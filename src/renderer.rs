use std::ffi::c_void;

use crate::gdiplus_ffi::*;

pub const MIN_CANVAS_WIDTH: u32 = 240;
pub const MAX_CANVAS_WIDTH: u32 = 3840;
pub const MIN_CANVAS_HEIGHT: u32 = 80;
pub const MAX_CANVAS_HEIGHT: u32 = 1080;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TemplateKind {
    MinimalBar = 0,
    BroadcastNews = 1,
    GlassPill = 2,
    UnderlineClean = 3,
    CustomBackground = 4,
    ModernSplit = 5,
    FloatingTag = 6,
}

impl TemplateKind {
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => Self::BroadcastNews,
            2 => Self::GlassPill,
            3 => Self::UnderlineClean,
            4 => Self::CustomBackground,
            5 => Self::ModernSplit,
            6 => Self::FloatingTag,
            _ => Self::MinimalBar,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AnimStyle {
    SlideLeft = 0,
    SlideUp = 1,
    Pop = 2,
    Fade = 3,
    None = 4,
}

impl AnimStyle {
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => Self::SlideUp,
            2 => Self::Pop,
            3 => Self::Fade,
            4 => Self::None,
            _ => Self::SlideLeft,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AlignMode {
    Left = 0,
    Center = 1,
    Right = 2,
}

impl AlignMode {
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => Self::Center,
            2 => Self::Right,
            _ => Self::Left,
        }
    }
}

#[derive(Clone)]
pub struct FontConfig {
    pub face: String,
    pub size: f32,
    pub style: i32,
}

#[derive(Clone)]
pub struct LowerThirdConfig {
    pub template: TemplateKind,
    pub title: String,
    pub subtitle: String,
    pub align: AlignMode,

    pub logo_path: String,
    pub logo_size: f32,
    pub auto_color_from_logo: bool,
    pub custom_bg_path: String,

    pub title_font: FontConfig,
    pub subtitle_font: FontConfig,
    pub title_color: u32,
    pub subtitle_color: u32,

    pub text_border_enabled: bool,
    pub text_border_width: f32,
    pub text_border_color: u32,
    pub text_shadow_enabled: bool,

    pub accent_color: u32,
    pub bg_color: u32,
    pub corner_radius: f32,
    pub box_border_enabled: bool,
    pub box_border_width: f32,
    pub box_border_color: u32,

    pub anim_style: AnimStyle,
    pub anim_duration: f32,
    pub auto_hide_seconds: f32,
}

pub struct CachedImage {
    pub path: String,
    pub handle: *mut c_void,
    pub width: u32,
    pub height: u32,
    pub dominant_color: Option<u32>,
}

unsafe impl Send for CachedImage {}

impl CachedImage {
    pub fn empty() -> Self {
        Self {
            path: String::new(),
            handle: std::ptr::null_mut(),
            width: 0,
            height: 0,
            dominant_color: None,
        }
    }

    pub fn update(&mut self, new_path: &str) {
        if self.path == new_path {
            return;
        }
        self.clear();
        self.path = new_path.to_string();
        if new_path.is_empty() {
            return;
        }
        unsafe {
            let gp = gdip();
            let wide = to_wide(new_path);
            let mut img: *mut c_void = std::ptr::null_mut();
            if (gp.GdipLoadImageFromFile)(wide.as_ptr(), &mut img) == 0 && !img.is_null() {
                let mut w = 0u32;
                let mut h = 0u32;
                (gp.GdipGetImageWidth)(img, &mut w);
                (gp.GdipGetImageHeight)(img, &mut h);
                if w > 0 && h > 0 {
                    self.handle = img;
                    self.width = w;
                    self.height = h;
                    self.dominant_color = extract_dominant_color(img, w, h);
                } else {
                    (gp.GdipDisposeImage)(img);
                }
            }
        }
    }

    pub fn clear(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                (gdip().GdipDisposeImage)(self.handle);
            }
            self.handle = std::ptr::null_mut();
            self.width = 0;
            self.height = 0;
            self.dominant_color = None;
        }
    }
}

impl Drop for CachedImage {
    fn drop(&mut self) {
        self.clear();
    }
}

/// 2-layer CPU-rendered static bitmaps (rendered ONLY on content/style change,
/// then animated 100% on the GPU in `video_render`).
pub struct RenderedLayers {
    pub width: u32,
    pub height: u32,
    pub bg_pixels: Vec<u8>,
    pub fg_pixels: Vec<u8>,
}

