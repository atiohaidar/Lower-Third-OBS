#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{c_char, c_double, c_float, c_int, c_void, CStr};
use std::sync::OnceLock;

// Opaque OBS types
pub type obs_module_t = c_void;
pub type obs_source_t = c_void;
pub type obs_data_t = c_void;
pub type obs_properties_t = c_void;
pub type obs_property_t = c_void;
pub type gs_effect_t = c_void;
pub type gs_technique_t = c_void;
pub type gs_eparam_t = c_void;
pub type gs_texture_t = c_void;

// Constants from libobs
pub const LIBOBS_API_VER_32: u32 = (32 << 24) | (0 << 16) | 0;

pub const OBS_SOURCE_TYPE_INPUT: u32 = 0;
pub const OBS_SOURCE_VIDEO: u32 = 1 << 0;
pub const OBS_SOURCE_CUSTOM_DRAW: u32 = 1 << 3;
pub const OBS_SOURCE_CONTROLLABLE_MEDIA: u32 = 1 << 13;

pub const OBS_ICON_TYPE_TEXT: u32 = 10;

pub const OBS_MEDIA_STATE_NONE: u32 = 0;
pub const OBS_MEDIA_STATE_PLAYING: u32 = 1;
pub const OBS_MEDIA_STATE_PAUSED: u32 = 4;
pub const OBS_MEDIA_STATE_STOPPED: u32 = 5;
pub const OBS_MEDIA_STATE_ENDED: u32 = 6;

pub const OBS_TEXT_DEFAULT: u32 = 0;
pub const OBS_TEXT_MULTILINE: u32 = 2;
pub const OBS_COMBO_FORMAT_INT: u32 = 1;
pub const OBS_COMBO_FORMAT_STRING: u32 = 3;
pub const OBS_COMBO_TYPE_LIST: u32 = 2;
pub const OBS_PATH_FILE: u32 = 0;
pub const OBS_GROUP_NORMAL: u32 = 1;
pub const OBS_GROUP_CHECKABLE: u32 = 2;

pub const OBS_FONT_BOLD: i64 = 1 << 0;
pub const OBS_FONT_ITALIC: i64 = 1 << 1;
pub const OBS_FONT_UNDERLINE: i64 = 1 << 2;
pub const OBS_FONT_STRIKEOUT: i64 = 1 << 3;

pub const GS_BGRA: u32 = 5;
pub const GS_DYNAMIC: u32 = 1 << 1;

pub const LOG_INFO: c_int = 300;
pub const LOG_WARNING: c_int = 200;
pub const LOG_ERROR: c_int = 100;

pub type obs_scene_t = c_void;
pub type obs_sceneitem_t = c_void;
pub type obs_task_t = unsafe extern "C" fn(param: *mut c_void);
pub type obs_scene_enum_cb =
    unsafe extern "C" fn(scene: *mut obs_scene_t, item: *mut obs_sceneitem_t, param: *mut c_void) -> bool;

pub const OBS_TASK_UI: u32 = 0;

pub type obs_hotkey_id = usize;
pub type obs_hotkey_t = c_void;
pub type obs_hotkey_func =
    unsafe extern "C" fn(data: *mut c_void, id: obs_hotkey_id, hotkey: *mut obs_hotkey_t, pressed: bool);

pub type obs_property_clicked_t =
    unsafe extern "C" fn(props: *mut obs_properties_t, property: *mut obs_property_t, data: *mut c_void) -> bool;

pub type obs_property_modified_t =
    unsafe extern "C" fn(props: *mut obs_properties_t, property: *mut obs_property_t, settings: *mut obs_data_t) -> bool;

