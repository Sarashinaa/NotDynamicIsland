//! High-resolution Dock icon extraction, PE resource inspection, and area/bilinear resamplers.
use super::*;
// =========================================================================
// High-Res 64x64 + Pre-Baked Resting Icon Cache
// =========================================================================

#[derive(Clone)]
pub struct CachedDockIcon {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    pub mip64_pixels: Vec<u32>,
    pub rest_size: usize,
    pub rest_pixels: Vec<u32>,
}

pub struct DockIconCache {
    entries: HashMap<String, CachedDockIcon>,
    order: Vec<String>,
}

impl DockIconCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: Vec::new(),
        }
    }

    pub fn get_or_load(&mut self, item: &DockItem, base_icon_px: u32) -> &CachedDockIcon {
        let target_rest = base_icon_px.max(16) as usize;
        if !self.entries.contains_key(&item.icon_key) {
            if self.entries.len() >= MAX_CACHED_ICONS {
                if let Some(oldest) = self.order.first().cloned() {
                    self.order.remove(0);
                    self.entries.remove(&oldest);
                }
            }
            let mut loaded = load_dock_icon(item);
            crate::render::buffer::premultiply_argb_inplace(&mut loaded.pixels);
            // Supersample 256px masters down to 96px with exact box-area averaging to eliminate
            // diagonal aliasing while keeping cached memory compact (~36 KB per icon).
            if loaded.width > 96 || loaded.height > 96 {
                let ds_w = 96.min(loaded.width);
                let ds_h = 96.min(loaded.height);
                loaded.pixels = resample_icon_premul_area(
                    &loaded.pixels,
                    loaded.width,
                    loaded.height,
                    ds_w,
                    ds_h,
                );
                loaded.width = ds_w;
                loaded.height = ds_h;
            }
            loaded.mip64_pixels =
                resample_icon_premul_area(&loaded.pixels, loaded.width, loaded.height, 64, 64);
            loaded.rest_size = target_rest;
            loaded.rest_pixels = resample_icon_premul_area(
                &loaded.pixels,
                loaded.width,
                loaded.height,
                target_rest,
                target_rest,
            );
            self.order.push(item.icon_key.clone());
            self.entries.insert(item.icon_key.clone(), loaded);
        }
        let entry = self
            .entries
            .get_mut(&item.icon_key)
            .expect("inserted icon must exist");
        if entry.rest_size != target_rest {
            entry.rest_size = target_rest;
            entry.rest_pixels = resample_icon_premul_area(
                &entry.pixels,
                entry.width,
                entry.height,
                target_rest,
                target_rest,
            );
        }
        entry
    }

    pub fn get_cached(&self, icon_key: &str) -> Option<(Vec<u32>, usize, usize)> {
        self.entries
            .get(icon_key)
            .map(|e| (e.pixels.clone(), e.width, e.height))
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}

