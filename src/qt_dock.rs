#![allow(non_snake_case, dead_code)]

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::rc::Rc;
use std::sync::atomic::AtomicI32;
use std::sync::OnceLock;

use crate::obs_ffi::init_obs_frontend_api;
use crate::{
    current_state_version, dock_action_add, dock_action_hide, dock_action_open_props,
    dock_action_select, dock_action_show, dock_action_step, dock_get_snapshot, SourceSnapshot,
};

pub const DOCK_ID: &[u8] = b"obs_lower_third_native_dock\0";
pub const DOCK_TITLE: &[u8] = b"Lower Third Control\0";

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleA(lpModuleName: *const c_char) -> *mut c_void;
    fn LoadLibraryA(lpLibFileName: *const c_char) -> *mut c_void;
    fn GetProcAddress(hModule: *mut c_void, lpProcName: *const c_char) -> *mut c_void;
}

#[repr(C)]
struct QStringBuf([usize; 3]);

#[repr(C)]
struct QByteArrayBuf([usize; 3]);

#[repr(C)]
struct QVariantBuf([usize; 4]);

#[repr(C)]
struct QConnectionBuf([usize; 1]);

#[repr(C)]
struct RustSlotObject {
    m_ref: AtomicI32,
    m_impl: unsafe extern "C" fn(c_int, *mut c_void, *mut c_void, *mut *mut c_void, *mut bool),
    callback: Box<dyn FnMut()>,
}

unsafe extern "C" fn rust_slot_impl(
    which: c_int,
    this_: *mut c_void,
    _receiver: *mut c_void,
    _args: *mut *mut c_void,
    ret: *mut bool,
) {
    match which {
        0 => {
            // QSlotObjectBase::Destroy
            let _ = Box::from_raw(this_ as *mut RustSlotObject);
        }
        1 => {
            // QSlotObjectBase::Call
            let obj = &mut *(this_ as *mut RustSlotObject);
            (obj.callback)();
        }
        2 => {
            // QSlotObjectBase::Compare
            if !ret.is_null() {
                *ret = false;
            }
        }
        _ => {}
    }
}

struct QtApi {
    op_new: unsafe extern "C" fn(usize) -> *mut c_void,

    // QString / QByteArray / QVariant / QObject
    qstring_from_utf8: unsafe extern "C" fn(*mut QStringBuf, *const c_char, isize) -> *mut QStringBuf,
    qstring_dtor: unsafe extern "C" fn(*mut QStringBuf),
    qstring_to_utf8: unsafe extern "C" fn(*const QStringBuf, *mut QByteArrayBuf) -> *mut QByteArrayBuf,
    qbytearray_const_data: unsafe extern "C" fn(*const QByteArrayBuf) -> *const c_char,
    qbytearray_dtor: unsafe extern "C" fn(*mut QByteArrayBuf),
    qvariant_ctor: unsafe extern "C" fn(*mut QVariantBuf) -> *mut QVariantBuf,
    qvariant_dtor: unsafe extern "C" fn(*mut QVariantBuf),
    qconnection_dtor: unsafe extern "C" fn(*mut QConnectionBuf),

    qobject_connect_impl: unsafe extern "C" fn(
        *mut QConnectionBuf,
        *const c_void,
        *const *mut c_void,
        *const c_void,
        *mut *mut c_void,
        *mut c_void,
        c_int,
        *const c_int,
        *const c_void,
    ) -> *mut QConnectionBuf,
    qobject_block_signals: unsafe extern "C" fn(*mut c_void, bool) -> bool,

    // QTimer
    qtimer_ctor: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    qtimer_start: unsafe extern "C" fn(*mut c_void, c_int),
    qtimer_stop: unsafe extern "C" fn(*mut c_void),
    qtimer_sig_timeout: *mut c_void,
    qtimer_meta: *const c_void,