/// Prefix of `struct obs_source_info` from libobs/obs-source.h through media controls (OBS 32 ABI)
#[repr(C)]
pub struct obs_source_info {
    pub id: *const c_char,
    pub type_: u32,
    pub output_flags: u32,
    pub get_name: Option<unsafe extern "C" fn(type_data: *mut c_void) -> *const c_char>,
    pub create: Option<unsafe extern "C" fn(settings: *mut obs_data_t, source: *mut obs_source_t) -> *mut c_void>,
    pub destroy: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub get_width: Option<unsafe extern "C" fn(data: *mut c_void) -> u32>,
    pub get_height: Option<unsafe extern "C" fn(data: *mut c_void) -> u32>,
    pub get_defaults: Option<unsafe extern "C" fn(settings: *mut obs_data_t)>,
    pub get_properties: Option<unsafe extern "C" fn(data: *mut c_void) -> *mut obs_properties_t>,
    pub update: Option<unsafe extern "C" fn(data: *mut c_void, settings: *mut obs_data_t)>,
    pub activate: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub deactivate: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub show: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub hide: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub video_tick: Option<unsafe extern "C" fn(data: *mut c_void, seconds: c_float)>,
    pub video_render: Option<unsafe extern "C" fn(data: *mut c_void, effect: *mut gs_effect_t)>,
    pub filter_video: *const c_void,
    pub filter_audio: *const c_void,
    pub enum_active_sources: *const c_void,
    pub save: *const c_void,
    pub load: *const c_void,
    pub mouse_click: *const c_void,
    pub mouse_move: *const c_void,
    pub mouse_wheel: *const c_void,
    pub focus: *const c_void,
    pub key_click: *const c_void,
    pub filter_remove: *const c_void,
    pub type_data: *mut c_void,
    pub free_type_data: *const c_void,
    pub audio_render: *const c_void,
    pub enum_all_sources: *const c_void,
    pub transition_start: *const c_void,
    pub transition_stop: *const c_void,
    pub get_defaults2: *const c_void,
    pub get_properties2: *const c_void,
    pub audio_mix: *const c_void,
    pub icon_type: u32,
    pub media_play_pause: Option<unsafe extern "C" fn(data: *mut c_void, pause: bool)>,
    pub media_restart: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub media_stop: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub media_next: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub media_previous: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub media_get_duration: Option<unsafe extern "C" fn(data: *mut c_void) -> i64>,
    pub media_get_time: Option<unsafe extern "C" fn(data: *mut c_void) -> i64>,
    pub media_set_time: Option<unsafe extern "C" fn(data: *mut c_void, milliseconds: i64)>,
    pub media_get_state: Option<unsafe extern "C" fn(data: *mut c_void) -> u32>,
}

// Win32 kernel32 dynamic loader
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleA(lpModuleName: *const c_char) -> *mut c_void;
    fn GetProcAddress(hModule: *mut c_void, lpProcName: *const c_char) -> *mut c_void;
}

pub struct ObsApi {
    pub obs_register_source_s: unsafe extern "C" fn(*const obs_source_info, usize),

    pub obs_properties_create: unsafe extern "C" fn() -> *mut obs_properties_t,
    pub obs_properties_add_text:
        unsafe extern "C" fn(*mut obs_properties_t, *const c_char, *const c_char, u32) -> *mut obs_property_t,
    pub obs_properties_add_list:
        unsafe extern "C" fn(*mut obs_properties_t, *const c_char, *const c_char, u32, u32) -> *mut obs_property_t,
    pub obs_property_list_add_string:
        unsafe extern "C" fn(*mut obs_property_t, *const c_char, *const c_char) -> usize,
    pub obs_property_list_add_int:
        unsafe extern "C" fn(*mut obs_property_t, *const c_char, i64) -> usize,
    pub obs_property_list_clear: unsafe extern "C" fn(*mut obs_property_t),
    pub obs_properties_add_color_alpha:
        unsafe extern "C" fn(*mut obs_properties_t, *const c_char, *const c_char) -> *mut obs_property_t,
    pub obs_properties_add_color:
        unsafe extern "C" fn(*mut obs_properties_t, *const c_char, *const c_char) -> *mut obs_property_t,
    pub obs_properties_add_font:
        unsafe extern "C" fn(*mut obs_properties_t, *const c_char, *const c_char) -> *mut obs_property_t,
    pub obs_properties_add_path: unsafe extern "C" fn(
        *mut obs_properties_t,
        *const c_char,
        *const c_char,
        u32,
        *const c_char,
        *const c_char,
    ) -> *mut obs_property_t,
    pub obs_properties_add_bool:
        unsafe extern "C" fn(*mut obs_properties_t, *const c_char, *const c_char) -> *mut obs_property_t,
    pub obs_properties_add_int_slider: unsafe extern "C" fn(
        *mut obs_properties_t,
        *const c_char,
        *const c_char,
        c_int,
        c_int,
        c_int,
    ) -> *mut obs_property_t,
    pub obs_properties_add_float_slider: unsafe extern "C" fn(
        *mut obs_properties_t,
        *const c_char,
        *const c_char,
        c_double,
        c_double,
        c_double,
    ) -> *mut obs_property_t,
    pub obs_properties_add_group: unsafe extern "C" fn(
        *mut obs_properties_t,
        *const c_char,
        *const c_char,
        u32,
        *mut obs_properties_t,
    ) -> *mut obs_property_t,
    pub obs_properties_add_button: unsafe extern "C" fn(
        *mut obs_properties_t,
        *const c_char,
        *const c_char,
        obs_property_clicked_t,
    ) -> *mut obs_property_t,
    pub obs_property_set_modified_callback:
        unsafe extern "C" fn(*mut obs_property_t, obs_property_modified_t),
    pub obs_property_set_visible: unsafe extern "C" fn(*mut obs_property_t, bool),
    pub obs_properties_get:
        unsafe extern "C" fn(*mut obs_properties_t, *const c_char) -> *mut obs_property_t,