/// GPU transform & opacity for one layer (computed in pure Rust math, zero allocations).
#[derive(Clone, Copy, Debug)]
pub struct LayerTransform {
    pub offset_x: f32,
    pub offset_y: f32,
    pub scale: f32,
    pub opacity: f32,
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[inline]
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.4;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Compute GPU-side transforms for Background Layer and Foreground (Text/Logo) Layer.
pub fn compute_layer_transforms(
    cfg: &LowerThirdConfig,
    box_progress: f32,
    text_progress: f32,
) -> (LayerTransform, LayerTransform) {
    if cfg.anim_style == AnimStyle::None {
        let vis_b = if box_progress > 0.001 { 1.0 } else { 0.0 };
        let vis_t = if text_progress > 0.001 { 1.0 } else { 0.0 };
        return (
            LayerTransform { offset_x: 0.0, offset_y: 0.0, scale: 1.0, opacity: vis_b },
            LayerTransform { offset_x: 0.0, offset_y: 0.0, scale: 1.0, opacity: vis_t },
        );
    }

    let eased_box = match cfg.anim_style {
        AnimStyle::Pop => ease_out_back(box_progress),
        _ => ease_out_cubic(box_progress),
    };
    let eased_text = match cfg.template {
        TemplateKind::FloatingTag => ease_out_back(text_progress),
        _ => ease_out_cubic(text_progress),
    };

    let dir = if cfg.align == AlignMode::Right { 1.0 } else { -1.0 };

    let bg = match cfg.anim_style {
        AnimStyle::SlideLeft => LayerTransform {
            offset_x: dir * (1.0 - eased_box) * 72.0,
            offset_y: 0.0,
            scale: 1.0,
            opacity: box_progress.clamp(0.0, 1.0),
        },
        AnimStyle::SlideUp => LayerTransform {
            offset_x: 0.0,
            offset_y: (1.0 - eased_box) * 44.0,
            scale: 1.0,
            opacity: box_progress.clamp(0.0, 1.0),
        },
        AnimStyle::Pop => LayerTransform {
            offset_x: 0.0,
            offset_y: (1.0 - eased_box) * 10.0,
            scale: 0.84 + 0.16 * eased_box,
            opacity: box_progress.clamp(0.0, 1.0),
        },
        AnimStyle::Fade | AnimStyle::None => LayerTransform {
            offset_x: 0.0,
            offset_y: 0.0,
            scale: 1.0,
            opacity: box_progress.clamp(0.0, 1.0),
        },
    };

    // Staggered foreground (text + logo + floating tag) motion relative to background
    let fg = match cfg.anim_style {
        AnimStyle::SlideLeft => LayerTransform {
            offset_x: bg.offset_x + dir * (1.0 - eased_text) * 24.0,
            offset_y: 0.0,
            scale: 1.0,
            opacity: text_progress.clamp(0.0, 1.0),
        },
        AnimStyle::SlideUp => LayerTransform {
            offset_x: 0.0,
            offset_y: bg.offset_y + (1.0 - eased_text) * 16.0,
            scale: 1.0,
            opacity: text_progress.clamp(0.0, 1.0),
        },
        AnimStyle::Pop => LayerTransform {
            offset_x: 0.0,
            offset_y: bg.offset_y + (1.0 - eased_text) * 6.0,
            scale: (0.90 + 0.10 * eased_text) * (bg.scale / 1.0),
            opacity: text_progress.clamp(0.0, 1.0),
        },
        AnimStyle::Fade | AnimStyle::None => LayerTransform {
            offset_x: 0.0,
            offset_y: 0.0,
            scale: 1.0,
            opacity: text_progress.clamp(0.0, 1.0),
        },
    };

    (bg, fg)
}

unsafe fn extract_dominant_color(img: *mut c_void, src_w: u32, src_h: u32) -> Option<u32> {
    const S: i32 = 48;
    let mut buf = vec![0u8; (S * S * 4) as usize];
    let gp = gdip();

    let mut bmp: *mut c_void = std::ptr::null_mut();
    if (gp.GdipCreateBitmapFromScan0)(S, S, S * 4, PIXEL_FORMAT_32BPP_ARGB, buf.as_mut_ptr(), &mut bmp) != 0
        || bmp.is_null()
    {
        return None;
    }

    let mut g: *mut c_void = std::ptr::null_mut();
    if (gp.GdipGetImageGraphicsContext)(bmp, &mut g) != 0 || g.is_null() {
        (gp.GdipDisposeImage)(bmp);
        return None;
    }

    (gp.GdipGraphicsClear)(g, 0x0000_0000);
    (gp.GdipSetInterpolationMode)(g, INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC);
    (gp.GdipDrawImageRectRect)(
        g, img, 0.0, 0.0, S as f32, S as f32, 0.0, 0.0, src_w as f32, src_h as f32,
        UNIT_PIXEL, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(),
    );
    (gp.GdipDeleteGraphics)(g);
    (gp.GdipDisposeImage)(bmp);

    let mut buckets = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); 24];
    let mut fallback = (0.0f64, 0.0f64, 0.0f64, 0.0f64);

    for px in buf.chunks_exact(4) {
        let b = px[0] as f64 / 255.0;
        let g = px[1] as f64 / 255.0;
        let r = px[2] as f64 / 255.0;
        let a = px[3] as f64 / 255.0;
        if a < 0.45 {
            continue;
        }
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        let sat = if max_c > 1e-4 { delta / max_c } else { 0.0 };
        let val = max_c;

        if (val > 0.88 && sat < 0.16) || val < 0.08 {
            continue;
        }
        if sat >= 0.18 && delta > 1e-4 {
            let mut hue = if (max_c - r).abs() < 1e-6 {
                60.0 * (((g - b) / delta) % 6.0)
            } else if (max_c - g).abs() < 1e-6 {
                60.0 * (((b - r) / delta) + 2.0)
            } else {
                60.0 * (((r - g) / delta) + 4.0)
            };
            if hue < 0.0 {
                hue += 360.0;
            }
            let idx = ((hue / 15.0) as usize).min(23);
            let weight = a * sat * sat * (0.35 + 0.65 * val);
            buckets[idx].0 += weight;
            buckets[idx].1 += r * weight;
            buckets[idx].2 += g * weight;
            buckets[idx].3 += b * weight;
        } else {
            let weight = a * (1.0 - (val - 0.5).abs());
            fallback.0 += weight;
            fallback.1 += r * weight;
            fallback.2 += g * weight;
            fallback.3 += b * weight;
        }
    }

    let best = buckets
        .iter()
        .max_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal))
        .copied()
        .unwrap_or((0.0, 0.0, 0.0, 0.0));

    let chosen = if best.0 > 0.5 {
        best
    } else if fallback.0 > 0.5 {
        fallback
    } else {
        return None;
    };

    let rr = ((chosen.1 / chosen.0) * 255.0).round().clamp(0.0, 255.0) as u32;
    let gg = ((chosen.2 / chosen.0) * 255.0).round().clamp(0.0, 255.0) as u32;
    let bb = ((chosen.3 / chosen.0) * 255.0).round().clamp(0.0, 255.0) as u32;
    Some(0xFF00_0000 | (rr << 16) | (gg << 8) | bb)
}