    // QWidget / Layouts
    qwidget_ctor: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int) -> *mut c_void,
    qwidget_set_layout: unsafe extern "C" fn(*mut c_void, *mut c_void),
    qwidget_set_visible: unsafe extern "C" fn(*mut c_void, bool),
    qwidget_set_tooltip: unsafe extern "C" fn(*mut c_void, *const QStringBuf),
    qwidget_set_focus: unsafe extern "C" fn(*mut c_void),
    qvbox_ctor: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    qhbox_ctor: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    qbox_add_widget: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int),
    qbox_add_layout: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int),
    qlayout_set_margins: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int),
    qbox_set_spacing: unsafe extern "C" fn(*mut c_void, c_int),

    // QPushButton / QAbstractButton
    qpushbutton_ctor: unsafe extern "C" fn(*mut c_void, *const QStringBuf, *mut c_void) -> *mut c_void,
    qbutton_set_text: unsafe extern "C" fn(*mut c_void, *const QStringBuf),
    qbutton_set_checkable: unsafe extern "C" fn(*mut c_void, bool),
    qbutton_set_checked: unsafe extern "C" fn(*mut c_void, bool),
    qbutton_sig_clicked: *mut c_void,
    qbutton_meta: *const c_void,

    // QComboBox
    qcombobox_ctor: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    qcombobox_clear: unsafe extern "C" fn(*mut c_void),
    qcombobox_add_item: unsafe extern "C" fn(*mut c_void, *const QStringBuf, *const QVariantBuf),
    qcombobox_current_index: unsafe extern "C" fn(*const c_void) -> c_int,
    qcombobox_set_current_index: unsafe extern "C" fn(*mut c_void, c_int),
    qcombobox_sig_activated: *mut c_void,
    qcombobox_meta: *const c_void,

    // QLabel
    qlabel_ctor: unsafe extern "C" fn(*mut c_void, *const QStringBuf, *mut c_void, c_int) -> *mut c_void,
    qlabel_set_text: unsafe extern "C" fn(*mut c_void, *const QStringBuf),

    // QLineEdit
    qlineedit_ctor: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void,
    qlineedit_text: unsafe extern "C" fn(*const c_void, *mut QStringBuf) -> *mut QStringBuf,
    qlineedit_clear: unsafe extern "C" fn(*mut c_void),
    qlineedit_set_placeholder: unsafe extern "C" fn(*mut c_void, *const QStringBuf),
}

unsafe impl Sync for QtApi {}
unsafe impl Send for QtApi {}

static QT_API: OnceLock<QtApi> = OnceLock::new();

macro_rules! load_qt {
    ($h:expr, $sym:literal) => {{
        let p = GetProcAddress($h, concat!($sym, "\0").as_ptr() as *const c_char);
        if p.is_null() {
            return None;
        }
        std::mem::transmute(p)
    }};
}

