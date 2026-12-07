use std::ffi::c_void;

use crate::gdiplus_ffi::*;
use crate::obs_ffi::apply_alpha;

pub const CANVAS_WIDTH: u32 = 1200;
pub const CANVAS_HEIGHT: u32 = 280;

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

/// Extract the dominant vibrant brand color from a loaded image via 48x48 hue bucketing.
unsafe fn extract_dominant_color(img: *mut c_void, src_w: u32, src_h: u32) -> Option<u32> {
    const S: i32 = 48;
    let mut buf = vec![0u8; (S * S * 4) as usize];
    let gp = gdip();

    let mut bmp: *mut c_void = std::ptr::null_mut();
    if (gp.GdipCreateBitmapFromScan0)(
        S,
        S,
        S * 4,
        PIXEL_FORMAT_32BPP_ARGB,
        buf.as_mut_ptr(),
        &mut bmp,
    ) != 0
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
        g,
        img,
        0.0,
        0.0,
        S as f32,
        S as f32,
        0.0,
        0.0,
        src_w as f32,
        src_h as f32,
        UNIT_PIXEL,
        std::ptr::null(),
        std::ptr::null(),
        std::ptr::null_mut(),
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

        if val > 0.88 && sat < 0.16 {
            continue;
        }
        if val < 0.08 {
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

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[inline]
fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.4;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

unsafe fn measure_text(
    g: *mut c_void,
    text: &str,
    font_cfg: &FontConfig,
    fmt: *mut c_void,
) -> (f32, f32) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let gp = gdip();
    let family = create_font_family(&font_cfg.face);
    let mut font: *mut c_void = std::ptr::null_mut();
    (gp.GdipCreateFont)(family, font_cfg.size, font_cfg.style, UNIT_PIXEL, &mut font);
    let wide = to_wide(text);
    let layout = RectF {
        x: 0.0,
        y: 0.0,
        width: 2000.0,
        height: 400.0,
    };
    let mut bbox = RectF {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };
    let mut fitted = 0i32;
    let mut lines = 0i32;
    if !font.is_null() {
        (gp.GdipMeasureString)(
            g,
            wide.as_ptr(),
            -1,
            font,
            &layout,
            fmt,
            &mut bbox,
            &mut fitted,
            &mut lines,
        );
        (gp.GdipDeleteFont)(font);
    }
    if !family.is_null() {
        (gp.GdipDeleteFontFamily)(family);
    }
    (bbox.width.ceil(), bbox.height.ceil())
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
    alpha_mul: f32,
    fmt: *mut c_void,
) {
    if text.is_empty() || alpha_mul <= 0.01 {
        return;
    }

    let gp = gdip();
    let family = create_font_family(&font_cfg.face);
    let wide = to_wide(text);
    let fill_col = apply_alpha(color, alpha_mul);
    let use_path = border_enabled && border_width > 0.1;

    if use_path {
        let mut path: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreatePath)(FILL_MODE_WINDING, &mut path);
        let rect = RectF {
            x,
            y,
            width: 2000.0,
            height: 400.0,
        };
        (gp.GdipAddPathString)(
            path,
            wide.as_ptr(),
            -1,
            family,
            font_cfg.style,
            font_cfg.size,
            &rect,
            fmt,
        );

        if shadow_enabled {
            let mut spath: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreatePath)(FILL_MODE_WINDING, &mut spath);
            let srect = RectF {
                x: x + 2.0,
                y: y + 3.0,
                width: 2000.0,
                height: 400.0,
            };
            (gp.GdipAddPathString)(
                spath,
                wide.as_ptr(),
                -1,
                family,
                font_cfg.style,
                font_cfg.size,
                &srect,
                fmt,
            );
            let mut sbrush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(apply_alpha(0x8800_0000, alpha_mul), &mut sbrush);
            (gp.GdipFillPath)(g, sbrush, spath);
            (gp.GdipDeleteBrush)(sbrush);
            (gp.GdipDeletePath)(spath);
        }

        let mut pen: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreatePen1)(
            apply_alpha(border_color, alpha_mul),
            border_width * 2.0,
            UNIT_PIXEL,
            &mut pen,
        );
        (gp.GdipSetPenLineJoin)(pen, LINE_JOIN_ROUND);
        (gp.GdipDrawPath)(g, pen, path);
        (gp.GdipDeletePen)(pen);

        let mut brush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(fill_col, &mut brush);
        (gp.GdipFillPath)(g, brush, path);
        (gp.GdipDeleteBrush)(brush);
        (gp.GdipDeletePath)(path);
    } else {
        let mut font: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateFont)(family, font_cfg.size, font_cfg.style, UNIT_PIXEL, &mut font);

        if shadow_enabled {
            let srect = RectF {
                x: x + 2.0,
                y: y + 3.0,
                width: 2000.0,
                height: 400.0,
            };
            let mut sbrush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(apply_alpha(0x6600_0000, alpha_mul), &mut sbrush);
            (gp.GdipDrawString)(g, wide.as_ptr(), -1, font, &srect, fmt, sbrush);
            (gp.GdipDeleteBrush)(sbrush);
        }

        let rect = RectF {
            x,
            y,
            width: 2000.0,
            height: 400.0,
        };
        let mut brush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(fill_col, &mut brush);
        (gp.GdipDrawString)(g, wide.as_ptr(), -1, font, &rect, fmt, brush);
        (gp.GdipDeleteBrush)(brush);
        (gp.GdipDeleteFont)(font);
    }

    if !family.is_null() {
        (gp.GdipDeleteFontFamily)(family);
    }
}