    pub obs_data_create: unsafe extern "C" fn() -> *mut obs_data_t,
    pub obs_data_release: unsafe extern "C" fn(*mut obs_data_t),
    pub obs_data_set_default_string: unsafe extern "C" fn(*mut obs_data_t, *const c_char, *const c_char),
    pub obs_data_set_default_int: unsafe extern "C" fn(*mut obs_data_t, *const c_char, i64),
    pub obs_data_set_default_double: unsafe extern "C" fn(*mut obs_data_t, *const c_char, c_double),
    pub obs_data_set_default_bool: unsafe extern "C" fn(*mut obs_data_t, *const c_char, bool),
    pub obs_data_set_default_obj: unsafe extern "C" fn(*mut obs_data_t, *const c_char, *mut obs_data_t),
    pub obs_data_set_string: unsafe extern "C" fn(*mut obs_data_t, *const c_char, *const c_char),
    pub obs_data_set_int: unsafe extern "C" fn(*mut obs_data_t, *const c_char, i64),

    pub obs_data_get_string: unsafe extern "C" fn(*mut obs_data_t, *const c_char) -> *const c_char,
    pub obs_data_get_int: unsafe extern "C" fn(*mut obs_data_t, *const c_char) -> i64,
    pub obs_data_get_double: unsafe extern "C" fn(*mut obs_data_t, *const c_char) -> c_double,
    pub obs_data_get_bool: unsafe extern "C" fn(*mut obs_data_t, *const c_char) -> bool,
    pub obs_data_get_obj: unsafe extern "C" fn(*mut obs_data_t, *const c_char) -> *mut obs_data_t,