#[inline]
fn color_luminance(argb: u32) -> f32 {
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    0.299 * r + 0.587 * g + 0.114 * b
}

#[inline]
fn scale_rgb(argb: u32, factor: f32) -> u32 {
    let a = argb & 0xFF00_0000;
    let r = (((argb >> 16) & 0xFF) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    let g = (((argb >> 8) & 0xFF) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    let b = ((argb & 0xFF) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    a | (r << 16) | (g << 8) | b
}

#[inline]
fn lighten_rgb(argb: u32, amount: f32) -> u32 {
    let a = argb & 0xFF00_0000;
    let r = ((argb >> 16) & 0xFF) as f32;
    let g = ((argb >> 8) & 0xFF) as f32;
    let b = (argb & 0xFF) as f32;
    let nr = (r + (255.0 - r) * amount).round().clamp(0.0, 255.0) as u32;
    let ng = (g + (255.0 - g) * amount).round().clamp(0.0, 255.0) as u32;
    let nb = (b + (255.0 - b) * amount).round().clamp(0.0, 255.0) as u32;
    a | (nr << 16) | (ng << 8) | nb
}

unsafe fn measure_text_once(text: &str, font_cfg: &FontConfig, fmt: *mut c_void) -> (f32, f32) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let gp = gdip();
    let mut dummy = [0u8; 16];
    let mut bmp: *mut c_void = std::ptr::null_mut();
    if (gp.GdipCreateBitmapFromScan0)(2, 2, 8, PIXEL_FORMAT_32BPP_ARGB, dummy.as_mut_ptr(), &mut bmp) != 0
        || bmp.is_null()
    {
        return (120.0, font_cfg.size * 1.25);
    }
    let mut g: *mut c_void = std::ptr::null_mut();
    let res = if (gp.GdipGetImageGraphicsContext)(bmp, &mut g) == 0 && !g.is_null() {
        let family = create_font_family(&font_cfg.face);
        let mut font: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateFont)(family, font_cfg.size, font_cfg.style, UNIT_PIXEL, &mut font);
        let wide = to_wide(text);
        let layout = RectF { x: 0.0, y: 0.0, width: 3800.0, height: 800.0 };
        let mut bbox = RectF { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
        let mut fitted = 0i32;
        let mut lines = 0i32;
        if !font.is_null() {
            (gp.GdipMeasureString)(g, wide.as_ptr(), -1, font, &layout, fmt, &mut bbox, &mut fitted, &mut lines);
            (gp.GdipDeleteFont)(font);
        }
        if !family.is_null() {
            (gp.GdipDeleteFontFamily)(family);
        }
        (gp.GdipDeleteGraphics)(g);
        (bbox.width.ceil(), bbox.height.ceil())
    } else {
        (120.0, font_cfg.size * 1.25)
    };
    (gp.GdipDisposeImage)(bmp);
    res
}

unsafe fn draw_styled_text(
    g: *mut c_void,
    text: &str,
    x: f32,
    y: f32,
    font_cfg: &FontConfig,
    color: u32,
    border_enabled: bool,
    border_width: f32,
    border_color: u32,
    shadow_enabled: bool,
    fmt: *mut c_void,
) {
    if text.is_empty() {
        return;
    }
    let gp = gdip();
    let family = create_font_family(&font_cfg.face);
    let wide = to_wide(text);
    let use_path = border_enabled && border_width > 0.1;

    if use_path {
        let mut path: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreatePath)(FILL_MODE_WINDING, &mut path);
        let rect = RectF { x, y, width: 3800.0, height: 800.0 };
        (gp.GdipAddPathString)(path, wide.as_ptr(), -1, family, font_cfg.style, font_cfg.size, &rect, fmt);

        if shadow_enabled {
            let mut spath: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreatePath)(FILL_MODE_WINDING, &mut spath);
            let srect = RectF { x: x + 2.0, y: y + 3.0, width: 3800.0, height: 800.0 };
            (gp.GdipAddPathString)(spath, wide.as_ptr(), -1, family, font_cfg.style, font_cfg.size, &srect, fmt);
            let mut sbrush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(0x8800_0000, &mut sbrush);
            (gp.GdipFillPath)(g, sbrush, spath);
            (gp.GdipDeleteBrush)(sbrush);
            (gp.GdipDeletePath)(spath);
        }

        let mut pen: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreatePen1)(border_color, border_width * 2.0, UNIT_PIXEL, &mut pen);
        (gp.GdipSetPenLineJoin)(pen, LINE_JOIN_ROUND);
        (gp.GdipDrawPath)(g, pen, path);
        (gp.GdipDeletePen)(pen);

        let mut brush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(color, &mut brush);
        (gp.GdipFillPath)(g, brush, path);
        (gp.GdipDeleteBrush)(brush);
        (gp.GdipDeletePath)(path);
    } else {
        let mut font: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateFont)(family, font_cfg.size, font_cfg.style, UNIT_PIXEL, &mut font);

        if shadow_enabled {
            let srect = RectF { x: x + 2.0, y: y + 3.0, width: 3800.0, height: 800.0 };
            let mut sbrush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(0x6600_0000, &mut sbrush);
            (gp.GdipDrawString)(g, wide.as_ptr(), -1, font, &srect, fmt, sbrush);
            (gp.GdipDeleteBrush)(sbrush);
        }

        let rect = RectF { x, y, width: 3800.0, height: 800.0 };
        let mut brush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(color, &mut brush);
        (gp.GdipDrawString)(g, wide.as_ptr(), -1, font, &rect, fmt, brush);
        (gp.GdipDeleteBrush)(brush);
        (gp.GdipDeleteFont)(font);
    }

    if !family.is_null() {
        (gp.GdipDeleteFontFamily)(family);
    }
}