fn init_qt_api() -> Option<&'static QtApi> {
    if let Some(api) = QT_API.get() {
        return Some(api);
    }
    unsafe {
        let mut h_core = GetModuleHandleA(b"Qt6Core.dll\0".as_ptr() as *const c_char);
        if h_core.is_null() {
            h_core = LoadLibraryA(b"Qt6Core.dll\0".as_ptr() as *const c_char);
        }
        let mut h_widgets = GetModuleHandleA(b"Qt6Widgets.dll\0".as_ptr() as *const c_char);
        if h_widgets.is_null() {
            h_widgets = LoadLibraryA(b"Qt6Widgets.dll\0".as_ptr() as *const c_char);
        }
        let mut h_crt = GetModuleHandleA(b"vcruntime140.dll\0".as_ptr() as *const c_char);
        if h_crt.is_null() {
            h_crt = LoadLibraryA(b"vcruntime140.dll\0".as_ptr() as *const c_char);
        }
        if h_core.is_null() || h_widgets.is_null() || h_crt.is_null() {
            return None;
        }

        let op_new_ptr = GetProcAddress(h_crt, b"??2@YAPEAX_K@Z\0".as_ptr() as *const c_char);
        let op_new: unsafe extern "C" fn(usize) -> *mut c_void = if !op_new_ptr.is_null() {
            std::mem::transmute(op_new_ptr)
        } else {
            let h_ucrt = GetModuleHandleA(b"ucrtbase.dll\0".as_ptr() as *const c_char);
            let m = GetProcAddress(h_ucrt, b"malloc\0".as_ptr() as *const c_char);
            if m.is_null() {
                return None;
            }
            std::mem::transmute(m)
        };

        let api = QtApi {
            op_new,
            qstring_from_utf8: load_qt!(h_core, "?fromUtf8@QString@@SA?AV1@PEBD_J@Z"),
            qstring_dtor: load_qt!(h_core, "??1QString@@QEAA@XZ"),
            qstring_to_utf8: load_qt!(h_core, "?toUtf8@QString@@QEGBA?AVQByteArray@@XZ"),
            qbytearray_const_data: load_qt!(h_core, "?constData@QByteArray@@QEBAPEBDXZ"),
            qbytearray_dtor: load_qt!(h_core, "??1QByteArray@@QEAA@XZ"),
            qvariant_ctor: load_qt!(h_core, "??0QVariant@@QEAA@XZ"),
            qvariant_dtor: load_qt!(h_core, "??1QVariant@@QEAA@XZ"),
            qconnection_dtor: load_qt!(h_core, "??1Connection@QMetaObject@@QEAA@XZ"),
            qobject_connect_impl: load_qt!(
                h_core,
                "?connectImpl@QObject@@CA?AVConnection@QMetaObject@@PEBV1@PEAPEAX01PEAVQSlotObjectBase@QtPrivate@@W4ConnectionType@Qt@@PEBHPEBU3@@Z"
            ),
            qobject_block_signals: load_qt!(h_core, "?blockSignals@QObject@@QEAA_N_N@Z"),

            qtimer_ctor: load_qt!(h_core, "??0QTimer@@QEAA@PEAVQObject@@@Z"),
            qtimer_start: load_qt!(h_core, "?start@QTimer@@QEAAXH@Z"),
            qtimer_stop: load_qt!(h_core, "?stop@QTimer@@QEAAXXZ"),
            qtimer_sig_timeout: GetProcAddress(h_core, b"?timeout@QTimer@@QEAAXUQPrivateSignal@1@@Z\0".as_ptr() as *const c_char),
            qtimer_meta: GetProcAddress(h_core, b"?staticMetaObject@QTimer@@2UQMetaObject@@B\0".as_ptr() as *const c_char),

            qwidget_ctor: load_qt!(h_widgets, "??0QWidget@@QEAA@PEAV0@V?$QFlags@W4WindowType@Qt@@@@@Z"),
            qwidget_set_layout: load_qt!(h_widgets, "?setLayout@QWidget@@QEAAXPEAVQLayout@@@Z"),
            qwidget_set_visible: load_qt!(h_widgets, "?setVisible@QWidget@@UEAAX_N@Z"),
            qwidget_set_tooltip: load_qt!(h_widgets, "?setToolTip@QWidget@@QEAAXAEBVQString@@@Z"),
            qwidget_set_focus: load_qt!(h_widgets, "?setFocus@QWidget@@QEAAXXZ"),
            qvbox_ctor: load_qt!(h_widgets, "??0QVBoxLayout@@QEAA@PEAVQWidget@@@Z"),
            qhbox_ctor: load_qt!(h_widgets, "??0QHBoxLayout@@QEAA@XZ"),
            qbox_add_widget: load_qt!(h_widgets, "?addWidget@QBoxLayout@@QEAAXPEAVQWidget@@HV?$QFlags@W4AlignmentFlag@Qt@@@@@Z"),
            qbox_add_layout: load_qt!(h_widgets, "?addLayout@QBoxLayout@@QEAAXPEAVQLayout@@H@Z"),
            qlayout_set_margins: load_qt!(h_widgets, "?setContentsMargins@QLayout@@QEAAXHHHH@Z"),
            qbox_set_spacing: load_qt!(h_widgets, "?setSpacing@QBoxLayout@@UEAAXH@Z"),

            qpushbutton_ctor: load_qt!(h_widgets, "??0QPushButton@@QEAA@AEBVQString@@PEAVQWidget@@@Z"),
            qbutton_set_text: load_qt!(h_widgets, "?setText@QAbstractButton@@QEAAXAEBVQString@@@Z"),
            qbutton_set_checkable: load_qt!(h_widgets, "?setCheckable@QAbstractButton@@QEAAX_N@Z"),
            qbutton_set_checked: load_qt!(h_widgets, "?setChecked@QAbstractButton@@QEAAX_N@Z"),
            qbutton_sig_clicked: GetProcAddress(h_widgets, b"?clicked@QAbstractButton@@QEAAX_N@Z\0".as_ptr() as *const c_char),
            qbutton_meta: GetProcAddress(h_widgets, b"?staticMetaObject@QAbstractButton@@2UQMetaObject@@B\0".as_ptr() as *const c_char),

            qcombobox_ctor: load_qt!(h_widgets, "??0QComboBox@@QEAA@PEAVQWidget@@@Z"),
            qcombobox_clear: load_qt!(h_widgets, "?clear@QComboBox@@QEAAXXZ"),
            qcombobox_add_item: load_qt!(h_widgets, "?addItem@QComboBox@@QEAAXAEBVQString@@AEBVQVariant@@@Z"),
            qcombobox_current_index: load_qt!(h_widgets, "?currentIndex@QComboBox@@QEBAHXZ"),
            qcombobox_set_current_index: load_qt!(h_widgets, "?setCurrentIndex@QComboBox@@QEAAXH@Z"),
            qcombobox_sig_activated: GetProcAddress(h_widgets, b"?activated@QComboBox@@QEAAXH@Z\0".as_ptr() as *const c_char),
            qcombobox_meta: GetProcAddress(h_widgets, b"?staticMetaObject@QComboBox@@2UQMetaObject@@B\0".as_ptr() as *const c_char),

            qlabel_ctor: load_qt!(h_widgets, "??0QLabel@@QEAA@AEBVQString@@PEAVQWidget@@V?$QFlags@W4WindowType@Qt@@@@@Z"),
            qlabel_set_text: load_qt!(h_widgets, "?setText@QLabel@@QEAAXAEBVQString@@@Z"),

            qlineedit_ctor: load_qt!(h_widgets, "??0QLineEdit@@QEAA@PEAVQWidget@@@Z"),
            qlineedit_text: load_qt!(h_widgets, "?text@QLineEdit@@QEBA?AVQString@@XZ"),
            qlineedit_clear: load_qt!(h_widgets, "?clear@QLineEdit@@QEAAXXZ"),
            qlineedit_set_placeholder: load_qt!(h_widgets, "?setPlaceholderText@QLineEdit@@QEAAXAEBVQString@@@Z"),
        };

        if api.qtimer_sig_timeout.is_null()
            || api.qtimer_meta.is_null()
            || api.qbutton_sig_clicked.is_null()
            || api.qbutton_meta.is_null()
            || api.qcombobox_sig_activated.is_null()
            || api.qcombobox_meta.is_null()
        {
            return None;
        }

        let _ = QT_API.set(api);
        QT_API.get()
    }
}