    pub obs_enter_graphics: unsafe extern "C" fn(),
    pub obs_leave_graphics: unsafe extern "C" fn(),
    pub gs_texture_create:
        unsafe extern "C" fn(u32, u32, u32, u32, *const *const u8, u32) -> *mut gs_texture_t,
    pub gs_texture_destroy: unsafe extern "C" fn(*mut gs_texture_t),
    pub gs_texture_set_image: unsafe extern "C" fn(*mut gs_texture_t, *const u8, u32, bool),
    pub gs_effect_create:
        unsafe extern "C" fn(*const c_char, *const c_char, *mut *mut c_char) -> *mut gs_effect_t,
    pub gs_effect_destroy: unsafe extern "C" fn(*mut gs_effect_t),
    pub gs_effect_get_technique:
        unsafe extern "C" fn(*const gs_effect_t, *const c_char) -> *mut gs_technique_t,
    pub gs_technique_begin: unsafe extern "C" fn(*mut gs_technique_t) -> usize,
    pub gs_technique_begin_pass: unsafe extern "C" fn(*mut gs_technique_t, usize) -> bool,
    pub gs_technique_end_pass: unsafe extern "C" fn(*mut gs_technique_t),
    pub gs_technique_end: unsafe extern "C" fn(*mut gs_technique_t),
    pub gs_effect_get_param_by_name:
        unsafe extern "C" fn(*const gs_effect_t, *const c_char) -> *mut gs_eparam_t,
    pub gs_effect_set_texture: unsafe extern "C" fn(*mut gs_eparam_t, *mut gs_texture_t),
    pub gs_effect_set_float: unsafe extern "C" fn(*mut gs_eparam_t, c_float),
    pub gs_draw_sprite: unsafe extern "C" fn(*mut gs_texture_t, u32, u32, u32),
    pub gs_matrix_push: unsafe extern "C" fn(),
    pub gs_matrix_pop: unsafe extern "C" fn(),
    pub gs_matrix_translate3f: unsafe extern "C" fn(c_float, c_float, c_float),
    pub gs_matrix_scale3f: unsafe extern "C" fn(c_float, c_float, c_float),
    pub obs_source_draw: unsafe extern "C" fn(*mut gs_texture_t, c_int, c_int, u32, u32, bool),
    pub obs_source_get_settings: unsafe extern "C" fn(*mut obs_source_t) -> *mut obs_data_t,
    pub obs_source_get_name: unsafe extern "C" fn(*const obs_source_t) -> *const c_char,
    pub obs_source_get_ref: unsafe extern "C" fn(*mut obs_source_t) -> *mut obs_source_t,
    pub obs_source_release: unsafe extern "C" fn(*mut obs_source_t),
    pub obs_source_update: unsafe extern "C" fn(*mut obs_source_t, *mut obs_data_t),
    pub obs_source_update_properties: unsafe extern "C" fn(*mut obs_source_t),
    pub obs_scene_from_source: unsafe extern "C" fn(*const obs_source_t) -> *mut obs_scene_t,
    pub obs_scene_enum_items: unsafe extern "C" fn(*mut obs_scene_t, obs_scene_enum_cb, *mut c_void),
    pub obs_sceneitem_get_source: unsafe extern "C" fn(*const obs_sceneitem_t) -> *mut obs_source_t,
    pub obs_sceneitem_visible: unsafe extern "C" fn(*const obs_sceneitem_t) -> bool,
    pub obs_sceneitem_set_visible: unsafe extern "C" fn(*mut obs_sceneitem_t, bool) -> bool,
    pub obs_sceneitem_is_group: unsafe extern "C" fn(*const obs_sceneitem_t) -> bool,
    pub obs_sceneitem_group_enum_items: unsafe extern "C" fn(*mut obs_sceneitem_t, obs_scene_enum_cb, *mut c_void),
    pub obs_queue_task: unsafe extern "C" fn(u32, obs_task_t, *mut c_void, bool),
    pub obs_source_media_started: unsafe extern "C" fn(*mut obs_source_t),
    pub obs_source_media_ended: unsafe extern "C" fn(*mut obs_source_t),
    pub obs_hotkey_register_source: unsafe extern "C" fn(
        *mut obs_source_t,
        *const c_char,
        *const c_char,
        obs_hotkey_func,
        *mut c_void,
    ) -> obs_hotkey_id,
    pub obs_hotkey_unregister: unsafe extern "C" fn(obs_hotkey_id),

    pub blog: unsafe extern "C" fn(c_int, *const c_char, ...),
}

unsafe impl Sync for ObsApi {}
unsafe impl Send for ObsApi {}

static OBS_API: OnceLock<ObsApi> = OnceLock::new();

macro_rules! load_sym {
    ($mod_handle:expr, $name:literal) => {{
        let ptr = GetProcAddress($mod_handle, concat!($name, "\0").as_ptr() as *const c_char);
        if ptr.is_null() {
            return Err($name);
        }
        std::mem::transmute(ptr)
    }};
}