unsafe fn draw_image_full(g: *mut c_void, img: &CachedImage, dx: f32, dy: f32, dw: f32, dh: f32) {
    if img.handle.is_null() {
        return;
    }
    (gdip().GdipDrawImageRectRect)(
        g, img.handle, dx, dy, dw, dh, 0.0, 0.0, img.width as f32, img.height as f32,
        UNIT_PIXEL, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(),
    );
}

unsafe fn with_surface<F>(w: u32, h: u32, pixels: &mut [u8], f: F)
where
    F: FnOnce(*mut c_void),
{
    let gp = gdip();
    let mut bitmap: *mut c_void = std::ptr::null_mut();
    if (gp.GdipCreateBitmapFromScan0)(
        w as i32,
        h as i32,
        (w * 4) as i32,
        PIXEL_FORMAT_32BPP_ARGB,
        pixels.as_mut_ptr(),
        &mut bitmap,
    ) != 0
        || bitmap.is_null()
    {
        return;
    }
    let mut g: *mut c_void = std::ptr::null_mut();
    if (gp.GdipGetImageGraphicsContext)(bitmap, &mut g) == 0 && !g.is_null() {
        (gp.GdipGraphicsClear)(g, 0x0000_0000);
        (gp.GdipSetSmoothingMode)(g, SMOOTHING_MODE_ANTI_ALIAS);
        (gp.GdipSetTextRenderingHint)(g, TEXT_RENDERING_HINT_ANTI_ALIAS);
        (gp.GdipSetCompositingQuality)(g, COMPOSITING_QUALITY_HIGH_QUALITY);
        (gp.GdipSetInterpolationMode)(g, INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC);
        f(g);
        (gp.GdipDeleteGraphics)(g);
    }
    (gp.GdipDisposeImage)(bitmap);
}