unsafe fn qt_alloc(api: &QtApi) -> *mut c_void {
    let ptr = (api.op_new)(256);
    if !ptr.is_null() {
        std::ptr::write_bytes(ptr as *mut u8, 0, 256);
    }
    ptr
}

struct QStr<'a>(&'a QtApi, QStringBuf);
impl<'a> QStr<'a> {
    unsafe fn new(api: &'a QtApi, s: &str) -> Self {
        let mut buf = QStringBuf([0; 3]);
        (api.qstring_from_utf8)(&mut buf, s.as_ptr() as *const c_char, s.len() as isize);
        Self(api, buf)
    }
}
impl Drop for QStr<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.qstring_dtor)(&mut self.1) }
    }
}

unsafe fn read_line_edit(api: &QtApi, le: *const c_void) -> String {
    let mut qs = QStringBuf([0; 3]);
    (api.qlineedit_text)(le, &mut qs);
    let mut ba = QByteArrayBuf([0; 3]);
    (api.qstring_to_utf8)(&qs, &mut ba);
    let cptr = (api.qbytearray_const_data)(&ba);
    let out = if cptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(cptr).to_string_lossy().into_owned()
    };
    (api.qbytearray_dtor)(&mut ba);
    (api.qstring_dtor)(&mut qs);
    out
}

unsafe fn connect_qt<F: FnMut() + 'static>(
    api: &QtApi,
    sender: *const c_void,
    sig_ptr: *mut c_void,
    sender_meta: *const c_void,
    receiver: *const c_void,
    f: F,
) -> bool {
    let slot = Box::into_raw(Box::new(RustSlotObject {
        m_ref: AtomicI32::new(1),
        m_impl: rust_slot_impl,
        callback: Box::new(f),
    }));
    // MSVC pointer-to-member for QWidget-derived classes (multiple inheritance: QObject + QPaintDevice)
    // is 16 bytes {code_ptr, this_adjustment}. Qt compares the FULL PMF, so pass both words (adj = 0).
    let mut sig: [*mut c_void; 2] = [sig_ptr, std::ptr::null_mut()];
    let mut conn = QConnectionBuf([0; 1]);
    (api.qobject_connect_impl)(
        &mut conn,
        sender,
        sig.as_mut_ptr(),
        receiver,
        std::ptr::null_mut(),
        slot as *mut c_void,
        0, // Qt::AutoConnection
        std::ptr::null(),
        sender_meta,
    );
    let ok = conn.0[0] != 0;
    (api.qconnection_dtor)(&mut conn);
    ok
}

struct DockUiState {
    api: &'static QtApi,
    empty_label: *mut c_void,
    main_panel: *mut c_void,
    single_src_label: *mut c_void,
    src_combo: *mut c_void,
    speaker_combo: *mut c_void,
    toggle_btn: *mut c_void,
    add_panel: *mut c_void,
    name_edit: *mut c_void,
    role_edit: *mut c_void,

    sources: Vec<SourceSnapshot>,
    selected_id: usize,
    last_version: u64,
    last_src_sig: String,
    last_spk_sig: String,
    add_open: bool,
}

impl DockUiState {
    fn active_source(&mut self) -> Option<&SourceSnapshot> {
        if self.sources.is_empty() {
            return None;
        }
        if !self.sources.iter().any(|s| s.id == self.selected_id) {
            self.selected_id = self.sources[0].id;
        }
        self.sources.iter().find(|s| s.id == self.selected_id)
    }

