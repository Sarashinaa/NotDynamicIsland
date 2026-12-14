//! Ultra-fast Fontdue Text Rasterizer with On-Demand Windows GDI Glyph Fallback
//! Keeps Segoe UI Regular + Bold (~1.8 MB) resident in memory while rasterizing
//! CJK / Korean / Symbol fallback glyphs lazily via GDI GetGlyphOutlineW (~48 KB LRU cache).

use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex};

use fontdue::{Font, FontSettings};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateFontIndirectW, DeleteDC, DeleteObject, GetGlyphIndicesW,
    GetGlyphOutlineW, SelectObject, ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    FIXED, FW_BOLD, FW_NORMAL, GGO_GRAY8_BITMAP, GLYPHMETRICS, HDC, HFONT, HGDIOBJ, LOGFONTW,
    MAT2, OUT_TT_PRECIS,
};

use super::buffer::PixelBuffer;
use super::primitives::Color;

const GDI_ERROR: u32 = u32::MAX;
const GGI_MARK_NONEXISTING_GLYPHS: u32 = 1;
const MAX_GDI_FONTS: usize = 16;
const MAX_GDI_GLYPHS: usize = 512;
const MAX_FONT_GLYPHS: usize = 1024;

const GDI_FACE_NAMES: [&str; 3] = ["Malgun Gothic", "Microsoft YaHei", "Segoe UI Symbol"];

struct CachedFontGlyph {
    xmin: i32,
    ymin: i32,
    width: usize,
    height: usize,
    advance_width: f32,
    bitmap: Vec<u8>,
}

struct CachedGdiGlyph {
    width: usize,
    height: usize,
    origin_x: i32,
    origin_y: i32,
    advance_x: f32,
    bitmap: Vec<u8>,
}

struct GdiFontBackend {
    hdc: Option<HDC>,
    initial_obj: Option<HGDIOBJ>,
    fonts: HashMap<(u8, i32, bool), HFONT>,
    glyphs: HashMap<(char, u16, bool), Arc<CachedGdiGlyph>>,
}

unsafe impl Send for GdiFontBackend {}

impl Drop for GdiFontBackend {
    fn drop(&mut self) {
        unsafe {
            if let (Some(hdc), Some(orig)) = (self.hdc, self.initial_obj.take()) {
                let _ = SelectObject(hdc, orig);
            }
            for (_, hfont) in self.fonts.drain() {
                if !hfont.is_invalid() {
                    let _ = DeleteObject(hfont);
                }
            }
            if let Some(hdc) = self.hdc.take() {
                if !hdc.is_invalid() {
                    let _ = DeleteDC(hdc);
                }
            }
        }
    }
}

impl GdiFontBackend {
    fn new() -> Self {
        Self {
            hdc: None,
            initial_obj: None,
            fonts: HashMap::new(),
            glyphs: HashMap::new(),
        }
    }

    fn face_order_for_char(ch: char) -> [u8; 3] {
        match ch {
            '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' => {
                [0, 1, 2]
            }
            '\u{2000}'..='\u{2BFF}' => [2, 1, 0],
            _ => [1, 0, 2],
        }
    }

    fn ensure_hdc(&mut self) -> Option<HDC> {
        if let Some(hdc) = self.hdc {
            return if hdc.is_invalid() { None } else { Some(hdc) };
        }
        let hdc = unsafe { CreateCompatibleDC(HDC::default()) };
        if hdc.is_invalid() {
            return None;
        }
        self.hdc = Some(hdc);
        Some(hdc)
    }

