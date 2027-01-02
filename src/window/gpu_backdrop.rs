//! Native Windows.UI.Composition (DirectComposition) GPU Backdrop Blur Engine
//! Hardware-accelerated 60-240Hz HostBackdropBlur + D2D GaussianBlur + Flip-Sequential D3D11 SwapChain
//! with zero GPU-to-CPU pixel readbacks. Falls back cleanly to GDI UpdateLayeredWindow on unsupported systems.

use std::mem::size_of;
use std::sync::atomic::{AtomicI32, Ordering};

use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
};
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBrush, CompositionClip, CompositionEffectBrush, CompositionEffectSourceParameter,
    CompositionGeometricClip, CompositionGeometry, CompositionPath, CompositionPathGeometry,
    CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::{E_INVALIDARG, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_SIZE_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1CreateFactory, ID2D1Factory, ID2D1Geometry,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_WRITE,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_PRESENT_PARAMETERS, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
    IDXGIAdapter, IDXGIDevice3, IDXGIFactory2, IDXGISwapChain1,
};
use windows::Win32::System::WinRT::Composition::{ICompositorDesktopInterop, ICompositorInterop};
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
    IGeometrySource2DInterop, IGeometrySource2DInterop_Impl, IGraphicsEffectD2D1Interop,
    IGraphicsEffectD2D1Interop_Impl,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::core::{HSTRING, Interface, PCWSTR, implement};

pub const GPU_BLUR_STANDARD_DEVIATION: f32 = 7.5;

pub fn union_dirty_rect(a: (u32, u32, u32, u32), b: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
    let a_valid = a.2 > a.0 && a.3 > a.1;
    let b_valid = b.2 > b.0 && b.3 > b.1;
    match (a_valid, b_valid) {
        (true, true) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
        (true, false) => a,
        (false, true) => b,
        (false, false) => (0, 0, 0, 0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BackdropClipShape {
    FloatingPill {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
    },
    TopNotch {
        x: f32,
        w: f32,
        h: f32,
        r: f32,
    },
}

impl BackdropClipShape {
    pub fn scaled(self, s: f32) -> Self {
        match self {
            Self::FloatingPill { x, y, w, h, r } => Self::FloatingPill {
                x: x * s,
                y: y * s,
                w: w * s,
                h: h * s,
                r: r * s,
            },
            Self::TopNotch { x, w, h, r } => Self::TopNotch {
                x: x * s,
                w: w * s,
                h: h * s,
                r: r * s,
            },
        }
    }
}

pub fn clip_approx_eq(
    a: Option<(BackdropClipShape, f32)>,
    b: Option<(BackdropClipShape, f32)>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some((sa, oa)), Some((sb, ob))) => {
            if (oa - ob).abs() >= 0.01 {
                return false;
            }
            match (sa, sb) {
                (
                    BackdropClipShape::FloatingPill {
                        x: ax,
                        y: ay,
                        w: aw,
                        h: ah,
                        r: ar,
                    },
                    BackdropClipShape::FloatingPill {
                        x: bx,
                        y: by,
                        w: bw,
                        h: bh,
                        r: br,
                    },
                ) => {
                    (ax - bx).abs() < 0.05
                        && (ay - by).abs() < 0.05
                        && (aw - bw).abs() < 0.05
                        && (ah - bh).abs() < 0.05
                        && (ar - br).abs() < 0.05
                }
                (
                    BackdropClipShape::TopNotch {
                        x: ax,
                        w: aw,
                        h: ah,
                        r: ar,
                    },
                    BackdropClipShape::TopNotch {
                        x: bx,
                        w: bw,
                        h: bh,
                        r: br,
                    },
                ) => {
                    (ax - bx).abs() < 0.05
                        && (aw - bw).abs() < 0.05
                        && (ah - bh).abs() < 0.05
                        && (ar - br).abs() < 0.05
                }
                _ => false,
            }
        }
        _ => false,
    }
}

fn sub_approx_eq(
    a: Option<(f32, f32, f32, f32, f32, f32)>,
    b: Option<(f32, f32, f32, f32, f32, f32)>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some((ax, ay, aw, ah, ar, ao)), Some((bx, by, bw, bh, br, bo))) => {
            (ax - bx).abs() < 0.05
                && (ay - by).abs() < 0.05
                && (aw - bw).abs() < 0.05
                && (ah - bh).abs() < 0.05
                && (ar - br).abs() < 0.05
                && (ao - bo).abs() < 0.01
        }
        _ => false,
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlurEffect {
    blur_amount: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for GaussianBlurEffect_Impl {}

impl IGraphicsEffect_Impl for GaussianBlurEffect_Impl {
    fn Name(&self) -> windows_core::Result<HSTRING> {
        Ok(HSTRING::from("GaussianBlur"))
    }

    fn SetName(&self, _name: &HSTRING) -> windows_core::Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect_Impl {
    fn GetEffectId(&self) -> windows_core::Result<windows_core::GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows_core::Result<()> {
        let name_str = unsafe { name.to_string() }.unwrap_or_default();
        if name_str == "BlurAmount" {
            unsafe {
                if !index.is_null() {
                    *index = 0;
                }
                if !mapping.is_null() {
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                }
            }
            Ok(())
        } else {
            Err(windows_core::Error::from(E_INVALIDARG))
        }
    }

    fn GetPropertyCount(&self) -> windows_core::Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> windows_core::Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(self.blur_amount)?.cast(),
            // D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION = SPEED (0) for minimal laptop iGPU load
            1 => PropertyValue::CreateUInt32(0)?.cast(),
            // D2D1_GAUSSIANBLUR_PROP_BORDER_MODE = HARD (1) to avoid dark edge halo
            2 => PropertyValue::CreateUInt32(1)?.cast(),
            _ => Err(windows_core::Error::from(E_INVALIDARG)),
        }
    }

    fn GetSource(&self, index: u32) -> windows_core::Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(windows_core::Error::from(E_INVALIDARG))
        }
    }

    fn GetSourceCount(&self) -> windows_core::Result<u32> {
        Ok(1)
    }
}