pub fn init_obs_api() -> Result<&'static ObsApi, &'static str> {
    if let Some(api) = OBS_API.get() {
        return Ok(api);
    }
    unsafe {
        let hmod = GetModuleHandleA(b"obs.dll\0".as_ptr() as *const c_char);
        if hmod.is_null() {
            return Err("obs.dll not loaded");
        }
        let api = ObsApi {
            obs_register_source_s: load_sym!(hmod, "obs_register_source_s"),
            obs_properties_create: load_sym!(hmod, "obs_properties_create"),
            obs_properties_add_text: load_sym!(hmod, "obs_properties_add_text"),
            obs_properties_add_list: load_sym!(hmod, "obs_properties_add_list"),
            obs_property_list_add_string: load_sym!(hmod, "obs_property_list_add_string"),
            obs_property_list_add_int: load_sym!(hmod, "obs_property_list_add_int"),
            obs_property_list_clear: load_sym!(hmod, "obs_property_list_clear"),
            obs_properties_add_color_alpha: load_sym!(hmod, "obs_properties_add_color_alpha"),
            obs_properties_add_color: load_sym!(hmod, "obs_properties_add_color"),
            obs_properties_add_font: load_sym!(hmod, "obs_properties_add_font"),
            obs_properties_add_path: load_sym!(hmod, "obs_properties_add_path"),
            obs_properties_add_bool: load_sym!(hmod, "obs_properties_add_bool"),
            obs_properties_add_int_slider: load_sym!(hmod, "obs_properties_add_int_slider"),
            obs_properties_add_float_slider: load_sym!(hmod, "obs_properties_add_float_slider"),
            obs_properties_add_group: load_sym!(hmod, "obs_properties_add_group"),
            obs_properties_add_button: load_sym!(hmod, "obs_properties_add_button"),
            obs_property_set_modified_callback: load_sym!(hmod, "obs_property_set_modified_callback"),
            obs_property_set_visible: load_sym!(hmod, "obs_property_set_visible"),
            obs_properties_get: load_sym!(hmod, "obs_properties_get"),
            obs_data_create: load_sym!(hmod, "obs_data_create"),
            obs_data_release: load_sym!(hmod, "obs_data_release"),
            obs_data_set_default_string: load_sym!(hmod, "obs_data_set_default_string"),
            obs_data_set_default_int: load_sym!(hmod, "obs_data_set_default_int"),
            obs_data_set_default_double: load_sym!(hmod, "obs_data_set_default_double"),
            obs_data_set_default_bool: load_sym!(hmod, "obs_data_set_default_bool"),
            obs_data_set_default_obj: load_sym!(hmod, "obs_data_set_default_obj"),
            obs_data_set_string: load_sym!(hmod, "obs_data_set_string"),
            obs_data_set_int: load_sym!(hmod, "obs_data_set_int"),
            obs_data_get_string: load_sym!(hmod, "obs_data_get_string"),
            obs_data_get_int: load_sym!(hmod, "obs_data_get_int"),
            obs_data_get_double: load_sym!(hmod, "obs_data_get_double"),
            obs_data_get_bool: load_sym!(hmod, "obs_data_get_bool"),
            obs_data_get_obj: load_sym!(hmod, "obs_data_get_obj"),
            obs_enter_graphics: load_sym!(hmod, "obs_enter_graphics"),
            obs_leave_graphics: load_sym!(hmod, "obs_leave_graphics"),
            gs_texture_create: load_sym!(hmod, "gs_texture_create"),
            gs_texture_destroy: load_sym!(hmod, "gs_texture_destroy"),
            gs_texture_set_image: load_sym!(hmod, "gs_texture_set_image"),
            gs_effect_create: load_sym!(hmod, "gs_effect_create"),
            gs_effect_destroy: load_sym!(hmod, "gs_effect_destroy"),
            gs_effect_get_technique: load_sym!(hmod, "gs_effect_get_technique"),
            gs_technique_begin: load_sym!(hmod, "gs_technique_begin"),
            gs_technique_begin_pass: load_sym!(hmod, "gs_technique_begin_pass"),
            gs_technique_end_pass: load_sym!(hmod, "gs_technique_end_pass"),
            gs_technique_end: load_sym!(hmod, "gs_technique_end"),
            gs_effect_get_param_by_name: load_sym!(hmod, "gs_effect_get_param_by_name"),
            gs_effect_set_texture: load_sym!(hmod, "gs_effect_set_texture"),
            gs_effect_set_float: load_sym!(hmod, "gs_effect_set_float"),
            gs_draw_sprite: load_sym!(hmod, "gs_draw_sprite"),
            gs_matrix_push: load_sym!(hmod, "gs_matrix_push"),
            gs_matrix_pop: load_sym!(hmod, "gs_matrix_pop"),
            gs_matrix_translate3f: load_sym!(hmod, "gs_matrix_translate3f"),
            gs_matrix_scale3f: load_sym!(hmod, "gs_matrix_scale3f"),
            obs_source_draw: load_sym!(hmod, "obs_source_draw"),
            obs_source_get_settings: load_sym!(hmod, "obs_source_get_settings"),
            obs_source_get_name: load_sym!(hmod, "obs_source_get_name"),
            obs_source_get_ref: load_sym!(hmod, "obs_source_get_ref"),
            obs_source_release: load_sym!(hmod, "obs_source_release"),
            obs_source_update: load_sym!(hmod, "obs_source_update"),
            obs_source_update_properties: load_sym!(hmod, "obs_source_update_properties"),
            obs_scene_from_source: load_sym!(hmod, "obs_scene_from_source"),
            obs_scene_enum_items: load_sym!(hmod, "obs_scene_enum_items"),
            obs_sceneitem_get_source: load_sym!(hmod, "obs_sceneitem_get_source"),
            obs_sceneitem_visible: load_sym!(hmod, "obs_sceneitem_visible"),
            obs_sceneitem_set_visible: load_sym!(hmod, "obs_sceneitem_set_visible"),
            obs_sceneitem_is_group: load_sym!(hmod, "obs_sceneitem_is_group"),
            obs_sceneitem_group_enum_items: load_sym!(hmod, "obs_sceneitem_group_enum_items"),
            obs_queue_task: load_sym!(hmod, "obs_queue_task"),
            obs_source_media_started: load_sym!(hmod, "obs_source_media_started"),
            obs_source_media_ended: load_sym!(hmod, "obs_source_media_ended"),
            obs_hotkey_register_source: load_sym!(hmod, "obs_hotkey_register_source"),
            obs_hotkey_unregister: load_sym!(hmod, "obs_hotkey_unregister"),
            blog: load_sym!(hmod, "blog"),
        };
        let _ = OBS_API.set(api);
        Ok(OBS_API.get().unwrap())
    }
}