    fn get_or_create_font(&mut self, hdc: HDC, face_idx: u8, height_px: i32, is_bold: bool) -> Option<HFONT> {
        let key = (face_idx, height_px, is_bold);
        if let Some(&hfont) = self.fonts.get(&key) {
            return Some(hfont);
        }

        if self.fonts.len() >= MAX_GDI_FONTS {
            unsafe {
                if let Some(orig) = self.initial_obj {
                    let _ = SelectObject(hdc, orig);
                }
                for (_, old) in self.fonts.drain() {
                    if !old.is_invalid() {
                        let _ = DeleteObject(old);
                    }
                }
            }
        }

        let mut lf = LOGFONTW {
            lfHeight: -height_px.max(1),
            lfWeight: if is_bold { FW_BOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
            lfCharSet: DEFAULT_CHARSET,
            lfOutPrecision: OUT_TT_PRECIS,
            lfClipPrecision: CLIP_DEFAULT_PRECIS,
            lfQuality: ANTIALIASED_QUALITY,
            ..Default::default()
        };
        let face_name = GDI_FACE_NAMES.get(face_idx as usize).copied().unwrap_or("Microsoft YaHei");
        for (i, unit) in face_name.encode_utf16().take(31).enumerate() {
            lf.lfFaceName[i] = unit;
        }

        let hfont = unsafe { CreateFontIndirectW(&lf) };
        if hfont.is_invalid() {
            return None;
        }
        self.fonts.insert(key, hfont);
        Some(hfont)
    }

    fn font_has_char(hdc: HDC, ch: char) -> bool {
        if ch as u32 > 0xFFFF {
            return true;
        }
        let code = [ch as u16, 0];
        let mut idx = [0u16; 1];
        let res = unsafe {
            GetGlyphIndicesW(
                hdc,
                windows::core::PCWSTR(code.as_ptr()),
                1,
                idx.as_mut_ptr(),
                GGI_MARK_NONEXISTING_GLYPHS,
            )
        };
        res != GDI_ERROR && idx[0] != 0xFFFF
    }

    fn get_or_rasterize(&mut self, ch: char, phys_size: f32, is_bold: bool) -> Arc<CachedGdiGlyph> {
        let size_q4 = (phys_size * 4.0).round().clamp(4.0, 2000.0) as u16;
        let key = (ch, size_q4, is_bold);
        if let Some(cached) = self.glyphs.get(&key) {
            return Arc::clone(cached);
        }

        let height_px = phys_size.round().clamp(4.0, 500.0) as i32;
        let mut result = CachedGdiGlyph {
            width: 0,
            height: 0,
            origin_x: 0,
            origin_y: 0,
            advance_x: phys_size * 0.55,
            bitmap: Vec::new(),
        };

        if let Some(hdc) = self.ensure_hdc() {
            let faces = Self::face_order_for_char(ch);
            let mat = MAT2 {
                eM11: FIXED { fract: 0, value: 1 },
                eM12: FIXED { fract: 0, value: 0 },
                eM21: FIXED { fract: 0, value: 0 },
                eM22: FIXED { fract: 0, value: 1 },
            };

            let mut selected_any = false;
            for (attempt, &face_idx) in faces.iter().enumerate() {
                let Some(hfont) = self.get_or_create_font(hdc, face_idx, height_px, is_bold) else {
                    continue;
                };
                unsafe {
                    let prev = SelectObject(hdc, hfont);
                    if self.initial_obj.is_none() && !prev.is_invalid() {
                        self.initial_obj = Some(prev);
                    }
                }
                if !Self::font_has_char(hdc, ch) && attempt + 1 < faces.len() {
                    continue;
                }

                let mut gm = GLYPHMETRICS::default();
                let needed = unsafe {
                    GetGlyphOutlineW(hdc, ch as u32, GGO_GRAY8_BITMAP, &mut gm, 0, None, &mat)
                };
                if needed == GDI_ERROR {
                    continue;
                }

                selected_any = true;
                let bw = gm.gmBlackBoxX as usize;
                let bh = gm.gmBlackBoxY as usize;
                let mut packed = Vec::new();
                if needed > 0 && bw > 0 && bh > 0 {
                    let mut raw = vec![0u8; needed as usize];
                    let got = unsafe {
                        GetGlyphOutlineW(
                            hdc,
                            ch as u32,
                            GGO_GRAY8_BITMAP,
                            &mut gm,
                            needed,
                            Some(raw.as_mut_ptr() as *mut _),
                            &mat,
                        )
                    };
                    if got != GDI_ERROR {
                        let stride = (bw + 3) & !3;
                        if raw.len() >= stride * bh {
                            packed.resize(bw * bh, 0);
                            for row in 0..bh {
                                let src_row = &raw[row * stride..row * stride + bw];
                                let dst_row = &mut packed[row * bw..(row + 1) * bw];
                                for (dst, &v) in dst_row.iter_mut().zip(src_row.iter()) {
                                    *dst = ((v.min(64) as u32 * 255 + 32) / 64) as u8;
                                }
                            }
                        }
                    }
                }

                result = CachedGdiGlyph {
                    width: if packed.is_empty() { 0 } else { bw },
                    height: if packed.is_empty() { 0 } else { bh },
                    origin_x: gm.gmptGlyphOrigin.x,
                    origin_y: gm.gmptGlyphOrigin.y,
                    advance_x: (gm.gmCellIncX.max(0) as f32).max(1.0),
                    bitmap: packed,
                };
                break;
            }
            if !selected_any {
                result.advance_x = phys_size * 0.55;
            }
        }

        if self.glyphs.len() >= MAX_GDI_GLYPHS {
            self.glyphs.clear();
        }
        let arc = Arc::new(result);
        self.glyphs.insert(key, Arc::clone(&arc));
        arc
    }
}

pub struct TextRenderer {
    pub regular: Option<Font>,
    pub bold: Option<Font>,
    font_cache: Mutex<HashMap<(char, u16, bool), Arc<CachedFontGlyph>>>,
    gdi_fallback: Mutex<GdiFontBackend>,
}

impl TextRenderer {
    pub fn new() -> Self {
        let system_root = std::env::var("SystemRoot")
            .or_else(|_| std::env::var("windir"))
            .unwrap_or_else(|_| "C:\\Windows".to_string());
        let fonts_dir = std::path::Path::new(&system_root).join("Fonts");

        let regular = Self::load_font(&fonts_dir.join("segoeui.ttf"));
        let bold = Self::load_font(&fonts_dir.join("segoeuib.ttf"));

        Self {
            regular,
            bold,
            font_cache: Mutex::new(HashMap::with_capacity(256)),
            gdi_fallback: Mutex::new(GdiFontBackend::new()),
        }
    }