    unsafe fn refresh(&mut self, force: bool) {
        let ver = current_state_version();
        if !force && ver == self.last_version {
            return;
        }
        self.last_version = ver;
        self.sources = dock_get_snapshot();

        let api = self.api;
        if self.sources.is_empty() {
            (api.qwidget_set_visible)(self.empty_label, true);
            (api.qwidget_set_visible)(self.main_panel, false);
            return;
        }
        (api.qwidget_set_visible)(self.empty_label, false);
        (api.qwidget_set_visible)(self.main_panel, true);

        let multi = self.sources.len() > 1;
        let active_idx = self
            .sources
            .iter()
            .position(|s| s.id == self.selected_id)
            .unwrap_or(0);
        self.selected_id = self.sources[active_idx].id;

        if multi {
            (api.qwidget_set_visible)(self.single_src_label, false);
            (api.qwidget_set_visible)(self.src_combo, true);
            let src_sig: String = self
                .sources
                .iter()
                .map(|s| format!("{}:{}|", s.id, s.name))
                .collect();
            if src_sig != self.last_src_sig {
                self.last_src_sig = src_sig;
                (api.qobject_block_signals)(self.src_combo, true);
                (api.qcombobox_clear)(self.src_combo);
                let mut var = QVariantBuf([0; 4]);
                (api.qvariant_ctor)(&mut var);
                for s in &self.sources {
                    let qs = QStr::new(api, &s.name);
                    (api.qcombobox_add_item)(self.src_combo, &qs.1, &var);
                }
                (api.qvariant_dtor)(&mut var);
                (api.qobject_block_signals)(self.src_combo, false);
            }
            (api.qobject_block_signals)(self.src_combo, true);
            (api.qcombobox_set_current_index)(self.src_combo, active_idx as c_int);
            (api.qobject_block_signals)(self.src_combo, false);
        } else {
            (api.qwidget_set_visible)(self.src_combo, false);
            (api.qwidget_set_visible)(self.single_src_label, true);
            let label = QStr::new(api, &self.sources[0].name);
            (api.qlabel_set_text)(self.single_src_label, &label.1);
        }

        let src = &self.sources[active_idx];
        let spk_sig: String = format!(
            "{}::{}",
            src.id,
            src.speakers
                .iter()
                .enumerate()
                .map(|(i, (n, r))| format!("{}:{}|{}\n", i + 1, n, r))
                .collect::<String>()
        );
        if spk_sig != self.last_spk_sig {
            self.last_spk_sig = spk_sig;
            (api.qobject_block_signals)(self.speaker_combo, true);
            (api.qcombobox_clear)(self.speaker_combo);
            let mut var = QVariantBuf([0; 4]);
            (api.qvariant_ctor)(&mut var);
            for (i, (n, r)) in src.speakers.iter().enumerate() {
                let text = if r.is_empty() {
                    format!("{}. {}", i + 1, n)
                } else {
                    format!("{}. {} — {}", i + 1, n, r)
                };
                let qs = QStr::new(api, &text);
                (api.qcombobox_add_item)(self.speaker_combo, &qs.1, &var);
            }
            (api.qvariant_dtor)(&mut var);
            (api.qobject_block_signals)(self.speaker_combo, false);
        }

        let spk_idx = (src.active_slot - 1).clamp(0, (src.speakers.len().saturating_sub(1)) as i64) as c_int;
        (api.qobject_block_signals)(self.speaker_combo, true);
        (api.qcombobox_set_current_index)(self.speaker_combo, spk_idx);
        (api.qobject_block_signals)(self.speaker_combo, false);

        // Native OBS checkable button automatically inherits OBS Light/Dark active theme!
        (api.qobject_block_signals)(self.toggle_btn, true);
        if src.showing {
            (api.qbutton_set_checked)(self.toggle_btn, true);
            let t = QStr::new(api, "■  Hide (ON AIR)");
            (api.qbutton_set_text)(self.toggle_btn, &t.1);
        } else {
            (api.qbutton_set_checked)(self.toggle_btn, false);
            let t = QStr::new(api, "▶  Show");
            (api.qbutton_set_text)(self.toggle_btn, &t.1);
        }
        (api.qobject_block_signals)(self.toggle_btn, false);
    }
}