unsafe fn draw_image_alpha(
    g: *mut c_void,
    img: &CachedImage,
    dx: f32,
    dy: f32,
    dw: f32,
    dh: f32,
    alpha: f32,
) {
    if img.handle.is_null() || alpha <= 0.01 {
        return;
    }
    let gp = gdip();
    let mut attr: *mut c_void = std::ptr::null_mut();
    (gp.GdipCreateImageAttributes)(&mut attr);
    let cm = ColorMatrix::with_alpha(alpha);
    (gp.GdipSetImageAttributesColorMatrix)(
        attr,
        COLOR_ADJUST_TYPE_DEFAULT,
        1,
        &cm,
        std::ptr::null(),
        COLOR_MATRIX_FLAGS_DEFAULT,
    );
    (gp.GdipDrawImageRectRect)(
        g,
        img.handle,
        dx,
        dy,
        dw,
        dh,
        0.0,
        0.0,
        img.width as f32,
        img.height as f32,
        UNIT_PIXEL,
        attr,
        std::ptr::null(),
        std::ptr::null_mut(),
    );
    (gp.GdipDisposeImageAttributes)(attr);
}

/// Original Template 1: "Modern Split Card (Auto-Color)"
/// Two-panel broadcast card: a vibrant brand-colored square tile on the left
/// (holding the centered logo inside a soft frosted frame, or a clean geometric mark)
/// seamlessly paired with a sleek dark content card on the right that wipes open
/// with an accent progress rule and staggered typography.
unsafe fn render_modern_split(
    g: *mut c_void,
    fmt: *mut c_void,
    cfg: &LowerThirdConfig,
    logo: &CachedImage,
    brand_color: u32,
    box_progress: f32,
    text_progress: f32,
) {
    let gp = gdip();
    let has_logo = !logo.handle.is_null();
    let has_sub = !cfg.subtitle.trim().is_empty();

    let (title_w, title_h) = measure_text(g, &cfg.title, &cfg.title_font, fmt);
    let (sub_w, sub_h) = measure_text(g, &cfg.subtitle, &cfg.subtitle_font, fmt);

    let text_gap = if has_sub { 10.0 } else { 0.0 };
    let text_block_h = title_h + if has_sub { sub_h + text_gap } else { 0.0 };
    let card_h = (text_block_h + 38.0).max(if has_logo { cfg.logo_size + 34.0 } else { 96.0 }).min(200.0);

    // Left brand square tile width (square aspect if logo present, sleek accent block if no logo)
    let tile_w = if has_logo { card_h } else { 18.0 };
    let text_w = title_w.max(sub_w).max(200.0);
    let right_w = (text_w + 68.0).min(CANVAS_WIDTH as f32 - 80.0 - tile_w);
    let total_w = tile_w + right_w;

    let base_x = match cfg.align {
        AlignMode::Left => 40.0,
        AlignMode::Center => (CANVAS_WIDTH as f32 - total_w) * 0.5,
        AlignMode::Right => CANVAS_WIDTH as f32 - total_w - 40.0,
    };
    let base_y = (CANVAS_HEIGHT as f32 - card_h) * 0.5;
    let r = cfg.corner_radius.clamp(6.0, 22.0);

    let instant = cfg.anim_style == AnimStyle::None;
    let tile_t = if instant { 1.0 } else { ease_out_back((box_progress / 0.50).clamp(0.0, 1.0)) };
    let tile_alpha = if instant { 1.0 } else { (box_progress / 0.35).clamp(0.0, 1.0) };
    let panel_t = if instant { 1.0 } else { ease_out_cubic(((box_progress - 0.16) / 0.84).clamp(0.0, 1.0)) };
    let panel_alpha = if instant { 1.0 } else { ((box_progress - 0.12) / 0.45).clamp(0.0, 1.0) };
    let txt_t = if instant { 1.0 } else { ease_out_cubic(text_progress) };
    let txt_alpha = if instant { 1.0 } else { text_progress.clamp(0.0, 1.0) };

    let brand_hi = lighten_rgb(brand_color, 0.16);
    let brand_lo = scale_rgb(brand_color, 0.72);

    // 1. Right Content Panel (wipes cleanly out from right edge of the brand tile)
    let panel_x = base_x + tile_w;
    if panel_alpha > 0.01 {
        let slide_x = -(1.0 - panel_t) * (right_w * 0.65);
        (gp.GdipSetClipRect)(
            g,
            panel_x - 1.0,
            base_y - 12.0,
            right_w + 26.0,
            card_h + 28.0,
            COMBINE_MODE_REPLACE,
        );

        let cur_px = panel_x + slide_x;

        // Soft drop shadow
        let spath = create_custom_rounded_rect_path(cur_px + 3.0, base_y + 7.0, right_w, card_h, 0.0, r, r, 0.0);
        let mut sbrush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(apply_alpha(0x5500_0000, panel_alpha), &mut sbrush);
        (gp.GdipFillPath)(g, sbrush, spath);
        (gp.GdipDeleteBrush)(sbrush);
        (gp.GdipDeletePath)(spath);

        // Dark sleek panel background
        let ppath = create_custom_rounded_rect_path(cur_px, base_y, right_w, card_h, 0.0, r, r, 0.0);
        let mut bg_brush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(apply_alpha(cfg.bg_color, panel_alpha), &mut bg_brush);
        (gp.GdipFillPath)(g, bg_brush, ppath);
        (gp.GdipDeleteBrush)(bg_brush);

        // Subtle crisp border along outer edge
        let bcol = if cfg.box_border_enabled { cfg.box_border_color } else { 0x33FF_FFFF };
        let bw = if cfg.box_border_enabled { cfg.box_border_width } else { 1.2 };
        let mut pen: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreatePen1)(apply_alpha(bcol, panel_alpha), bw, UNIT_PIXEL, &mut pen);
        (gp.GdipDrawPath)(g, pen, ppath);
        (gp.GdipDeletePen)(pen);
        (gp.GdipDeletePath)(ppath);

        // Typography inside right panel
        let text_x = cur_px + 28.0 + (1.0 - txt_t) * -14.0;
        let title_y = base_y + (card_h - text_block_h) * 0.5;
        draw_styled_text(
            g,
            &cfg.title,
            text_x,
            title_y,
            &cfg.title_font,
            cfg.title_color,
            cfg.text_border_enabled,
            cfg.text_border_width,
            cfg.text_border_color,
            cfg.text_shadow_enabled,
            txt_alpha,
            fmt,
        );

        if has_sub {
            // Slim animated brand-colored divider rule between Title and Subtitle
            let rule_y = title_y + title_h + 4.0;
            let rule_w = (text_w.min(right_w - 56.0) * 0.45 * txt_t).max(24.0 * txt_t);
            let mut rbrush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(apply_alpha(brand_color, txt_alpha), &mut rbrush);
            let rpath = create_rounded_rect_path(text_x, rule_y, rule_w, 3.0, 1.5);
            (gp.GdipFillPath)(g, rbrush, rpath);
            (gp.GdipDeleteBrush)(rbrush);
            (gp.GdipDeletePath)(rpath);

            draw_styled_text(
                g,
                &cfg.subtitle,
                text_x,
                rule_y + 7.0,
                &cfg.subtitle_font,
                cfg.subtitle_color,
                cfg.text_border_enabled,
                cfg.text_border_width,
                cfg.text_border_color,
                cfg.text_shadow_enabled,
                txt_alpha,
                fmt,
            );
        }

        (gp.GdipResetClip)(g);
    }

    // 2. Left Brand Tile (pops cleanly in place on the left)
    if tile_alpha > 0.01 {
        let scale = 0.80 + 0.20 * tile_t;
        let tcx = base_x + tile_w * 0.5;
        let tcy = base_y + card_h * 0.5;
        (gp.GdipTranslateWorldTransform)(g, tcx, tcy, MATRIX_ORDER_PREPEND);
        (gp.GdipScaleWorldTransform)(g, scale, scale, MATRIX_ORDER_PREPEND);
        (gp.GdipTranslateWorldTransform)(g, -tcx, -tcy, MATRIX_ORDER_PREPEND);

        // Tile shadow
        let tspath = create_custom_rounded_rect_path(base_x + 2.0, base_y + 7.0, tile_w, card_h, r, 0.0, 0.0, r);
        let mut tsbrush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(apply_alpha(0x5500_0000, tile_alpha), &mut tsbrush);
        (gp.GdipFillPath)(g, tsbrush, tspath);
        (gp.GdipDeleteBrush)(tsbrush);
        (gp.GdipDeletePath)(tspath);

        // Vibrant vertical gradient tile matched to logo brand color
        let tpath = create_custom_rounded_rect_path(base_x, base_y, tile_w, card_h, r, 0.0, 0.0, r);
        let grad_rect = RectF {
            x: base_x,
            y: base_y,
            width: tile_w,
            height: card_h + 1.0,
        };
        let mut gbrush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateLineBrushFromRect)(
            &grad_rect,
            apply_alpha(brand_hi, tile_alpha),
            apply_alpha(brand_lo, tile_alpha),
            LINEAR_GRADIENT_VERTICAL,
            WRAP_MODE_TILE_FLIP_XY,
            &mut gbrush,
        );
        if !gbrush.is_null() {
            (gp.GdipFillPath)(g, gbrush, tpath);
            (gp.GdipDeleteBrush)(gbrush);
        }
        (gp.GdipDeletePath)(tpath);

        // Centered Logo inside a clean subtle translucent backing square (so dark or colored logos stay crisp!)
        if has_logo {
            let pad = 12.0;
            let badge_s = (tile_w - pad * 2.0).max(32.0);
            let bx = base_x + (tile_w - badge_s) * 0.5;
            let by = base_y + (card_h - badge_s) * 0.5;
            let bpath = create_rounded_rect_path(bx, by, badge_s, badge_s, (r * 0.7).max(6.0));
            let mut bbrush: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreateSolidFill)(apply_alpha(0xEBFF_FFFF, tile_alpha), &mut bbrush);
            (gp.GdipFillPath)(g, bbrush, bpath);
            (gp.GdipDeleteBrush)(bbrush);
            (gp.GdipDeletePath)(bpath);

            let max_logo = badge_s - 12.0;
            let aspect = logo.width as f32 / (logo.height as f32).max(1.0);
            let (lw, lh) = if aspect >= 1.0 {
                (max_logo, max_logo / aspect)
            } else {
                (max_logo * aspect, max_logo)
            };
            let lx = base_x + (tile_w - lw) * 0.5;
            let ly = base_y + (card_h - lh) * 0.5;
            draw_image_alpha(g, logo, lx, ly, lw, lh, tile_alpha);
        }

        (gp.GdipResetWorldTransform)(g);
    }
}