pub(super) fn path_ext_lower(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

pub(super) fn is_pe_icon_file(path: &str) -> bool {
    matches!(
        path_ext_lower(path).as_str(),
        "exe" | "dll" | "ico" | "cpl" | "icl" | "ocx" | "scr"
    )
}

pub(super) fn is_dll_icon_container(path: &str) -> bool {
    matches!(path_ext_lower(path).as_str(), "dll" | "cpl" | "icl" | "ocx")
}

pub(super) fn is_exe_file(path: &str) -> bool {
    path_ext_lower(path) == "exe"
}

pub(super) fn parse_grp_icon_dir_max_dim(hmod: isize, res_name: PCWSTR) -> u32 {
    pub(super) const RT_GROUP_ICON: usize = 14;
    unsafe {
        let hr = FindResourceW(hmod, res_name, PCWSTR(RT_GROUP_ICON as *const u16));
        if hr == 0 {
            return 0;
        }
        let sz = SizeofResource(hmod, hr) as usize;
        if sz < 6 {
            return 0;
        }
        let hglobal = LoadResource(hmod, hr);
        if hglobal == 0 {
            return 0;
        }
        let ptr = LockResource(hglobal) as *const u8;
        if ptr.is_null() {
            return 0;
        }
        let bytes = std::slice::from_raw_parts(ptr, sz);
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        let mut max_dim = 0u32;
        for i in 0..count {
            let off = 6 + i * 14;
            if off + 14 > sz {
                break;
            }
            let bw = if bytes[off] == 0 {
                256u32
            } else {
                bytes[off] as u32
            };
            let bh = if bytes[off + 1] == 0 {
                256u32
            } else {
                bytes[off + 1] as u32
            };
            max_dim = max_dim.max(bw).max(bh);
        }
        max_dim
    }
}

pub(super) struct EnumIconGroupState {
    target_index: Option<usize>,
    total: usize,
    max_dim: u32,
}

unsafe extern "system" fn enum_icon_group_proc(
    hmod: isize,
    _res_type: PCWSTR,
    res_name: PCWSTR,
    lparam: LPARAM,
) -> BOOL {
    let state = unsafe { &mut *(lparam.0 as *mut EnumIconGroupState) };
    if state.target_index == Some(state.total) {
        state.max_dim = parse_grp_icon_dir_max_dim(hmod, res_name);
    }
    state.total += 1;
    BOOL(1)
}

pub(super) fn inspect_pe_icon_group(path: &str, icon_index: i32) -> Option<(usize, u32)> {
    pub(super) const LOAD_LIBRARY_AS_DATAFILE: u32 = 0x0000_0002;
    pub(super) const LOAD_LIBRARY_AS_IMAGE_RESOURCE: u32 = 0x0000_0020;
    pub(super) const RT_GROUP_ICON: usize = 14;

    let wide = to_wide_null(path);
    unsafe {
        let mut hmod = LoadLibraryExW(
            PCWSTR(wide.as_ptr()),
            HANDLE::default(),
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        );
        if hmod == 0 {
            hmod = LoadLibraryExW(
                PCWSTR(wide.as_ptr()),
                HANDLE::default(),
                LOAD_LIBRARY_AS_DATAFILE,
            );
        }
        if hmod == 0 {
            return None;
        }

        let mut state = EnumIconGroupState {
            target_index: if icon_index >= 0 {
                Some(icon_index as usize)
            } else {
                None
            },
            total: 0,
            max_dim: 0,
        };
        if icon_index < 0 {
            let res_id = icon_index.unsigned_abs();
            if res_id <= 0xFFFF {
                state.max_dim =
                    parse_grp_icon_dir_max_dim(hmod, PCWSTR(res_id as usize as *const u16));
            }
        }
        let _ = EnumResourceNamesW(
            hmod,
            PCWSTR(RT_GROUP_ICON as *const u16),
            Some(enum_icon_group_proc),
            LPARAM(&mut state as *mut _ as isize),
        );
        if icon_index < 0 && state.total == 0 && state.max_dim > 0 {
            state.total = 1;
        }
        let _ = FreeLibrary(hmod);
        Some((state.total, state.max_dim))
    }
}

pub(super) fn extract_pe_icon_argb(
    path: &str,
    icon_index: i32,
    size_px: i32,
) -> Option<CachedDockIcon> {
    let wide = to_wide_null(path);
    let mut hicon = HICON::default();
    let mut icon_id = 0u32;
    let extracted = unsafe {
        PrivateExtractIconsW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            size_px,
            size_px,
            &mut hicon,
            &mut icon_id,
            1,
            0,
        )
    };
    if extracted == 0 || extracted == u32::MAX || hicon.is_invalid() {
        return None;
    }
    let res = read_hicon_argb(hicon);
    unsafe {
        let _ = DestroyIcon(hicon);
    }
    res
}