/// Build the pure native Qt6 QWidget tree for the OBS Dock.
/// Returns the root `QWidget*` (owned by OBS after `obs_frontend_add_dock_by_id`).
unsafe fn build_dock_widget(api: &'static QtApi) -> *mut c_void {
    let root = qt_alloc(api);
    (api.qwidget_ctor)(root, std::ptr::null_mut(), 0);

    let root_layout = qt_alloc(api);
    (api.qvbox_ctor)(root_layout, root);
    (api.qlayout_set_margins)(root_layout, 8, 8, 8, 8);
    (api.qbox_set_spacing)(root_layout, 6);

    // Empty state label
    let empty_text = QStr::new(api, "Belum ada source Lower Third.\nKlik '+' di panel Sources -> Lower Third.");
    let empty_label = qt_alloc(api);
    (api.qlabel_ctor)(empty_label, &empty_text.1, root, 0);
    (api.qbox_add_widget)(root_layout, empty_label, 0, 0);

    // Main controls container
    let main_panel = qt_alloc(api);
    (api.qwidget_ctor)(main_panel, root, 0);
    let main_layout = qt_alloc(api);
    (api.qvbox_ctor)(main_layout, main_panel);
    (api.qlayout_set_margins)(main_layout, 0, 0, 0, 0);
    (api.qbox_set_spacing)(main_layout, 6);

    // Row 1: Header (Source label/combo + Properties button)
    let hdr_row = qt_alloc(api);
    (api.qhbox_ctor)(hdr_row);
    (api.qbox_set_spacing)(hdr_row, 6);

    let single_src_txt = QStr::new(api, "Lower Third");
    let single_src_label = qt_alloc(api);
    (api.qlabel_ctor)(single_src_label, &single_src_txt.1, main_panel, 0);
    (api.qbox_add_widget)(hdr_row, single_src_label, 1, 0);

    let src_combo = qt_alloc(api);
    (api.qcombobox_ctor)(src_combo, main_panel);
    (api.qwidget_set_visible)(src_combo, false);
    (api.qbox_add_widget)(hdr_row, src_combo, 1, 0);

    let props_txt = QStr::new(api, "⚙");
    let props_btn = qt_alloc(api);
    (api.qpushbutton_ctor)(props_btn, &props_txt.1, main_panel);
    let props_tip = QStr::new(api, "Open Lower Third Properties");
    (api.qwidget_set_tooltip)(props_btn, &props_tip.1);
    (api.qbox_add_widget)(hdr_row, props_btn, 0, 0);

    (api.qbox_add_layout)(main_layout, hdr_row, 0);

    // Row 2: Speaker Dropdown
    let speaker_combo = qt_alloc(api);
    (api.qcombobox_ctor)(speaker_combo, main_panel);
    (api.qbox_add_widget)(main_layout, speaker_combo, 0, 0);

    // Row 3: [ ◀ ] [ ▶ Show / ■ Hide ] [ ▶ ]
    let act_row = qt_alloc(api);
    (api.qhbox_ctor)(act_row);
    (api.qbox_set_spacing)(act_row, 6);

    let prev_txt = QStr::new(api, "◀");
    let prev_btn = qt_alloc(api);
    (api.qpushbutton_ctor)(prev_btn, &prev_txt.1, main_panel);
    let prev_tip = QStr::new(api, "Previous Speaker");
    (api.qwidget_set_tooltip)(prev_btn, &prev_tip.1);
    (api.qbox_add_widget)(act_row, prev_btn, 0, 0);

    let toggle_txt = QStr::new(api, "▶  Show");
    let toggle_btn = qt_alloc(api);
    (api.qpushbutton_ctor)(toggle_btn, &toggle_txt.1, main_panel);
    (api.qbutton_set_checkable)(toggle_btn, true);
    (api.qbox_add_widget)(act_row, toggle_btn, 1, 0);

    let next_txt = QStr::new(api, "▶");
    let next_btn = qt_alloc(api);
    (api.qpushbutton_ctor)(next_btn, &next_txt.1, main_panel);
    let next_tip = QStr::new(api, "Next Speaker");
    (api.qwidget_set_tooltip)(next_btn, &next_tip.1);
    (api.qbox_add_widget)(act_row, next_btn, 0, 0);

    (api.qbox_add_layout)(main_layout, act_row, 0);

    // Row 4: Quick Add Speaker toggle button
    let add_toggle_txt = QStr::new(api, "+ Quick Add Speaker");
    let add_toggle_btn = qt_alloc(api);
    (api.qpushbutton_ctor)(add_toggle_btn, &add_toggle_txt.1, main_panel);
    (api.qbox_add_widget)(main_layout, add_toggle_btn, 0, 0);

    // Row 5: Collapsible Quick Add form
    let add_panel = qt_alloc(api);
    (api.qwidget_ctor)(add_panel, main_panel, 0);
    let add_layout = qt_alloc(api);
    (api.qvbox_ctor)(add_layout, add_panel);
    (api.qlayout_set_margins)(add_layout, 0, 4, 0, 0);
    (api.qbox_set_spacing)(add_layout, 4);

    let name_edit = qt_alloc(api);
    (api.qlineedit_ctor)(name_edit, add_panel);
    let name_ph = QStr::new(api, "Speaker Name");
    (api.qlineedit_set_placeholder)(name_edit, &name_ph.1);
    (api.qbox_add_widget)(add_layout, name_edit, 0, 0);

    let role_edit = qt_alloc(api);
    (api.qlineedit_ctor)(role_edit, add_panel);
    let role_ph = QStr::new(api, "Role / Subtitle (optional)");
    (api.qlineedit_set_placeholder)(role_edit, &role_ph.1);
    (api.qbox_add_widget)(add_layout, role_edit, 0, 0);

    let add_btns = qt_alloc(api);
    (api.qhbox_ctor)(add_btns);
    (api.qbox_set_spacing)(add_btns, 6);

    let cancel_txt = QStr::new(api, "Cancel");
    let cancel_btn = qt_alloc(api);
    (api.qpushbutton_ctor)(cancel_btn, &cancel_txt.1, add_panel);
    (api.qbox_add_widget)(add_btns, cancel_btn, 1, 0);

    let confirm_txt = QStr::new(api, "Add & Select");
    let confirm_btn = qt_alloc(api);
    (api.qpushbutton_ctor)(confirm_btn, &confirm_txt.1, add_panel);
    (api.qbox_add_widget)(add_btns, confirm_btn, 1, 0);

    (api.qbox_add_layout)(add_layout, add_btns, 0);
    (api.qwidget_set_visible)(add_panel, false);
    (api.qbox_add_widget)(main_layout, add_panel, 0, 0);

    (api.qbox_add_widget)(root_layout, main_panel, 0, 0);

    let state = Rc::new(RefCell::new(DockUiState {
        api,
        empty_label,
        main_panel,
        single_src_label,
        src_combo,
        speaker_combo,
        toggle_btn,
        add_panel,
        name_edit,
        role_edit,
        sources: Vec::new(),
        selected_id: 0,
        last_version: u64::MAX,
        last_src_sig: String::new(),
        last_spk_sig: String::new(),
        add_open: false,
    }));

    // Initial sync
    state.borrow_mut().refresh(true);

    // Wire Qt Signals (all parented to `root` so Qt cleanly frees every closure on Dock destroy!)
    {
        let st = Rc::clone(&state);
        connect_qt(api, src_combo, api.qcombobox_sig_activated, api.qcombobox_meta, root, move || {
            let mut s = st.borrow_mut();
            let idx = (api.qcombobox_current_index)(s.src_combo);
            if idx >= 0 && (idx as usize) < s.sources.len() {
                s.selected_id = s.sources[idx as usize].id;
                s.last_spk_sig.clear();
                s.refresh(true);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        connect_qt(api, speaker_combo, api.qcombobox_sig_activated, api.qcombobox_meta, root, move || {
            let (idx, id) = {
                let s = st.borrow();
                ((api.qcombobox_current_index)(s.speaker_combo), s.selected_id)
            };
            if idx >= 0 {
                dock_action_select(id, (idx + 1) as i64);
                st.borrow_mut().refresh(true);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        connect_qt(api, toggle_btn, api.qbutton_sig_clicked, api.qbutton_meta, root, move || {
            let (id, showing) = {
                let mut s = st.borrow_mut();
                match s.active_source() {
                    Some(src) => (src.id, src.showing),
                    None => return,
                }
            };
            if showing {
                dock_action_hide(id);
            } else {
                dock_action_show(id);
            }
            st.borrow_mut().refresh(true);
        });
    }
    {
        let st = Rc::clone(&state);
        connect_qt(api, prev_btn, api.qbutton_sig_clicked, api.qbutton_meta, root, move || {
            let id = st.borrow().selected_id;
            dock_action_step(id, -1);
            st.borrow_mut().refresh(true);
        });
    }
    {
        let st = Rc::clone(&state);
        connect_qt(api, next_btn, api.qbutton_sig_clicked, api.qbutton_meta, root, move || {
            let id = st.borrow().selected_id;
            dock_action_step(id, 1);
            st.borrow_mut().refresh(true);
        });
    }
    {
        let st = Rc::clone(&state);
        connect_qt(api, props_btn, api.qbutton_sig_clicked, api.qbutton_meta, root, move || {
            let id = st.borrow().selected_id;
            dock_action_open_props(id);
        });
    }
    {
        let st = Rc::clone(&state);
        connect_qt(api, add_toggle_btn, api.qbutton_sig_clicked, api.qbutton_meta, root, move || {
            let mut s = st.borrow_mut();
            s.add_open = !s.add_open;
            (api.qwidget_set_visible)(s.add_panel, s.add_open);
            if s.add_open {
                (api.qwidget_set_focus)(s.name_edit);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        connect_qt(api, cancel_btn, api.qbutton_sig_clicked, api.qbutton_meta, root, move || {
            let mut s = st.borrow_mut();
            s.add_open = false;
            (api.qwidget_set_visible)(s.add_panel, false);
        });
    }
    {
        let st = Rc::clone(&state);
        connect_qt(api, confirm_btn, api.qbutton_sig_clicked, api.qbutton_meta, root, move || {
            let (id, name, role) = {
                let s = st.borrow();
                (
                    s.selected_id,
                    read_line_edit(api, s.name_edit).trim().to_string(),
                    read_line_edit(api, s.role_edit).trim().to_string(),
                )
            };
            if !name.is_empty() {
                dock_action_add(id, &name, &role);
                let mut s = st.borrow_mut();
                (api.qlineedit_clear)(s.name_edit);
                (api.qlineedit_clear)(s.role_edit);
                s.add_open = false;
                (api.qwidget_set_visible)(s.add_panel, false);
                s.refresh(true);
            }
        });
    }

    // Ultra-lightweight 200ms in-memory AtomicU64 version check timer (zero disk/network I/O)
    let timer = qt_alloc(api);
    (api.qtimer_ctor)(timer, root);
    {
        let st = Rc::clone(&state);
        connect_qt(api, timer, api.qtimer_sig_timeout, api.qtimer_meta, root, move || {
            st.borrow_mut().refresh(false);
        });
    }
    (api.qtimer_start)(timer, 200);

    root
}

/// Register the pure native Qt6 Dock directly inside OBS Studio (`View / Docks -> Lower Third Control`).
pub fn register_native_dock() -> bool {
    let Some(fe) = init_obs_frontend_api() else {
        return false;
    };
    let Some(api) = init_qt_api() else {
        return false;
    };
    unsafe {
        let widget = build_dock_widget(api);
        if widget.is_null() {
            return false;
        }
        (fe.obs_frontend_add_dock_by_id)(
            DOCK_ID.as_ptr() as *const c_char,
            DOCK_TITLE.as_ptr() as *const c_char,
            widget,
        )
    }
}

pub fn unregister_native_dock() {
    if let Some(fe) = init_obs_frontend_api() {
        unsafe {
            (fe.obs_frontend_remove_dock)(DOCK_ID.as_ptr() as *const c_char);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[link(name = "kernel32")]
    extern "system" {
        fn SetDllDirectoryA(lpPathName: *const c_char) -> i32;
    }

    #[test]
    fn test_native_qt6_dock_widget_and_signals() {
        unsafe {
            // Point DLL & Qt platform plugin search to OBS Studio's real Qt6 6.11.1 binaries
            std::env::set_var("QT_PLUGIN_PATH", r"C:\Program Files\obs-studio\bin\64bit");
            let obs_bin = b"C:\\Program Files\\obs-studio\\bin\\64bit\0";
            SetDllDirectoryA(obs_bin.as_ptr() as *const c_char);

            let Some(api) = init_qt_api() else {
                panic!("Failed to load OBS Qt6Core.dll / Qt6Widgets.dll symbols!");
            };

            let h_widgets = GetModuleHandleA(b"Qt6Widgets.dll\0".as_ptr() as *const c_char);
            let qapp_ctor_p = GetProcAddress(
                h_widgets,
                b"??0QApplication@@QEAA@AEAHPEAPEADH@Z\0".as_ptr() as *const c_char,
            );
            let qbtn_click_p = GetProcAddress(
                h_widgets,
                b"?click@QAbstractButton@@QEAAXXZ\0".as_ptr() as *const c_char,
            );
            let qle_set_text_p = GetProcAddress(
                h_widgets,
                b"?setText@QLineEdit@@QEAAXAEBVQString@@@Z\0".as_ptr() as *const c_char,
            );
            let qwidget_dtor_p = GetProcAddress(
                h_widgets,
                b"??1QWidget@@UEAA@XZ\0".as_ptr() as *const c_char,
            );
            assert!(!qapp_ctor_p.is_null(), "QApplication ctor missing");
            assert!(!qbtn_click_p.is_null(), "QAbstractButton::click missing");
            assert!(!qle_set_text_p.is_null(), "QLineEdit::setText missing");
            assert!(!qwidget_dtor_p.is_null(), "QWidget dtor missing");

            let qapp_ctor: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut *mut c_char, c_int) -> *mut c_void =
                std::mem::transmute(qapp_ctor_p);
            let qbtn_click: unsafe extern "C" fn(*mut c_void) = std::mem::transmute(qbtn_click_p);
            let qle_set_text: unsafe extern "C" fn(*mut c_void, *const QStringBuf) =
                std::mem::transmute(qle_set_text_p);
            let qwidget_dtor: unsafe extern "C" fn(*mut c_void) = std::mem::transmute(qwidget_dtor_p);

            // Create QApplication
            let mut arg0 = b"test.exe\0".to_vec();
            let mut argv = [arg0.as_mut_ptr() as *mut c_char, std::ptr::null_mut()];
            let mut argc: c_int = 1;
            let qapp = qt_alloc(api);
            qapp_ctor(qapp, &mut argc, argv.as_mut_ptr(), 0x060B01);

            // 1. Test QLineEdit setText -> read_line_edit roundtrip (verifies QString/QByteArray sret ABI!)
            let le = qt_alloc(api);
            (api.qlineedit_ctor)(le, std::ptr::null_mut());
            let sample = QStr::new(api, "Wafi Pratama • Host");
            qle_set_text(le, &sample.1);
            assert_eq!(read_line_edit(api, le), "Wafi Pratama • Host");
            qwidget_dtor(le);

            // 2. Test QPushButton, QComboBox, and QTimer connections with dirty stack!
            let _dirty = [0xDEAD_BEEF_usize; 32];
            std::hint::black_box(&_dirty);

            let btn_txt = QStr::new(api, "Show");
            let btn = qt_alloc(api);
            (api.qpushbutton_ctor)(btn, &btn_txt.1, std::ptr::null_mut());
            static FIRED: AtomicBool = AtomicBool::new(false);
            assert!(
                connect_qt(api, btn, api.qbutton_sig_clicked, api.qbutton_meta, btn, || {
                    FIRED.store(true, Ordering::SeqCst);
                }),
                "QAbstractButton::clicked connection failed"
            );
            qbtn_click(btn);
            assert!(FIRED.load(Ordering::SeqCst), "Qt6 signal callback should have fired!");
            qwidget_dtor(btn);

            let combo = qt_alloc(api);
            (api.qcombobox_ctor)(combo, std::ptr::null_mut());
            assert!(
                connect_qt(api, combo, api.qcombobox_sig_activated, api.qcombobox_meta, combo, || {}),
                "QComboBox::activated connection failed"
            );
            qwidget_dtor(combo);

            // 3. Build full native dock widget tree & verify zero crash on construction + destruction!
            let dock_root = build_dock_widget(api);
            assert!(!dock_root.is_null());
            qwidget_dtor(dock_root);
        }
    }
}
