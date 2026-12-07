#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

pub const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;
pub const UNIT_PIXEL: i32 = 2;
pub const SMOOTHING_MODE_ANTI_ALIAS: i32 = 4;
pub const TEXT_RENDERING_HINT_ANTI_ALIAS: i32 = 4;
pub const COMPOSITING_QUALITY_HIGH_QUALITY: i32 = 2;
pub const INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC: i32 = 7;
pub const LINE_JOIN_ROUND: i32 = 2;
pub const FILL_MODE_WINDING: i32 = 1;
pub const STRING_FORMAT_FLAGS_NO_WRAP: i32 = 0x0000_1000;
pub const COLOR_ADJUST_TYPE_DEFAULT: i32 = 0;
pub const COLOR_MATRIX_FLAGS_DEFAULT: i32 = 0;
pub const MATRIX_ORDER_PREPEND: i32 = 0;
pub const COMBINE_MODE_REPLACE: i32 = 0;
pub const LINEAR_GRADIENT_HORIZONTAL: i32 = 0;
pub const LINEAR_GRADIENT_VERTICAL: i32 = 1;
pub const WRAP_MODE_TILE_FLIP_XY: i32 = 3;

#[repr(C)]
pub struct GdiplusStartupInput {
    pub GdiplusVersion: u32,
    pub DebugEventCallback: *const c_void,
    pub SuppressBackgroundThread: i32,
    pub SuppressExternalCodecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ColorMatrix {
    pub m: [[f32; 5]; 5],
}

impl ColorMatrix {
    pub fn with_alpha(alpha: f32) -> Self {
        Self {
            m: [
                [1.0, 0.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, alpha.clamp(0.0, 1.0), 0.0],
                [0.0, 0.0, 0.0, 0.0, 1.0],
            ],
        }
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryA(lpLibFileName: *const c_char) -> *mut c_void;
    fn GetProcAddress(hModule: *mut c_void, lpProcName: *const c_char) -> *mut c_void;
}

pub struct GdiplusApi {
    pub GdiplusStartup: unsafe extern "system" fn(*mut usize, *const GdiplusStartupInput, *mut c_void) -> i32,
    pub GdiplusShutdown: unsafe extern "system" fn(usize),
    pub GdipCreateBitmapFromScan0: unsafe extern "system" fn(i32, i32, i32, i32, *mut u8, *mut *mut c_void) -> i32,
    pub GdipGetImageGraphicsContext: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    pub GdipDeleteGraphics: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipDisposeImage: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipGraphicsClear: unsafe extern "system" fn(*mut c_void, u32) -> i32,
    pub GdipSetSmoothingMode: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    pub GdipSetTextRenderingHint: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    pub GdipSetCompositingQuality: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    pub GdipSetInterpolationMode: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    pub GdipCreateSolidFill: unsafe extern "system" fn(u32, *mut *mut c_void) -> i32,
    pub GdipCreateLineBrushFromRect: unsafe extern "system" fn(
        *const RectF,
        u32,
        u32,
        i32,
        i32,
        *mut *mut c_void,
    ) -> i32,
    pub GdipDeleteBrush: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipCreatePen1: unsafe extern "system" fn(u32, f32, i32, *mut *mut c_void) -> i32,
    pub GdipSetPenLineJoin: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    pub GdipDeletePen: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipCreatePath: unsafe extern "system" fn(i32, *mut *mut c_void) -> i32,
    pub GdipDeletePath: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipAddPathArc: unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32, f32, f32) -> i32,
    pub GdipAddPathLine: unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32) -> i32,
    pub GdipAddPathRectangle: unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32) -> i32,
    pub GdipAddPathPolygon: unsafe extern "system" fn(*mut c_void, *const PointF, i32) -> i32,
    pub GdipClosePathFigure: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipFillPath: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
    pub GdipDrawPath: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
    pub GdipFillRectangle: unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32,
    pub GdipFillEllipse: unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32,
    pub GdipCreateFontFamilyFromName: unsafe extern "system" fn(*const u16, *mut c_void, *mut *mut c_void) -> i32,
    pub GdipGetGenericFontFamilySansSerif: unsafe extern "system" fn(*mut *mut c_void) -> i32,
    pub GdipDeleteFontFamily: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipCreateFont: unsafe extern "system" fn(*const c_void, f32, i32, i32, *mut *mut c_void) -> i32,
    pub GdipDeleteFont: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipCreateStringFormat: unsafe extern "system" fn(i32, u16, *mut *mut c_void) -> i32,
    pub GdipStringFormatGetGenericTypographic: unsafe extern "system" fn(*mut *mut c_void) -> i32,
    pub GdipCloneStringFormat: unsafe extern "system" fn(*const c_void, *mut *mut c_void) -> i32,
    pub GdipDeleteStringFormat: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipSetStringFormatFlags: unsafe extern "system" fn(*mut c_void, i32) -> i32,
    pub GdipMeasureString: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        i32,
        *const c_void,
        *const RectF,
        *const c_void,
        *mut RectF,
        *mut i32,
        *mut i32,
    ) -> i32,
    pub GdipAddPathString: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        i32,
        *const c_void,
        i32,
        f32,
        *const RectF,
        *const c_void,
    ) -> i32,
    pub GdipDrawString: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        i32,
        *const c_void,
        *const RectF,
        *const c_void,
        *const c_void,
    ) -> i32,
    pub GdipLoadImageFromFile: unsafe extern "system" fn(*const u16, *mut *mut c_void) -> i32,
    pub GdipGetImageWidth: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32,
    pub GdipGetImageHeight: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32,
    pub GdipDrawImageRectRect: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        i32,
        *const c_void,
        *const c_void,
        *mut c_void,
    ) -> i32,
    pub GdipCreateImageAttributes: unsafe extern "system" fn(*mut *mut c_void) -> i32,
    pub GdipDisposeImageAttributes: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipSetImageAttributesColorMatrix: unsafe extern "system" fn(
        *mut c_void,
        i32,
        i32,
        *const ColorMatrix,
        *const ColorMatrix,
        i32,
    ) -> i32,
    pub GdipTranslateWorldTransform: unsafe extern "system" fn(*mut c_void, f32, f32, i32) -> i32,
    pub GdipScaleWorldTransform: unsafe extern "system" fn(*mut c_void, f32, f32, i32) -> i32,
    pub GdipResetWorldTransform: unsafe extern "system" fn(*mut c_void) -> i32,
    pub GdipSetClipRect: unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32, i32) -> i32,
    pub GdipResetClip: unsafe extern "system" fn(*mut c_void) -> i32,
}