/// Render BOTH static layers (Background + Foreground) at tight dynamic canvas dimensions.
/// Called ONLY when config/text/logo changes (NOT every animation frame!).
pub fn render_layers(
    cfg: &LowerThirdConfig,
    logo: &CachedImage,
    custom_bg: &CachedImage,
) -> RenderedLayers {
    let effective_accent = if cfg.auto_color_from_logo {
        logo.dominant_color.unwrap_or(cfg.accent_color)
    } else {
        cfg.accent_color
    };

    unsafe {
        let gp = gdip();
        let mut fmt: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateStringFormat)(0, 0, &mut fmt);
        (gp.GdipSetStringFormatFlags)(fmt, STRING_FORMAT_FLAGS_NO_WRAP);

        let (title_w, title_h) = measure_text_once(&cfg.title, &cfg.title_font, fmt);
        let (sub_w, sub_h) = measure_text_once(&cfg.subtitle, &cfg.subtitle_font, fmt);

        let has_logo = !logo.handle.is_null();
        let has_sub = !cfg.subtitle.trim().is_empty();
        let border_pad = if cfg.text_border_enabled { cfg.text_border_width * 2.0 } else { 0.0 };
        let margin_x = 24.0 + border_pad;
        let margin_y = 20.0 + border_pad;

        let result = match cfg.template {
            TemplateKind::ModernSplit => {
                let text_gap = if has_sub { 10.0 } else { 0.0 };
                let text_block_h = title_h + if has_sub { sub_h + text_gap } else { 0.0 };
                let card_h = (text_block_h + 38.0).max(if has_logo { cfg.logo_size + 34.0 } else { 96.0 });
                let tile_w = if has_logo { card_h } else { 18.0 };
                let text_w = title_w.max(sub_w).max(200.0);
                let right_w = text_w + 68.0;
                let total_w = tile_w + right_w;

                let cw = ((total_w + margin_x * 2.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((card_h + margin_y * 2.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - total_w) * 0.5;
                let base_y = (ch as f32 - card_h) * 0.5;
                let r = cfg.corner_radius.clamp(6.0, 22.0);

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                // BG Layer: shadows, dark right panel, gradient left brand tile
                with_surface(cw, ch, &mut bg_pixels, |g| {
                    let panel_x = base_x + tile_w;
                    let spath = create_custom_rounded_rect_path(panel_x + 3.0, base_y + 7.0, right_w, card_h, 0.0, r, r, 0.0);
                    let mut sbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(0x5500_0000, &mut sbrush);
                    (gp.GdipFillPath)(g, sbrush, spath);
                    (gp.GdipDeleteBrush)(sbrush);
                    (gp.GdipDeletePath)(spath);

                    let ppath = create_custom_rounded_rect_path(panel_x, base_y, right_w, card_h, 0.0, r, r, 0.0);
                    let mut bg_brush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bg_brush);
                    (gp.GdipFillPath)(g, bg_brush, ppath);
                    (gp.GdipDeleteBrush)(bg_brush);

                    let bcol = if cfg.box_border_enabled { cfg.box_border_color } else { 0x33FF_FFFF };
                    let bw = if cfg.box_border_enabled { cfg.box_border_width } else { 1.2 };
                    let mut pen: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreatePen1)(bcol, bw, UNIT_PIXEL, &mut pen);
                    (gp.GdipDrawPath)(g, pen, ppath);
                    (gp.GdipDeletePen)(pen);
                    (gp.GdipDeletePath)(ppath);

                    // Left Brand Tile
                    let tspath = create_custom_rounded_rect_path(base_x + 2.0, base_y + 7.0, tile_w, card_h, r, 0.0, 0.0, r);
                    let mut tsbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(0x5500_0000, &mut tsbrush);
                    (gp.GdipFillPath)(g, tsbrush, tspath);
                    (gp.GdipDeleteBrush)(tsbrush);
                    (gp.GdipDeletePath)(tspath);

                    let tpath = create_custom_rounded_rect_path(base_x, base_y, tile_w, card_h, r, 0.0, 0.0, r);
                    let grad_rect = RectF { x: base_x, y: base_y, width: tile_w, height: card_h + 1.0 };
                    let mut gbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateLineBrushFromRect)(
                        &grad_rect,
                        lighten_rgb(effective_accent, 0.16),
                        scale_rgb(effective_accent, 0.72),
                        LINEAR_GRADIENT_VERTICAL,
                        WRAP_MODE_TILE_FLIP_XY,
                        &mut gbrush,
                    );
                    if !gbrush.is_null() {
                        (gp.GdipFillPath)(g, gbrush, tpath);
                        (gp.GdipDeleteBrush)(gbrush);
                    }
                    (gp.GdipDeletePath)(tpath);

                    if has_logo {
                        let pad = 12.0;
                        let badge_s = (tile_w - pad * 2.0).max(32.0);
                        let bx = base_x + (tile_w - badge_s) * 0.5;
                        let by = base_y + (card_h - badge_s) * 0.5;
                        let bpath = create_rounded_rect_path(bx, by, badge_s, badge_s, (r * 0.7).max(6.0));
                        let mut bbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(0xEBFF_FFFF, &mut bbrush);
                        (gp.GdipFillPath)(g, bbrush, bpath);
                        (gp.GdipDeleteBrush)(bbrush);
                        (gp.GdipDeletePath)(bpath);
                    }
                });

                // FG Layer: logo + title + accent rule + subtitle
                with_surface(cw, ch, &mut fg_pixels, |g| {
                    if has_logo {
                        let badge_s = (tile_w - 24.0).max(32.0);
                        let max_logo = badge_s - 12.0;
                        let aspect = logo.width as f32 / (logo.height as f32).max(1.0);
                        let (lw, lh) = if aspect >= 1.0 { (max_logo, max_logo / aspect) } else { (max_logo * aspect, max_logo) };
                        draw_image_full(g, logo, base_x + (tile_w - lw) * 0.5, base_y + (card_h - lh) * 0.5, lw, lh);
                    }

                    let text_x = base_x + tile_w + 28.0;
                    let title_y = base_y + (card_h - text_block_h) * 0.5;
                    draw_styled_text(
                        g, &cfg.title, text_x, title_y, &cfg.title_font, cfg.title_color,
                        cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, cfg.text_shadow_enabled, fmt,
                    );

                    if has_sub {
                        let rule_y = title_y + title_h + 4.0;
                        let rule_w = (text_w * 0.45).max(32.0);
                        let mut rbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(effective_accent, &mut rbrush);
                        let rpath = create_rounded_rect_path(text_x, rule_y, rule_w, 3.0, 1.5);
                        (gp.GdipFillPath)(g, rbrush, rpath);
                        (gp.GdipDeleteBrush)(rbrush);
                        (gp.GdipDeletePath)(rpath);

                        draw_styled_text(
                            g, &cfg.subtitle, text_x, rule_y + 7.0, &cfg.subtitle_font, cfg.subtitle_color,
                            cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, cfg.text_shadow_enabled, fmt,
                        );
                    }
                });

                RenderedLayers { width: cw, height: ch, bg_pixels, fg_pixels }
            }

            TemplateKind::FloatingTag => {
                let logo_slot = if has_logo { cfg.logo_size + 18.0 } else { 0.0 };
                let main_h = (title_h + 30.0).max(if has_logo { cfg.logo_size + 22.0 } else { 66.0 });
                let main_w = (title_w + logo_slot + 64.0).max(260.0);
                let tag_h = if has_sub { (sub_h + 14.0).max(32.0) } else { 0.0 };
                let tag_w = if has_sub { (sub_w + 34.0).max(110.0) } else { 0.0 };
                let gap = if has_sub { 8.0 } else { 0.0 };
                let total_w = main_w.max(tag_w);
                let total_h = tag_h + gap + main_h;

                let cw = ((total_w + margin_x * 2.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((total_h + margin_y * 2.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - main_w) * 0.5;
                let top_y = (ch as f32 - total_h) * 0.5;
                let main_y = top_y + tag_h + gap;
                let r = cfg.corner_radius.clamp(6.0, 20.0);

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                // BG Layer: Main Nameplate card + bottom accent underline
                with_surface(cw, ch, &mut bg_pixels, |g| {
                    let spath = create_rounded_rect_path(base_x + 3.0, main_y + 6.0, main_w, main_h, r);
                    let mut sbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(0x5500_0000, &mut sbrush);
                    (gp.GdipFillPath)(g, sbrush, spath);
                    (gp.GdipDeleteBrush)(sbrush);
                    (gp.GdipDeletePath)(spath);

                    let mpath = create_rounded_rect_path(base_x, main_y, main_w, main_h, r);
                    let mut bg_brush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bg_brush);
                    (gp.GdipFillPath)(g, bg_brush, mpath);
                    (gp.GdipDeleteBrush)(bg_brush);

                    let bar_h = 4.0;
                    let bpath = create_custom_rounded_rect_path(base_x + 14.0, main_y + main_h - bar_h, main_w - 28.0, bar_h, 2.0, 2.0, 0.0, 0.0);
                    let mut abrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(effective_accent, &mut abrush);
                    (gp.GdipFillPath)(g, abrush, bpath);
                    (gp.GdipDeleteBrush)(abrush);
                    (gp.GdipDeletePath)(bpath);

                    if cfg.box_border_enabled && cfg.box_border_width > 0.1 {
                        let mut pen: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreatePen1)(cfg.box_border_color, cfg.box_border_width, UNIT_PIXEL, &mut pen);
                        (gp.GdipDrawPath)(g, pen, mpath);
                        (gp.GdipDeletePen)(pen);
                    }
                    (gp.GdipDeletePath)(mpath);
                });

                // FG Layer: Floating Role Tag + Logo + Title
                with_surface(cw, ch, &mut fg_pixels, |g| {
                    if has_sub {
                        let tag_x = match cfg.align {
                            AlignMode::Right => base_x + main_w - tag_w,
                            AlignMode::Center => base_x + (main_w - tag_w) * 0.5,
                            AlignMode::Left => base_x,
                        };
                        let tr = (tag_h * 0.42).min(12.0);
                        let spath = create_rounded_rect_path(tag_x + 2.0, top_y + 4.0, tag_w, tag_h, tr);
                        let mut sbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(0x4500_0000, &mut sbrush);
                        (gp.GdipFillPath)(g, sbrush, spath);
                        (gp.GdipDeleteBrush)(sbrush);
                        (gp.GdipDeletePath)(spath);

                        let tpath = create_rounded_rect_path(tag_x, top_y, tag_w, tag_h, tr);
                        let grad_r = RectF { x: tag_x, y: top_y, width: tag_w, height: tag_h + 1.0 };
                        let mut gbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateLineBrushFromRect)(
                            &grad_r,
                            lighten_rgb(effective_accent, 0.10),
                            scale_rgb(effective_accent, 0.82),
                            LINEAR_GRADIENT_HORIZONTAL,
                            WRAP_MODE_TILE_FLIP_XY,
                            &mut gbrush,
                        );
                        if !gbrush.is_null() {
                            (gp.GdipFillPath)(g, gbrush, tpath);
                            (gp.GdipDeleteBrush)(gbrush);
                        }
                        (gp.GdipDeletePath)(tpath);

                        let sub_col = if cfg.auto_color_from_logo {
                            if color_luminance(effective_accent) > 0.68 { 0xFF14_1414 } else { 0xFFFF_FFFF }
                        } else {
                            cfg.subtitle_color
                        };
                        draw_styled_text(
                            g, &cfg.subtitle, tag_x + 17.0, top_y + (tag_h - sub_h) * 0.5 - 1.0,
                            &cfg.subtitle_font, sub_col, cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                        );
                    }

                    let inner_x = base_x + 26.0;
                    if has_logo {
                        let max_s = cfg.logo_size;
                        let aspect = logo.width as f32 / (logo.height as f32).max(1.0);
                        let (lw, lh) = if aspect >= 1.0 { (max_s, max_s / aspect) } else { (max_s * aspect, max_s) };
                        draw_image_full(g, logo, inner_x + (max_s - lw) * 0.5, main_y + (main_h - lh) * 0.5 - 1.0, lw, lh);
                    }
                    draw_styled_text(
                        g, &cfg.title, inner_x + logo_slot, main_y + (main_h - title_h) * 0.5 - 2.0,
                        &cfg.title_font, cfg.title_color, cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, cfg.text_shadow_enabled, fmt,
                    );
                });

                RenderedLayers { width: cw, height: ch, bg_pixels, fg_pixels }
            }

            _ => {
                // Standard 5 templates: MinimalBar, BroadcastNews, GlassPill, UnderlineClean, CustomBackground
                let text_w = title_w.max(sub_w).max(120.0);
                let text_gap = if has_sub { 4.0 } else { 0.0 };
                let text_block_h = title_h + if has_sub { sub_h + text_gap } else { 0.0 };
                let pad_x = 26.0;
                let pad_y = 18.0;
                let accent_bar_w = if cfg.template == TemplateKind::MinimalBar { 8.0 } else { 0.0 };
                let dot_space = if cfg.template == TemplateKind::GlassPill && !has_logo { 24.0 } else { 0.0 };
                let logo_slot = if has_logo { cfg.logo_size + 18.0 } else { 0.0 };

                let content_h = text_block_h.max(if has_logo { cfg.logo_size } else { 0.0 });
                let box_w = accent_bar_w + pad_x * 2.0 + logo_slot + dot_space + text_w + 14.0;
                let box_h = if cfg.template == TemplateKind::BroadcastNews {
                    let top_h = (title_h + 22.0).max(if has_logo { cfg.logo_size * 0.65 } else { 44.0 });
                    let bot_h = if has_sub { (sub_h + 16.0).max(32.0) } else { 0.0 };
                    top_h + bot_h
                } else {
                    content_h + pad_y * 2.0
                };

                let cw = ((box_w + margin_x * 2.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((box_h + margin_y * 2.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - box_w) * 0.5;
                let base_y = (ch as f32 - box_h) * 0.5;

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                // BG Layer
                with_surface(cw, ch, &mut bg_pixels, |g| match cfg.template {
                    TemplateKind::MinimalBar => {
                        let spath = create_rounded_rect_path(base_x + 4.0, base_y + 6.0, box_w, box_h, cfg.corner_radius);
                        let mut sbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(0x5500_0000, &mut sbrush);
                        (gp.GdipFillPath)(g, sbrush, spath);
                        (gp.GdipDeleteBrush)(sbrush);
                        (gp.GdipDeletePath)(spath);

                        let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, cfg.corner_radius);
                        let mut bg_brush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bg_brush);
                        (gp.GdipFillPath)(g, bg_brush, path);
                        (gp.GdipDeleteBrush)(bg_brush);

                        let bar_path = create_rounded_rect_path(base_x, base_y, accent_bar_w + 4.0, box_h, cfg.corner_radius.min(6.0));
                        let mut acc_brush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(effective_accent, &mut acc_brush);
                        (gp.GdipFillPath)(g, acc_brush, bar_path);
                        (gp.GdipDeleteBrush)(acc_brush);
                        (gp.GdipDeletePath)(bar_path);

                        if cfg.box_border_enabled && cfg.box_border_width > 0.1 {
                            let mut pen: *mut c_void = std::ptr::null_mut();
                            (gp.GdipCreatePen1)(cfg.box_border_color, cfg.box_border_width, UNIT_PIXEL, &mut pen);
                            (gp.GdipDrawPath)(g, pen, path);
                            (gp.GdipDeletePen)(pen);
                        }
                        (gp.GdipDeletePath)(path);
                    }
                    TemplateKind::BroadcastNews => {
                        let top_h = (title_h + 22.0).max(if has_logo { cfg.logo_size * 0.65 } else { 44.0 });
                        let bot_h = if has_sub { (sub_h + 16.0).max(32.0) } else { 0.0 };

                        let mut sbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(0x5500_0000, &mut sbrush);
                        (gp.GdipFillRectangle)(g, sbrush, base_x + 4.0, base_y + 6.0, box_w, box_h);
                        (gp.GdipDeleteBrush)(sbrush);

                        let mut top_brush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(effective_accent, &mut top_brush);
                        (gp.GdipFillRectangle)(g, top_brush, base_x, base_y, box_w, top_h);
                        (gp.GdipDeleteBrush)(top_brush);

                        if has_sub {
                            let mut bot_brush: *mut c_void = std::ptr::null_mut();
                            (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bot_brush);
                            (gp.GdipFillRectangle)(g, bot_brush, base_x, base_y + top_h, box_w, bot_h);
                            (gp.GdipDeleteBrush)(bot_brush);
                        }

                        if cfg.box_border_enabled && cfg.box_border_width > 0.1 {
                            let bpath = create_rounded_rect_path(base_x, base_y, box_w, box_h, 0.0);
                            let mut pen: *mut c_void = std::ptr::null_mut();
                            (gp.GdipCreatePen1)(cfg.box_border_color, cfg.box_border_width, UNIT_PIXEL, &mut pen);
                            (gp.GdipDrawPath)(g, pen, bpath);
                            (gp.GdipDeletePen)(pen);
                            (gp.GdipDeletePath)(bpath);
                        }
                    }
                    TemplateKind::GlassPill => {
                        let pill_r = box_h * 0.5;
                        let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, pill_r);
                        let mut bg_brush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bg_brush);
                        (gp.GdipFillPath)(g, bg_brush, path);
                        (gp.GdipDeleteBrush)(bg_brush);

                        let border_col = if cfg.box_border_enabled { cfg.box_border_color } else { effective_accent };
                        let border_w = if cfg.box_border_enabled { cfg.box_border_width } else { 2.5 };
                        let mut pen: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreatePen1)(border_col, border_w, UNIT_PIXEL, &mut pen);
                        (gp.GdipDrawPath)(g, pen, path);
                        (gp.GdipDeletePen)(pen);
                        (gp.GdipDeletePath)(path);

                        if !has_logo {
                            let dot_r = 12.0;
                            let mut dot_brush: *mut c_void = std::ptr::null_mut();
                            (gp.GdipCreateSolidFill)(effective_accent, &mut dot_brush);
                            (gp.GdipFillEllipse)(g, dot_brush, base_x + pad_x, base_y + (box_h - dot_r) * 0.5, dot_r, dot_r);
                            (gp.GdipDeleteBrush)(dot_brush);
                        }
                    }
                    TemplateKind::UnderlineClean => {
                        let line_y = base_y + pad_y + title_h + 2.0;
                        let line_w = text_w + logo_slot;
                        let mut acc_brush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(effective_accent, &mut acc_brush);
                        (gp.GdipFillRectangle)(g, acc_brush, base_x + pad_x, line_y, line_w, 4.0);
                        (gp.GdipDeleteBrush)(acc_brush);
                    }
                    TemplateKind::CustomBackground => {
                        if !custom_bg.handle.is_null() {
                            draw_image_full(g, custom_bg, base_x, base_y, box_w, box_h);
                        } else {
                            let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, cfg.corner_radius);
                            let mut bg_brush: *mut c_void = std::ptr::null_mut();
                            (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bg_brush);
                            (gp.GdipFillPath)(g, bg_brush, path);
                            (gp.GdipDeleteBrush)(bg_brush);
                            (gp.GdipDeletePath)(path);
                        }
                    }
                    TemplateKind::ModernSplit | TemplateKind::FloatingTag => unreachable!(),
                });

                // FG Layer: Logo + Title + Subtitle
                with_surface(cw, ch, &mut fg_pixels, |g| {
                    let inner_left = base_x + accent_bar_w + pad_x + dot_space;
                    if has_logo {
                        let max_s = cfg.logo_size;
                        let aspect = logo.width as f32 / (logo.height as f32).max(1.0);
                        let (lw, lh) = if aspect >= 1.0 { (max_s, max_s / aspect) } else { (max_s * aspect, max_s) };
                        draw_image_full(g, logo, inner_left + (max_s - lw) * 0.5, base_y + (box_h - lh) * 0.5, lw, lh);
                    }

                    let text_x = inner_left + logo_slot;
                    let (title_y, sub_y) = if cfg.template == TemplateKind::BroadcastNews {
                        let top_h = (title_h + 22.0).max(if has_logo { cfg.logo_size * 0.65 } else { 44.0 });
                        let bot_h = if has_sub { (sub_h + 16.0).max(32.0) } else { 0.0 };
                        (base_y + (top_h - title_h) * 0.5, base_y + top_h + (bot_h - sub_h) * 0.5)
                    } else if cfg.template == TemplateKind::UnderlineClean {
                        let ty = base_y + pad_y;
                        (ty, ty + title_h + 10.0)
                    } else {
                        let ty = base_y + (box_h - text_block_h) * 0.5;
                        (ty, ty + title_h + text_gap)
                    };

                    draw_styled_text(
                        g, &cfg.title, text_x, title_y, &cfg.title_font, cfg.title_color,
                        cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, cfg.text_shadow_enabled, fmt,
                    );
                    if has_sub {
                        draw_styled_text(
                            g, &cfg.subtitle, text_x, sub_y, &cfg.subtitle_font, cfg.subtitle_color,
                            cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, cfg.text_shadow_enabled, fmt,
                        );
                    }
                });

                RenderedLayers { width: cw, height: ch, bg_pixels, fg_pixels }
            }
        };

        (gp.GdipDeleteStringFormat)(fmt);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cfg(template: TemplateKind, title: &str) -> LowerThirdConfig {
        LowerThirdConfig {
            template,
            title: title.to_string(),
            subtitle: "Host • Tech Talk Live".to_string(),
            align: AlignMode::Left,
            logo_path: String::new(),
            logo_size: 64.0,
            auto_color_from_logo: true,
            custom_bg_path: String::new(),
            title_font: FontConfig { face: "Segoe UI".to_string(), size: 38.0, style: 1 },
            subtitle_font: FontConfig { face: "Segoe UI".to_string(), size: 22.0, style: 1 },
            title_color: 0xFFFF_FFFF,
            subtitle_color: 0xFFCB_D5E1,
            text_border_enabled: false,
            text_border_width: 2.0,
            text_border_color: 0xFF00_0000,
            text_shadow_enabled: true,
            accent_color: 0xFF10_B981,
            bg_color: 0xEB0F_172A,
            corner_radius: 12.0,
            box_border_enabled: false,
            box_border_width: 2.0,
            box_border_color: 0x66FF_FFFF,
            anim_style: AnimStyle::SlideLeft,
            anim_duration: 0.55,
            auto_hide_seconds: 0.0,
        }
    }

    #[test]
    fn test_dynamic_canvas_and_all_templates() {
        assert!(crate::gdiplus_ffi::startup());
        let logo = CachedImage::empty();
        let bg = CachedImage::empty();

        let short_layers = render_layers(&sample_cfg(TemplateKind::ModernSplit, "Ali"), &logo, &bg);
        let long_layers = render_layers(
            &sample_cfg(TemplateKind::ModernSplit, "Prof. Dr. Ir. Muhammad Al-Fatih Panjang Sekali"),
            &logo,
            &bg,
        );
        assert!(long_layers.width > short_layers.width, "canvas should dynamically expand for longer titles");
        assert!(short_layers.width < 700, "short title should stay compact, got {}", short_layers.width);

        for tpl in [
            TemplateKind::MinimalBar,
            TemplateKind::BroadcastNews,
            TemplateKind::GlassPill,
            TemplateKind::UnderlineClean,
            TemplateKind::CustomBackground,
            TemplateKind::ModernSplit,
            TemplateKind::FloatingTag,
        ] {
            let layers = render_layers(&sample_cfg(tpl, "Raka Pratama"), &logo, &bg);
            assert!(layers.width >= MIN_CANVAS_WIDTH);
            assert!(layers.height >= MIN_CANVAS_HEIGHT);
            assert!(layers.bg_pixels.iter().any(|&b| b != 0));
            assert!(layers.fg_pixels.iter().any(|&b| b != 0));
        }
    }

    #[test]
    fn test_gpu_layer_transforms() {
        let cfg = sample_cfg(TemplateKind::ModernSplit, "Test");
        let (bg0, fg0) = compute_layer_transforms(&cfg, 0.0, 0.0);
        assert_eq!(bg0.opacity, 0.0);
        assert_eq!(fg0.opacity, 0.0);

        let (bg1, fg1) = compute_layer_transforms(&cfg, 1.0, 1.0);
        assert_eq!(bg1.opacity, 1.0);
        assert_eq!(fg1.opacity, 1.0);
        assert!(bg1.offset_x.abs() < 0.01);
        assert!(fg1.offset_x.abs() < 0.01);
    }
}