#[inline]
pub fn obs() -> &'static ObsApi {
    OBS_API.get().expect("OBS API not initialized")
}

pub struct ObsFrontendApi {
    pub obs_frontend_get_current_scene: unsafe extern "C" fn() -> *mut obs_source_t,
    pub obs_frontend_get_current_preview_scene: unsafe extern "C" fn() -> *mut obs_source_t,
    pub obs_frontend_open_source_properties: unsafe extern "C" fn(*mut obs_source_t),
    pub obs_frontend_add_dock_by_id: unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void) -> bool,
    pub obs_frontend_remove_dock: unsafe extern "C" fn(*const c_char),
}

unsafe impl Sync for ObsFrontendApi {}
unsafe impl Send for ObsFrontendApi {}

static OBS_FRONTEND_API: OnceLock<ObsFrontendApi> = OnceLock::new();

pub fn init_obs_frontend_api() -> Option<&'static ObsFrontendApi> {
    if let Some(api) = OBS_FRONTEND_API.get() {
        return Some(api);
    }
    unsafe {
        let hmod = GetModuleHandleA(b"obs-frontend-api.dll\0".as_ptr() as *const c_char);
        if hmod.is_null() {
            return None;
        }
        let get_cur = GetProcAddress(hmod, b"obs_frontend_get_current_scene\0".as_ptr() as *const c_char);
        let get_prev = GetProcAddress(hmod, b"obs_frontend_get_current_preview_scene\0".as_ptr() as *const c_char);
        let open_props = GetProcAddress(hmod, b"obs_frontend_open_source_properties\0".as_ptr() as *const c_char);
        let add_dock = GetProcAddress(hmod, b"obs_frontend_add_dock_by_id\0".as_ptr() as *const c_char);
        let rem_dock = GetProcAddress(hmod, b"obs_frontend_remove_dock\0".as_ptr() as *const c_char);
        if get_cur.is_null() || get_prev.is_null() || open_props.is_null() || add_dock.is_null() || rem_dock.is_null() {
            return None;
        }
        let api = ObsFrontendApi {
            obs_frontend_get_current_scene: std::mem::transmute(get_cur),
            obs_frontend_get_current_preview_scene: std::mem::transmute(get_prev),
            obs_frontend_open_source_properties: std::mem::transmute(open_props),
            obs_frontend_add_dock_by_id: std::mem::transmute(add_dock),
            obs_frontend_remove_dock: std::mem::transmute(rem_dock),
        };
        let _ = OBS_FRONTEND_API.set(api);
        OBS_FRONTEND_API.get()
    }
}