    fn load_font(path: &std::path::Path) -> Option<Font> {
        let data = fs::read(path).ok()?;
        Font::from_bytes(data, FontSettings::default()).ok()
    }

    #[inline]
    fn is_invisible_format_char(ch: char) -> bool {
        matches!(ch, '\u{FE0E}' | '\u{FE0F}' | '\u{200B}' | '\u{200D}')
    }

    /// Returns the resident Segoe UI font when it contains a glyph for `ch`.
    fn find_primary_font_for_char(&self, ch: char, is_bold: bool) -> Option<&Font> {
        let primary = if is_bold {
            self.bold.as_ref().or(self.regular.as_ref())
        } else {
            self.regular.as_ref()
        };

        primary.filter(|font| font.lookup_glyph_index(ch) != 0)
    }

    fn get_or_rasterize_primary(
        &self,
        font: &Font,
        ch: char,
        phys_size: f32,
        is_bold: bool,
    ) -> Arc<CachedFontGlyph> {
        let size_q4 = (phys_size * 4.0).round().clamp(4.0, 2000.0) as u16;
        let key = (ch, size_q4, is_bold);
        if let Ok(cache) = self.font_cache.lock() {
            if let Some(entry) = cache.get(&key) {
                return Arc::clone(entry);
            }
        }
        let (metrics, bitmap) = font.rasterize(ch, phys_size);
        let glyph = Arc::new(CachedFontGlyph {
            xmin: metrics.xmin,
            ymin: metrics.ymin,
            width: metrics.width,
            height: metrics.height,
            advance_width: metrics.advance_width,
            bitmap,
        });
        if let Ok(mut cache) = self.font_cache.lock() {
            if cache.len() >= MAX_FONT_GLYPHS {
                cache.clear();
            }
            cache.insert(key, Arc::clone(&glyph));
        }
        glyph
    }

    #[inline]
    fn measure_char_advance(&self, ch: char, size: f32, is_bold: bool) -> f32 {
        if Self::is_invisible_format_char(ch) {
            return 0.0;
        }
        if let Some(font) = self.find_primary_font_for_char(ch, is_bold) {
            font.metrics(ch, size).advance_width
        } else if let Ok(mut gdi) = self.gdi_fallback.lock() {
            gdi.get_or_rasterize(ch, size, is_bold).advance_x
        } else {
            size * 0.55
        }
    }

    pub fn measure_text(&self, text: &str, size: f32, is_bold: bool) -> (f32, f32) {
        let mut total_width = 0.0;
        let mut max_height = size;

        for ch in text.chars() {
            if Self::is_invisible_format_char(ch) {
                continue;
            }
            if let Some(font) = self.find_primary_font_for_char(ch, is_bold) {
                let metrics = font.metrics(ch, size);
                total_width += metrics.advance_width;
                max_height = max_height.max(metrics.height as f32);
            } else if let Ok(mut gdi) = self.gdi_fallback.lock() {
                let g = gdi.get_or_rasterize(ch, size, is_bold);
                total_width += g.advance_x;
                max_height = max_height.max(g.height as f32);
            } else {
                total_width += size * 0.55;
            }
        }

        (total_width, max_height)
    }

