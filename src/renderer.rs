use std::ffi::c_void;

use crate::gdiplus_ffi::*;

pub const MIN_CANVAS_WIDTH: u32 = 220;
pub const MAX_CANVAS_WIDTH: u32 = 3840;
pub const MIN_CANVAS_HEIGHT: u32 = 64;
pub const MAX_CANVAS_HEIGHT: u32 = 1080;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TemplateKind {
    StudioMatte = 0,
    BroadcastCrisp = 1,
    SlimInline = 2,
    EditorialClean = 3,
    CustomBackground = 4,
    BroadcastSlant = 5,
}

impl TemplateKind {
    pub fn from_i64(v: i64) -> Self {
        match v {
            0 => Self::StudioMatte,
            1 => Self::BroadcastCrisp,
            2 => Self::SlimInline,
            3 => Self::EditorialClean,
            4 => Self::CustomBackground,
            5 => Self::BroadcastSlant,
            _ => Self::EditorialClean,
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

pub struct RenderedLayers {
    pub width: u32,
    pub height: u32,
    pub bg_pixels: Vec<u8>,
    pub fg_pixels: Vec<u8>,
}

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
    let c1 = 1.25;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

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
    let eased_text = ease_out_cubic(text_progress);
    let dir = if cfg.align == AlignMode::Right { 1.0 } else { -1.0 };

    let bg = match cfg.anim_style {
        AnimStyle::SlideLeft => LayerTransform {
            offset_x: dir * (1.0 - eased_box) * 54.0,
            offset_y: 0.0,
            scale: 1.0,
            opacity: box_progress.clamp(0.0, 1.0),
        },
        AnimStyle::SlideUp => LayerTransform {
            offset_x: 0.0,
            offset_y: (1.0 - eased_box) * 32.0,
            scale: 1.0,
            opacity: box_progress.clamp(0.0, 1.0),
        },
        AnimStyle::Pop => LayerTransform {
            offset_x: 0.0,
            offset_y: (1.0 - eased_box) * 8.0,
            scale: 0.90 + 0.10 * eased_box,
            opacity: box_progress.clamp(0.0, 1.0),
        },
        AnimStyle::Fade | AnimStyle::None => LayerTransform {
            offset_x: 0.0,
            offset_y: 0.0,
            scale: 1.0,
            opacity: box_progress.clamp(0.0, 1.0),
        },
    };

    let fg = match cfg.anim_style {
        AnimStyle::SlideLeft => LayerTransform {
            offset_x: bg.offset_x + dir * (1.0 - eased_text) * 18.0,
            offset_y: 0.0,
            scale: 1.0,
            opacity: text_progress.clamp(0.0, 1.0),
        },
        AnimStyle::SlideUp => LayerTransform {
            offset_x: 0.0,
            offset_y: bg.offset_y + (1.0 - eased_text) * 12.0,
            scale: 1.0,
            opacity: text_progress.clamp(0.0, 1.0),
        },
        AnimStyle::Pop => LayerTransform {
            offset_x: 0.0,
            offset_y: bg.offset_y + (1.0 - eased_text) * 4.0,
            scale: (0.94 + 0.06 * eased_text) * bg.scale,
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
fn auto_contrast_text(bg: u32) -> u32 {
    if color_luminance(bg) > 0.62 {
        0xFF14_1416
    } else {
        0xFFFA_FAFA
    }
}

/// Measure text cleanly using GenericTypographic (zero GDI+ fake left/right overhang!)
/// with optional per-character tracking (letter spacing in pixels).
unsafe fn measure_text_tracked(
    text: &str,
    font_cfg: &FontConfig,
    tracking: f32,
    fmt: *mut c_void,
) -> (f32, f32) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let gp = gdip();
    let mut dummy = [0u8; 16];
    let mut bmp: *mut c_void = std::ptr::null_mut();
    if (gp.GdipCreateBitmapFromScan0)(2, 2, 8, PIXEL_FORMAT_32BPP_ARGB, dummy.as_mut_ptr(), &mut bmp) != 0
        || bmp.is_null()
    {
        return (120.0, font_cfg.size * 1.2);
    }
    let mut g: *mut c_void = std::ptr::null_mut();
    let res = if (gp.GdipGetImageGraphicsContext)(bmp, &mut g) == 0 && !g.is_null() {
        let family = create_font_family(&font_cfg.face);
        let mut font: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateFont)(family, font_cfg.size, font_cfg.style, UNIT_PIXEL, &mut font);

        let (mut total_w, mut max_h) = (0.0f32, 0.0f32);
        if !font.is_null() {
            if tracking.abs() <= 0.05 {
                let wide = to_wide(text);
                let layout = RectF { x: 0.0, y: 0.0, width: 3800.0, height: 800.0 };
                let mut bbox = RectF { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
                let mut fitted = 0i32;
                let mut lines = 0i32;
                (gp.GdipMeasureString)(g, wide.as_ptr(), -1, font, &layout, fmt, &mut bbox, &mut fitted, &mut lines);
                total_w = bbox.width;
                max_h = bbox.height;
            } else {
                let chars: Vec<char> = text.chars().collect();
                for (i, ch) in chars.iter().enumerate() {
                    let s = ch.to_string();
                    let wide = to_wide(&s);
                    let layout = RectF { x: 0.0, y: 0.0, width: 400.0, height: 400.0 };
                    let mut bbox = RectF { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
                    let mut fitted = 0i32;
                    let mut lines = 0i32;
                    (gp.GdipMeasureString)(g, wide.as_ptr(), -1, font, &layout, fmt, &mut bbox, &mut fitted, &mut lines);
                    let adv = if *ch == ' ' {
                        (font_cfg.size * 0.30).max(bbox.width)
                    } else {
                        bbox.width
                    };
                    total_w += adv;
                    if i + 1 < chars.len() {
                        total_w += tracking;
                    }
                    if bbox.height > max_h {
                        max_h = bbox.height;
                    }
                }
            }
            (gp.GdipDeleteFont)(font);
        }
        if !family.is_null() {
            (gp.GdipDeleteFontFamily)(family);
        }
        (gp.GdipDeleteGraphics)(g);
        (total_w.ceil(), max_h.ceil())
    } else {
        (120.0, font_cfg.size * 1.2)
    };
    (gp.GdipDisposeImage)(bmp);
    res
}

/// Draw crisp optically-aligned text with optional letter-spacing (tracking),
/// subtle readable shadow, and smooth outline border.
unsafe fn draw_styled_text(
    g: *mut c_void,
    text: &str,
    x: f32,
    y: f32,
    font_cfg: &FontConfig,
    color: u32,
    tracking: f32,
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
    let use_path = border_enabled && border_width > 0.1;

    if tracking.abs() > 0.05 && !use_path {
        let mut font: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateFont)(family, font_cfg.size, font_cfg.style, UNIT_PIXEL, &mut font);
        if !font.is_null() {
            let mut sbrush: *mut c_void = std::ptr::null_mut();
            if shadow_enabled {
                (gp.GdipCreateSolidFill)(0x5500_0000, &mut sbrush);
            }
            let mut brush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(color, &mut brush);

            let mut cur_x = x;
            for ch in text.chars() {
                let s = ch.to_string();
                let wide = to_wide(&s);
                let layout = RectF { x: 0.0, y: 0.0, width: 400.0, height: 400.0 };
                let mut bbox = RectF { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
                let mut fitted = 0i32;
                let mut lines = 0i32;
                (gp.GdipMeasureString)(g, wide.as_ptr(), -1, font, &layout, fmt, &mut bbox, &mut fitted, &mut lines);
                let adv = if ch == ' ' {
                    (font_cfg.size * 0.30).max(bbox.width)
                } else {
                    bbox.width
                };

                if shadow_enabled && !sbrush.is_null() {
                    let srect = RectF { x: cur_x + 1.0, y: y + 2.0, width: 400.0, height: 400.0 };
                    (gp.GdipDrawString)(g, wide.as_ptr(), -1, font, &srect, fmt, sbrush);
                }
                let rect = RectF { x: cur_x, y, width: 400.0, height: 400.0 };
                (gp.GdipDrawString)(g, wide.as_ptr(), -1, font, &rect, fmt, brush);
                cur_x += adv + tracking;
            }

            if !sbrush.is_null() {
                (gp.GdipDeleteBrush)(sbrush);
            }
            (gp.GdipDeleteBrush)(brush);
            (gp.GdipDeleteFont)(font);
        }
        if !family.is_null() {
            (gp.GdipDeleteFontFamily)(family);
        }
        return;
    }

    let wide = to_wide(text);
    if use_path {
        let mut path: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreatePath)(FILL_MODE_WINDING, &mut path);
        let rect = RectF { x, y, width: 3800.0, height: 800.0 };
        (gp.GdipAddPathString)(path, wide.as_ptr(), -1, family, font_cfg.style, font_cfg.size, &rect, fmt);

        if shadow_enabled {
            let mut spath: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreatePath)(FILL_MODE_WINDING, &mut spath);
            let srect = RectF { x: x + 1.5, y: y + 2.5, width: 3800.0, height: 800.0 };
            (gp.GdipAddPathString)(spath, wide.as_ptr(), -1, family, font_cfg.style, font_cfg.size, &srect, fmt);
            let mut sbrush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(0x6600_0000, &mut sbrush);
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
            let srect = RectF { x: x + 1.5, y: y + 2.0, width: 3800.0, height: 800.0 };
            let mut sbrush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(0x5500_0000, &mut sbrush);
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

unsafe fn draw_image_fit(g: *mut c_void, img: &CachedImage, box_x: f32, box_y: f32, box_w: f32, box_h: f32) {
    if img.handle.is_null() {
        return;
    }
    let aspect = img.width as f32 / (img.height as f32).max(1.0);
    let (dw, dh) = if (box_w / box_h.max(1.0)) >= aspect {
        (box_h * aspect, box_h)
    } else {
        (box_w, box_w / aspect)
    };
    let dx = box_x + (box_w - dw) * 0.5;
    let dy = box_y + (box_h - dh) * 0.5;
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
pub fn render_layers(
    cfg: &LowerThirdConfig,
    logo: &CachedImage,
    custom_bg: &CachedImage,
) -> RenderedLayers {
    let accent = if cfg.auto_color_from_logo {
        logo.dominant_color.unwrap_or(cfg.accent_color)
    } else {
        cfg.accent_color
    };

    unsafe {
        let gp = gdip();
        let fmt = create_typographic_format();
        let has_logo = !logo.handle.is_null();
        let has_sub = !cfg.subtitle.trim().is_empty();
        let border_pad = if cfg.text_border_enabled { cfg.text_border_width * 2.0 } else { 0.0 };
        let mx = 18.0 + border_pad;
        let my = 16.0 + border_pad;

        let result = match cfg.template {
            // ================================================================
            // 1. EDITORIAL CLEAN (Netflix Documentary / YouTube Essay)
            //    No heavy box: crisp typography + razor-sharp 3px accent rule
            //    + uppercase tracked subtitle + clean readability shadow.
            // ================================================================
            TemplateKind::EditorialClean => {
                let sub_upper = cfg.subtitle.to_uppercase();
                let sub_font = FontConfig {
                    face: cfg.subtitle_font.face.clone(),
                    size: cfg.subtitle_font.size.min(cfg.title_font.size * 0.56).max(12.0),
                    style: cfg.subtitle_font.style,
                };
                let sub_tracking = 1.6;

                let (title_w, title_h) = measure_text_tracked(&cfg.title, &cfg.title_font, 0.0, fmt);
                let (sub_w, sub_h) = measure_text_tracked(&sub_upper, &sub_font, sub_tracking, fmt);

                let text_gap = if has_sub { 5.0 } else { 0.0 };
                let text_h = title_h + if has_sub { sub_h + text_gap } else { 0.0 };
                let rule_w = 3.5;
                let rule_gap = 16.0;
                let logo_w = if has_logo { cfg.logo_size.min(text_h + 12.0) } else { 0.0 };
                let logo_gap = if has_logo { 16.0 } else { 0.0 };

                let content_w = logo_w + logo_gap + rule_w + rule_gap + title_w.max(sub_w);
                let content_h = text_h.max(logo_w);

                let cw = ((content_w + mx * 2.0 + 16.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((content_h + my * 2.0 + 10.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - content_w) * 0.5;
                let base_y = (ch as f32 - content_h) * 0.5;

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                // BG Layer: crisp vertical accent hairline only (zero heavy box!)
                with_surface(cw, ch, &mut bg_pixels, |g| {
                    let rx = base_x + logo_w + logo_gap;
                    let ry = base_y + (content_h - text_h) * 0.5 + 3.0;
                    let rh = (text_h - 4.0).max(20.0);
                    let mut abrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(accent, &mut abrush);
                    (gp.GdipFillRectangle)(g, abrush, rx, ry, rule_w, rh);
                    (gp.GdipDeleteBrush)(abrush);
                });

                // FG Layer: optional logo + clean title + tracked uppercase subtitle
                with_surface(cw, ch, &mut fg_pixels, |g| {
                    if has_logo {
                        let ly = base_y + (content_h - logo_w) * 0.5;
                        draw_image_fit(g, logo, base_x, ly, logo_w, logo_w);
                    }
                    let tx = base_x + logo_w + logo_gap + rule_w + rule_gap;
                    let ty = base_y + (content_h - text_h) * 0.5;
                    draw_styled_text(
                        g, &cfg.title, tx, ty, &cfg.title_font, cfg.title_color, 0.0,
                        cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, true, fmt,
                    );
                    if has_sub {
                        draw_styled_text(
                            g, &sub_upper, tx, ty + title_h + text_gap, &sub_font, cfg.subtitle_color, sub_tracking,
                            cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, true, fmt,
                        );
                    }
                });

                RenderedLayers { width: cw, height: ch, bg_pixels, fg_pixels }
            }

            // ================================================================
            // 2. BROADCAST CRISP (BBC / Bloomberg / Corporate Event)
            //    Architectural sharp 0px corners: bright matte off-white title
            //    plate + compact solid brand-colored role plate tucked below.
            // ================================================================
            TemplateKind::BroadcastCrisp => {
                let sub_upper = cfg.subtitle.to_uppercase();
                let sub_font = FontConfig {
                    face: cfg.subtitle_font.face.clone(),
                    size: cfg.subtitle_font.size.min(cfg.title_font.size * 0.52).max(12.0),
                    style: cfg.subtitle_font.style | 1, // semibold/bold uppercase
                };
                let sub_tracking = 1.4;

                let (title_w, title_h) = measure_text_tracked(&cfg.title, &cfg.title_font, 0.0, fmt);
                let (sub_w, sub_h) = measure_text_tracked(&sub_upper, &sub_font, sub_tracking, fmt);

                let top_h = (title_h + 18.0).max(46.0);
                let bot_h = if has_sub { (sub_h + 14.0).max(28.0) } else { 0.0 };
                let stack_h = top_h + bot_h;

                let logo_tile = if has_logo { stack_h } else { 0.0 };
                let top_w = (title_w + 48.0).max(sub_w + 56.0).max(220.0);
                let bot_w = if has_sub { (sub_w + 36.0).min(top_w).max(120.0) } else { 0.0 };
                let total_w = logo_tile + top_w;

                let cw = ((total_w + mx * 2.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((stack_h + my * 2.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - total_w) * 0.5;
                let base_y = (ch as f32 - stack_h) * 0.5;

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                // BG Layer: crisp sharp broadcast blocks (0px radius)
                with_surface(cw, ch, &mut bg_pixels, |g| {
                    let bar_x = base_x + logo_tile;

                    // Subtle tight broadcast shadow
                    let mut sbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(0x3800_0000, &mut sbrush);
                    (gp.GdipFillRectangle)(g, sbrush, base_x + 2.0, base_y + 4.0, total_w, top_h);
                    if has_sub {
                        (gp.GdipFillRectangle)(g, sbrush, bar_x + 2.0, base_y + top_h + 4.0, bot_w, bot_h);
                    }
                    (gp.GdipDeleteBrush)(sbrush);

                    // Top off-white matte plate (#F8F8F8)
                    let mut wbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(0xFFF8_F8F8, &mut wbrush);
                    (gp.GdipFillRectangle)(g, wbrush, bar_x, base_y, top_w, top_h);
                    (gp.GdipDeleteBrush)(wbrush);

                    // Left solid accent notch (6px) when no logo, or clean dark/brand logo tile
                    if has_logo {
                        let mut lbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(0xFF14_1416, &mut lbrush);
                        (gp.GdipFillRectangle)(g, lbrush, base_x, base_y, logo_tile, stack_h);
                        (gp.GdipDeleteBrush)(lbrush);
                    } else {
                        let mut nbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(accent, &mut nbrush);
                        (gp.GdipFillRectangle)(g, nbrush, base_x, base_y, 5.0, top_h);
                        (gp.GdipDeleteBrush)(nbrush);
                    }

                    // Bottom compact brand-colored role bar
                    if has_sub {
                        let mut bbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(accent, &mut bbrush);
                        (gp.GdipFillRectangle)(g, bbrush, bar_x, base_y + top_h, bot_w, bot_h);
                        (gp.GdipDeleteBrush)(bbrush);
                    }
                });

                // FG Layer: Logo + dark crisp Title + auto-contrast uppercase Subtitle
                with_surface(cw, ch, &mut fg_pixels, |g| {
                    if has_logo {
                        let pad = 10.0;
                        draw_image_fit(g, logo, base_x + pad, base_y + pad, logo_tile - pad * 2.0, stack_h - pad * 2.0);
                    }
                    let tx = base_x + logo_tile + if has_logo { 18.0 } else { 22.0 };
                    let title_col = if color_luminance(cfg.title_color) > 0.72 { 0xFF14_1416 } else { cfg.title_color };
                    draw_styled_text(
                        g, &cfg.title, tx, base_y + (top_h - title_h) * 0.5, &cfg.title_font, title_col, 0.0,
                        cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                    );
                    if has_sub {
                        let sub_col = auto_contrast_text(accent);
                        draw_styled_text(
                            g, &sub_upper, tx, base_y + top_h + (bot_h - sub_h) * 0.5, &sub_font, sub_col, sub_tracking,
                            cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                        );
                    }
                });

                RenderedLayers { width: cw, height: ch, bg_pixels, fg_pixels }
            }

            // ================================================================
            // 3. STUDIO MATTE (MKBHD / Modern Podcast / Talkshow)
            //    Slim horizontal matte neutral charcoal, zero borders/dots,
            //    crisp flush accent edge, refined typography & breathing room.
            // ================================================================
            TemplateKind::StudioMatte => {
                let sub_upper = cfg.subtitle.to_uppercase();
                let sub_font = FontConfig {
                    face: cfg.subtitle_font.face.clone(),
                    size: cfg.subtitle_font.size.min(cfg.title_font.size * 0.52).max(12.0),
                    style: cfg.subtitle_font.style,
                };
                let sub_tracking = 1.3;

                let (title_w, title_h) = measure_text_tracked(&cfg.title, &cfg.title_font, 0.0, fmt);
                let (sub_w, sub_h) = measure_text_tracked(&sub_upper, &sub_font, sub_tracking, fmt);

                let text_gap = if has_sub { 4.0 } else { 0.0 };
                let text_h = title_h + if has_sub { sub_h + text_gap } else { 0.0 };
                let pad_y = 14.0;
                let pad_left = 22.0;
                let pad_right = 40.0;
                let logo_s = if has_logo { cfg.logo_size.min(text_h + 10.0) } else { 0.0 };
                let logo_slot = if has_logo { logo_s + 18.0 } else { 0.0 };

                let box_w = pad_left + logo_slot + title_w.max(sub_w) + pad_right;
                let box_h = text_h.max(logo_s) + pad_y * 2.0;
                let r = cfg.corner_radius.min(6.0);

                let cw = ((box_w + mx * 2.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((box_h + my * 2.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - box_w) * 0.5;
                let base_y = (ch as f32 - box_h) * 0.5;

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                // BG Layer: pure neutral matte surface + flush 3px left accent edge
                with_surface(cw, ch, &mut bg_pixels, |g| {
                    let spath = create_rounded_rect_path(base_x + 2.0, base_y + 5.0, box_w, box_h, r);
                    let mut sbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(0x3A00_0000, &mut sbrush);
                    (gp.GdipFillPath)(g, sbrush, spath);
                    (gp.GdipDeleteBrush)(sbrush);
                    (gp.GdipDeletePath)(spath);

                    let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, r);
                    let mut bg_brush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bg_brush);
                    (gp.GdipFillPath)(g, bg_brush, path);
                    (gp.GdipDeleteBrush)(bg_brush);

                    // Crisp 3.5px accent bar inset neatly to match text height
                    let bar_h = (text_h - 4.0).max(20.0);
                    let bar_y = base_y + (box_h - bar_h) * 0.5;
                    let mut abrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(accent, &mut abrush);
                    (gp.GdipFillRectangle)(g, abrush, base_x, bar_y, 3.5, bar_h);
                    (gp.GdipDeleteBrush)(abrush);

                    if cfg.box_border_enabled && cfg.box_border_width > 0.1 {
                        let mut pen: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreatePen1)(cfg.box_border_color, cfg.box_border_width, UNIT_PIXEL, &mut pen);
                        (gp.GdipDrawPath)(g, pen, path);
                        (gp.GdipDeletePen)(pen);
                    }
                    (gp.GdipDeletePath)(path);
                });

                // FG Layer: optional logo + clean title + tracked subtitle
                with_surface(cw, ch, &mut fg_pixels, |g| {
                    let inner_x = base_x + pad_left;
                    if has_logo {
                        draw_image_fit(g, logo, inner_x, base_y + (box_h - logo_s) * 0.5, logo_s, logo_s);
                    }
                    let tx = inner_x + logo_slot;
                    let ty = base_y + (box_h - text_h) * 0.5;
                    draw_styled_text(
                        g, &cfg.title, tx, ty, &cfg.title_font, cfg.title_color, 0.0,
                        cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                    );
                    if has_sub {
                        draw_styled_text(
                            g, &sub_upper, tx, ty + title_h + text_gap, &sub_font, cfg.subtitle_color, sub_tracking,
                            cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                        );
                    }
                });

                RenderedLayers { width: cw, height: ch, bg_pixels, fg_pixels }
            }

            // ================================================================
            // 4. SLIM INLINE BAR (Single-Row Conference / Keynote Strip)
            //    Ultra-slim 1-row strip: [Logo]  Name   |   Role
            // ================================================================
            TemplateKind::SlimInline => {
                let title_font = FontConfig {
                    face: cfg.title_font.face.clone(),
                    size: cfg.title_font.size.min(30.0).max(16.0),
                    style: cfg.title_font.style,
                };
                let sub_font = FontConfig {
                    face: cfg.subtitle_font.face.clone(),
                    size: (title_font.size * 0.72).max(13.0),
                    style: cfg.subtitle_font.style,
                };
                let (title_w, title_h) = measure_text_tracked(&cfg.title, &title_font, 0.0, fmt);
                let (sub_w, sub_h) = measure_text_tracked(&cfg.subtitle, &sub_font, 0.3, fmt);

                let pad_x = 22.0;
                let pad_y = 12.0;
                let row_h = title_h.max(sub_h);
                let logo_s = if has_logo { (row_h + 6.0).min(cfg.logo_size) } else { 0.0 };
                let logo_slot = if has_logo { logo_s + 14.0 } else { 0.0 };
                let sep_slot = if has_sub { 28.0 } else { 0.0 };

                let box_w = pad_x * 2.0 + logo_slot + title_w + sep_slot + if has_sub { sub_w } else { 0.0 };
                let box_h = row_h.max(logo_s) + pad_y * 2.0;
                let r = cfg.corner_radius.min(4.0);

                let cw = ((box_w + mx * 2.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((box_h + my * 2.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - box_w) * 0.5;
                let base_y = (ch as f32 - box_h) * 0.5;

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                with_surface(cw, ch, &mut bg_pixels, |g| {
                    let spath = create_rounded_rect_path(base_x + 2.0, base_y + 4.0, box_w, box_h, r);
                    let mut sbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(0x3500_0000, &mut sbrush);
                    (gp.GdipFillPath)(g, sbrush, spath);
                    (gp.GdipDeleteBrush)(sbrush);
                    (gp.GdipDeletePath)(spath);

                    let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, r);
                    let mut bg_brush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bg_brush);
                    (gp.GdipFillPath)(g, bg_brush, path);
                    (gp.GdipDeleteBrush)(bg_brush);

                    if cfg.box_border_enabled && cfg.box_border_width > 0.1 {
                        let mut pen: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreatePen1)(cfg.box_border_color, cfg.box_border_width, UNIT_PIXEL, &mut pen);
                        (gp.GdipDrawPath)(g, pen, path);
                        (gp.GdipDeletePen)(pen);
                    }
                    (gp.GdipDeletePath)(path);
                });

                with_surface(cw, ch, &mut fg_pixels, |g| {
                    let mut cur_x = base_x + pad_x;
                    if has_logo {
                        draw_image_fit(g, logo, cur_x, base_y + (box_h - logo_s) * 0.5, logo_s, logo_s);
                        cur_x += logo_slot;
                    }
                    draw_styled_text(
                        g, &cfg.title, cur_x, base_y + (box_h - title_h) * 0.5, &title_font, cfg.title_color, 0.0,
                        cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                    );
                    cur_x += title_w;

                    if has_sub {
                        // Clean 2px vertical accent separator
                        let sep_x = cur_x + 13.0;
                        let sep_h = (row_h * 0.68).max(16.0);
                        let mut abrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(accent, &mut abrush);
                        (gp.GdipFillRectangle)(g, abrush, sep_x, base_y + (box_h - sep_h) * 0.5, 2.0, sep_h);
                        (gp.GdipDeleteBrush)(abrush);

                        draw_styled_text(
                            g, &cfg.subtitle, cur_x + sep_slot, base_y + (box_h - sub_h) * 0.5, &sub_font, cfg.subtitle_color, 0.3,
                            cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                        );
                    }
                });

                RenderedLayers { width: cw, height: ch, bg_pixels, fg_pixels }
            }

            // ================================================================
            // 5. BROADCAST SLANT (Live Event / Sports Diagonal Plates)
            //    Crisp 12-degree diagonal parallelograms — unmistakably broadcast!
            // ================================================================
            TemplateKind::BroadcastSlant => {
                let sub_upper = cfg.subtitle.to_uppercase();
                let sub_font = FontConfig {
                    face: cfg.subtitle_font.face.clone(),
                    size: cfg.subtitle_font.size.min(cfg.title_font.size * 0.52).max(12.0),
                    style: cfg.subtitle_font.style | 1,
                };
                let sub_tracking = 1.4;

                let (title_w, title_h) = measure_text_tracked(&cfg.title, &cfg.title_font, 0.0, fmt);
                let (sub_w, sub_h) = measure_text_tracked(&sub_upper, &sub_font, sub_tracking, fmt);

                let top_h = (title_h + 18.0).max(46.0);
                let bot_h = if has_sub { (sub_h + 13.0).max(28.0) } else { 0.0 };
                let stack_h = top_h + bot_h;
                let slant_top = top_h * 0.24;
                let slant_bot = bot_h * 0.24;

                let logo_s = if has_logo { cfg.logo_size.min(top_h - 8.0) } else { 0.0 };
                let logo_slot = if has_logo { logo_s + 14.0 } else { 0.0 };
                let strip_w = 10.0;
                let top_w = (strip_w + 20.0 + logo_slot + title_w + 34.0).max(sub_w + 56.0).max(230.0);
                let bot_w = if has_sub { (sub_w + 42.0).min(top_w - 12.0).max(130.0) } else { 0.0 };
                let total_w = top_w + slant_top + slant_bot;

                let cw = ((total_w + mx * 2.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((stack_h + my * 2.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - total_w) * 0.5;
                let base_y = (ch as f32 - stack_h) * 0.5;

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                with_surface(cw, ch, &mut bg_pixels, |g| {
                    // Main slanted dark plate
                    let top_x = base_x + slant_bot;
                    let mpath = create_slanted_rect_path(top_x, base_y, top_w, top_h, slant_top);
                    let mut mbrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(cfg.bg_color, &mut mbrush);
                    (gp.GdipFillPath)(g, mbrush, mpath);
                    (gp.GdipDeleteBrush)(mbrush);
                    (gp.GdipDeletePath)(mpath);

                    // Left slanted accent slash
                    let apath = create_slanted_rect_path(top_x, base_y, strip_w, top_h, slant_top);
                    let mut abrush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(accent, &mut abrush);
                    (gp.GdipFillPath)(g, abrush, apath);
                    (gp.GdipDeleteBrush)(abrush);
                    (gp.GdipDeletePath)(apath);

                    // Bottom slanted brand plate aligned along exact same diagonal slope!
                    if has_sub {
                        let bpath = create_slanted_rect_path(base_x, base_y + top_h, bot_w, bot_h, slant_bot);
                        let mut bbrush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(accent, &mut bbrush);
                        (gp.GdipFillPath)(g, bbrush, bpath);
                        (gp.GdipDeleteBrush)(bbrush);
                        (gp.GdipDeletePath)(bpath);
                    }
                });

                with_surface(cw, ch, &mut fg_pixels, |g| {
                    let top_x = base_x + slant_bot;
                    let inner_x = top_x + strip_w + slant_top * 0.5 + 16.0;
                    if has_logo {
                        draw_image_fit(g, logo, inner_x, base_y + (top_h - logo_s) * 0.5, logo_s, logo_s);
                    }
                    draw_styled_text(
                        g, &cfg.title, inner_x + logo_slot, base_y + (top_h - title_h) * 0.5, &cfg.title_font, cfg.title_color, 0.0,
                        cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                    );
                    if has_sub {
                        let sub_col = auto_contrast_text(accent);
                        draw_styled_text(
                            g, &sub_upper, base_x + slant_bot + 16.0, base_y + top_h + (bot_h - sub_h) * 0.5,
                            &sub_font, sub_col, sub_tracking, cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, false, fmt,
                        );
                    }
                });

                RenderedLayers { width: cw, height: ch, bg_pixels, fg_pixels }
            }

            // ================================================================
            // 6. CUSTOM BACKGROUND IMAGE
            // ================================================================
            TemplateKind::CustomBackground => {
                let (title_w, title_h) = measure_text_tracked(&cfg.title, &cfg.title_font, 0.0, fmt);
                let (sub_w, sub_h) = measure_text_tracked(&cfg.subtitle, &cfg.subtitle_font, 0.0, fmt);

                let text_gap = if has_sub { 4.0 } else { 0.0 };
                let text_h = title_h + if has_sub { sub_h + text_gap } else { 0.0 };
                let pad_x = 28.0;
                let pad_y = 18.0;
                let logo_s = if has_logo { cfg.logo_size } else { 0.0 };
                let logo_slot = if has_logo { logo_s + 18.0 } else { 0.0 };

                let box_w = pad_x * 2.0 + logo_slot + title_w.max(sub_w).max(160.0);
                let box_h = text_h.max(logo_s) + pad_y * 2.0;

                let cw = ((box_w + mx * 2.0).ceil() as u32).clamp(MIN_CANVAS_WIDTH, MAX_CANVAS_WIDTH);
                let ch = ((box_h + my * 2.0).ceil() as u32).clamp(MIN_CANVAS_HEIGHT, MAX_CANVAS_HEIGHT);
                let base_x = (cw as f32 - box_w) * 0.5;
                let base_y = (ch as f32 - box_h) * 0.5;

                let mut bg_pixels = vec![0u8; (cw * ch * 4) as usize];
                let mut fg_pixels = vec![0u8; (cw * ch * 4) as usize];

                with_surface(cw, ch, &mut bg_pixels, |g| {
                    if !custom_bg.handle.is_null() {
                        (gp.GdipDrawImageRectRect)(
                            g, custom_bg.handle, base_x, base_y, box_w, box_h,
                            0.0, 0.0, custom_bg.width as f32, custom_bg.height as f32,
                            UNIT_PIXEL, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(),
                        );
                    } else {
                        let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, cfg.corner_radius.min(6.0));
                        let mut bg_brush: *mut c_void = std::ptr::null_mut();
                        (gp.GdipCreateSolidFill)(cfg.bg_color, &mut bg_brush);
                        (gp.GdipFillPath)(g, bg_brush, path);
                        (gp.GdipDeleteBrush)(bg_brush);
                        (gp.GdipDeletePath)(path);
                    }
                });

                with_surface(cw, ch, &mut fg_pixels, |g| {
                    let inner_x = base_x + pad_x;
                    if has_logo {
                        draw_image_fit(g, logo, inner_x, base_y + (box_h - logo_s) * 0.5, logo_s, logo_s);
                    }
                    let tx = inner_x + logo_slot;
                    let ty = base_y + (box_h - text_h) * 0.5;
                    draw_styled_text(
                        g, &cfg.title, tx, ty, &cfg.title_font, cfg.title_color, 0.0,
                        cfg.text_border_enabled, cfg.text_border_width, cfg.text_border_color, cfg.text_shadow_enabled, fmt,
                    );
                    if has_sub {
                        draw_styled_text(
                            g, &cfg.subtitle, tx, ty + title_h + text_gap, &cfg.subtitle_font, cfg.subtitle_color, 0.0,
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
            logo_size: 52.0,
            auto_color_from_logo: true,
            custom_bg_path: String::new(),
            title_font: FontConfig { face: "Segoe UI".to_string(), size: 34.0, style: 1 },
            subtitle_font: FontConfig { face: "Segoe UI".to_string(), size: 16.0, style: 0 },
            title_color: 0xFFFA_FAFA,
            subtitle_color: 0xFFC8_C8CE,
            text_border_enabled: false,
            text_border_width: 2.0,
            text_border_color: 0xFF00_0000,
            text_shadow_enabled: true,
            accent_color: 0xFFC8_3232, // refined broadcast crimson
            bg_color: 0xEB14_1416,     // pure neutral matte charcoal
            corner_radius: 4.0,
            box_border_enabled: false,
            box_border_width: 1.0,
            box_border_color: 0x44FF_FFFF,
            anim_style: AnimStyle::SlideLeft,
            anim_duration: 0.50,
            auto_hide_seconds: 0.0,
        }
    }

    #[test]
    fn test_dynamic_canvas_and_all_templates() {
        assert!(crate::gdiplus_ffi::startup());
        let logo = CachedImage::empty();
        let bg = CachedImage::empty();

        let short_layers = render_layers(&sample_cfg(TemplateKind::EditorialClean, "Ali"), &logo, &bg);
        let long_layers = render_layers(
            &sample_cfg(TemplateKind::EditorialClean, "Prof. Dr. Ir. Muhammad Al-Fatih Panjang Sekali"),
            &logo,
            &bg,
        );
        assert!(long_layers.width > short_layers.width);

        for (idx, tpl) in [
            TemplateKind::EditorialClean,
            TemplateKind::BroadcastCrisp,
            TemplateKind::StudioMatte,
            TemplateKind::SlimInline,
            TemplateKind::BroadcastSlant,
            TemplateKind::CustomBackground,
        ]
        .into_iter()
        .enumerate()
        {
            let layers = render_layers(&sample_cfg(tpl, "Raka Pratama"), &logo, &bg);
            assert!(layers.width >= MIN_CANVAS_WIDTH);
            assert!(layers.height >= MIN_CANVAS_HEIGHT);
            assert!(layers.bg_pixels.iter().any(|&b| b != 0));
            assert!(layers.fg_pixels.iter().any(|&b| b != 0));
            if let Ok(dir) = std::env::var("DUMP_GALLERY_DIR") {
                let meta = format!("{} {} {}", idx, layers.width, layers.height);
                let _ = std::fs::write(format!("{}/clean_{}.meta", dir, idx), meta);
                let _ = std::fs::write(format!("{}/clean_{}_bg.bgra", dir, idx), &layers.bg_pixels);
                let _ = std::fs::write(format!("{}/clean_{}_fg.bgra", dir, idx), &layers.fg_pixels);
            }
        }
    }

    #[test]
    fn test_gpu_layer_transforms() {
        let cfg = sample_cfg(TemplateKind::EditorialClean, "Test");
        let (bg0, fg0) = compute_layer_transforms(&cfg, 0.0, 0.0);
        assert_eq!(bg0.opacity, 0.0);
        assert_eq!(fg0.opacity, 0.0);

        let (bg1, fg1) = compute_layer_transforms(&cfg, 1.0, 1.0);
        assert_eq!(bg1.opacity, 1.0);
        assert_eq!(fg1.opacity, 1.0);
    }
}