/// Original Template 2: "Floating Tag & Card (Conference / Podcast)"
/// A compact brand-colored role badge floating cleanly ABOVE a sleek primary nameplate
/// with integrated optional logo and bottom accent highlight.
unsafe fn render_floating_tag(
    g: *mut c_void,
    fmt: *mut c_void,
    cfg: &LowerThirdConfig,
    logo: &CachedImage,
    brand_color: u32,
    box_progress: f32,
    text_progress: f32,
) {
    let gp = gdip();
    let has_logo = !logo.handle.is_null();
    let has_sub = !cfg.subtitle.trim().is_empty();

    let (title_w, title_h) = measure_text(g, &cfg.title, &cfg.title_font, fmt);
    let (sub_w, sub_h) = measure_text(g, &cfg.subtitle, &cfg.subtitle_font, fmt);

    let logo_slot = if has_logo { cfg.logo_size + 18.0 } else { 0.0 };
    let main_h = (title_h + 30.0).max(if has_logo { cfg.logo_size + 22.0 } else { 66.0 });
    let main_w = (title_w + logo_slot + 64.0).max(260.0).min(CANVAS_WIDTH as f32 - 80.0);

    let tag_h = if has_sub { (sub_h + 14.0).max(32.0) } else { 0.0 };
    let tag_w = if has_sub {
        (sub_w + 34.0).min(main_w - 16.0).max(110.0)
    } else {
        0.0
    };
    let gap = if has_sub { 8.0 } else { 0.0 };
    let total_h = tag_h + gap + main_h;

    let base_x = match cfg.align {
        AlignMode::Left => 40.0,
        AlignMode::Center => (CANVAS_WIDTH as f32 - main_w) * 0.5,
        AlignMode::Right => CANVAS_WIDTH as f32 - main_w - 40.0,
    };
    let top_y = (CANVAS_HEIGHT as f32 - total_h) * 0.5;
    let main_y = top_y + tag_h + gap;
    let r = cfg.corner_radius.clamp(6.0, 20.0);

    let instant = cfg.anim_style == AnimStyle::None;
    let main_t = if instant { 1.0 } else { ease_out_cubic(box_progress) };
    let main_alpha = if instant { 1.0 } else { box_progress.clamp(0.0, 1.0) };
    let tag_t = if instant { 1.0 } else { ease_out_back(((text_progress - 0.15) / 0.85).clamp(0.0, 1.0)) };
    let tag_alpha = if instant { 1.0 } else { ((text_progress - 0.10) / 0.50).clamp(0.0, 1.0) };

    // 1. Floating Brand Tag ABOVE the Nameplate
    if has_sub && tag_alpha > 0.01 {
        let tag_x = match cfg.align {
            AlignMode::Right => base_x + main_w - tag_w,
            AlignMode::Center => base_x + (main_w - tag_w) * 0.5,
            AlignMode::Left => base_x,
        };
        let lift_y = (1.0 - tag_t) * 18.0;
        let ty = top_y + lift_y;
        let tr = (tag_h * 0.42).min(12.0);

        let spath = create_rounded_rect_path(tag_x + 2.0, ty + 4.0, tag_w, tag_h, tr);
        let mut sbrush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(apply_alpha(0x4500_0000, tag_alpha), &mut sbrush);
        (gp.GdipFillPath)(g, sbrush, spath);
        (gp.GdipDeleteBrush)(sbrush);
        (gp.GdipDeletePath)(spath);

        let tpath = create_rounded_rect_path(tag_x, ty, tag_w, tag_h, tr);
        let grad_r = RectF { x: tag_x, y: ty, width: tag_w, height: tag_h + 1.0 };
        let mut gbrush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateLineBrushFromRect)(
            &grad_r,
            apply_alpha(lighten_rgb(brand_color, 0.10), tag_alpha),
            apply_alpha(scale_rgb(brand_color, 0.82), tag_alpha),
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
            if color_luminance(brand_color) > 0.68 { 0xFF14_1414 } else { 0xFFFF_FFFF }
        } else {
            cfg.subtitle_color
        };
        draw_styled_text(
            g,
            &cfg.subtitle,
            tag_x + 17.0,
            ty + (tag_h - sub_h) * 0.5 - 1.0,
            &cfg.subtitle_font,
            sub_col,
            cfg.text_border_enabled,
            cfg.text_border_width,
            cfg.text_border_color,
            false,
            tag_alpha,
            fmt,
        );
    }

    // 2. Main Bold Nameplate Card
    if main_alpha > 0.01 {
        let dir = if cfg.align == AlignMode::Right { 1.0 } else { -1.0 };
        let mx = base_x + dir * (1.0 - main_t) * 56.0;

        let spath = create_rounded_rect_path(mx + 3.0, main_y + 6.0, main_w, main_h, r);
        let mut sbrush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(apply_alpha(0x5500_0000, main_alpha), &mut sbrush);
        (gp.GdipFillPath)(g, sbrush, spath);
        (gp.GdipDeleteBrush)(sbrush);
        (gp.GdipDeletePath)(spath);

        let mpath = create_rounded_rect_path(mx, main_y, main_w, main_h, r);
        let mut bg_brush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(apply_alpha(cfg.bg_color, main_alpha), &mut bg_brush);
        (gp.GdipFillPath)(g, bg_brush, mpath);
        (gp.GdipDeleteBrush)(bg_brush);

        // Sleek bottom accent underline bar inside the nameplate
        let bar_h = 4.0;
        let bpath = create_custom_rounded_rect_path(
            mx + 14.0,
            main_y + main_h - bar_h,
            (main_w - 28.0) * main_t,
            bar_h,
            2.0,
            2.0,
            0.0,
            0.0,
        );
        let mut abrush: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateSolidFill)(apply_alpha(brand_color, main_alpha), &mut abrush);
        (gp.GdipFillPath)(g, abrush, bpath);
        (gp.GdipDeleteBrush)(abrush);
        (gp.GdipDeletePath)(bpath);

        if cfg.box_border_enabled && cfg.box_border_width > 0.1 {
            let mut pen: *mut c_void = std::ptr::null_mut();
            (gp.GdipCreatePen1)(
                apply_alpha(cfg.box_border_color, main_alpha),
                cfg.box_border_width,
                UNIT_PIXEL,
                &mut pen,
            );
            (gp.GdipDrawPath)(g, pen, mpath);
            (gp.GdipDeletePen)(pen);
        }
        (gp.GdipDeletePath)(mpath);

        let inner_x = mx + 26.0;
        if has_logo {
            let max_s = cfg.logo_size;
            let aspect = logo.width as f32 / (logo.height as f32).max(1.0);
            let (lw, lh) = if aspect >= 1.0 {
                (max_s, max_s / aspect)
            } else {
                (max_s * aspect, max_s)
            };
            draw_image_alpha(
                g,
                logo,
                inner_x + (max_s - lw) * 0.5,
                main_y + (main_h - lh) * 0.5 - 1.0,
                lw,
                lh,
                main_alpha,
            );
        }

        draw_styled_text(
            g,
            &cfg.title,
            inner_x + logo_slot,
            main_y + (main_h - title_h) * 0.5 - 2.0,
            &cfg.title_font,
            cfg.title_color,
            cfg.text_border_enabled,
            cfg.text_border_width,
            cfg.text_border_color,
            cfg.text_shadow_enabled,
            text_progress.clamp(0.0, 1.0),
            fmt,
        );
    }
}