unsafe impl Sync for GdiplusApi {}
unsafe impl Send for GdiplusApi {}

static GDIP: OnceLock<GdiplusApi> = OnceLock::new();
static GDIPLUS_TOKEN: AtomicUsize = AtomicUsize::new(0);

macro_rules! load_gdip {
    ($h:expr, $name:literal) => {{
        let ptr = GetProcAddress($h, concat!($name, "\0").as_ptr() as *const c_char);
        if ptr.is_null() {
            return false;
        }
        std::mem::transmute(ptr)
    }};
}

#[inline]
pub fn gdip() -> &'static GdiplusApi {
    GDIP.get().expect("GDI+ not initialized")
}

pub fn startup() -> bool {
    if GDIP.get().is_none() {
        unsafe {
            let h = LoadLibraryA(b"gdiplus.dll\0".as_ptr() as *const c_char);
            if h.is_null() {
                return false;
            }
            let api = GdiplusApi {
                GdiplusStartup: load_gdip!(h, "GdiplusStartup"),
                GdiplusShutdown: load_gdip!(h, "GdiplusShutdown"),
                GdipCreateBitmapFromScan0: load_gdip!(h, "GdipCreateBitmapFromScan0"),
                GdipGetImageGraphicsContext: load_gdip!(h, "GdipGetImageGraphicsContext"),
                GdipDeleteGraphics: load_gdip!(h, "GdipDeleteGraphics"),
                GdipDisposeImage: load_gdip!(h, "GdipDisposeImage"),
                GdipGraphicsClear: load_gdip!(h, "GdipGraphicsClear"),
                GdipSetSmoothingMode: load_gdip!(h, "GdipSetSmoothingMode"),
                GdipSetTextRenderingHint: load_gdip!(h, "GdipSetTextRenderingHint"),
                GdipSetCompositingQuality: load_gdip!(h, "GdipSetCompositingQuality"),
                GdipSetInterpolationMode: load_gdip!(h, "GdipSetInterpolationMode"),
                GdipCreateSolidFill: load_gdip!(h, "GdipCreateSolidFill"),
                GdipCreateLineBrushFromRect: load_gdip!(h, "GdipCreateLineBrushFromRect"),
                GdipDeleteBrush: load_gdip!(h, "GdipDeleteBrush"),
                GdipCreatePen1: load_gdip!(h, "GdipCreatePen1"),
                GdipSetPenLineJoin: load_gdip!(h, "GdipSetPenLineJoin"),
                GdipDeletePen: load_gdip!(h, "GdipDeletePen"),
                GdipCreatePath: load_gdip!(h, "GdipCreatePath"),
                GdipDeletePath: load_gdip!(h, "GdipDeletePath"),
                GdipAddPathArc: load_gdip!(h, "GdipAddPathArc"),
                GdipAddPathLine: load_gdip!(h, "GdipAddPathLine"),
                GdipAddPathRectangle: load_gdip!(h, "GdipAddPathRectangle"),
                GdipAddPathPolygon: load_gdip!(h, "GdipAddPathPolygon"),
                GdipClosePathFigure: load_gdip!(h, "GdipClosePathFigure"),
                GdipFillPath: load_gdip!(h, "GdipFillPath"),
                GdipDrawPath: load_gdip!(h, "GdipDrawPath"),
                GdipFillRectangle: load_gdip!(h, "GdipFillRectangle"),
                GdipFillEllipse: load_gdip!(h, "GdipFillEllipse"),
                GdipCreateFontFamilyFromName: load_gdip!(h, "GdipCreateFontFamilyFromName"),
                GdipGetGenericFontFamilySansSerif: load_gdip!(h, "GdipGetGenericFontFamilySansSerif"),
                GdipDeleteFontFamily: load_gdip!(h, "GdipDeleteFontFamily"),
                GdipCreateFont: load_gdip!(h, "GdipCreateFont"),
                GdipDeleteFont: load_gdip!(h, "GdipDeleteFont"),
                GdipCreateStringFormat: load_gdip!(h, "GdipCreateStringFormat"),
                GdipStringFormatGetGenericTypographic: load_gdip!(h, "GdipStringFormatGetGenericTypographic"),
                GdipCloneStringFormat: load_gdip!(h, "GdipCloneStringFormat"),
                GdipDeleteStringFormat: load_gdip!(h, "GdipDeleteStringFormat"),
                GdipSetStringFormatFlags: load_gdip!(h, "GdipSetStringFormatFlags"),
                GdipMeasureString: load_gdip!(h, "GdipMeasureString"),
                GdipAddPathString: load_gdip!(h, "GdipAddPathString"),
                GdipDrawString: load_gdip!(h, "GdipDrawString"),
                GdipLoadImageFromFile: load_gdip!(h, "GdipLoadImageFromFile"),
                GdipGetImageWidth: load_gdip!(h, "GdipGetImageWidth"),
                GdipGetImageHeight: load_gdip!(h, "GdipGetImageHeight"),
                GdipDrawImageRectRect: load_gdip!(h, "GdipDrawImageRectRect"),
                GdipCreateImageAttributes: load_gdip!(h, "GdipCreateImageAttributes"),
                GdipDisposeImageAttributes: load_gdip!(h, "GdipDisposeImageAttributes"),
                GdipSetImageAttributesColorMatrix: load_gdip!(h, "GdipSetImageAttributesColorMatrix"),
                GdipTranslateWorldTransform: load_gdip!(h, "GdipTranslateWorldTransform"),
                GdipScaleWorldTransform: load_gdip!(h, "GdipScaleWorldTransform"),
                GdipResetWorldTransform: load_gdip!(h, "GdipResetWorldTransform"),
                GdipSetClipRect: load_gdip!(h, "GdipSetClipRect"),
                GdipResetClip: load_gdip!(h, "GdipResetClip"),
            };
            let _ = GDIP.set(api);
        }
    }

    if GDIPLUS_TOKEN.load(Ordering::SeqCst) != 0 {
        return true;
    }
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: std::ptr::null(),
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    let mut token: usize = 0;
    unsafe {
        if (gdip().GdiplusStartup)(&mut token, &input, std::ptr::null_mut()) == 0 {
            GDIPLUS_TOKEN.store(token, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

pub fn shutdown() {
    let token = GDIPLUS_TOKEN.swap(0, Ordering::SeqCst);
    if token != 0 {
        if let Some(api) = GDIP.get() {
            unsafe {
                (api.GdiplusShutdown)(token);
            }
        }
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub unsafe fn create_slanted_rect_path(x: f32, y: f32, w: f32, h: f32, slant: f32) -> *mut c_void {
    let g = gdip();
    let mut path: *mut c_void = std::ptr::null_mut();
    (g.GdipCreatePath)(FILL_MODE_WINDING, &mut path);
    if path.is_null() {
        return path;
    }
    let pts = [
        PointF { x: x + slant, y },
        PointF { x: x + w + slant, y },
        PointF { x: x + w, y: y + h },
        PointF { x, y: y + h },
    ];
    (g.GdipAddPathPolygon)(path, pts.as_ptr(), 4);
    path
}

pub unsafe fn create_typographic_format() -> *mut c_void {
    let g = gdip();
    let mut generic: *mut c_void = std::ptr::null_mut();
    let mut cloned: *mut c_void = std::ptr::null_mut();
    if (g.GdipStringFormatGetGenericTypographic)(&mut generic) == 0 && !generic.is_null() {
        if (g.GdipCloneStringFormat)(generic, &mut cloned) == 0 && !cloned.is_null() {
            (g.GdipSetStringFormatFlags)(cloned, STRING_FORMAT_FLAGS_NO_WRAP);
            return cloned;
        }
    }
    (g.GdipCreateStringFormat)(STRING_FORMAT_FLAGS_NO_WRAP, 0, &mut cloned);
    cloned
}

pub unsafe fn create_rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> *mut c_void {
    create_custom_rounded_rect_path(x, y, w, h, radius, radius, radius, radius)
}

pub unsafe fn create_custom_rounded_rect_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r_tl: f32,
    r_tr: f32,
    r_br: f32,
    r_bl: f32,
) -> *mut c_void {
    let g = gdip();
    let mut path: *mut c_void = std::ptr::null_mut();
    (g.GdipCreatePath)(FILL_MODE_WINDING, &mut path);
    if path.is_null() {
        return path;
    }
    let max_r = (w * 0.5).min(h * 0.5).max(0.0);
    let tl = r_tl.clamp(0.0, max_r);
    let tr = r_tr.clamp(0.0, max_r);
    let br = r_br.clamp(0.0, max_r);
    let bl = r_bl.clamp(0.0, max_r);

    if tl <= 0.5 && tr <= 0.5 && br <= 0.5 && bl <= 0.5 {
        (g.GdipAddPathRectangle)(path, x, y, w, h);
        return path;
    }

    // Top-left
    if tl > 0.5 {
        (g.GdipAddPathArc)(path, x, y, tl * 2.0, tl * 2.0, 180.0, 90.0);
    } else {
        (g.GdipAddPathLine)(path, x, y, x + (w - tr).max(0.0), y);
    }
    // Top-right
    if tr > 0.5 {
        (g.GdipAddPathArc)(path, x + w - tr * 2.0, y, tr * 2.0, tr * 2.0, 270.0, 90.0);
    } else {
        (g.GdipAddPathLine)(path, x + w, y, x + w, y + (h - br).max(0.0));
    }
    // Bottom-right
    if br > 0.5 {
        (g.GdipAddPathArc)(path, x + w - br * 2.0, y + h - br * 2.0, br * 2.0, br * 2.0, 0.0, 90.0);
    } else {
        (g.GdipAddPathLine)(path, x + w, y + h, x + bl, y + h);
    }
    // Bottom-left
    if bl > 0.5 {
        (g.GdipAddPathArc)(path, x, y + h - bl * 2.0, bl * 2.0, bl * 2.0, 90.0, 90.0);
    } else {
        (g.GdipAddPathLine)(path, x, y + h, x, y + tl);
    }
    (g.GdipClosePathFigure)(path);
    path
}

pub unsafe fn create_font_family(face: &str) -> *mut c_void {
    let g = gdip();
    let mut family: *mut c_void = std::ptr::null_mut();
    if !face.is_empty() {
        let w = to_wide(face);
        if (g.GdipCreateFontFamilyFromName)(w.as_ptr(), std::ptr::null_mut(), &mut family) == 0
            && !family.is_null()
        {
            return family;
        }
    }
    let fallback = to_wide("Segoe UI");
    if (g.GdipCreateFontFamilyFromName)(fallback.as_ptr(), std::ptr::null_mut(), &mut family) == 0
        && !family.is_null()
    {
        return family;
    }
    (g.GdipGetGenericFontFamilySansSerif)(&mut family);
    family
}