#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct D2DNotchGeometrySource {
    fallback_factory: ID2D1Factory,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
}

impl IGeometrySource2D_Impl for D2DNotchGeometrySource_Impl {}

impl IGeometrySource2DInterop_Impl for D2DNotchGeometrySource_Impl {
    fn GetGeometry(&self) -> windows_core::Result<ID2D1Geometry> {
        build_top_notch_d2d_geometry(
            &self.fallback_factory,
            self.x,
            self.w,
            self.h,
            self.bottom_radius,
        )
    }

    fn TryGetGeometryUsingFactory(
        &self,
        factory: Option<&ID2D1Factory>,
    ) -> windows_core::Result<ID2D1Geometry> {
        let f = factory.unwrap_or(&self.fallback_factory);
        build_top_notch_d2d_geometry(f, self.x, self.w, self.h, self.bottom_radius)
    }
}

fn build_top_notch_d2d_geometry(
    factory: &ID2D1Factory,
    x: f32,
    w: f32,
    h: f32,
    bottom_radius: f32,
) -> windows_core::Result<ID2D1Geometry> {
    let r_bottom = bottom_radius.min(w * 0.5).min(h * 0.5).max(0.5);
    let r_top = r_bottom;

    unsafe {
        let path_geom = factory.CreatePathGeometry()?;
        let sink = path_geom.Open()?;

        sink.BeginFigure(
            D2D_POINT_2F {
                x: x - r_top,
                y: 0.0,
            },
            D2D1_FIGURE_BEGIN_FILLED,
        );
        sink.AddLine(D2D_POINT_2F {
            x: x + w + r_top,
            y: 0.0,
        });
        // Top-right concave flare into screen bezel
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: D2D_POINT_2F { x: x + w, y: r_top },
            size: D2D_SIZE_F {
                width: r_top,
                height: r_top,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.AddLine(D2D_POINT_2F {
            x: x + w,
            y: (h - r_bottom).max(r_top),
        });
        // Bottom-right convex corner
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: D2D_POINT_2F {
                x: x + w - r_bottom,
                y: h,
            },
            size: D2D_SIZE_F {
                width: r_bottom,
                height: r_bottom,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.AddLine(D2D_POINT_2F {
            x: x + r_bottom,
            y: h,
        });
        // Bottom-left convex corner
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: D2D_POINT_2F {
                x,
                y: (h - r_bottom).max(r_top),
            },
            size: D2D_SIZE_F {
                width: r_bottom,
                height: r_bottom,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.AddLine(D2D_POINT_2F { x, y: r_top });
        // Top-left concave flare into screen bezel
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: D2D_POINT_2F {
                x: x - r_top,
                y: 0.0,
            },
            size: D2D_SIZE_F {
                width: r_top,
                height: r_top,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });

        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        path_geom.cast()
    }
}

#[derive(Clone)]
pub struct GpuSharedContext {
    pub d3d_device: ID3D11Device,
    pub d3d_context: ID3D11DeviceContext,
    pub dxgi_device: IDXGIDevice3,
    pub d2d_factory: ID2D1Factory,
    pub compositor: Compositor,
    pub blur_brush: Option<CompositionEffectBrush>,
    pub blur_sigma: f32,
}

pub struct GpuBackdropCompositor {
    // Visual tree & clips dropped first before underlying D3D11/DXGI/DQ resources
    width: usize,
    height: usize,
    blur_sigma: f32,
    host_backdrop_enabled: bool,
    last_main: Option<(BackdropClipShape, f32)>,
    last_sub: Option<(f32, f32, f32, f32, f32, f32)>,
    last_main_was_pill: bool,
    has_presented_full: bool,
    prev_dirty: [(u32, u32, u32, u32); 2],
    main_pill_geom: CompositionRoundedRectangleGeometry,
    main_notch_geom: Option<CompositionPathGeometry>,
    main_clip: CompositionGeometricClip,
    sub_pill_geom: CompositionRoundedRectangleGeometry,
    sub_backdrop_visual: SpriteVisual,
    main_backdrop_visual: SpriteVisual,
    _ui_visual: SpriteVisual,
    root: ContainerVisual,
    blur_brush: Option<CompositionEffectBrush>,
    _target: DesktopWindowTarget,
    compositor: Compositor,
    d2d_factory: ID2D1Factory,
    swap_chain: IDXGISwapChain1,
    staging_tex: Option<ID3D11Texture2D>,
    d3d_context: ID3D11DeviceContext,
    dxgi_device: IDXGIDevice3,
    d3d_device: ID3D11Device,
    _dq_controller: Option<DispatcherQueueController>,
}

static DIAGNOSTIC_GPU_INIT_STATUS: AtomicI32 = AtomicI32::new(0);

#[allow(dead_code)]
pub fn gpu_backdrop_init_status() -> i32 {
    DIAGNOSTIC_GPU_INIT_STATUS.load(Ordering::Relaxed)
}

fn create_staging_texture(
    d3d_device: &ID3D11Device,
    width: usize,
    height: usize,
) -> windows_core::Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width.max(1) as u32,
        Height: height.max(1) as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
    };
    let mut tex: Option<ID3D11Texture2D> = None;
    unsafe {
        d3d_device.CreateTexture2D(&desc, None, Some(&mut tex))?;
    }
    tex.ok_or_else(|| windows_core::Error::from(E_INVALIDARG))
}