unsafe extern "C" fn unhide_matching_item_cb(
    _scene: *mut obs_scene_t,
    item: *mut obs_sceneitem_t,
    param: *mut c_void,
) -> bool {
    let api = obs();
    let target = param as *mut obs_source_t;
    let item_src = (api.obs_sceneitem_get_source)(item);
    if item_src == target {
        if !(api.obs_sceneitem_visible)(item) {
            (api.obs_sceneitem_set_visible)(item, true);
        }
    } else if (api.obs_sceneitem_is_group)(item) {
        (api.obs_sceneitem_group_enum_items)(item, unhide_matching_item_cb, param);
    }
    true
}

/// Automatically turn ON the eye icon (visibility) for `target` in the current
/// Program scene and Studio Mode Preview scene so clicking "Show" in the Dock
/// always reveals the lower third even if the source was hidden!
pub unsafe fn ensure_source_visible_in_active_scenes(target: *mut obs_source_t) {
    if target.is_null() {
        return;
    }
    let Some(fe) = init_obs_frontend_api() else { return };
    let api = obs();

    let prog_src = (fe.obs_frontend_get_current_scene)();
    if !prog_src.is_null() {
        let scene = (api.obs_scene_from_source)(prog_src);
        if !scene.is_null() {
            (api.obs_scene_enum_items)(scene, unhide_matching_item_cb, target as *mut c_void);
        }
        (api.obs_source_release)(prog_src);
    }

    let prev_src = (fe.obs_frontend_get_current_preview_scene)();
    if !prev_src.is_null() {
        let scene = (api.obs_scene_from_source)(prev_src);
        if !scene.is_null() {
            (api.obs_scene_enum_items)(scene, unhide_matching_item_cb, target as *mut c_void);
        }
        (api.obs_source_release)(prev_src);
    }
}

unsafe extern "C" fn open_props_ui_task(param: *mut c_void) {
    let src = param as *mut obs_source_t;
    if src.is_null() {
        return;
    }
    if let Some(fe) = init_obs_frontend_api() {
        (fe.obs_frontend_open_source_properties)(src);
    }
    (obs().obs_source_release)(src);
}

pub unsafe fn open_source_properties_async(target: *mut obs_source_t) {
    if target.is_null() {
        return;
    }
    let ref_src = (obs().obs_source_get_ref)(target);
    if !ref_src.is_null() {
        (obs().obs_queue_task)(OBS_TASK_UI, open_props_ui_task, ref_src as *mut c_void, false);
    }
}

pub unsafe fn get_string(settings: *mut obs_data_t, key: &[u8]) -> String {
    let ptr = (obs().obs_data_get_string)(settings, key.as_ptr() as *const c_char);
    if ptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

/// Convert OBS color (0xAABBGGRR) to GDI+ ARGB (0xAARRGGBB).
#[inline]
pub fn obs_color_to_argb(c: u32, force_opaque: bool) -> u32 {
    let r = c & 0xFF;
    let g = (c >> 8) & 0xFF;
    let b = (c >> 16) & 0xFF;
    let a = if force_opaque { 0xFF } else { (c >> 24) & 0xFF };
    (a << 24) | (r << 16) | (g << 8) | b
}

#[inline]
pub fn apply_alpha(argb: u32, factor: f32) -> u32 {
    let a = ((argb >> 24) & 0xFF) as f32;
    let na = (a * factor.clamp(0.0, 1.0)).round() as u32;
    (na << 24) | (argb & 0x00FF_FFFF)
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn verify_obs_source_info_abi_offsets() {
        assert_eq!(offset_of!(obs_source_info, get_name), 16);
        assert_eq!(offset_of!(obs_source_info, video_render), 16 + 13 * 8);
        assert_eq!(offset_of!(obs_source_info, icon_type), 16 + 34 * 8);
        assert_eq!(offset_of!(obs_source_info, media_play_pause), 16 + 35 * 8);
        assert_eq!(offset_of!(obs_source_info, media_get_state), 16 + 43 * 8);
        assert_eq!(size_of::<obs_source_info>(), 368);
    }
}