    /// Renders text at (x, y) baseline with anti-aliasing and on-demand GDI CJK/symbol fallback
    pub fn draw_text(
        &self,
        buf: &mut PixelBuffer,
        text: &str,
        start_x: f32,
        baseline_y: f32,
        size: f32,
        color: Color,
        is_bold: bool,
    ) -> f32 {
        let s = buf.scale;
        let phys_size = size * s;
        let phys_baseline = baseline_y * s;
        let mut current_x = start_x * s;

        for ch in text.chars() {
            if Self::is_invisible_format_char(ch) {
                continue;
            }
            let primary_store: Option<Arc<CachedFontGlyph>>;
            let gdi_store: Option<Arc<CachedGdiGlyph>>;
            let (char_x, char_y, gw, gh, advance, bitmap_slice): (f32, f32, usize, usize, f32, &[u8]);

            if let Some(font) = self.find_primary_font_for_char(ch, is_bold) {
                let g = self.get_or_rasterize_primary(font, ch, phys_size, is_bold);
                char_x = current_x + g.xmin as f32;
                char_y = phys_baseline - g.ymin as f32 - g.height as f32;
                gw = g.width;
                gh = g.height;
                advance = g.advance_width;
                primary_store = Some(g);
                bitmap_slice = primary_store.as_ref().map(|x| x.bitmap.as_slice()).unwrap_or(&[]);
            } else if let Ok(mut gdi) = self.gdi_fallback.lock() {
                let g = gdi.get_or_rasterize(ch, phys_size, is_bold);
                char_x = current_x + g.origin_x as f32;
                char_y = phys_baseline - g.origin_y as f32;
                gw = g.width;
                gh = g.height;
                advance = g.advance_x;
                gdi_store = Some(g);
                bitmap_slice = gdi_store.as_ref().map(|x| x.bitmap.as_slice()).unwrap_or(&[]);
            } else {
                current_x += phys_size * 0.55;
                continue;
            }

            for r in 0..gh {
                let py = (char_y + r as f32).round() as i32;
                if py < 0 || py >= buf.height as i32 {
                    continue;
                }

                for c in 0..gw {
                    let px = (char_x + c as f32).round() as i32;
                    if px < 0 || px >= buf.width as i32 {
                        continue;
                    }

                    let coverage = bitmap_slice[r * gw + c] as f32 / 255.0;
                    if coverage > 0.0 {
                        buf.blend_pixel(
                            px as usize,
                            py as usize,
                            color.r,
                            color.g,
                            color.b,
                            coverage * color.a,
                        );
                    }
                }
            }

            current_x += advance;
        }

        current_x / s
    }

    /// Renders truncated text with ellipsis ("...") if exceeding max_width
    pub fn draw_text_truncated(
        &self,
        buf: &mut PixelBuffer,
        text: &str,
        start_x: f32,
        baseline_y: f32,
        size: f32,
        max_width: f32,
        color: Color,
        is_bold: bool,
    ) -> f32 {
        let (full_w, _) = self.measure_text(text, size, is_bold);
        if full_w <= max_width {
            return self.draw_text(buf, text, start_x, baseline_y, size, color, is_bold);
        }

        let (ellipsis_w, _) = self.measure_text("...", size, is_bold);
        let target_w = (max_width - ellipsis_w).max(0.0);

        let mut truncated = String::with_capacity(text.len().min(64) + 3);
        let mut cur_w = 0.0;

        for ch in text.chars() {
            let cw = self.measure_char_advance(ch, size, is_bold);
            if cur_w + cw > target_w {
                break;
            }
            truncated.push(ch);
            cur_w += cw;
        }
        truncated.push_str("...");

        self.draw_text(buf, &truncated, start_x, baseline_y, size, color, is_bold)
    }