fn create_blur_brush(
    compositor: &Compositor,
    blur_amount: f32,
) -> windows_core::Result<CompositionEffectBrush> {
    let source_param = CompositionEffectSourceParameter::Create(&HSTRING::from("source"))?;
    let source: IGraphicsEffectSource = source_param.cast()?;
    let effect: IGraphicsEffect = GaussianBlurEffect {
        blur_amount: blur_amount.max(1.0),
        source,
    }
    .into();
    let effect_factory = compositor.CreateEffectFactory(&effect)?;
    let blur_brush = effect_factory.CreateBrush()?;
    let host_backdrop = compositor.CreateHostBackdropBrush()?;
    blur_brush.SetSourceParameter(&HSTRING::from("source"), &host_backdrop)?;
    Ok(blur_brush)
}

impl GpuBackdropCompositor {
    pub fn shared_context(&self) -> GpuSharedContext {
        GpuSharedContext {
            d3d_device: self.d3d_device.clone(),
            d3d_context: self.d3d_context.clone(),
            dxgi_device: self.dxgi_device.clone(),
            d2d_factory: self.d2d_factory.clone(),
            compositor: self.compositor.clone(),
            blur_brush: self.blur_brush.clone(),
            blur_sigma: self.blur_sigma,
        }
    }

    pub fn is_host_backdrop_enabled(&self) -> bool {
        self.host_backdrop_enabled
    }

    #[allow(dead_code)]
    pub fn new(hwnd: HWND, width: usize, height: usize) -> windows_core::Result<Self> {
        Self::new_with_blur(hwnd, width, height, GPU_BLUR_STANDARD_DEVIATION)
    }

    pub fn new_with_blur(
        hwnd: HWND,
        width: usize,
        height: usize,
        blur_sigma: f32,
    ) -> windows_core::Result<Self> {
        Self::new_with_blur_and_host_backdrop(hwnd, width, height, blur_sigma, true)
    }

    pub fn new_with_blur_and_host_backdrop(
        hwnd: HWND,
        width: usize,
        height: usize,
        blur_sigma: f32,
        host_backdrop_enabled: bool,
    ) -> windows_core::Result<Self> {
        let dq_controller = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        };

        let feature_levels = [
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];

