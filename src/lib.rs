mod dock_server;
mod gdiplus_ffi;
mod obs_ffi;
mod renderer;

use std::ffi::{c_char, c_float, c_void, CStr, CString};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use obs_ffi::*;
use renderer::*;

static mut MODULE_PTR: *mut obs_module_t = std::ptr::null_mut();

const ALPHA_EFFECT_SRC: &[u8] = b"
uniform float4x4 ViewProj;
uniform texture2d image;
uniform float opacity;

sampler_state def_sampler {
    Filter   = Linear;
    AddressU = Clamp;
    AddressV = Clamp;
};

struct VertInOut {
    float4 pos : POSITION;
    float2 uv  : TEXCOORD0;
};

VertInOut VSDefault(VertInOut vert_in) {
    VertInOut vert_out;
    vert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);
    vert_out.uv  = vert_in.uv;
    return vert_out;
}

float4 PSDrawAlpha(VertInOut vert_in) : TARGET {
    float4 rgba = image.Sample(def_sampler, vert_in.uv);
    rgba.a *= opacity;
    return rgba;
}

technique Draw {
    pass {
        vertex_shader = VSDefault(vert_in);
        pixel_shader  = PSDrawAlpha(vert_in);
    }
}
\0";

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnimState {
    Hidden,
    Entering,
    Visible,
    Exiting,
}

struct LowerThirdInner {
    cfg: LowerThirdConfig,
    playlist: Vec<(String, String)>,
    active_slot: i64, // 1..=N
    logo: CachedImage,
    custom_bg: CachedImage,

    // Cached 2-layer CPU bitmaps (re-rendered ONLY when content/style changes!)
    canvas_w: u32,
    canvas_h: u32,
    bg_pixels: Vec<u8>,
    fg_pixels: Vec<u8>,

    state: AnimState,
    anim_time: f32,
    hold_time: f32,
    box_progress: f32,
    text_progress: f32,

    content_dirty: bool,
    texture_needs_upload: bool,
}

struct RegisteredSource {
    id: usize,
    obs_source: usize,
    inner: Arc<Mutex<LowerThirdInner>>,
}

static SOURCE_REGISTRY: OnceLock<Mutex<Vec<RegisteredSource>>> = OnceLock::new();
static STATE_SIGNAL: OnceLock<(Mutex<u64>, Condvar)> = OnceLock::new();

fn registry() -> &'static Mutex<Vec<RegisteredSource>> {
    SOURCE_REGISTRY.get_or_init(|| Mutex::new(Vec::new()))
}

fn state_signal() -> &'static (Mutex<u64>, Condvar) {
    STATE_SIGNAL.get_or_init(|| (Mutex::new(1), Condvar::new()))
}

pub fn notify_state_changed() {
    let (lock, cvar) = state_signal();
    if let Ok(mut ver) = lock.lock() {
        *ver = ver.wrapping_add(1);
        cvar.notify_all();
    }
}

pub fn current_state_version() -> u64 {
    let (lock, _) = state_signal();
    lock.lock().map(|v| *v).unwrap_or(0)
}

pub fn wait_for_state_change(last_ver: u64, timeout: Duration) -> u64 {
    let (lock, cvar) = state_signal();
    let Ok(guard) = lock.lock() else {
        return last_ver;
    };
    if *guard != last_ver {
        return *guard;
    }
    match cvar.wait_timeout(guard, timeout) {
        Ok((g, _)) => *g,
        Err(_) => last_ver,
    }
}

struct ThemeCache {
    theme: &'static str,
    last_checked: Option<Instant>,
    last_mtime: Option<SystemTime>,
}

static THEME_CACHE: OnceLock<Mutex<ThemeCache>> = OnceLock::new();

/// Cached OBS theme detector: checks file metadata at most once every 2 seconds
/// and ONLY reads/parses `user.ini` when its `modified()` timestamp changes.
pub fn detect_obs_theme() -> &'static str {
    let cache_mutex = THEME_CACHE.get_or_init(|| {
        Mutex::new(ThemeCache {
            theme: "dark",
            last_checked: None,
            last_mtime: None,
        })
    });

    let Ok(mut cache) = cache_mutex.lock() else {
        return "dark";
    };

    let now = Instant::now();
    if let Some(prev) = cache.last_checked {
        if now.duration_since(prev) < Duration::from_secs(2) {
            return cache.theme;
        }
    }
    cache.last_checked = Some(now);

    let Ok(appdata) = std::env::var("APPDATA") else {
        return cache.theme;
    };
    let path = std::path::Path::new(&appdata).join("obs-studio").join("user.ini");
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if mtime.is_some() && mtime == cache.last_mtime {
        return cache.theme;
    }
    cache.last_mtime = mtime;

    if let Ok(content) = std::fs::read_to_string(&path) {
        let mut in_appearance = false;
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                in_appearance = trimmed.eq_ignore_ascii_case("[Appearance]");
                continue;
            }
            if in_appearance {
                if let Some((k, v)) = trimmed.split_once('=') {
                    if k.trim().eq_ignore_ascii_case("Theme") {
                        let val = v.trim().to_ascii_lowercase();
                        cache.theme = if val.contains("light") || val.contains("system") {
                            "light"
                        } else {
                            "dark"
                        };
                        return cache.theme;
                    }
                }
            }
        }
    }
    cache.theme
}

struct LowerThirdSource {
    id: usize,
    source: *mut obs_source_t,
    inner: Arc<Mutex<LowerThirdInner>>,

    // GPU resources (owned exclusively by OBS graphics thread)
    bg_texture: *mut gs_texture_t,
    fg_texture: *mut gs_texture_t,
    tex_w: u32,
    tex_h: u32,
    alpha_effect: *mut gs_effect_t,
    param_image: *mut gs_eparam_t,
    param_opacity: *mut gs_eparam_t,
    tech_draw: *mut gs_technique_t,

    hk_next: obs_hotkey_id,
    hk_prev: obs_hotkey_id,
    hk_show: obs_hotkey_id,
    hk_hide: obs_hotkey_id,
}

fn parse_playlist(raw: &str) -> Vec<(String, String)> {
    raw.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|line| {
            if let Some((n, r)) = line.split_once('|') {
                (n.trim().to_string(), r.trim().to_string())
            } else {
                (line.to_string(), String::new())
            }
        })
        .collect()
}