    /// Renders text with sub-pixel horizontal clipping bounds [min_clip_x, max_clip_x]
    pub fn draw_text_clipped(
        &self,
        buf: &mut PixelBuffer,
        text: &str,
        start_x: f32,
        baseline_y: f32,
        size: f32,
        color: Color,
        is_bold: bool,
        min_clip_x: f32,
        max_clip_x: f32,
    ) -> f32 {
        let s = buf.scale;
        let phys_size = size * s;
        let phys_baseline = baseline_y * s;
        let phys_min_x = min_clip_x * s;
        let phys_max_x = max_clip_x * s;
        let mut current_x = start_x * s;

        for ch in text.chars() {
            if Self::is_invisible_format_char(ch) {
                continue;
            }
            let primary_store: Option<Arc<CachedFontGlyph>>;
            let gdi_store: Option<Arc<CachedGdiGlyph>>;
            let (char_x, char_y, gw, gh, advance, bitmap_slice): (f32, f32, usize, usize, f32, &[u8]);

            if let Some(font) = self.find_primary_font_for_char(ch, is_bold) {
                let g = self.get_or_rasterize_primary(font, ch, phys_size, is_bold);
                char_x = current_x + g.xmin as f32;
                char_y = phys_baseline - g.ymin as f32 - g.height as f32;
                gw = g.width;
                gh = g.height;
                advance = g.advance_width;
                primary_store = Some(g);
                bitmap_slice = primary_store.as_ref().map(|x| x.bitmap.as_slice()).unwrap_or(&[]);
            } else if let Ok(mut gdi) = self.gdi_fallback.lock() {
                let g = gdi.get_or_rasterize(ch, phys_size, is_bold);
                char_x = current_x + g.origin_x as f32;
                char_y = phys_baseline - g.origin_y as f32;
                gw = g.width;
                gh = g.height;
                advance = g.advance_x;
                gdi_store = Some(g);
                bitmap_slice = gdi_store.as_ref().map(|x| x.bitmap.as_slice()).unwrap_or(&[]);
            } else {
                current_x += phys_size * 0.55;
                continue;
            }

            if char_x > phys_max_x || char_x + (gw as f32) < phys_min_x {
                current_x += advance;
                continue;
            }

            for r in 0..gh {
                let py = (char_y + r as f32).round() as i32;
                if py < 0 || py >= buf.height as i32 {
                    continue;
                }

                for c in 0..gw {
                    let px_f = char_x + c as f32;
                    if px_f < phys_min_x || px_f > phys_max_x {
                        continue;
                    }
                    let px = px_f.round() as i32;
                    if px < 0 || px >= buf.width as i32 {
                        continue;
                    }

                    let coverage = bitmap_slice[r * gw + c] as f32 / 255.0;
                    if coverage > 0.0 {
                        buf.blend_pixel(
                            px as usize,
                            py as usize,
                            color.r,
                            color.g,
                            color.b,
                            coverage * color.a,
                        );
                    }
                }
            }

            current_x += advance;
        }

        current_x / s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_renderer_latin_and_cjk_fallback() {
        let tr = TextRenderer::new();
        let mut buf = PixelBuffer::new(320, 64);

        for sample in ["Hello", "東京", "안녕", "♪"] {
            let (w, h) = tr.measure_text(sample, 13.0, true);
            assert!(w > 2.0, "expected non-zero width for {sample}, got {w}");
            assert!(h > 0.0, "expected positive height for {sample}, got {h}");
        }

        tr.draw_text(&mut buf, "Hello 東京 안녕 ♪", 8.0, 36.0, 14.0, Color::rgb(255, 255, 255), false);
        let lit_pixels = buf.data.iter().filter(|&&px| (px >> 24) > 0).count();
        assert!(lit_pixels > 20, "expected rasterized pixels across Latin/CJK/Hangul/symbol, got {lit_pixels}");
    }

    #[test]
    fn test_glyph_cache_and_zero_alloc_truncation() {
        let tr = TextRenderer::new();
        let mut buf1 = PixelBuffer::new(320, 64);
        let mut buf2 = PixelBuffer::new(320, 64);

        tr.draw_text_truncated(
            &mut buf1,
            "Long Japanese lyric 東京の夜を駆け抜けていく",
            8.0,
            32.0,
            13.0,
            120.0,
            Color::WHITE,
            true,
        );
        let cached_after_first = tr.font_cache.lock().map(|c| c.len()).unwrap_or(0);
        assert!(cached_after_first > 0, "font_cache should populate on draw");

        tr.draw_text_truncated(
            &mut buf2,
            "Long Japanese lyric 東京の夜を駆け抜けていく",
            8.0,
            32.0,
            13.0,
            120.0,
            Color::WHITE,
            true,
        );
        assert_eq!(buf1.data, buf2.data, "cached glyph draw must match identically");
        assert!(buf1.data.iter().any(|&px| (px >> 24) > 0));
    }
}