pub fn render_lower_third(
    pixels: &mut [u8],
    cfg: &LowerThirdConfig,
    logo: &CachedImage,
    custom_bg: &CachedImage,
    box_progress: f32,
    text_progress: f32,
) {
    let w = CANVAS_WIDTH as i32;
    let h = CANVAS_HEIGHT as i32;
    let stride = w * 4;

    if box_progress <= 0.001 {
        pixels.fill(0);
        return;
    }

    let effective_accent = if cfg.auto_color_from_logo {
        logo.dominant_color.unwrap_or(cfg.accent_color)
    } else {
        cfg.accent_color
    };

    unsafe {
        let gp = gdip();
        let mut bitmap: *mut c_void = std::ptr::null_mut();
        if (gp.GdipCreateBitmapFromScan0)(
            w,
            h,
            stride,
            PIXEL_FORMAT_32BPP_ARGB,
            pixels.as_mut_ptr(),
            &mut bitmap,
        ) != 0
            || bitmap.is_null()
        {
            return;
        }

        let mut g: *mut c_void = std::ptr::null_mut();
        if (gp.GdipGetImageGraphicsContext)(bitmap, &mut g) != 0 || g.is_null() {
            (gp.GdipDisposeImage)(bitmap);
            return;
        }

        (gp.GdipGraphicsClear)(g, 0x0000_0000);
        (gp.GdipSetSmoothingMode)(g, SMOOTHING_MODE_ANTI_ALIAS);
        (gp.GdipSetTextRenderingHint)(g, TEXT_RENDERING_HINT_ANTI_ALIAS);
        (gp.GdipSetCompositingQuality)(g, COMPOSITING_QUALITY_HIGH_QUALITY);
        (gp.GdipSetInterpolationMode)(g, INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC);

        let mut fmt: *mut c_void = std::ptr::null_mut();
        (gp.GdipCreateStringFormat)(0, 0, &mut fmt);
        (gp.GdipSetStringFormatFlags)(fmt, STRING_FORMAT_FLAGS_NO_WRAP);

        if cfg.template == TemplateKind::ModernSplit {
            render_modern_split(g, fmt, cfg, logo, effective_accent, box_progress, text_progress);
            (gp.GdipDeleteStringFormat)(fmt);
            (gp.GdipDeleteGraphics)(g);
            (gp.GdipDisposeImage)(bitmap);
            return;
        }
        if cfg.template == TemplateKind::FloatingTag {
            render_floating_tag(g, fmt, cfg, logo, effective_accent, box_progress, text_progress);
            (gp.GdipDeleteStringFormat)(fmt);
            (gp.GdipDeleteGraphics)(g);
            (gp.GdipDisposeImage)(bitmap);
            return;
        }

        let (title_w, title_h) = measure_text(g, &cfg.title, &cfg.title_font, fmt);
        let (sub_w, sub_h) = measure_text(g, &cfg.subtitle, &cfg.subtitle_font, fmt);

        let has_logo = !logo.handle.is_null();
        let has_sub = !cfg.subtitle.trim().is_empty();
        let text_w = title_w.max(sub_w).max(120.0);
        let text_gap = if has_sub { 4.0 } else { 0.0 };
        let text_block_h = title_h + if has_sub { sub_h + text_gap } else { 0.0 };

        let pad_x = 26.0;
        let pad_y = 18.0;
        let accent_bar_w = if cfg.template == TemplateKind::MinimalBar {
            8.0
        } else {
            0.0
        };
        let dot_space = if cfg.template == TemplateKind::GlassPill && !has_logo {
            24.0
        } else {
            0.0
        };
        let logo_slot = if has_logo { cfg.logo_size + 18.0 } else { 0.0 };

        let content_h = text_block_h.max(if has_logo { cfg.logo_size } else { 0.0 });
        let box_w = (accent_bar_w + pad_x * 2.0 + logo_slot + dot_space + text_w + 14.0)
            .min(CANVAS_WIDTH as f32 - 80.0);
        let box_h = (content_h + pad_y * 2.0).min(CANVAS_HEIGHT as f32 - 40.0);

        let base_x = match cfg.align {
            AlignMode::Left => 40.0,
            AlignMode::Center => (CANVAS_WIDTH as f32 - box_w) * 0.5,
            AlignMode::Right => CANVAS_WIDTH as f32 - box_w - 40.0,
        };
        let base_y = (CANVAS_HEIGHT as f32 - box_h) * 0.5;

        let eased_box = match cfg.anim_style {
            AnimStyle::Pop => ease_out_back(box_progress),
            AnimStyle::None => 1.0,
            _ => ease_out_cubic(box_progress),
        };
        let eased_text = match cfg.anim_style {
            AnimStyle::None => 1.0,
            _ => ease_out_cubic(text_progress),
        };

        let box_alpha = if cfg.anim_style == AnimStyle::None {
            1.0
        } else {
            box_progress.clamp(0.0, 1.0)
        };
        let text_alpha = if cfg.anim_style == AnimStyle::None {
            1.0
        } else {
            text_progress.clamp(0.0, 1.0)
        };

        let (offset_x, offset_y, scale) = match cfg.anim_style {
            AnimStyle::SlideLeft => {
                let dir = if cfg.align == AlignMode::Right { 1.0 } else { -1.0 };
                (dir * (1.0 - eased_box) * 70.0, 0.0, 1.0)
            }
            AnimStyle::SlideUp => (0.0, (1.0 - eased_box) * 45.0, 1.0),
            AnimStyle::Pop => (0.0, (1.0 - eased_box) * 10.0, 0.85 + 0.15 * eased_box),
            AnimStyle::Fade | AnimStyle::None => (0.0, 0.0, 1.0),
        };

        let text_slide_x = match cfg.anim_style {
            AnimStyle::SlideLeft => (1.0 - eased_text) * -18.0,
            _ => 0.0,
        };
        let text_slide_y = match cfg.anim_style {
            AnimStyle::SlideUp => (1.0 - eased_text) * 12.0,
            _ => 0.0,
        };

        let cx = base_x + box_w * 0.5;
        let cy = base_y + box_h * 0.5;
        (gp.GdipTranslateWorldTransform)(g, cx + offset_x, cy + offset_y, MATRIX_ORDER_PREPEND);
        if (scale - 1.0).abs() > 0.001 {
            (gp.GdipScaleWorldTransform)(g, scale, scale, MATRIX_ORDER_PREPEND);
        }
        (gp.GdipTranslateWorldTransform)(g, -cx, -cy, MATRIX_ORDER_PREPEND);

        match cfg.template {
            TemplateKind::MinimalBar => {
                let spath = create_rounded_rect_path(
                    base_x + 4.0,
                    base_y + 6.0,
                    box_w,
                    box_h,
                    cfg.corner_radius,
                );
                let mut sbrush: *mut c_void = std::ptr::null_mut();
                (gp.GdipCreateSolidFill)(apply_alpha(0x5500_0000, box_alpha), &mut sbrush);
                (gp.GdipFillPath)(g, sbrush, spath);
                (gp.GdipDeleteBrush)(sbrush);
                (gp.GdipDeletePath)(spath);

                let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, cfg.corner_radius);
                let mut bg_brush: *mut c_void = std::ptr::null_mut();
                (gp.GdipCreateSolidFill)(apply_alpha(cfg.bg_color, box_alpha), &mut bg_brush);
                (gp.GdipFillPath)(g, bg_brush, path);
                (gp.GdipDeleteBrush)(bg_brush);

                let bar_path = create_rounded_rect_path(
                    base_x,
                    base_y,
                    accent_bar_w + 4.0,
                    box_h,
                    cfg.corner_radius.min(6.0),
                );
                let mut acc_brush: *mut c_void = std::ptr::null_mut();
                (gp.GdipCreateSolidFill)(apply_alpha(effective_accent, box_alpha), &mut acc_brush);
                (gp.GdipFillPath)(g, acc_brush, bar_path);
                (gp.GdipDeleteBrush)(acc_brush);
                (gp.GdipDeletePath)(bar_path);

                if cfg.box_border_enabled && cfg.box_border_width > 0.1 {
                    let mut pen: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreatePen1)(
                        apply_alpha(cfg.box_border_color, box_alpha),
                        cfg.box_border_width,
                        UNIT_PIXEL,
                        &mut pen,
                    );
                    (gp.GdipDrawPath)(g, pen, path);
                    (gp.GdipDeletePen)(pen);
                }
                (gp.GdipDeletePath)(path);
            }

            TemplateKind::BroadcastNews => {
                let top_h = (title_h + 22.0).max(if has_logo { cfg.logo_size * 0.65 } else { 44.0 });
                let bot_h = if has_sub { (sub_h + 16.0).max(32.0) } else { 0.0 };
                let total_h = top_h + bot_h;
                let by = (CANVAS_HEIGHT as f32 - total_h) * 0.5;

                let mut sbrush: *mut c_void = std::ptr::null_mut();
                (gp.GdipCreateSolidFill)(apply_alpha(0x5500_0000, box_alpha), &mut sbrush);
                (gp.GdipFillRectangle)(g, sbrush, base_x + 4.0, by + 6.0, box_w, total_h);
                (gp.GdipDeleteBrush)(sbrush);

                let mut top_brush: *mut c_void = std::ptr::null_mut();
                (gp.GdipCreateSolidFill)(apply_alpha(effective_accent, box_alpha), &mut top_brush);
                (gp.GdipFillRectangle)(g, top_brush, base_x, by, box_w, top_h);
                (gp.GdipDeleteBrush)(top_brush);

                if has_sub {
                    let mut bot_brush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(apply_alpha(cfg.bg_color, box_alpha), &mut bot_brush);
                    (gp.GdipFillRectangle)(g, bot_brush, base_x, by + top_h, box_w, bot_h);
                    (gp.GdipDeleteBrush)(bot_brush);
                }

                if cfg.box_border_enabled && cfg.box_border_width > 0.1 {
                    let bpath = create_rounded_rect_path(base_x, by, box_w, total_h, 0.0);
                    let mut pen: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreatePen1)(
                        apply_alpha(cfg.box_border_color, box_alpha),
                        cfg.box_border_width,
                        UNIT_PIXEL,
                        &mut pen,
                    );
                    (gp.GdipDrawPath)(g, pen, bpath);
                    (gp.GdipDeletePen)(pen);
                    (gp.GdipDeletePath)(bpath);
                }
            }

            TemplateKind::GlassPill => {
                let pill_r = box_h * 0.5;
                let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, pill_r);

                let mut bg_brush: *mut c_void = std::ptr::null_mut();
                (gp.GdipCreateSolidFill)(apply_alpha(cfg.bg_color, box_alpha), &mut bg_brush);
                (gp.GdipFillPath)(g, bg_brush, path);
                (gp.GdipDeleteBrush)(bg_brush);

                let border_col = if cfg.box_border_enabled {
                    cfg.box_border_color
                } else {
                    effective_accent
                };
                let border_w = if cfg.box_border_enabled {
                    cfg.box_border_width
                } else {
                    2.5
                };
                let mut pen: *mut c_void = std::ptr::null_mut();
                (gp.GdipCreatePen1)(apply_alpha(border_col, box_alpha), border_w, UNIT_PIXEL, &mut pen);
                (gp.GdipDrawPath)(g, pen, path);
                (gp.GdipDeletePen)(pen);
                (gp.GdipDeletePath)(path);

                if !has_logo {
                    let dot_r = 12.0;
                    let mut dot_brush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(apply_alpha(effective_accent, box_alpha), &mut dot_brush);
                    (gp.GdipFillEllipse)(
                        g,
                        dot_brush,
                        base_x + pad_x,
                        base_y + (box_h - dot_r) * 0.5,
                        dot_r,
                        dot_r,
                    );
                    (gp.GdipDeleteBrush)(dot_brush);
                }
            }

            TemplateKind::UnderlineClean => {
                let line_y = base_y + pad_y + title_h + 2.0;
                let line_w = (text_w + logo_slot) * eased_box;
                let mut acc_brush: *mut c_void = std::ptr::null_mut();
                (gp.GdipCreateSolidFill)(apply_alpha(effective_accent, box_alpha), &mut acc_brush);
                (gp.GdipFillRectangle)(g, acc_brush, base_x + pad_x, line_y, line_w, 4.0);
                (gp.GdipDeleteBrush)(acc_brush);
            }

            TemplateKind::CustomBackground => {
                if !custom_bg.handle.is_null() {
                    draw_image_alpha(g, custom_bg, base_x, base_y, box_w, box_h, box_alpha);
                } else {
                    let path = create_rounded_rect_path(base_x, base_y, box_w, box_h, cfg.corner_radius);
                    let mut bg_brush: *mut c_void = std::ptr::null_mut();
                    (gp.GdipCreateSolidFill)(apply_alpha(cfg.bg_color, box_alpha), &mut bg_brush);
                    (gp.GdipFillPath)(g, bg_brush, path);
                    (gp.GdipDeleteBrush)(bg_brush);
                    (gp.GdipDeletePath)(path);
                }
            }

            TemplateKind::ModernSplit | TemplateKind::FloatingTag => unreachable!(),
        }

        let inner_left = base_x + accent_bar_w + pad_x + dot_space;
        if has_logo {
            let max_s = cfg.logo_size;
            let aspect = logo.width as f32 / (logo.height as f32).max(1.0);
            let (lw, lh) = if aspect >= 1.0 {
                (max_s, max_s / aspect)
            } else {
                (max_s * aspect, max_s)
            };
            let lx = inner_left + (max_s - lw) * 0.5;
            let ly = base_y + (box_h - lh) * 0.5;
            draw_image_alpha(g, logo, lx, ly, lw, lh, text_alpha);
        }

        let text_x = inner_left + logo_slot + text_slide_x;
        let (title_y, sub_y) = if cfg.template == TemplateKind::BroadcastNews {
            let top_h = (title_h + 22.0).max(if has_logo { cfg.logo_size * 0.65 } else { 44.0 });
            let bot_h = if has_sub { (sub_h + 16.0).max(32.0) } else { 0.0 };
            let by = (CANVAS_HEIGHT as f32 - (top_h + bot_h)) * 0.5;
            (
                by + (top_h - title_h) * 0.5 + text_slide_y,
                by + top_h + (bot_h - sub_h) * 0.5 + text_slide_y,
            )
        } else if cfg.template == TemplateKind::UnderlineClean {
            let ty = base_y + pad_y + text_slide_y;
            (ty, ty + title_h + 10.0)
        } else {
            let ty = base_y + (box_h - text_block_h) * 0.5 + text_slide_y;
            (ty, ty + title_h + text_gap)
        };

        draw_styled_text(
            g,
            &cfg.title,
            text_x,
            title_y,
            &cfg.title_font,
            cfg.title_color,
            cfg.text_border_enabled,
            cfg.text_border_width,
            cfg.text_border_color,
            cfg.text_shadow_enabled,
            text_alpha,
            fmt,
        );

        if has_sub {
            draw_styled_text(
                g,
                &cfg.subtitle,
                text_x,
                sub_y,
                &cfg.subtitle_font,
                cfg.subtitle_color,
                cfg.text_border_enabled,
                cfg.text_border_width,
                cfg.text_border_color,
                cfg.text_shadow_enabled,
                text_alpha,
                fmt,
            );
        }

        (gp.GdipResetWorldTransform)(g);
        (gp.GdipDeleteStringFormat)(fmt);
        (gp.GdipDeleteGraphics)(g);
        (gp.GdipDisposeImage)(bitmap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cfg(template: TemplateKind) -> LowerThirdConfig {
        LowerThirdConfig {
            template,
            title: "Raka Pratama".to_string(),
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
    fn test_render_original_templates() {
        assert!(crate::gdiplus_ffi::startup());
        let logo = CachedImage::empty();
        let bg = CachedImage::empty();
        let mut pixels = vec![0u8; (CANVAS_WIDTH * CANVAS_HEIGHT * 4) as usize];

        for tpl in [TemplateKind::ModernSplit, TemplateKind::FloatingTag] {
            let cfg = sample_cfg(tpl);
            render_lower_third(&mut pixels, &cfg, &logo, &bg, 1.0, 1.0);
            assert!(pixels.iter().any(|&b| b != 0));
        }
    }
}