pub(crate) fn is_shell_framed_small_icon(pixels: &[u32], w: usize, h: usize) -> bool {
    if w < 64 || h < 64 || pixels.len() < w * h {
        return false;
    }
    let mut top_hits = 0usize;
    let mut bot_hits = 0usize;
    for x in 4..w - 4 {
        if ((pixels[x] >> 24) & 0xFF) > 10
            || ((pixels[w + x] >> 24) & 0xFF) > 10
            || ((pixels[2 * w + x] >> 24) & 0xFF) > 10
        {
            top_hits += 1;
        }
        if ((pixels[(h - 1) * w + x] >> 24) & 0xFF) > 10
            || ((pixels[(h - 2) * w + x] >> 24) & 0xFF) > 10
            || ((pixels[(h - 3) * w + x] >> 24) & 0xFF) > 10
        {
            bot_hits += 1;
        }
    }
    let mut left_hits = 0usize;
    let mut right_hits = 0usize;
    for y in 4..h - 4 {
        let row = y * w;
        if ((pixels[row] >> 24) & 0xFF) > 10
            || ((pixels[row + 1] >> 24) & 0xFF) > 10
            || ((pixels[row + 2] >> 24) & 0xFF) > 10
        {
            left_hits += 1;
        }
        if ((pixels[row + (w - 1)] >> 24) & 0xFF) > 10
            || ((pixels[row + (w - 2)] >> 24) & 0xFF) > 10
            || ((pixels[row + (w - 3)] >> 24) & 0xFF) > 10
        {
            right_hits += 1;
        }
    }
    let span_x = w - 8;
    let span_y = h - 8;
    let has_border = top_hits * 100 >= span_x * 85
        && bot_hits * 100 >= span_x * 85
        && left_hits * 100 >= span_y * 85
        && right_hits * 100 >= span_y * 85;

    let pad = (w / 32).max(6);
    if pad * 2 >= w || pad * 2 >= h {
        return false;
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in pad..h - pad {
        let row = y * w;
        for x in pad..w - pad {
            if ((pixels[row + x] >> 24) & 0xFF) > 12 {
                found = true;
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }
    if !found || max_x < min_x || max_y < min_y {
        return false;
    }
    let iw = max_x - min_x + 1;
    let ih = max_y - min_y + 1;

    (has_border && iw * 100 <= w * 55 && ih * 100 <= h * 55)
        || (!has_border && iw * 100 <= w * 40 && ih * 100 <= h * 40)
}

pub(crate) fn crop_inner_icon_square(pixels: &[u32], w: usize, h: usize) -> Option<CachedDockIcon> {
    if w < 16 || h < 16 || pixels.len() < w * h {
        return None;
    }
    let pad = (w / 32).max(6);
    if pad * 2 >= w || pad * 2 >= h {
        return None;
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in pad..h - pad {
        let row = y * w;
        for x in pad..w - pad {
            if ((pixels[row + x] >> 24) & 0xFF) > 12 {
                found = true;
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }
    if !found || max_x < min_x || max_y < min_y {
        return None;
    }
    let iw = max_x - min_x + 1;
    let ih = max_y - min_y + 1;
    if iw < 4 || ih < 4 {
        return None;
    }
    let max_span = iw.max(ih);
    let margin = (max_span / 16).max(2);
    let side = (max_span + margin * 2).min(w.min(h));
    let dst_x0 = (side.saturating_sub(iw)) / 2;
    let dst_y0 = (side.saturating_sub(ih)) / 2;
    let mut out = vec![0u32; side * side];
    for ry in 0..ih {
        let dy = dst_y0 + ry;
        if dy >= side {
            break;
        }
        let src_row = (min_y + ry) * w;
        let dst_row = dy * side;
        for rx in 0..iw {
            let dx = dst_x0 + rx;
            if dx >= side {
                break;
            }
            out[dst_row + dx] = pixels[src_row + min_x + rx];
        }
    }
    Some(CachedDockIcon {
        width: side,
        height: side,
        pixels: out,
        mip64_pixels: Vec::new(),
        rest_size: 0,
        rest_pixels: Vec::new(),
    })
}

pub(super) fn extract_best_shell_icon(
    path: &str,
    pe_fallback: Option<(&str, i32)>,
) -> Option<CachedDockIcon> {
    let icon = extract_shell_item_icon(path, 256)?;
    if !is_shell_framed_small_icon(&icon.pixels, icon.width, icon.height) {
        return Some(icon);
    }

    if let Some((pe_path, pe_idx)) = pe_fallback {
        if let Some((_, max_dim)) = inspect_pe_icon_group(pe_path, pe_idx) {
            if max_dim >= 64 {
                if let Some(pe_icon) = extract_pe_icon_argb(pe_path, pe_idx, 256) {
                    if !is_shell_framed_small_icon(&pe_icon.pixels, pe_icon.width, pe_icon.height) {
                        return Some(pe_icon);
                    }
                }
            }
        }
    }

    if let Some(i48) = extract_shell_item_icon(path, 48) {
        if !is_shell_framed_small_icon(&i48.pixels, i48.width, i48.height) {
            return Some(i48);
        }
    }
    if let Some(i32_ico) = extract_shell_item_icon(path, 32) {
        if !is_shell_framed_small_icon(&i32_ico.pixels, i32_ico.width, i32_ico.height) {
            return Some(i32_ico);
        }
    }

    crop_inner_icon_square(&icon.pixels, icon.width, icon.height).or(Some(icon))
}

pub(super) fn load_dock_icon(item: &DockItem) -> CachedDockIcon {
    let exists_or_shell = |p: &str| {
        !p.is_empty() && (p.to_ascii_lowercase().starts_with("shell:") || Path::new(p).exists())
    };
    let is_pwa = item.id.starts_with("run:pwa:")
        || item.icon_key.starts_with("run:pwa:")
        || item.args.to_ascii_lowercase().contains("--app=");

    // 1. Explicit non-zero icon_index or DLL/CPL/ICL/OCX icon container
    if !item.icon_path.is_empty()
        && Path::new(&item.icon_path).exists()
        && is_pe_icon_file(&item.icon_path)
        && (item.icon_index != 0 || is_dll_icon_container(&item.icon_path))
    {
        let req_sz = match inspect_pe_icon_group(&item.icon_path, item.icon_index) {
            Some((_, m)) if m >= 64 => 256,
            Some((_, m)) if m >= 48 => 48,
            Some((_, m)) if m > 0 => 32,
            _ => 256,
        };
        if let Some(icon) = extract_pe_icon_argb(&item.icon_path, item.icon_index, req_sz) {
            return icon;
        }
    }

    // 2. Standalone PWAs (e.g. YouTube app window) carry their site icon on the window HICON
    // or on their AppsFolder / .ico source, whereas host browsers carry the browser icon.
    if is_pwa && !item.hwnds.is_empty() {
        if exists_or_shell(&item.icon_path)
            && (item.icon_path.to_ascii_lowercase().starts_with("shell:")
                || item.icon_path.to_ascii_lowercase().ends_with(".ico"))
        {
            if let Some(icon) = extract_best_shell_icon(&item.icon_path, None) {
                return icon;
            }
        }
        for &raw in &item.hwnds {
            if let Some(icon) = extract_window_hicon_argb(HWND(raw as *mut _)) {
                return icon;
            }
        }
    }

    // 3. Running .exe with 0 embedded PE icon groups (launcher / WinUI3 / scripting hosts):
    // prefer the live window HICON over Shell's generic white-window executable icon.
    if !item.hwnds.is_empty()
        && is_exe_file(&item.icon_path)
        && Path::new(&item.icon_path).exists()
        && matches!(inspect_pe_icon_group(&item.icon_path, 0), Some((0, _)))
    {
        for &raw in &item.hwnds {
            if let Some(icon) = extract_window_hicon_argb(HWND(raw as *mut _)) {
                return icon;
            }
        }
    }

    // 4. Primary icon_path via Shell image factory with framed-small-icon rescue
    let pe_fallback = if is_pe_icon_file(&item.icon_path) && Path::new(&item.icon_path).exists() {
        Some((item.icon_path.as_str(), item.icon_index))
    } else if is_pe_icon_file(&item.target_path) && Path::new(&item.target_path).exists() {
        Some((item.target_path.as_str(), 0))
    } else {
        None
    };

    if exists_or_shell(&item.icon_path) {
        if let Some(icon) = extract_best_shell_icon(&item.icon_path, pe_fallback) {
            return icon;
        }
    }

    // 5. Secondary target_path via Shell image factory
    if item.target_path != item.icon_path && exists_or_shell(&item.target_path) {
        if let Some(icon) = extract_best_shell_icon(&item.target_path, pe_fallback) {
            return icon;
        }
    }

    // 6. Window HICON, SHGetFileInfoW, and monogram tile fallbacks
    if !item.hwnds.is_empty() {
        for &raw in &item.hwnds {
            if let Some(icon) = extract_window_hicon_argb(HWND(raw as *mut _)) {
                return icon;
            }
        }
    }
    if Path::new(&item.target_path).exists() {
        if let Some(icon) = extract_shgetfileinfo_icon(&item.target_path) {
            return icon;
        }
    }
    if !item.icon_path.is_empty() && Path::new(&item.icon_path).exists() {
        if let Some(icon) = extract_shgetfileinfo_icon(&item.icon_path) {
            return icon;
        }
    }
    build_monogram_tile(&item.label)
}

pub(super) fn extract_shell_item_icon(path: &str, size_px: i32) -> Option<CachedDockIcon> {
    let wide = to_wide_null(path);
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbm = factory
            .GetImage(
                SIZE {
                    cx: size_px,
                    cy: size_px,
                },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .or_else(|_| {
                factory.GetImage(
                    SIZE {
                        cx: size_px,
                        cy: size_px,
                    },
                    SIIGBF_ICONONLY,
                )
            })
            .ok()?;
        let res = read_hbitmap_argb(hbm, None);
        let _ = DeleteObject(hbm);
        res
    }
}

pub(super) fn try_copy_read_hicon(raw_icon: usize) -> Option<CachedDockIcon> {
    if raw_icon == 0 {
        return None;
    }
    unsafe {
        let hicon = HICON(raw_icon as *mut _);
        if let Ok(copied) = CopyIcon(hicon) {
            let res = read_hicon_argb(copied);
            let _ = DestroyIcon(copied);
            return res;
        }
        read_hicon_argb(hicon)
    }
}

pub(super) fn keep_larger_icon(best: &mut Option<CachedDockIcon>, cand: Option<CachedDockIcon>) {
    if let Some(c) = cand {
        let replace = match best {
            None => true,
            Some(prev) => c.width.max(c.height) > prev.width.max(prev.height),
        };
        if replace {
            *best = Some(c);
        }
    }
}

pub(super) fn extract_window_hicon_argb(hwnd: HWND) -> Option<CachedDockIcon> {
    unsafe {
        let mut best: Option<CachedDockIcon> = None;

        let mut big_icon = 0usize;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(1), // ICON_BIG
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            40,
            Some(&mut big_icon),
        );
        keep_larger_icon(&mut best, try_copy_read_hicon(big_icon));
        if best.as_ref().map(|i| i.width >= 48).unwrap_or(false) {
            return best;
        }

        let class_big = GetClassLongPtrW(hwnd, GCLP_HICON);
        keep_larger_icon(&mut best, try_copy_read_hicon(class_big));
        if best.as_ref().map(|i| i.width >= 32).unwrap_or(false) {
            return best;
        }

        let mut small2 = 0usize;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(2), // ICON_SMALL2
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            40,
            Some(&mut small2),
        );
        keep_larger_icon(&mut best, try_copy_read_hicon(small2));

        if best.is_none() {
            let mut small = 0usize;
            let _ = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(0), // ICON_SMALL
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                40,
                Some(&mut small),
            );
            keep_larger_icon(&mut best, try_copy_read_hicon(small));
        }

        if best.is_none() {
            let class_sm = GetClassLongPtrW(hwnd, GCLP_HICONSM);
            keep_larger_icon(&mut best, try_copy_read_hicon(class_sm));
        }

        best
    }
}

pub(super) fn extract_shgetfileinfo_icon(path: &str) -> Option<CachedDockIcon> {
    let wide = to_wide_null(path);
    let mut shfi = SHFILEINFOW::default();
    unsafe {
        let ok = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok != 0 && !shfi.hIcon.is_invalid() {
            let res = read_hicon_argb(shfi.hIcon);
            let _ = DestroyIcon(shfi.hIcon);
            return res;
        }
    }
    None
}

pub(super) fn read_hicon_argb(hicon: HICON) -> Option<CachedDockIcon> {
    unsafe {
        let mut info = ICONINFO::default();
        if GetIconInfo(hicon, &mut info).is_err() {
            return None;
        }
        let mask_opt = if !info.hbmMask.is_invalid() {
            Some(info.hbmMask)
        } else {
            None
        };
        let res = if !info.hbmColor.is_invalid() {
            read_hbitmap_argb(info.hbmColor, mask_opt)
        } else {
            None
        };
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask);
        }
        res
    }
}

pub(super) fn read_hbitmap_argb(hbm: HBITMAP, mask_hbm: Option<HBITMAP>) -> Option<CachedDockIcon> {
    unsafe {
        let mut bmp = BITMAP::default();
        if GetObjectW(
            hbm,
            size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let w = bmp.bmWidth.max(0) as usize;
        let h = bmp.bmHeight.unsigned_abs() as usize;
        if w == 0 || h == 0 || w > 512 || h > 512 {
            return None;
        }

        let hdc = CreateCompatibleDC(HDC::default());
        if hdc.is_invalid() {
            return None;
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u32; w * h];
        let lines = GetDIBits(
            hdc,
            hbm,
            0,
            h as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        let has_any_alpha = pixels.iter().any(|&p| (p >> 24) != 0);
        if lines != 0 && !has_any_alpha {
            if let Some(mhbm) = mask_hbm {
                let mut mask_px = vec![0u32; w * h];
                let mlines = GetDIBits(
                    hdc,
                    mhbm,
                    0,
                    h as u32,
                    Some(mask_px.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
                if mlines != 0 {
                    for (px, &m) in pixels.iter_mut().zip(mask_px.iter()) {
                        // In Win32 ICONINFO hbmMask, 0 = opaque icon foreground, 1/white = transparent
                        if (m & 0x00FF_FFFF) == 0 {
                            *px |= 0xFF00_0000;
                        } else {
                            *px &= 0x00FF_FFFF;
                        }
                    }
                }
            }
        }
        let _ = DeleteDC(hdc);
        if lines == 0 {
            return None;
        }

        normalize_argb_icon_pixels(&mut pixels);
        if pixels.iter().all(|&p| (p >> 24) == 0) {
            return None;
        }

        Some(CachedDockIcon {
            width: w,
            height: h,
            pixels,
            mip64_pixels: Vec::new(),
            rest_size: 0,
            rest_pixels: Vec::new(),
        })
    }
}

pub(super) fn normalize_argb_icon_pixels(pixels: &mut [u32]) {
    let has_any_alpha = pixels.iter().any(|&p| (p >> 24) != 0);
    if !has_any_alpha {
        for p in pixels.iter_mut() {
            if (*p & 0x00FF_FFFF) != 0 {
                *p |= 0xFF00_0000;
            }
        }
        return;
    }

    // Detect if bitmap carries premultiplied semi-transparent edges (RGB never exceeds A)
    let mut saw_semi = false;
    let mut all_rgb_le_alpha = true;
    for &p in pixels.iter() {
        let a = (p >> 24) & 0xFF;
        if a > 0 && a < 255 {
            saw_semi = true;
            let r = (p >> 16) & 0xFF;
            let g = (p >> 8) & 0xFF;
            let b = p & 0xFF;
            if r > a || g > a || b > a {
                all_rgb_le_alpha = false;
                break;
            }
        }
    }

    if saw_semi && all_rgb_le_alpha {
        for p in pixels.iter_mut() {
            let a = (*p >> 24) & 0xFF;
            if a > 0 && a < 255 {
                let r = ((((*p >> 16) & 0xFF) * 255) / a).min(255);
                let g = ((((*p >> 8) & 0xFF) * 255) / a).min(255);
                let b = (((*p & 0xFF) * 255) / a).min(255);
                *p = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }
}

pub(super) fn build_monogram_tile(label: &str) -> CachedDockIcon {
    let size = 128usize;
    let mut pixels = vec![0u32; size * size];
    let hash = label.bytes().fold(0x811c_9dc5u32, |acc, b| {
        acc.wrapping_mul(16_777_619) ^ b as u32
    });
    let palette: [(u8, u8, u8); 5] = [
        (56, 130, 246),
        (99, 102, 241),
        (16, 185, 129),
        (245, 158, 11),
        (236, 72, 153),
    ];
    let (br, bg, bb) = palette[(hash as usize) % palette.len()];

    let pad = 12.0f32;
    let half = (size as f32 - pad * 2.0) * 0.5;
    let rad = 28.0f32;
    let cx = size as f32 * 0.5;
    let cy = size as f32 * 0.5;

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dx = (px - cx).abs() - (half - rad);
            let dy = (py - cy).abs() - (half - rad);
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - rad;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.01 {
                let shade = 1.08 - (py / size as f32) * 0.22;
                let r = (br as f32 * shade).clamp(0.0, 255.0) as u8;
                let g = (bg as f32 * shade).clamp(0.0, 255.0) as u8;
                let b = (bb as f32 * shade).clamp(0.0, 255.0) as u8;
                let a = (cov * 245.0).round() as u32;
                pixels[y * size + x] =
                    (a << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
            }
        }
    }

    // Minimal crisp centered glyph dot/ring indicator for Settings/unknown apps
    let ch = label.chars().next().unwrap_or('A').to_ascii_uppercase();
    let is_settings = label.to_ascii_lowercase().contains("setting");
    for y in 40..88 {
        for x in 40..88 {
            let dx = (x as f32 + 0.5) - cx;
            let dy = (y as f32 + 0.5) - cy;
            let dist = dx.hypot(dy);
            let on = if is_settings {
                (dist - 16.0).abs() <= 4.4 || dist <= 5.2
            } else {
                // Clean geometric initial-inspired center emblem
                let bar = dy.abs() <= 4.4 && dx.abs() <= 14.0;
                let stem = dx.abs() <= 4.4 && dy.abs() <= 17.0;
                if matches!(ch, 'H' | 'T' | 'E' | 'F' | 'L') {
                    bar || stem
                } else {
                    (dist - 15.0).abs() <= 4.4
                }
            };
            if on {
                pixels[y * size + x] = 0xFF_FFFFFF;
            }
        }
    }

    CachedDockIcon {
        width: size,
        height: size,
        pixels,
        mip64_pixels: Vec::new(),
        rest_size: 0,
        rest_pixels: Vec::new(),
    }
}

/// Exact box/area-averaged downsampler for premultiplied ARGB icons (eliminates jagged diagonal edges).
pub fn resample_icon_premul_area(
    src: &[u32],
    sw: usize,
    sh: usize,
    dw: usize,
    dh: usize,
) -> Vec<u32> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh {
        return Vec::new();
    }
    if sw == dw && sh == dh {
        return src[..sw * sh].to_vec();
    }
    if sw <= dw && sh <= dh {
        return resample_icon_premul_bilinear(src, sw, sh, dw, dh);
    }

    let mut dst = vec![0u32; dw * dh];
    let scale_x = sw as f32 / dw as f32;
    let scale_y = sh as f32 / dh as f32;

    for dy in 0..dh {
        let sy0f = dy as f32 * scale_y;
        let sy1f = (dy + 1) as f32 * scale_y;
        let iy0 = (sy0f.floor() as usize).min(sh - 1);
        let iy1 = ((sy1f.ceil() as usize).saturating_sub(1)).min(sh - 1);

        for dx in 0..dw {
            let sx0f = dx as f32 * scale_x;
            let sx1f = (dx + 1) as f32 * scale_x;
            let ix0 = (sx0f.floor() as usize).min(sw - 1);
            let ix1 = ((sx1f.ceil() as usize).saturating_sub(1)).min(sw - 1);

            let mut sum_a = 0.0f32;
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_w = 0.0f32;

            for sy in iy0..=iy1 {
                let wy = (sy1f.min((sy + 1) as f32) - sy0f.max(sy as f32)).max(0.0);
                if wy <= 0.0 {
                    continue;
                }
                let row = sy * sw;
                for sx in ix0..=ix1 {
                    let wx = (sx1f.min((sx + 1) as f32) - sx0f.max(sx as f32)).max(0.0);
                    let w = wx * wy;
                    if w <= 0.0 {
                        continue;
                    }
                    sum_w += w;
                    let c = src[row + sx];
                    if c != 0 {
                        sum_a += (c >> 24) as f32 * w;
                        sum_r += ((c >> 16) & 0xFF) as f32 * w;
                        sum_g += ((c >> 8) & 0xFF) as f32 * w;
                        sum_b += (c & 0xFF) as f32 * w;
                    }
                }
            }

            if sum_w > 0.0 {
                let inv = 1.0 / sum_w;
                let a = (sum_a * inv).round().clamp(0.0, 255.0) as u32;
                if a == 0 {
                    continue;
                }
                let r = ((sum_r * inv).round().clamp(0.0, 255.0) as u32).min(a);
                let g = ((sum_g * inv).round().clamp(0.0, 255.0) as u32).min(a);
                let b = ((sum_b * inv).round().clamp(0.0, 255.0) as u32).min(a);
                dst[dy * dw + dx] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }
    dst
}

pub fn resample_icon_premul_bilinear(
    src: &[u32],
    sw: usize,
    sh: usize,
    dw: usize,
    dh: usize,
) -> Vec<u32> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh {
        return Vec::new();
    }
    if sw == dw && sh == dh {
        return src[..sw * sh].to_vec();
    }
    let mut dst = vec![0u32; dw * dh];
    let max_sx = (sw - 1) as f32;
    let max_sy = (sh - 1) as f32;

    for dy in 0..dh {
        let sy = (((dy as f32 + 0.5) / dh as f32) * sh as f32 - 0.5).clamp(0.0, max_sy);
        let sy0 = sy.floor() as usize;
        let sy1 = (sy0 + 1).min(sh - 1);
        let fy_q8 = ((sy - sy0 as f32) * 256.0).round() as u32;
        let inv_fy = 256 - fy_q8;
        let row0 = sy0 * sw;
        let row1 = sy1 * sw;

        for dx in 0..dw {
            let sx = (((dx as f32 + 0.5) / dw as f32) * sw as f32 - 0.5).clamp(0.0, max_sx);
            let sx0 = sx.floor() as usize;
            let sx1 = (sx0 + 1).min(sw - 1);
            let fx_q8 = ((sx - sx0 as f32) * 256.0).round() as u32;
            let inv_fx = 256 - fx_q8;

            let c00 = src[row0 + sx0];
            let c10 = src[row0 + sx1];
            let c01 = src[row1 + sx0];
            let c11 = src[row1 + sx1];
            if (c00 | c10 | c01 | c11) == 0 {
                continue;
            }

            let w00 = (inv_fx * inv_fy + 128) >> 8;
            let w10 = (fx_q8 * inv_fy + 128) >> 8;
            let w01 = (inv_fx * fy_q8 + 128) >> 8;
            let w11 = (fx_q8 * fy_q8 + 128) >> 8;

            let a = (((c00 >> 24) * w00
                + (c10 >> 24) * w10
                + (c01 >> 24) * w01
                + (c11 >> 24) * w11
                + 128)
                >> 8)
                .min(255);
            if a == 0 {
                continue;
            }
            let r = ((((c00 >> 16) & 0xFF) * w00
                + ((c10 >> 16) & 0xFF) * w10
                + ((c01 >> 16) & 0xFF) * w01
                + ((c11 >> 16) & 0xFF) * w11
                + 128)
                >> 8)
                .min(a);
            let g = ((((c00 >> 8) & 0xFF) * w00
                + ((c10 >> 8) & 0xFF) * w10
                + ((c01 >> 8) & 0xFF) * w01
                + ((c11 >> 8) & 0xFF) * w11
                + 128)
                >> 8)
                .min(a);
            let b = (((c00 & 0xFF) * w00
                + (c10 & 0xFF) * w10
                + (c01 & 0xFF) * w01
                + (c11 & 0xFF) * w11
                + 128)
                >> 8)
                .min(a);
            dst[dy * dw + dx] = (a << 24) | (r << 16) | (g << 8) | b;
        }
    }
    dst
}