fn serialize_playlist(items: &[(String, String)]) -> String {
    items
        .iter()
        .map(|(n, r)| {
            let clean_n = n.replace('|', "-").replace('\n', " ");
            let clean_r = r.replace('|', "-").replace('\n', " ");
            if clean_r.trim().is_empty() {
                clean_n
            } else {
                format!("{} | {}", clean_n.trim(), clean_r.trim())
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

unsafe fn set_str(settings: *mut obs_data_t, key: &[u8], val: &str) {
    if let Ok(cstr) = CString::new(val) {
        (obs().obs_data_set_string)(settings, key.as_ptr() as *const c_char, cstr.as_ptr());
    }
}

fn trigger_in_inner(inner_arc: &Arc<Mutex<LowerThirdInner>>) {
    if let Ok(mut inner) = inner_arc.lock() {
        inner.state = AnimState::Entering;
        inner.anim_time = 0.0;
        inner.hold_time = 0.0;
        inner.box_progress = 0.0;
        inner.text_progress = 0.0;
    }
    notify_state_changed();
}

fn trigger_out_inner(inner_arc: &Arc<Mutex<LowerThirdInner>>) {
    let mut changed = false;
    if let Ok(mut inner) = inner_arc.lock() {
        if inner.state == AnimState::Visible || inner.state == AnimState::Entering {
            inner.state = AnimState::Exiting;
            inner.anim_time = 0.0;
            changed = true;
        }
    }
    if changed {
        notify_state_changed();
    }
}

unsafe fn step_slot_on_source(source: *mut obs_source_t, delta: i64, update_props: bool) -> bool {
    if source.is_null() {
        return false;
    }
    let api = obs();
    let settings = (api.obs_source_get_settings)(source);
    if settings.is_null() {
        return false;
    }

    let raw = get_string(settings, b"speaker_playlist\0");
    let items = parse_playlist(&raw);
    let count = items.len() as i64;
    if count <= 0 {
        (api.obs_data_release)(settings);
        return false;
    }

    let cur = (api.obs_data_get_int)(settings, b"active_slot\0".as_ptr() as *const c_char);
    let cur_clamped = if cur < 1 || cur > count { 1 } else { cur };
    let next_slot = ((cur_clamped - 1 + delta).rem_euclid(count)) + 1;
    let (next_name, next_role) = &items[(next_slot - 1) as usize];

    (api.obs_data_set_int)(settings, b"active_slot\0".as_ptr() as *const c_char, next_slot);
    set_str(settings, b"form_name\0", next_name);
    set_str(settings, b"form_role\0", next_role);

    (api.obs_source_update)(source, settings);
    (api.obs_data_release)(settings);

    if update_props {
        (api.obs_source_update_properties)(source);
    }
    notify_state_changed();
    true
}

unsafe fn select_slot_on_source(source: *mut obs_source_t, target_slot: i64, update_props: bool) -> bool {
    if source.is_null() {
        return false;
    }
    let api = obs();
    let settings = (api.obs_source_get_settings)(source);
    if settings.is_null() {
        return false;
    }

    let raw = get_string(settings, b"speaker_playlist\0");
    let items = parse_playlist(&raw);
    let count = items.len() as i64;
    if count <= 0 {
        (api.obs_data_release)(settings);
        return false;
    }

    let clamped = target_slot.clamp(1, count);
    let (next_name, next_role) = &items[(clamped - 1) as usize];
    (api.obs_data_set_int)(settings, b"active_slot\0".as_ptr() as *const c_char, clamped);
    set_str(settings, b"form_name\0", next_name);
    set_str(settings, b"form_role\0", next_role);

    (api.obs_source_update)(source, settings);
    (api.obs_data_release)(settings);

    if update_props {
        (api.obs_source_update_properties)(source);
    }
    notify_state_changed();
    true
}

unsafe fn add_speaker_on_source(source: *mut obs_source_t, name: &str, role: &str, update_props: bool) -> bool {
    if source.is_null() {
        return false;
    }
    let api = obs();
    let settings = (api.obs_source_get_settings)(source);
    if settings.is_null() {
        return false;
    }

    let raw = get_string(settings, b"speaker_playlist\0");
    let mut items = parse_playlist(&raw);
    items.push((name.to_string(), role.to_string()));
    let serialized = serialize_playlist(&items);
    let new_slot = items.len() as i64;

    set_str(settings, b"speaker_playlist\0", &serialized);
    (api.obs_data_set_int)(settings, b"active_slot\0".as_ptr() as *const c_char, new_slot);
    set_str(settings, b"form_name\0", name);
    set_str(settings, b"form_role\0", role);

    (api.obs_source_update)(source, settings);
    (api.obs_data_release)(settings);

    if update_props {
        (api.obs_source_update_properties)(source);
    }
    notify_state_changed();
    true
}

// ============================================================================
// Dock Server Thread-Safe Bridge Functions
// ============================================================================

fn acquire_registered(id: usize) -> Option<(*mut obs_source_t, Arc<Mutex<LowerThirdInner>>)> {
    let guard = registry().lock().ok()?;
    let entry = if id == 0 {
        guard.first()?
    } else {
        guard.iter().find(|r| r.id == id).or_else(|| guard.first())?
    };
    unsafe {
        let src_ref = (obs().obs_source_get_ref)(entry.obs_source as *mut obs_source_t);
        if src_ref.is_null() {
            return None;
        }
        Some((src_ref, Arc::clone(&entry.inner)))
    }
}

pub fn dock_get_state_json() -> String {
    let theme = detect_obs_theme();
    let snapshot: Vec<(usize, *mut obs_source_t, Arc<Mutex<LowerThirdInner>>)> = {
        let Ok(guard) = registry().lock() else {
            return format!("{{\"theme\":\"{}\",\"sources\":[]}}", theme);
        };
        guard
            .iter()
            .filter_map(|r| unsafe {
                let sref = (obs().obs_source_get_ref)(r.obs_source as *mut obs_source_t);
                if sref.is_null() {
                    None
                } else {
                    Some((r.id, sref, Arc::clone(&r.inner)))
                }
            })
            .collect()
    };

    let mut out = format!("{{\"theme\":\"{}\",\"sources\":[", theme);
    for (idx, (id, sref, inner_arc)) in snapshot.into_iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let name = unsafe {
            let p = (obs().obs_source_get_name)(sref);
            let s = if p.is_null() {
                "Lower Third".to_string()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            };
            (obs().obs_source_release)(sref);
            s
        };

        let (showing, active_slot, speakers) = if let Ok(inner) = inner_arc.lock() {
            (
                matches!(inner.state, AnimState::Entering | AnimState::Visible),
                inner.active_slot,
                inner.playlist.clone(),
            )
        } else {
            (false, 1, Vec::new())
        };

        out.push_str(&format!(
            "{{\"id\":{},\"name\":\"{}\",\"showing\":{},\"active_slot\":{},\"speakers\":[",
            id,
            dock_server::json_escape(&name),
            if showing { "true" } else { "false" },
            active_slot
        ));
        for (si, (sn, sr)) in speakers.iter().enumerate() {
            if si > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"name\":\"{}\",\"role\":\"{}\"}}",
                dock_server::json_escape(sn),
                dock_server::json_escape(sr)
            ));
        }
        out.push_str("]}");
    }
    out.push_str("]}");
    out
}

pub fn dock_action_show(id: usize) {
    if let Some((src_ref, inner_arc)) = acquire_registered(id) {
        unsafe {
            ensure_source_visible_in_active_scenes(src_ref);
            trigger_in_inner(&inner_arc);
            (obs().obs_source_release)(src_ref);
        }
    }
}

pub fn dock_action_hide(id: usize) {
    if let Some((src_ref, inner_arc)) = acquire_registered(id) {
        trigger_out_inner(&inner_arc);
        unsafe {
            (obs().obs_source_release)(src_ref);
        }
    }
}

pub fn dock_action_step(id: usize, delta: i64) {
    if let Some((src_ref, _)) = acquire_registered(id) {
        unsafe {
            step_slot_on_source(src_ref, delta, true);
            (obs().obs_source_release)(src_ref);
        }
    }
}

pub fn dock_action_select(id: usize, slot: i64) {
    if let Some((src_ref, _)) = acquire_registered(id) {
        unsafe {
            select_slot_on_source(src_ref, slot, true);
            (obs().obs_source_release)(src_ref);
        }
    }
}

pub fn dock_action_add(id: usize, name: &str, role: &str) {
    if let Some((src_ref, _)) = acquire_registered(id) {
        unsafe {
            add_speaker_on_source(src_ref, name, role, true);
            (obs().obs_source_release)(src_ref);
        }
    }
}

pub fn dock_action_open_props(id: usize) {
    if let Some((src_ref, _)) = acquire_registered(id) {
        unsafe {
            open_source_properties_async(src_ref);
            (obs().obs_source_release)(src_ref);
        }
    }
}

// ============================================================================
// Source Implementation (GPU 2-Layer Cached Rendering)
// ============================================================================

impl LowerThirdSource {
    fn new(settings: *mut obs_data_t, source: *mut obs_source_t) -> Self {
        let (cfg, playlist, active_slot) = read_config(settings);
        let mut logo = CachedImage::empty();
        logo.update(&cfg.logo_path);
        let mut custom_bg = CachedImage::empty();
        custom_bg.update(&cfg.custom_bg_path);

        // Render initial 2 static layers once at dynamic tight size
        let layers = render_layers(&cfg, &logo, &custom_bg);

        let inner = Arc::new(Mutex::new(LowerThirdInner {
            cfg,
            playlist,
            active_slot,
            logo,
            custom_bg,
            canvas_w: layers.width,
            canvas_h: layers.height,
            bg_pixels: layers.bg_pixels,
            fg_pixels: layers.fg_pixels,
            state: AnimState::Entering,
            anim_time: 0.0,
            hold_time: 0.0,
            box_progress: 0.0,
            text_progress: 0.0,
            content_dirty: false,
            texture_needs_upload: true,
        }));

        let mut s = Self {
            id: source as usize,
            source,
            inner,
            bg_texture: std::ptr::null_mut(),
            fg_texture: std::ptr::null_mut(),
            tex_w: 0,
            tex_h: 0,
            alpha_effect: std::ptr::null_mut(),
            param_image: std::ptr::null_mut(),
            param_opacity: std::ptr::null_mut(),
            tech_draw: std::ptr::null_mut(),
            hk_next: usize::MAX,
            hk_prev: usize::MAX,
            hk_show: usize::MAX,
            hk_hide: usize::MAX,
        };

        unsafe {
            let api = obs();
            (api.obs_enter_graphics)();
            let effect = (api.gs_effect_create)(
                ALPHA_EFFECT_SRC.as_ptr() as *const c_char,
                b"lower_third_alpha_effect\0".as_ptr() as *const c_char,
                std::ptr::null_mut(),
            );
            if !effect.is_null() {
                s.alpha_effect = effect;
                s.param_image = (api.gs_effect_get_param_by_name)(effect, b"image\0".as_ptr() as *const c_char);
                s.param_opacity = (api.gs_effect_get_param_by_name)(effect, b"opacity\0".as_ptr() as *const c_char);
                s.tech_draw = (api.gs_effect_get_technique)(effect, b"Draw\0".as_ptr() as *const c_char);
            }
            (api.obs_leave_graphics)();
        }
        s
    }

    fn is_showing(&self) -> bool {
        if let Ok(inner) = self.inner.lock() {
            matches!(inner.state, AnimState::Entering | AnimState::Visible)
        } else {
            false
        }
    }

    fn trigger_in(&self, auto_unhide: bool) {
        if auto_unhide && !self.source.is_null() {
            unsafe {
                ensure_source_visible_in_active_scenes(self.source);
            }
        }
        trigger_in_inner(&self.inner);
    }

    fn trigger_out(&self) {
        trigger_out_inner(&self.inner);
    }

    unsafe fn draw_gpu_layer(&self, tex: *mut gs_texture_t, w: u32, h: u32, tf: LayerTransform) {
        if tex.is_null() || tf.opacity <= 0.005 {
            return;
        }
        let api = obs();
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;

        (api.gs_matrix_push)();
        (api.gs_matrix_translate3f)(cx + tf.offset_x, cy + tf.offset_y, 0.0);
        if (tf.scale - 1.0).abs() > 0.0005 {
            (api.gs_matrix_scale3f)(tf.scale, tf.scale, 1.0);
        }
        (api.gs_matrix_translate3f)(-cx, -cy, 0.0);

        if !self.alpha_effect.is_null()
            && !self.tech_draw.is_null()
            && !self.param_image.is_null()
            && !self.param_opacity.is_null()
        {
            (api.gs_effect_set_texture)(self.param_image, tex);
            (api.gs_effect_set_float)(self.param_opacity, tf.opacity);
            let passes = (api.gs_technique_begin)(self.tech_draw);
            for p in 0..passes {
                if (api.gs_technique_begin_pass)(self.tech_draw, p) {
                    (api.gs_draw_sprite)(tex, 0, w, h);
                    (api.gs_technique_end_pass)(self.tech_draw);
                }
            }
            (api.gs_technique_end)(self.tech_draw);
        } else {
            (api.obs_source_draw)(tex, 0, 0, w, h, false);
        }

        (api.gs_matrix_pop)();
    }
}

unsafe fn read_font(settings: *mut obs_data_t, key: &[u8], default_size: f32, default_bold: bool) -> FontConfig {
    let obj = (obs().obs_data_get_obj)(settings, key.as_ptr() as *const c_char);
    if obj.is_null() {
        return FontConfig {
            face: "Segoe UI".to_string(),
            size: default_size,
            style: if default_bold { 1 } else { 0 },
        };
    }
    let face = get_string(obj, b"face\0");
    let size = (obs().obs_data_get_int)(obj, b"size\0".as_ptr() as *const c_char) as f32;
    let flags = (obs().obs_data_get_int)(obj, b"flags\0".as_ptr() as *const c_char);
    (obs().obs_data_release)(obj);

    let mut style = 0i32;
    if (flags & OBS_FONT_BOLD) != 0 {
        style |= 1;
    }
    if (flags & OBS_FONT_ITALIC) != 0 {
        style |= 2;
    }

    FontConfig {
        face: if face.is_empty() { "Segoe UI".to_string() } else { face },
        size: if size >= 8.0 { size } else { default_size },
        style,
    }
}

fn read_config(settings: *mut obs_data_t) -> (LowerThirdConfig, Vec<(String, String)>, i64) {
    unsafe {
        let api = obs();
        let template = TemplateKind::from_i64((api.obs_data_get_int)(
            settings,
            b"template\0".as_ptr() as *const c_char,
        ));

        let playlist_raw = get_string(settings, b"speaker_playlist\0");
        let mut playlist = parse_playlist(&playlist_raw);
        let form_name = get_string(settings, b"form_name\0");
        let form_role = get_string(settings, b"form_role\0");

        if playlist.is_empty() {
            let fallback_name = if form_name.trim().is_empty() {
                "Nama Pembicara".to_string()
            } else {
                form_name.clone()
            };
            playlist.push((fallback_name, form_role.clone()));
        }

        let raw_slot = (api.obs_data_get_int)(settings, b"active_slot\0".as_ptr() as *const c_char);
        let active_slot = raw_slot.clamp(1, playlist.len() as i64);

        let (title, subtitle) = if !form_name.is_empty() || !form_role.is_empty() {
            (form_name, form_role)
        } else {
            playlist[(active_slot - 1) as usize].clone()
        };

        let align = AlignMode::from_i64((api.obs_data_get_int)(
            settings,
            b"align\0".as_ptr() as *const c_char,
        ));

        let logo_path = get_string(settings, b"logo_path\0");
        let logo_size = (api.obs_data_get_int)(settings, b"logo_size\0".as_ptr() as *const c_char) as f32;
        let auto_color_from_logo = (api.obs_data_get_bool)(
            settings,
            b"auto_color_from_logo\0".as_ptr() as *const c_char,
        );
        let custom_bg_path = get_string(settings, b"custom_bg_path\0");

        let title_font = read_font(settings, b"title_font\0", 36.0, true);
        let subtitle_font = read_font(settings, b"subtitle_font\0", 22.0, false);

        let title_color = obs_color_to_argb(
            (api.obs_data_get_int)(settings, b"title_color\0".as_ptr() as *const c_char) as u32,
            false,
        );
        let subtitle_color = obs_color_to_argb(
            (api.obs_data_get_int)(settings, b"subtitle_color\0".as_ptr() as *const c_char) as u32,
            false,
        );

        let text_border_enabled = (api.obs_data_get_bool)(
            settings,
            b"text_border_group\0".as_ptr() as *const c_char,
        );
        let text_border_width = (api.obs_data_get_int)(
            settings,
            b"text_border_width\0".as_ptr() as *const c_char,
        ) as f32;
        let text_border_color = obs_color_to_argb(
            (api.obs_data_get_int)(settings, b"text_border_color\0".as_ptr() as *const c_char) as u32,
            false,
        );
        let text_shadow_enabled = (api.obs_data_get_bool)(
            settings,
            b"text_shadow\0".as_ptr() as *const c_char,
        );

        let accent_color = obs_color_to_argb(
            (api.obs_data_get_int)(settings, b"accent_color\0".as_ptr() as *const c_char) as u32,
            false,
        );
        let bg_color = obs_color_to_argb(
            (api.obs_data_get_int)(settings, b"bg_color\0".as_ptr() as *const c_char) as u32,
            false,
        );
        let corner_radius = (api.obs_data_get_int)(
            settings,
            b"corner_radius\0".as_ptr() as *const c_char,
        ) as f32;
        let box_border_enabled = (api.obs_data_get_bool)(
            settings,
            b"box_border_enabled\0".as_ptr() as *const c_char,
        );
        let box_border_width = (api.obs_data_get_int)(
            settings,
            b"box_border_width\0".as_ptr() as *const c_char,
        ) as f32;
        let box_border_color = obs_color_to_argb(
            (api.obs_data_get_int)(settings, b"box_border_color\0".as_ptr() as *const c_char) as u32,
            false,
        );

        let anim_style = AnimStyle::from_i64((api.obs_data_get_int)(
            settings,
            b"anim_style\0".as_ptr() as *const c_char,
        ));
        let anim_duration = (api.obs_data_get_double)(
            settings,
            b"anim_duration\0".as_ptr() as *const c_char,
        ) as f32;
        let auto_hide_seconds = (api.obs_data_get_double)(
            settings,
            b"auto_hide_seconds\0".as_ptr() as *const c_char,
        ) as f32;

        let cfg = LowerThirdConfig {
            template,
            title,
            subtitle,
            align,
            logo_path,
            logo_size: logo_size.clamp(24.0, 140.0),
            auto_color_from_logo,
            custom_bg_path,
            title_font,
            subtitle_font,
            title_color,
            subtitle_color,
            text_border_enabled,
            text_border_width: text_border_width.clamp(0.0, 16.0),
            text_border_color,
            text_shadow_enabled,
            accent_color,
            bg_color,
            corner_radius: corner_radius.clamp(0.0, 60.0),
            box_border_enabled,
            box_border_width: box_border_width.clamp(0.0, 12.0),
            box_border_color,
            anim_style,
            anim_duration: anim_duration.clamp(0.1, 3.0),
            auto_hide_seconds: auto_hide_seconds.max(0.0),
        };
        (cfg, playlist, active_slot)
    }
}

// ============================================================================
// Hotkey Callbacks
// ============================================================================

unsafe extern "C" fn hk_next_cb(data: *mut c_void, _id: obs_hotkey_id, _hk: *mut obs_hotkey_t, pressed: bool) {
    if pressed && !data.is_null() {
        let src = &*(data as *mut LowerThirdSource);
        step_slot_on_source(src.source, 1, true);
    }
}

unsafe extern "C" fn hk_prev_cb(data: *mut c_void, _id: obs_hotkey_id, _hk: *mut obs_hotkey_t, pressed: bool) {
    if pressed && !data.is_null() {
        let src = &*(data as *mut LowerThirdSource);
        step_slot_on_source(src.source, -1, true);
    }
}

unsafe extern "C" fn hk_show_cb(data: *mut c_void, _id: obs_hotkey_id, _hk: *mut obs_hotkey_t, pressed: bool) {
    if pressed && !data.is_null() {
        let src = &*(data as *mut LowerThirdSource);
        src.trigger_in(true);
    }
}

unsafe extern "C" fn hk_hide_cb(data: *mut c_void, _id: obs_hotkey_id, _hk: *mut obs_hotkey_t, pressed: bool) {
    if pressed && !data.is_null() {
        let src = &*(data as *mut LowerThirdSource);
        src.trigger_out();
    }
}

// ============================================================================
// OBS Source Callbacks
// ============================================================================

unsafe extern "C" fn lt_get_name(_type_data: *mut c_void) -> *const c_char {
    b"Lower Third\0".as_ptr() as *const c_char
}

unsafe extern "C" fn lt_create(settings: *mut obs_data_t, source: *mut obs_source_t) -> *mut c_void {
    let src = Box::new(LowerThirdSource::new(settings, source));
    let id = src.id;
    let inner_clone = Arc::clone(&src.inner);
    let raw_ptr = Box::into_raw(src);

    if let Ok(mut reg) = registry().lock() {
        reg.push(RegisteredSource {
            id,
            obs_source: source as usize,
            inner: inner_clone,
        });
    }
    notify_state_changed();

    let api = obs();
    (*raw_ptr).hk_next = (api.obs_hotkey_register_source)(
        source,
        b"lower_third_next\0".as_ptr() as *const c_char,
        b"Next Speaker\0".as_ptr() as *const c_char,
        hk_next_cb,
        raw_ptr as *mut c_void,
    );
    (*raw_ptr).hk_prev = (api.obs_hotkey_register_source)(
        source,
        b"lower_third_prev\0".as_ptr() as *const c_char,
        b"Previous Speaker\0".as_ptr() as *const c_char,
        hk_prev_cb,
        raw_ptr as *mut c_void,
    );
    (*raw_ptr).hk_show = (api.obs_hotkey_register_source)(
        source,
        b"lower_third_show\0".as_ptr() as *const c_char,
        b"Show / Play In Animation\0".as_ptr() as *const c_char,
        hk_show_cb,
        raw_ptr as *mut c_void,
    );
    (*raw_ptr).hk_hide = (api.obs_hotkey_register_source)(
        source,
        b"lower_third_hide\0".as_ptr() as *const c_char,
        b"Hide / Play Out Animation\0".as_ptr() as *const c_char,
        hk_hide_cb,
        raw_ptr as *mut c_void,
    );

    raw_ptr as *mut c_void
}

unsafe extern "C" fn lt_destroy(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let src = Box::from_raw(data as *mut LowerThirdSource);

    if let Ok(mut reg) = registry().lock() {
        reg.retain(|r| r.id != src.id);
    }
    notify_state_changed();

    let api = obs();
    if src.hk_next != usize::MAX {
        (api.obs_hotkey_unregister)(src.hk_next);
    }
    if src.hk_prev != usize::MAX {
        (api.obs_hotkey_unregister)(src.hk_prev);
    }
    if src.hk_show != usize::MAX {
        (api.obs_hotkey_unregister)(src.hk_show);
    }
    if src.hk_hide != usize::MAX {
        (api.obs_hotkey_unregister)(src.hk_hide);
    }

    (api.obs_enter_graphics)();
    if !src.bg_texture.is_null() {
        (api.gs_texture_destroy)(src.bg_texture);
    }
    if !src.fg_texture.is_null() {
        (api.gs_texture_destroy)(src.fg_texture);
    }
    if !src.alpha_effect.is_null() {
        (api.gs_effect_destroy)(src.alpha_effect);
    }
    (api.obs_leave_graphics)();
}

unsafe extern "C" fn lt_get_width(data: *mut c_void) -> u32 {
    if data.is_null() {
        return MIN_CANVAS_WIDTH;
    }
    let src = &*(data as *mut LowerThirdSource);
    src.inner.lock().map(|i| i.canvas_w).unwrap_or(MIN_CANVAS_WIDTH)
}

unsafe extern "C" fn lt_get_height(data: *mut c_void) -> u32 {
    if data.is_null() {
        return MIN_CANVAS_HEIGHT;
    }
    let src = &*(data as *mut LowerThirdSource);
    src.inner.lock().map(|i| i.canvas_h).unwrap_or(MIN_CANVAS_HEIGHT)
}

unsafe extern "C" fn lt_get_defaults(settings: *mut obs_data_t) {
    let api = obs();
    let default_list = "Nama Pembicara | Jabatan / Topik";

    (api.obs_data_set_default_int)(settings, b"template\0".as_ptr() as *const c_char, 5);
    (api.obs_data_set_default_string)(
        settings,
        b"speaker_playlist\0".as_ptr() as *const c_char,
        CString::new(default_list).unwrap().as_ptr(),
    );
    (api.obs_data_set_default_string)(settings, b"bulk_text\0".as_ptr() as *const c_char, b"\0".as_ptr() as *const c_char);
    (api.obs_data_set_default_bool)(settings, b"bulk_group\0".as_ptr() as *const c_char, false);
    (api.obs_data_set_default_int)(settings, b"active_slot\0".as_ptr() as *const c_char, 1);
    (api.obs_data_set_default_string)(settings, b"form_name\0".as_ptr() as *const c_char, b"Nama Pembicara\0".as_ptr() as *const c_char);
    (api.obs_data_set_default_string)(settings, b"form_role\0".as_ptr() as *const c_char, b"Jabatan / Topik\0".as_ptr() as *const c_char);

    (api.obs_data_set_default_int)(settings, b"align\0".as_ptr() as *const c_char, 0);
    (api.obs_data_set_default_string)(settings, b"logo_path\0".as_ptr() as *const c_char, b"\0".as_ptr() as *const c_char);
    (api.obs_data_set_default_int)(settings, b"logo_size\0".as_ptr() as *const c_char, 64);
    (api.obs_data_set_default_bool)(settings, b"auto_color_from_logo\0".as_ptr() as *const c_char, true);
    (api.obs_data_set_default_string)(settings, b"custom_bg_path\0".as_ptr() as *const c_char, b"\0".as_ptr() as *const c_char);

    let tfont = (api.obs_data_create)();
    (api.obs_data_set_string)(tfont, b"face\0".as_ptr() as *const c_char, b"Segoe UI\0".as_ptr() as *const c_char);
    (api.obs_data_set_int)(tfont, b"size\0".as_ptr() as *const c_char, 36);
    (api.obs_data_set_int)(tfont, b"flags\0".as_ptr() as *const c_char, OBS_FONT_BOLD);
    (api.obs_data_set_default_obj)(settings, b"title_font\0".as_ptr() as *const c_char, tfont);
    (api.obs_data_release)(tfont);

    let sfont = (api.obs_data_create)();
    (api.obs_data_set_string)(sfont, b"face\0".as_ptr() as *const c_char, b"Segoe UI\0".as_ptr() as *const c_char);
    (api.obs_data_set_int)(sfont, b"size\0".as_ptr() as *const c_char, 22);
    (api.obs_data_set_int)(sfont, b"flags\0".as_ptr() as *const c_char, 0);
    (api.obs_data_set_default_obj)(settings, b"subtitle_font\0".as_ptr() as *const c_char, sfont);
    (api.obs_data_release)(sfont);

    (api.obs_data_set_default_int)(settings, b"title_color\0".as_ptr() as *const c_char, 0xFFFF_FFFFu32 as i64);
    (api.obs_data_set_default_int)(settings, b"subtitle_color\0".as_ptr() as *const c_char, 0xFFE2_D5CB_u32 as i64);

    (api.obs_data_set_default_bool)(settings, b"text_border_group\0".as_ptr() as *const c_char, false);
    (api.obs_data_set_default_int)(settings, b"text_border_width\0".as_ptr() as *const c_char, 2);
    (api.obs_data_set_default_int)(settings, b"text_border_color\0".as_ptr() as *const c_char, 0xFF00_0000u32 as i64);
    (api.obs_data_set_default_bool)(settings, b"text_shadow\0".as_ptr() as *const c_char, true);

    (api.obs_data_set_default_int)(settings, b"accent_color\0".as_ptr() as *const c_char, 0xFFF6_823Bu32 as i64);
    (api.obs_data_set_default_int)(settings, b"bg_color\0".as_ptr() as *const c_char, 0xE02A_170Fu32 as i64);
    (api.obs_data_set_default_int)(settings, b"corner_radius\0".as_ptr() as *const c_char, 10);
    (api.obs_data_set_default_bool)(settings, b"box_border_enabled\0".as_ptr() as *const c_char, false);
    (api.obs_data_set_default_int)(settings, b"box_border_width\0".as_ptr() as *const c_char, 2);
    (api.obs_data_set_default_int)(settings, b"box_border_color\0".as_ptr() as *const c_char, 0x66FF_FFFFu32 as i64);

    (api.obs_data_set_default_int)(settings, b"anim_style\0".as_ptr() as *const c_char, 0);
    (api.obs_data_set_default_double)(settings, b"anim_duration\0".as_ptr() as *const c_char, 0.55);
    (api.obs_data_set_default_double)(settings, b"auto_hide_seconds\0".as_ptr() as *const c_char, 0.0);
}

unsafe fn populate_slot_dropdown(props: *mut obs_properties_t, playlist_raw: &str) {
    let api = obs();
    let slot_prop = (api.obs_properties_get)(props, b"active_slot\0".as_ptr() as *const c_char);
    if slot_prop.is_null() {
        return;
    }
    (api.obs_property_list_clear)(slot_prop);
    let items = parse_playlist(playlist_raw);
    for (idx, (name, role)) in items.iter().enumerate() {
        let label = if role.is_empty() {
            format!("{}. {}", idx + 1, name)
        } else {
            format!("{}. {} — {}", idx + 1, name, role)
        };
        if let Ok(cstr) = CString::new(label) {
            (api.obs_property_list_add_int)(slot_prop, cstr.as_ptr(), (idx + 1) as i64);
        }
    }
}

unsafe fn sync_show_hide_buttons(props: *mut obs_properties_t, showing: bool) {
    let api = obs();
    let show_btn = (api.obs_properties_get)(props, b"btn_replay_in\0".as_ptr() as *const c_char);
    let hide_btn = (api.obs_properties_get)(props, b"btn_play_out\0".as_ptr() as *const c_char);
    if !show_btn.is_null() {
        (api.obs_property_set_visible)(show_btn, !showing);
    }
    if !hide_btn.is_null() {
        (api.obs_property_set_visible)(hide_btn, showing);
    }
}

unsafe extern "C" fn on_template_changed(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    settings: *mut obs_data_t,
) -> bool {
    let api = obs();
    let tpl = (api.obs_data_get_int)(settings, b"template\0".as_ptr() as *const c_char);
    let bg_prop = (api.obs_properties_get)(props, b"custom_bg_path\0".as_ptr() as *const c_char);
    if !bg_prop.is_null() {
        (api.obs_property_set_visible)(bg_prop, tpl == TemplateKind::CustomBackground as i64);
    }
    true
}

unsafe extern "C" fn on_slot_changed(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    settings: *mut obs_data_t,
) -> bool {
    let api = obs();
    let playlist_raw = get_string(settings, b"speaker_playlist\0");
    populate_slot_dropdown(props, &playlist_raw);

    let items = parse_playlist(&playlist_raw);
    if items.is_empty() {
        return true;
    }
    let slot = (api.obs_data_get_int)(settings, b"active_slot\0".as_ptr() as *const c_char)
        .clamp(1, items.len() as i64);
    let (name, role) = &items[(slot - 1) as usize];

    let cur_name = get_string(settings, b"form_name\0");
    let cur_role = get_string(settings, b"form_role\0");
    if cur_name != *name || cur_role != *role {
        set_str(settings, b"form_name\0", name);
        set_str(settings, b"form_role\0", role);
        return true;
    }
    false
}

unsafe extern "C" fn on_form_edited(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    settings: *mut obs_data_t,
) -> bool {
    let api = obs();
    let playlist_raw = get_string(settings, b"speaker_playlist\0");
    let mut items = parse_playlist(&playlist_raw);
    let form_name = get_string(settings, b"form_name\0");
    let form_role = get_string(settings, b"form_role\0");

    if items.is_empty() {
        items.push((form_name.clone(), form_role.clone()));
    } else {
        let slot = (api.obs_data_get_int)(settings, b"active_slot\0".as_ptr() as *const c_char)
            .clamp(1, items.len() as i64);
        items[(slot - 1) as usize] = (form_name, form_role);
    }

    let serialized = serialize_playlist(&items);
    set_str(settings, b"speaker_playlist\0", &serialized);
    populate_slot_dropdown(props, &serialized);
    false
}

unsafe extern "C" fn on_logo_path_changed(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    settings: *mut obs_data_t,
) -> bool {
    let api = obs();
    let logo_path = get_string(settings, b"logo_path\0");
    let clear_btn = (api.obs_properties_get)(props, b"btn_clear_logo\0".as_ptr() as *const c_char);
    if !clear_btn.is_null() {
        (api.obs_property_set_visible)(clear_btn, !logo_path.trim().is_empty());
    }
    true
}

unsafe extern "C" fn on_clear_logo_clicked(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    data: *mut c_void,
) -> bool {
    if data.is_null() {
        return false;
    }
    let src = &*(data as *mut LowerThirdSource);
    if src.source.is_null() {
        return false;
    }
    let api = obs();
    let settings = (api.obs_source_get_settings)(src.source);
    if !settings.is_null() {
        set_str(settings, b"logo_path\0", "");
        (api.obs_source_update)(src.source, settings);
        (api.obs_data_release)(settings);
    }
    let clear_btn = (api.obs_properties_get)(props, b"btn_clear_logo\0".as_ptr() as *const c_char);
    if !clear_btn.is_null() {
        (api.obs_property_set_visible)(clear_btn, false);
    }
    true
}

unsafe extern "C" fn on_prev_speaker_clicked(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    data: *mut c_void,
) -> bool {
    if data.is_null() {
        return false;
    }
    let src = &*(data as *mut LowerThirdSource);
    if step_slot_on_source(src.source, -1, false) {
        let settings = (obs().obs_source_get_settings)(src.source);
        if !settings.is_null() {
            let raw = get_string(settings, b"speaker_playlist\0");
            populate_slot_dropdown(props, &raw);
            (obs().obs_data_release)(settings);
        }
        return true;
    }
    false
}

unsafe extern "C" fn on_next_speaker_clicked(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    data: *mut c_void,
) -> bool {
    if data.is_null() {
        return false;
    }
    let src = &*(data as *mut LowerThirdSource);
    if step_slot_on_source(src.source, 1, false) {
        let settings = (obs().obs_source_get_settings)(src.source);
        if !settings.is_null() {
            let raw = get_string(settings, b"speaker_playlist\0");
            populate_slot_dropdown(props, &raw);
            (obs().obs_data_release)(settings);
        }
        return true;
    }
    false
}

unsafe extern "C" fn on_add_speaker_clicked(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    data: *mut c_void,
) -> bool {
    if data.is_null() {
        return false;
    }
    let src = &*(data as *mut LowerThirdSource);
    if src.source.is_null() {
        return false;
    }
    let api = obs();
    let settings = (api.obs_source_get_settings)(src.source);
    if settings.is_null() {
        return false;
    }

    let raw = get_string(settings, b"speaker_playlist\0");
    let mut items = parse_playlist(&raw);
    let new_idx = items.len() + 1;
    let new_name = format!("Speaker {}", new_idx);
    let new_role = "Jabatan / Role".to_string();
    items.push((new_name.clone(), new_role.clone()));

    let serialized = serialize_playlist(&items);
    let new_slot = items.len() as i64;

    set_str(settings, b"speaker_playlist\0", &serialized);
    (api.obs_data_set_int)(settings, b"active_slot\0".as_ptr() as *const c_char, new_slot);
    set_str(settings, b"form_name\0", &new_name);
    set_str(settings, b"form_role\0", &new_role);

    (api.obs_source_update)(src.source, settings);
    (api.obs_data_release)(settings);

    populate_slot_dropdown(props, &serialized);
    notify_state_changed();
    true
}

unsafe extern "C" fn on_delete_speaker_clicked(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    data: *mut c_void,
) -> bool {
    if data.is_null() {
        return false;
    }
    let src = &*(data as *mut LowerThirdSource);
    if src.source.is_null() {
        return false;
    }
    let api = obs();
    let settings = (api.obs_source_get_settings)(src.source);
    if settings.is_null() {
        return false;
    }

    let raw = get_string(settings, b"speaker_playlist\0");
    let mut items = parse_playlist(&raw);
    if items.is_empty() {
        (api.obs_data_release)(settings);
        return false;
    }

    let cur_slot = (api.obs_data_get_int)(settings, b"active_slot\0".as_ptr() as *const c_char)
        .clamp(1, items.len() as i64);

    if items.len() > 1 {
        items.remove((cur_slot - 1) as usize);
    } else {
        items[0] = ("Nama Pembicara".to_string(), "Jabatan / Topik".to_string());
    }

    let new_slot = cur_slot.clamp(1, items.len() as i64);
    let (next_name, next_role) = items[(new_slot - 1) as usize].clone();
    let serialized = serialize_playlist(&items);

    set_str(settings, b"speaker_playlist\0", &serialized);
    (api.obs_data_set_int)(settings, b"active_slot\0".as_ptr() as *const c_char, new_slot);
    set_str(settings, b"form_name\0", &next_name);
    set_str(settings, b"form_role\0", &next_role);

    (api.obs_source_update)(src.source, settings);
    (api.obs_data_release)(settings);

    populate_slot_dropdown(props, &serialized);
    notify_state_changed();
    true
}

unsafe extern "C" fn on_apply_bulk_clicked(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    data: *mut c_void,
) -> bool {
    if data.is_null() {
        return false;
    }
    let src = &*(data as *mut LowerThirdSource);
    if src.source.is_null() {
        return false;
    }
    let api = obs();
    let settings = (api.obs_source_get_settings)(src.source);
    if settings.is_null() {
        return false;
    }

    let bulk_raw = get_string(settings, b"bulk_text\0");
    let items = parse_playlist(&bulk_raw);
    if items.is_empty() {
        (api.obs_data_release)(settings);
        return false;
    }

    let serialized = serialize_playlist(&items);
    let (first_name, first_role) = items[0].clone();

    set_str(settings, b"speaker_playlist\0", &serialized);
    set_str(settings, b"bulk_text\0", "");
    (api.obs_data_set_int)(settings, b"active_slot\0".as_ptr() as *const c_char, 1);
    set_str(settings, b"form_name\0", &first_name);
    set_str(settings, b"form_role\0", &first_role);

    (api.obs_source_update)(src.source, settings);
    (api.obs_data_release)(settings);

    populate_slot_dropdown(props, &serialized);
    notify_state_changed();
    true
}

unsafe extern "C" fn on_replay_in_clicked(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    data: *mut c_void,
) -> bool {
    if !data.is_null() {
        let src = &*(data as *mut LowerThirdSource);
        src.trigger_in(true);
        sync_show_hide_buttons(props, true);
        return true;
    }
    false
}

unsafe extern "C" fn on_play_out_clicked(
    props: *mut obs_properties_t,
    _prop: *mut obs_property_t,
    data: *mut c_void,
) -> bool {
    if !data.is_null() {
        let src = &*(data as *mut LowerThirdSource);
        src.trigger_out();
        sync_show_hide_buttons(props, false);
        return true;
    }
    false
}

unsafe extern "C" fn lt_get_properties(data: *mut c_void) -> *mut obs_properties_t {
    let api = obs();
    let props = (api.obs_properties_create)();
    let showing = if !data.is_null() {
        let src = &*(data as *mut LowerThirdSource);
        src.is_showing()
    } else {
        true
    };

    // 1. Speaker Form (Top)
    let form_grp = (api.obs_properties_create)();
    let fn_prop = (api.obs_properties_add_text)(form_grp, b"form_name\0".as_ptr() as *const c_char, b"Speaker Name\0".as_ptr() as *const c_char, OBS_TEXT_DEFAULT);
    (api.obs_property_set_modified_callback)(fn_prop, on_form_edited);

    let fr_prop = (api.obs_properties_add_text)(form_grp, b"form_role\0".as_ptr() as *const c_char, b"Role / Subtitle\0".as_ptr() as *const c_char, OBS_TEXT_DEFAULT);
    (api.obs_property_set_modified_callback)(fr_prop, on_form_edited);

    (api.obs_properties_add_button)(form_grp, b"btn_add_speaker\0".as_ptr() as *const c_char, b"+ Add New Speaker\0".as_ptr() as *const c_char, on_add_speaker_clicked);
    (api.obs_properties_add_button)(form_grp, b"btn_del_speaker\0".as_ptr() as *const c_char, b"Delete Selected Speaker\0".as_ptr() as *const c_char, on_delete_speaker_clicked);
    (api.obs_properties_add_group)(props, b"speaker_form_group\0".as_ptr() as *const c_char, b"Speaker Details (Add / Edit Form)\0".as_ptr() as *const c_char, OBS_GROUP_NORMAL, form_grp);

    // 2. Active Speaker Switcher
    let slot = (api.obs_properties_add_list)(props, b"active_slot\0".as_ptr() as *const c_char, b"Active Speaker / Slot\0".as_ptr() as *const c_char, OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_INT);
    (api.obs_property_set_modified_callback)(slot, on_slot_changed);

    (api.obs_properties_add_button)(props, b"btn_prev_speaker\0".as_ptr() as *const c_char, b"Previous Speaker\0".as_ptr() as *const c_char, on_prev_speaker_clicked);
    (api.obs_properties_add_button)(props, b"btn_next_speaker\0".as_ptr() as *const c_char, b"Next Speaker\0".as_ptr() as *const c_char, on_next_speaker_clicked);

    // Quick Contextual Animation Toggle
    let show_btn = (api.obs_properties_add_button)(props, b"btn_replay_in\0".as_ptr() as *const c_char, b"Show / Play In Animation\0".as_ptr() as *const c_char, on_replay_in_clicked);
    (api.obs_property_set_visible)(show_btn, !showing);

    let hide_btn = (api.obs_properties_add_button)(props, b"btn_play_out\0".as_ptr() as *const c_char, b"Hide / Play Out Animation\0".as_ptr() as *const c_char, on_play_out_clicked);
    (api.obs_property_set_visible)(hide_btn, showing);

    // 3. Optional Bulk Paste Mode
    let bulk_grp = (api.obs_properties_create)();
    (api.obs_properties_add_text)(bulk_grp, b"bulk_text\0".as_ptr() as *const c_char, b"Paste List (1 per line: Name | Role)\0".as_ptr() as *const c_char, OBS_TEXT_MULTILINE);
    (api.obs_properties_add_button)(bulk_grp, b"btn_apply_bulk\0".as_ptr() as *const c_char, b"Apply / Import Bulk List\0".as_ptr() as *const c_char, on_apply_bulk_clicked);
    (api.obs_properties_add_group)(props, b"bulk_group\0".as_ptr() as *const c_char, b"Bulk Copy-Paste List (Optional)\0".as_ptr() as *const c_char, OBS_GROUP_CHECKABLE, bulk_grp);

    // 4. Template & Media
    let tpl = (api.obs_properties_add_list)(props, b"template\0".as_ptr() as *const c_char, b"Template Style\0".as_ptr() as *const c_char, OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_INT);
    (api.obs_property_list_add_int)(tpl, b"Modern Split Card (Auto-Color)\0".as_ptr() as *const c_char, 5);
    (api.obs_property_list_add_int)(tpl, b"Floating Tag & Card (Auto-Color)\0".as_ptr() as *const c_char, 6);
    (api.obs_property_list_add_int)(tpl, b"Minimal Accent Bar\0".as_ptr() as *const c_char, 0);
    (api.obs_property_list_add_int)(tpl, b"Broadcast News\0".as_ptr() as *const c_char, 1);
    (api.obs_property_list_add_int)(tpl, b"Glass Pill\0".as_ptr() as *const c_char, 2);
    (api.obs_property_list_add_int)(tpl, b"Underline Clean\0".as_ptr() as *const c_char, 3);
    (api.obs_property_list_add_int)(tpl, b"Custom Background Image\0".as_ptr() as *const c_char, 4);
    (api.obs_property_set_modified_callback)(tpl, on_template_changed);

    let img_filter = b"Images (*.png *.jpg *.jpeg *.bmp);;All Files (*.*)\0".as_ptr() as *const c_char;
    (api.obs_properties_add_path)(props, b"custom_bg_path\0".as_ptr() as *const c_char, b"Custom Background Image\0".as_ptr() as *const c_char, OBS_PATH_FILE, img_filter, std::ptr::null());

    let logo_prop = (api.obs_properties_add_path)(props, b"logo_path\0".as_ptr() as *const c_char, b"Logo (Optional)\0".as_ptr() as *const c_char, OBS_PATH_FILE, img_filter, std::ptr::null());
    (api.obs_property_set_modified_callback)(logo_prop, on_logo_path_changed);

    let clear_logo_btn = (api.obs_properties_add_button)(props, b"btn_clear_logo\0".as_ptr() as *const c_char, b"Remove Logo\0".as_ptr() as *const c_char, on_clear_logo_clicked);
    (api.obs_property_set_visible)(clear_logo_btn, false);

    (api.obs_properties_add_int_slider)(props, b"logo_size\0".as_ptr() as *const c_char, b"Logo Size (px)\0".as_ptr() as *const c_char, 28, 120, 2);
    (api.obs_properties_add_bool)(props, b"auto_color_from_logo\0".as_ptr() as *const c_char, b"Auto-Match Color from Logo\0".as_ptr() as *const c_char);

    let align = (api.obs_properties_add_list)(props, b"align\0".as_ptr() as *const c_char, b"Alignment\0".as_ptr() as *const c_char, OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_INT);
    (api.obs_property_list_add_int)(align, b"Left\0".as_ptr() as *const c_char, 0);
    (api.obs_property_list_add_int)(align, b"Center\0".as_ptr() as *const c_char, 1);
    (api.obs_property_list_add_int)(align, b"Right\0".as_ptr() as *const c_char, 2);

    // 5. Typography Group
    let typo = (api.obs_properties_create)();
    (api.obs_properties_add_font)(typo, b"title_font\0".as_ptr() as *const c_char, b"Title Font\0".as_ptr() as *const c_char);
    (api.obs_properties_add_color_alpha)(typo, b"title_color\0".as_ptr() as *const c_char, b"Title Color\0".as_ptr() as *const c_char);
    (api.obs_properties_add_font)(typo, b"subtitle_font\0".as_ptr() as *const c_char, b"Subtitle Font\0".as_ptr() as *const c_char);
    (api.obs_properties_add_color_alpha)(typo, b"subtitle_color\0".as_ptr() as *const c_char, b"Subtitle Color\0".as_ptr() as *const c_char);
    (api.obs_properties_add_bool)(typo, b"text_shadow\0".as_ptr() as *const c_char, b"Text Drop Shadow\0".as_ptr() as *const c_char);
    (api.obs_properties_add_group)(props, b"typo_group\0".as_ptr() as *const c_char, b"Typography & Fonts\0".as_ptr() as *const c_char, OBS_GROUP_NORMAL, typo);

    // 6. Text Border / Outline Group
    let tborder = (api.obs_properties_create)();
    (api.obs_properties_add_int_slider)(tborder, b"text_border_width\0".as_ptr() as *const c_char, b"Outline Width (px)\0".as_ptr() as *const c_char, 1, 10, 1);
    (api.obs_properties_add_color_alpha)(tborder, b"text_border_color\0".as_ptr() as *const c_char, b"Outline Color\0".as_ptr() as *const c_char);
    (api.obs_properties_add_group)(props, b"text_border_group\0".as_ptr() as *const c_char, b"Text Border / Outline\0".as_ptr() as *const c_char, OBS_GROUP_CHECKABLE, tborder);

    // 7. Box & Colors Group
    let box_grp = (api.obs_properties_create)();
    (api.obs_properties_add_color_alpha)(box_grp, b"accent_color\0".as_ptr() as *const c_char, b"Accent Color\0".as_ptr() as *const c_char);
    (api.obs_properties_add_color_alpha)(box_grp, b"bg_color\0".as_ptr() as *const c_char, b"Background Color\0".as_ptr() as *const c_char);
    (api.obs_properties_add_int_slider)(box_grp, b"corner_radius\0".as_ptr() as *const c_char, b"Corner Radius (px)\0".as_ptr() as *const c_char, 0, 40, 1);
    (api.obs_properties_add_bool)(box_grp, b"box_border_enabled\0".as_ptr() as *const c_char, b"Enable Box Border\0".as_ptr() as *const c_char);
    (api.obs_properties_add_int_slider)(box_grp, b"box_border_width\0".as_ptr() as *const c_char, b"Box Border Width (px)\0".as_ptr() as *const c_char, 1, 10, 1);
    (api.obs_properties_add_color_alpha)(box_grp, b"box_border_color\0".as_ptr() as *const c_char, b"Box Border Color\0".as_ptr() as *const c_char);
    (api.obs_properties_add_group)(props, b"box_group\0".as_ptr() as *const c_char, b"Colors & Box Style\0".as_ptr() as *const c_char, OBS_GROUP_NORMAL, box_grp);

    // 8. Animation & Auto-Hide Group
    let anim_grp = (api.obs_properties_create)();
    let astyle = (api.obs_properties_add_list)(anim_grp, b"anim_style\0".as_ptr() as *const c_char, b"Transition Style\0".as_ptr() as *const c_char, OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_INT);
    (api.obs_property_list_add_int)(astyle, b"Slide In\0".as_ptr() as *const c_char, 0);
    (api.obs_property_list_add_int)(astyle, b"Slide Up\0".as_ptr() as *const c_char, 1);
    (api.obs_property_list_add_int)(astyle, b"Pop / Scale\0".as_ptr() as *const c_char, 2);
    (api.obs_property_list_add_int)(astyle, b"Fade\0".as_ptr() as *const c_char, 3);
    (api.obs_property_list_add_int)(astyle, b"None (Instant)\0".as_ptr() as *const c_char, 4);
    (api.obs_properties_add_float_slider)(anim_grp, b"anim_duration\0".as_ptr() as *const c_char, b"Animation Duration (sec)\0".as_ptr() as *const c_char, 0.15, 1.5, 0.05);
    (api.obs_properties_add_float_slider)(anim_grp, b"auto_hide_seconds\0".as_ptr() as *const c_char, b"Auto-Hide After (sec, 0 = Stay)\0".as_ptr() as *const c_char, 0.0, 30.0, 0.5);
    (api.obs_properties_add_group)(props, b"anim_group\0".as_ptr() as *const c_char, b"Animation & Auto-Hide\0".as_ptr() as *const c_char, OBS_GROUP_NORMAL, anim_grp);

    props
}

unsafe extern "C" fn lt_update(data: *mut c_void, settings: *mut obs_data_t) {
    if data.is_null() {
        return;
    }
    let src = &*(data as *mut LowerThirdSource);
    let (mut new_cfg, playlist, active_slot) = read_config(settings);
    if let Ok(mut inner) = src.inner.lock() {
        let slot_changed = inner.active_slot != active_slot;
        if slot_changed && active_slot >= 1 && (active_slot as usize) <= playlist.len() {
            let (ref n, ref r) = playlist[(active_slot - 1) as usize];
            new_cfg.title = n.clone();
            new_cfg.subtitle = r.clone();
        }
        let text_changed = inner.cfg.title != new_cfg.title || inner.cfg.subtitle != new_cfg.subtitle;
        inner.logo.update(&new_cfg.logo_path);
        inner.custom_bg.update(&new_cfg.custom_bg_path);
        inner.cfg = new_cfg;
        inner.playlist = playlist;
        inner.active_slot = active_slot;

        if (slot_changed || text_changed) && inner.state == AnimState::Visible {
            inner.text_progress = 0.0;
            inner.hold_time = 0.0;
        }
        inner.content_dirty = true;
    }
    notify_state_changed();
}

unsafe extern "C" fn lt_show(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let src = &*(data as *mut LowerThirdSource);
    src.trigger_in(false);
}

unsafe extern "C" fn lt_hide(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let src = &*(data as *mut LowerThirdSource);
    if let Ok(mut inner) = src.inner.lock() {
        inner.state = AnimState::Hidden;
        inner.box_progress = 0.0;
        inner.text_progress = 0.0;
    }
    notify_state_changed();
}

unsafe extern "C" fn lt_video_tick(data: *mut c_void, seconds: c_float) {
    if data.is_null() {
        return;
    }
    let src = &*(data as *mut LowerThirdSource);
    let dt = seconds.clamp(0.0, 0.1);
    let mut state_changed = false;

    if let Ok(mut inner) = src.inner.lock() {
        let dur = inner.cfg.anim_duration.max(0.1);
        let instant = inner.cfg.anim_style == AnimStyle::None;

        // Pure float math — ZERO CPU GDI+ work during 60fps animations!
        match inner.state {
            AnimState::Hidden => {}
            AnimState::Entering => {
                if instant {
                    inner.box_progress = 1.0;
                    inner.text_progress = 1.0;
                    inner.state = AnimState::Visible;
                    inner.hold_time = 0.0;
                } else {
                    inner.anim_time += dt;
                    let t = (inner.anim_time / dur).clamp(0.0, 1.0);
                    inner.box_progress = (t / 0.72).clamp(0.0, 1.0);
                    inner.text_progress = ((t - 0.18) / 0.82).clamp(0.0, 1.0);
                    if t >= 1.0 {
                        inner.state = AnimState::Visible;
                        inner.hold_time = 0.0;
                    }
                }
            }
            AnimState::Visible => {
                if inner.text_progress < 1.0 {
                    inner.text_progress = (inner.text_progress + dt / (dur * 0.6)).min(1.0);
                }
                if inner.cfg.auto_hide_seconds > 0.05 {
                    inner.hold_time += dt;
                    if inner.hold_time >= inner.cfg.auto_hide_seconds {
                        inner.state = AnimState::Exiting;
                        inner.anim_time = 0.0;
                        state_changed = true;
                    }
                }
            }
            AnimState::Exiting => {
                if instant {
                    inner.box_progress = 0.0;
                    inner.text_progress = 0.0;
                    inner.state = AnimState::Hidden;
                    state_changed = true;
                } else {
                    inner.anim_time += dt;
                    let t = (inner.anim_time / dur).clamp(0.0, 1.0);
                    inner.text_progress = (1.0 - t / 0.55).clamp(0.0, 1.0);
                    inner.box_progress = (1.0 - ((t - 0.20) / 0.80)).clamp(0.0, 1.0);
                    if t >= 1.0 {
                        inner.state = AnimState::Hidden;
                        inner.box_progress = 0.0;
                        inner.text_progress = 0.0;
                        state_changed = true;
                    }
                }
            }
        }

        // Re-render static 2-layer textures ONLY when content/style/logo actually changed
        if inner.content_dirty {
            let layers = render_layers(&inner.cfg, &inner.logo, &inner.custom_bg);
            inner.canvas_w = layers.width;
            inner.canvas_h = layers.height;
            inner.bg_pixels = layers.bg_pixels;
            inner.fg_pixels = layers.fg_pixels;
            inner.content_dirty = false;
            inner.texture_needs_upload = true;
        }
    }

    if state_changed {
        notify_state_changed();
    }
}

unsafe extern "C" fn lt_video_render(data: *mut c_void, _effect: *mut gs_effect_t) {
    if data.is_null() {
        return;
    }
    let src = &mut *(data as *mut LowerThirdSource);
    let api = obs();

    let (w, h, bg_tf, fg_tf) = {
        let Ok(mut inner) = src.inner.lock() else { return };
        let cw = inner.canvas_w;
        let ch = inner.canvas_h;

        // Upload static 2-layer GPU textures ONLY when content changed (never during animations!)
        if inner.texture_needs_upload {
            if src.tex_w != cw || src.tex_h != ch || src.bg_texture.is_null() || src.fg_texture.is_null() {
                if !src.bg_texture.is_null() {
                    (api.gs_texture_destroy)(src.bg_texture);
                }
                if !src.fg_texture.is_null() {
                    (api.gs_texture_destroy)(src.fg_texture);
                }
                src.bg_texture = (api.gs_texture_create)(cw, ch, GS_BGRA, 1, std::ptr::null(), GS_DYNAMIC);
                src.fg_texture = (api.gs_texture_create)(cw, ch, GS_BGRA, 1, std::ptr::null(), GS_DYNAMIC);
                src.tex_w = cw;
                src.tex_h = ch;
            }
            if !src.bg_texture.is_null() && inner.bg_pixels.len() == (cw * ch * 4) as usize {
                (api.gs_texture_set_image)(src.bg_texture, inner.bg_pixels.as_ptr(), cw * 4, false);
            }
            if !src.fg_texture.is_null() && inner.fg_pixels.len() == (cw * ch * 4) as usize {
                (api.gs_texture_set_image)(src.fg_texture, inner.fg_pixels.as_ptr(), cw * 4, false);
            }
            inner.texture_needs_upload = false;
        }

        if inner.box_progress <= 0.001 && inner.text_progress <= 0.001 {
            return;
        }

        let (bg_tf, fg_tf) = compute_layer_transforms(&inner.cfg, inner.box_progress, inner.text_progress);
        (cw, ch, bg_tf, fg_tf)
    };

    // 100% GPU-accelerated 2-layer draw!
    src.draw_gpu_layer(src.bg_texture, w, h, bg_tf);
    src.draw_gpu_layer(src.fg_texture, w, h, fg_tf);
}

// ============================================================================
// OBS Module Exports
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn obs_module_set_pointer(module: *mut obs_module_t) {
    MODULE_PTR = module;
}

#[no_mangle]
pub unsafe extern "C" fn obs_module_ver() -> u32 {
    LIBOBS_API_VER_32
}

#[no_mangle]
pub unsafe extern "C" fn obs_module_name() -> *const c_char {
    b"Lower Third\0".as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn obs_module_description() -> *const c_char {
    b"Native OBS Lower Third source with GPU-accelerated animations, dynamic canvas, SSE OBS Dock, and auto-color templates.\0"
        .as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn obs_module_load() -> bool {
    if init_obs_api().is_err() {
        return false;
    }
    let _ = init_obs_frontend_api();
    if !gdiplus_ffi::startup() {
        return false;
    }

    let info = obs_source_info {
        id: b"native_lower_third_source\0".as_ptr() as *const c_char,
        type_: OBS_SOURCE_TYPE_INPUT,
        output_flags: OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW,
        get_name: Some(lt_get_name),
        create: Some(lt_create),
        destroy: Some(lt_destroy),
        get_width: Some(lt_get_width),
        get_height: Some(lt_get_height),
        get_defaults: Some(lt_get_defaults),
        get_properties: Some(lt_get_properties),
        update: Some(lt_update),
        activate: Some(lt_show),
        deactivate: None,
        show: Some(lt_show),
        hide: Some(lt_hide),
        video_tick: Some(lt_video_tick),
        video_render: Some(lt_video_render),
        filter_video: std::ptr::null(),
        filter_audio: std::ptr::null(),
        enum_active_sources: std::ptr::null(),
        save: std::ptr::null(),
        load: std::ptr::null(),
        mouse_click: std::ptr::null(),
        mouse_move: std::ptr::null(),
        mouse_wheel: std::ptr::null(),
        focus: std::ptr::null(),
        key_click: std::ptr::null(),
        filter_remove: std::ptr::null(),
        type_data: std::ptr::null_mut(),
        free_type_data: std::ptr::null(),
        audio_render: std::ptr::null(),
        enum_all_sources: std::ptr::null(),
        transition_start: std::ptr::null(),
        transition_stop: std::ptr::null(),
        get_defaults2: std::ptr::null(),
        get_properties2: std::ptr::null(),
        audio_mix: std::ptr::null(),
        icon_type: OBS_ICON_TYPE_TEXT,
        media_play_pause: None,
        media_restart: None,
        media_stop: None,
        media_next: None,
        media_previous: None,
        media_get_duration: None,
        media_get_time: None,
        media_set_time: None,
        media_get_state: None,
    };

    (obs().obs_register_source_s)(&info, std::mem::size_of::<obs_source_info>());
    dock_server::start();
    (obs().blog)(
        LOG_INFO,
        b"[obs-lower-third] Native Lower Third plugin (GPU 2-layer + dynamic canvas + SSE Dock) loaded (v0.7.0)\0"
            .as_ptr() as *const c_char,
    );
    true
}

#[no_mangle]
pub unsafe extern "C" fn obs_module_unload() {
    dock_server::stop();
    notify_state_changed();
    gdiplus_ffi::shutdown();
}