        let mut d3d_device_opt: Option<ID3D11Device> = None;
        let mut d3d_context_opt: Option<ID3D11DeviceContext> = None;
        let hw_res = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device_opt),
                None,
                Some(&mut d3d_context_opt),
            )
        };
        if hw_res.is_err() {
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_device_opt),
                    None,
                    Some(&mut d3d_context_opt),
                )?;
            }
        }

        let d3d_device = d3d_device_opt.ok_or_else(|| windows_core::Error::from(E_INVALIDARG))?;
        let d3d_context = d3d_context_opt.ok_or_else(|| windows_core::Error::from(E_INVALIDARG))?;
        let dxgi_device: IDXGIDevice3 = d3d_device.cast()?;
        let d2d_factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let _ = unsafe { dxgi_device.SetMaximumFrameLatency(1) };

        let compositor = Compositor::new()?;
        let blur_sigma = blur_sigma.max(1.0);
        let blur_brush = if host_backdrop_enabled {
            Some(create_blur_brush(&compositor, blur_sigma)?)
        } else {
            None
        };

        let shared = GpuSharedContext {
            d3d_device,
            d3d_context,
            dxgi_device,
            d2d_factory,
            compositor,
            blur_brush,
            blur_sigma,
        };

        Self::from_components(
            hwnd,
            width,
            height,
            shared,
            blur_sigma,
            host_backdrop_enabled,
            Some(dq_controller),
        )
    }

    #[allow(dead_code)]
    pub fn new_shared(
        hwnd: HWND,
        width: usize,
        height: usize,
        shared: &GpuSharedContext,
    ) -> windows_core::Result<Self> {
        Self::new_shared_with_blur(hwnd, width, height, shared, GPU_BLUR_STANDARD_DEVIATION)
    }

    pub fn new_shared_with_blur(
        hwnd: HWND,
        width: usize,
        height: usize,
        shared: &GpuSharedContext,
        blur_sigma: f32,
    ) -> windows_core::Result<Self> {
        Self::new_shared_with_blur_and_host_backdrop(hwnd, width, height, shared, blur_sigma, true)
    }

    pub fn new_shared_with_blur_and_host_backdrop(
        hwnd: HWND,
        width: usize,
        height: usize,
        shared: &GpuSharedContext,
        blur_sigma: f32,
        host_backdrop_enabled: bool,
    ) -> windows_core::Result<Self> {
        let mut s = shared.clone();
        let sigma = blur_sigma.max(1.0);
        if host_backdrop_enabled {
            let needs_new = s.blur_brush.is_none() || (sigma - s.blur_sigma).abs() > 0.25;
            if needs_new {
                if let Ok(b) = create_blur_brush(&s.compositor, sigma) {
                    s.blur_brush = Some(b);
                    s.blur_sigma = sigma;
                }
            }
        } else {
            s.blur_brush = None;
        }
        Self::from_components(hwnd, width, height, s, sigma, host_backdrop_enabled, None)
    }

    fn from_components(
        hwnd: HWND,
        width: usize,
        height: usize,
        shared: GpuSharedContext,
        blur_sigma: f32,
        initial_host_backdrop_enabled: bool,
        dq_controller: Option<DispatcherQueueController>,
    ) -> windows_core::Result<Self> {
        let adapter: IDXGIAdapter = unsafe { shared.dxgi_device.GetAdapter()? };
        let dxgi_factory: IDXGIFactory2 = unsafe { adapter.GetParent()? };

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width as u32,
            Height: height as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swap_chain =
            unsafe { dxgi_factory.CreateSwapChainForComposition(&shared.d3d_device, &desc, None)? };

        let compositor = &shared.compositor;
        let desktop_interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { desktop_interop.CreateDesktopWindowTarget(hwnd, true)? };

        let root = compositor.CreateContainerVisual()?;
        let full_size = Vector2 {
            X: width as f32,
            Y: height as f32,
        };
        root.SetSize(full_size)?;
        target.SetRoot(&root)?;

        // Layer 1: Main notch / pill live GPU backdrop blur (tightly sized to active geometry)
        let tiny_size = Vector2 { X: 1.0, Y: 1.0 };
        let initial_blur_brush = if initial_host_backdrop_enabled {
            shared.blur_brush
        } else {
            None
        };
        let main_pill_geom = compositor.CreateRoundedRectangleGeometry()?;
        let main_clip = compositor.CreateGeometricClipWithGeometry(&main_pill_geom)?;
        let main_backdrop_visual = compositor.CreateSpriteVisual()?;
        main_backdrop_visual.SetSize(tiny_size)?;
        if let Some(ref b) = initial_blur_brush {
            main_backdrop_visual.SetBrush(b)?;
        } else {
            main_backdrop_visual.SetBrush(None::<&CompositionBrush>)?;
        }
        main_backdrop_visual.SetClip(&main_clip.cast::<CompositionClip>()?)?;
        main_backdrop_visual.SetIsVisible(false)?;

        // Layer 2: Floating sub-notification live GPU backdrop blur (tightly sized to sub-pill bounds)
        let sub_pill_geom = compositor.CreateRoundedRectangleGeometry()?;
        let sub_clip = compositor.CreateGeometricClipWithGeometry(&sub_pill_geom)?;
        let sub_backdrop_visual = compositor.CreateSpriteVisual()?;
        sub_backdrop_visual.SetSize(tiny_size)?;
        if let Some(ref b) = initial_blur_brush {
            sub_backdrop_visual.SetBrush(b)?;
        } else {
            sub_backdrop_visual.SetBrush(None::<&CompositionBrush>)?;
        }
        sub_backdrop_visual.SetClip(&sub_clip.cast::<CompositionClip>()?)?;
        sub_backdrop_visual.SetIsVisible(false)?;

        // Layer 3: Foreground UI / tint / glass specular rim + typography via Direct3D11 SwapChain
        let comp_interop: ICompositorInterop = compositor.cast()?;
        let ui_surface = unsafe { comp_interop.CreateCompositionSurfaceForSwapChain(&swap_chain)? };
        let ui_brush = compositor.CreateSurfaceBrushWithSurface(&ui_surface)?;
        let ui_visual = compositor.CreateSpriteVisual()?;
        ui_visual.SetSize(full_size)?;
        ui_visual.SetBrush(&ui_brush)?;

        let children = root.Children()?;
        children.InsertAtTop(&main_backdrop_visual)?;
        children.InsertAtTop(&sub_backdrop_visual)?;
        children.InsertAtTop(&ui_visual)?;

        DIAGNOSTIC_GPU_INIT_STATUS.store(1, Ordering::Relaxed);

        Ok(Self {
            width,
            height,
            blur_sigma,
            host_backdrop_enabled: initial_host_backdrop_enabled,
            last_main: None,
            last_sub: None,
            last_main_was_pill: true,
            has_presented_full: false,
            prev_dirty: [(0, 0, width as u32, height as u32); 2],
            main_pill_geom,
            main_notch_geom: None,
            main_clip,
            sub_pill_geom,
            sub_backdrop_visual,
            main_backdrop_visual,
            _ui_visual: ui_visual,
            root,
            blur_brush: initial_blur_brush,
            _target: target,
            compositor: shared.compositor,
            d2d_factory: shared.d2d_factory,
            swap_chain,
            staging_tex: None,
            d3d_context: shared.d3d_context,
            dxgi_device: shared.dxgi_device,
            d3d_device: shared.d3d_device,
            _dq_controller: dq_controller,
        })
    }

    pub fn resize(
        &mut self,
        new_w: usize,
        new_h: usize,
        blur_sigma: f32,
    ) -> windows_core::Result<()> {
        let nw = new_w.max(1);
        let nh = new_h.max(1);
        let size_changed = nw != self.width || nh != self.height;
        if size_changed {
            self.staging_tex = None;
            unsafe {
                self.swap_chain.ResizeBuffers(
                    2,
                    nw as u32,
                    nh as u32,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                self.dxgi_device.Trim();
            }
            let full_size = Vector2 {
                X: nw as f32,
                Y: nh as f32,
            };
            self.root.SetSize(full_size)?;
            self._ui_visual.SetSize(full_size)?;
            self.width = nw;
            self.height = nh;
            self.last_main = None;
            self.last_sub = None;
            self.has_presented_full = false;
            self.prev_dirty = [(0, 0, nw as u32, nh as u32); 2];
        }
        let target_sigma = blur_sigma.max(1.0);
        if (self.blur_sigma - target_sigma).abs() > 0.25 {
            self.blur_sigma = target_sigma;
            if self.host_backdrop_enabled {
                if let Ok(new_brush) = create_blur_brush(&self.compositor, target_sigma) {
                    let _ = self.main_backdrop_visual.SetBrush(&new_brush);
                    let _ = self.sub_backdrop_visual.SetBrush(&new_brush);
                    self.blur_brush = Some(new_brush);
                }
            } else {
                self.blur_brush = None;
            }
        }
        Ok(())
    }

    pub fn update_backdrop_shapes(
        &mut self,
        main: Option<(BackdropClipShape, f32)>,
        sub_pill: Option<(f32, f32, f32, f32, f32, f32)>,
    ) {
        if !self.host_backdrop_enabled {
            let _ = self.main_backdrop_visual.SetIsVisible(false);
            let _ = self.sub_backdrop_visual.SetIsVisible(false);
            self.last_main = None;
            self.last_sub = None;
            return;
        }
        if !clip_approx_eq(self.last_main, main) {
            self.last_main = main;
            match main {
                None => {
                    let _ = self.main_backdrop_visual.SetIsVisible(false);
                }
                Some((shape, opacity)) => {
                    let _ = self.main_backdrop_visual.SetIsVisible(true);
                    let _ = self
                        .main_backdrop_visual
                        .SetOpacity(opacity.clamp(0.0, 1.0));
                    match shape {
                        BackdropClipShape::FloatingPill { x, y, w, h, r } => {
                            let rad = r.min(w * 0.5).min(h * 0.5).max(0.5);
                            let _ =
                                self.main_backdrop_visual
                                    .SetOffset(Vector3 { X: x, Y: y, Z: 0.0 });
                            let _ = self.main_backdrop_visual.SetSize(Vector2 { X: w, Y: h });
                            let _ = self.main_pill_geom.SetOffset(Vector2 { X: 0.0, Y: 0.0 });
                            let _ = self.main_pill_geom.SetSize(Vector2 { X: w, Y: h });
                            let _ = self
                                .main_pill_geom
                                .SetCornerRadius(Vector2 { X: rad, Y: rad });
                            if !self.last_main_was_pill {
                                if let Ok(g) = self.main_pill_geom.cast::<CompositionGeometry>() {
                                    let _ = self.main_clip.SetGeometry(&g);
                                }
                                self.last_main_was_pill = true;
                            }
                        }
                        BackdropClipShape::TopNotch { x, w, h, r } => {
                            let r_top = r.min(w * 0.5).min(h * 0.5).max(0.5);
                            let vis_x = (x - r_top).max(0.0);
                            let vis_w = (w + r_top * 2.0).min((self.width as f32 - vis_x).max(1.0));
                            let _ = self.main_backdrop_visual.SetOffset(Vector3 {
                                X: vis_x,
                                Y: 0.0,
                                Z: 0.0,
                            });
                            let _ = self
                                .main_backdrop_visual
                                .SetSize(Vector2 { X: vis_w, Y: h });
                            let src: IGeometrySource2D = D2DNotchGeometrySource {
                                fallback_factory: self.d2d_factory.clone(),
                                x: x - vis_x,
                                w,
                                h,
                                bottom_radius: r,
                            }
                            .into();
                            if let Ok(path) = CompositionPath::Create(&src) {
                                if let Some(ref notch_geom) = self.main_notch_geom {
                                    let _ = notch_geom.SetPath(&path);
                                    if self.last_main_was_pill {
                                        if let Ok(g) = notch_geom.cast::<CompositionGeometry>() {
                                            let _ = self.main_clip.SetGeometry(&g);
                                        }
                                    }
                                    self.last_main_was_pill = false;
                                } else if let Ok(path_geom) =
                                    self.compositor.CreatePathGeometryWithPath(&path)
                                {
                                    if let Ok(g) = path_geom.cast::<CompositionGeometry>() {
                                        let _ = self.main_clip.SetGeometry(&g);
                                        self.last_main_was_pill = false;
                                    }
                                    self.main_notch_geom = Some(path_geom);
                                }
                            }
                        }
                    }
                }
            }
        }

        if !sub_approx_eq(self.last_sub, sub_pill) {
            self.last_sub = sub_pill;
            match sub_pill {
                None => {
                    let _ = self.sub_backdrop_visual.SetIsVisible(false);
                }
                Some((x, y, w, h, r, opacity)) => {
                    let rad = r.min(w * 0.5).min(h * 0.5).max(0.5);
                    let _ = self
                        .sub_backdrop_visual
                        .SetOffset(Vector3 { X: x, Y: y, Z: 0.0 });
                    let _ = self.sub_backdrop_visual.SetSize(Vector2 { X: w, Y: h });
                    let _ = self.sub_pill_geom.SetOffset(Vector2 { X: 0.0, Y: 0.0 });
                    let _ = self.sub_pill_geom.SetSize(Vector2 { X: w, Y: h });
                    let _ = self
                        .sub_pill_geom
                        .SetCornerRadius(Vector2 { X: rad, Y: rad });
                    let _ = self.sub_backdrop_visual.SetOpacity(opacity.clamp(0.0, 1.0));
                    let _ = self.sub_backdrop_visual.SetIsVisible(true);
                }
            }
        }
    }

    fn upload_rect(
        &mut self,
        backbuffer: &ID3D11Texture2D,
        pixels: &[u32],
        rect: (u32, u32, u32, u32),
    ) {
        let w_u32 = self.width as u32;
        let h_u32 = self.height as u32;
        let l = rect.0.min(w_u32);
        let t = rect.1.min(h_u32);
        let r = rect.2.min(w_u32);
        let b = rect.3.min(h_u32);
        if r <= l || b <= t {
            return;
        }
        if self.staging_tex.is_none() {
            self.staging_tex =
                create_staging_texture(&self.d3d_device, self.width, self.height).ok();
        }
        unsafe {
            if let Some(ref staging) = self.staging_tex {
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                if self
                    .d3d_context
                    .Map(staging, 0, D3D11_MAP_WRITE, 0, Some(&mut mapped))
                    .is_ok()
                    && !mapped.pData.is_null()
                {
                    let row_bytes = (r - l) as usize * 4;
                    let dst_pitch = mapped.RowPitch as usize;
                    let dst_base = mapped.pData as *mut u8;
                    for row in (t as usize)..(b as usize) {
                        let src_ptr =
                            pixels.as_ptr().add(row * self.width + (l as usize)) as *const u8;
                        let dst_ptr = dst_base.add(row * dst_pitch + (l as usize) * 4);
                        std::ptr::copy_nonoverlapping(src_ptr, dst_ptr, row_bytes);
                    }
                    self.d3d_context.Unmap(staging, 0);
                    let src_box = D3D11_BOX {
                        left: l,
                        top: t,
                        front: 0,
                        right: r,
                        bottom: b,
                        back: 1,
                    };
                    self.d3d_context.CopySubresourceRegion(
                        backbuffer,
                        0,
                        l,
                        t,
                        0,
                        staging,
                        0,
                        Some(&src_box),
                    );
                    return;
                }
            }

            let dst_box = D3D11_BOX {
                left: l,
                top: t,
                front: 0,
                right: r,
                bottom: b,
                back: 1,
            };
            let src_ptr = pixels
                .as_ptr()
                .add((t as usize) * self.width + (l as usize));
            self.d3d_context.UpdateSubresource(
                backbuffer,
                0,
                Some(&dst_box),
                src_ptr as *const _,
                (self.width * 4) as u32,
                0,
            );
        }
    }

    pub fn present_ui_buffer(&mut self, pixels: &[u32], dirty: Option<(u32, u32, u32, u32)>) {
        if pixels.len() != self.width * self.height {
            return;
        }
        unsafe {
            if let Ok(backbuffer) = self.swap_chain.GetBuffer::<ID3D11Texture2D>(0) {
                let w_u32 = self.width as u32;
                let h_u32 = self.height as u32;

                if !self.has_presented_full || dirty.is_none() {
                    self.upload_rect(&backbuffer, pixels, (0, 0, w_u32, h_u32));
                    let _ = self.swap_chain.Present(0, DXGI_PRESENT(0));
                    self.has_presented_full = true;
                    self.prev_dirty = [(0, 0, w_u32, h_u32); 2];
                    return;
                }

                let (l, t, r, b) = dirty.unwrap();
                let cur = (l.min(w_u32), t.min(h_u32), r.min(w_u32), b.min(h_u32));
                let upload = union_dirty_rect(
                    cur,
                    union_dirty_rect(self.prev_dirty[0], self.prev_dirty[1]),
                );
                self.prev_dirty = [cur, self.prev_dirty[0]];

                if upload.2 > upload.0 && upload.3 > upload.1 {
                    self.upload_rect(&backbuffer, pixels, upload);
                    let mut dirty_rc = RECT {
                        left: upload.0 as i32,
                        top: upload.1 as i32,
                        right: upload.2 as i32,
                        bottom: upload.3 as i32,
                    };
                    let params = DXGI_PRESENT_PARAMETERS {
                        DirtyRectsCount: 1,
                        pDirtyRects: &mut dirty_rc,
                        pScrollRect: std::ptr::null_mut(),
                        pScrollOffset: std::ptr::null_mut(),
                    };
                    if self
                        .swap_chain
                        .Present1(0, DXGI_PRESENT(0), &params)
                        .is_err()
                    {
                        self.upload_rect(&backbuffer, pixels, (0, 0, w_u32, h_u32));
                        let _ = self.swap_chain.Present(0, DXGI_PRESENT(0));
                        self.prev_dirty = [(0, 0, w_u32, h_u32); 2];
                    }
                }
            }
        }
    }

    pub fn set_host_backdrop_enabled(&mut self, enabled: bool) {
        if self.host_backdrop_enabled == enabled {
            return;
        }
        self.host_backdrop_enabled = enabled;
        if enabled {
            self.refresh_host_backdrop();
        } else {
            let _ = self
                .main_backdrop_visual
                .SetBrush(None::<&CompositionBrush>);
            let _ = self.sub_backdrop_visual.SetBrush(None::<&CompositionBrush>);
            let _ = self.main_backdrop_visual.SetIsVisible(false);
            let _ = self.sub_backdrop_visual.SetIsVisible(false);
            self.blur_brush = None;
            self.last_main = None;
            self.last_sub = None;
            self.has_presented_full = false;
        }
    }

    pub fn refresh_host_backdrop(&mut self) {
        if !self.host_backdrop_enabled {
            return;
        }
        if let Ok(new_brush) = create_blur_brush(&self.compositor, self.blur_sigma) {
            let _ = self.main_backdrop_visual.SetBrush(&new_brush);
            let _ = self.sub_backdrop_visual.SetBrush(&new_brush);
            self.blur_brush = Some(new_brush);
        }
        self.last_main = None;
        self.last_sub = None;
        self.has_presented_full = false;
        self.prev_dirty = [(0, 0, self.width as u32, self.height as u32); 2];
    }

    pub fn release_staging_and_trim(&mut self) {
        self.staging_tex = None;
        unsafe {
            self.dxgi_device.Trim();
        }
    }

    pub fn trim_gpu_memory(&self) {
        unsafe {
            self.dxgi_device.Trim();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::UI::Composition::CompositionEffectSourceParameter;

    #[test]
    fn test_gaussian_blur_effect_interop() {
        let param = CompositionEffectSourceParameter::Create(&HSTRING::from("source")).unwrap();
        let src: IGraphicsEffectSource = param.cast().unwrap();
        let effect = GaussianBlurEffect {
            blur_amount: GPU_BLUR_STANDARD_DEVIATION,
            source: src,
        };
        let interop: IGraphicsEffectD2D1Interop = effect.into();
        unsafe {
            assert_eq!(interop.GetEffectId().unwrap(), CLSID_D2D1GaussianBlur);
            assert_eq!(interop.GetPropertyCount().unwrap(), 3);
            assert_eq!(interop.GetSourceCount().unwrap(), 1);
            assert_eq!(
                interop.GetProperty(0).unwrap().GetSingle().unwrap(),
                GPU_BLUR_STANDARD_DEVIATION
            );
            assert_eq!(interop.GetProperty(1).unwrap().GetUInt32().unwrap(), 0);
            assert_eq!(interop.GetProperty(2).unwrap().GetUInt32().unwrap(), 1);
            assert!(interop.GetProperty(3).is_err());
            assert!(interop.GetSource(0).is_ok());
            assert!(interop.GetSource(1).is_err());
        }
    }

    #[test]
    fn test_union_dirty_rect() {
        assert_eq!(
            union_dirty_rect((100, 10, 300, 60), (250, 20, 420, 90)),
            (100, 10, 420, 90)
        );
        assert_eq!(
            union_dirty_rect((0, 0, 0, 0), (150, 8, 520, 48)),
            (150, 8, 520, 48)
        );
        assert_eq!(
            union_dirty_rect((150, 8, 520, 48), (10, 10, 10, 20)),
            (150, 8, 520, 48)
        );
        assert_eq!(union_dirty_rect((0, 0, 0, 0), (5, 5, 5, 5)), (0, 0, 0, 0));
    }

    #[test]
    fn test_clip_approx_eq() {
        let a = Some((
            BackdropClipShape::FloatingPill {
                x: 292.0,
                y: 8.0,
                w: 236.0,
                h: 32.0,
                r: 16.0,
            },
            1.0,
        ));
        let b = Some((
            BackdropClipShape::FloatingPill {
                x: 292.02,
                y: 8.01,
                w: 236.0,
                h: 32.0,
                r: 16.0,
            },
            1.0,
        ));
        let c = Some((
            BackdropClipShape::TopNotch {
                x: 292.0,
                w: 236.0,
                h: 32.0,
                r: 16.0,
            },
            1.0,
        ));
        assert!(clip_approx_eq(a, b));
        assert!(!clip_approx_eq(a, c));
        assert!(!clip_approx_eq(a, None));
        assert!(clip_approx_eq(None, None));
    }
}
