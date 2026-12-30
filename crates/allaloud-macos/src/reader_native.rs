//! Safe Rust bindings for the macOS scoped AX reader, strict AXObserver,
//! strict-voice generation-fenced AVSpeechSynthesizer driver, and
//! generation-stamped opt-in fail-open CGEventTap.
use crate::model;
use crate::speech_queue::{Message, Queue, Utterance};
use crate::tap_policy::TapPolicy;
use crate::text::{context_with_line, MAX_TEXT_UNITS};
use allaloud_core::event::{FocusEvent, TextContext};
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use xa11y_core::{ElementData, Role, Toggled};

/// Lightweight event-driven wakeup primitive shared between `AXObserver`,
/// `CGEventTap`, `AVSpeechSynthesizer` callbacks, and the runtime worker loop.
#[derive(Clone, Default)]
pub struct WakeSignal {
    inner: Arc<(Mutex<bool>, Condvar)>,
}

impl WakeSignal {
    pub fn new() -> Self {
        Self::default()
    }

    /// Non-blocking notify: sets dirty flag and wakes waiting worker immediately.
    pub fn notify(&self) {
        if let Ok(mut guard) = self.inner.0.try_lock() {
            *guard = true;
            self.inner.1.notify_one();
        } else {
            self.inner.1.notify_one();
        }
    }

    /// Blocking notify for command senders where immediate delivery is guaranteed.
    pub fn notify_guaranteed(&self) {
        let mut guard = match self.inner.0.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = true;
        self.inner.1.notify_one();
    }

    /// Wait up to `timeout` for a wakeup signal. Returns `true` if woken by an
    /// event before the timeout expired.
    pub fn wait_timeout(&self, timeout: Duration) -> bool {
        let mut guard = match self.inner.0.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if *guard {
            *guard = false;
            return true;
        }
        let (mut next, _) = match self.inner.1.wait_timeout(guard, timeout) {
            Ok(res) => res,
            Err(p) => p.into_inner(),
        };
        let woke = *next;
        *next = false;
        woke
    }
}

const MAX_META: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReaderError {
    PermissionDenied,
    Protected,
    WrongTarget,
    Stale,
    Oversize,
    Malformed,
    Unavailable,
    InvalidVoice,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoiceQuality {
    Default,
    Enhanced,
    Premium,
}

impl VoiceQuality {
    pub fn from_raw(code: u8) -> Self {
        match code {
            2 => Self::Enhanced,
            3 => Self::Premium,
            _ => Self::Default,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Enhanced => "enhanced",
            Self::Premium => "premium",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VoiceDescriptor {
    pub id: String,
    pub name: String,
    pub language: String,
    pub quality: VoiceQuality,
    pub verified_local: bool,
    pub is_novelty: bool,
    pub is_personal: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AxEventKind {
    FocusedUIElementChanged,
    FocusedWindowChanged,
    TitleChanged,
    SelectedTextChanged,
    ValueChanged,
    SelectedItemsChanged,
    MenuOpened,
    MenuClosed,
    MenuItemSelected,
    LiveRegionChanged,
    LoadComplete,
    LayoutChanged,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AxNotification {
    pub kind: AxEventKind,
    pub timestamp_ms: u64,
    pub sequence: u64,
}

#[derive(Clone, Debug)]
pub struct AppSnapshot {
    pub pid: i32,
    pub launch_epoch_ms: u64,
    pub element_hash: u64,
    pub is_protected: bool,
    pub app_name: Option<String>,
    pub window_title: Option<String>,
    pub role: String,
    pub subrole: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub enabled: bool,
    pub focused: bool,
    pub checked: Option<Toggled>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub in_menu_bar: bool,
    pub in_menu: bool,
    pub has_submenu: bool,
    pub in_web_area: bool,
    pub in_dialog: bool,
    pub ime_composing: bool,
    pub level: Option<u8>,
    pub pos_in_set: Option<usize>,
    pub size_of_set: Option<usize>,
    pub text: Option<TextContext>,
}

impl AppSnapshot {
    /// Numeric tri-state checked code (`0` off, `1` on, `2` mixed) for
    /// platform-neutral focus-signature change detection.
    pub fn checked_code(&self) -> Option<u8> {
        self.checked.map(|c| match c {
            Toggled::Off => 0,
            Toggled::On => 1,
            Toggled::Mixed => 2,
        })
    }

    /// Convert this native snapshot into a shared engine [`FocusEvent`] while
    /// enforcing defense-in-depth redaction for protected controls.
    pub fn to_focus_event(&self, window_generation: u64) -> FocusEvent {
        let xa_role = map_ax_role_with_subrole(&self.role, self.subrole.as_deref());
        let mut data = ElementData::for_role(xa_role);
        data.states.enabled = self.enabled;
        data.states.focused = self.focused;
        data.states.visible = true;
        data.states.password = self.is_protected;
        data.states.selected = self.selected.unwrap_or(false);
        data.states.checked = self.checked;
        if !self.is_protected {
            data.name = self.name.clone();
            data.description = self.description.clone();
        }
        let mut focus = model::focus(
            &data,
            self.pid,
            self.app_name.clone(),
            self.window_title.clone(),
            window_generation,
            self.is_protected,
        );
        focus.platform.window_id = Some(format!(
            "mac:{}:{}:{}",
            self.pid, window_generation, self.element_hash
        ));
        focus.states.expanded = self.expanded;
        if let (Some(pos), Some(size)) = (self.pos_in_set, self.size_of_set) {
            focus.item_index = Some(pos);
            focus.item_count = Some(size);
        }
        if let Some(lv) = self.level {
            focus.tree_level = Some(usize::from(lv));
        }
        if self.role == "AXOutline" {
            focus.role = allaloud_core::aom::Role::Tree;
        } else if self.role == "AXOutlineRow" {
            focus.role = allaloud_core::aom::Role::TreeItem;
        }
        focus.in_menu_bar = self.in_menu_bar || self.role == "AXMenuBarItem";
        focus.in_menu = self.in_menu || self.role == "AXMenuItem";
        focus.opens_menu = self.has_submenu;
        if self.role == "AXTextArea" {
            focus.multi_line = true;
        }
        if !self.is_protected {
            if focus.name.is_none() && self.role == "AXWindow" {
                focus.name = self.window_title.clone().or_else(|| self.app_name.clone());
            }
            focus.text = self.text.clone();
        } else {
            focus.content_denied = true;
            focus.text = None;
            focus.value = None;
        }
        focus
    }
}

pub fn map_ax_role_with_subrole(role: &str, subrole: Option<&str>) -> Role {
    if role == "AXRadioButton" && subrole == Some("AXTabButton") {
        return Role::Tab;
    }
    map_ax_role(role)
}

pub fn map_ax_role(role: &str) -> Role {
    match role {
        "AXApplication" => Role::Application,
        "AXWindow" => Role::Window,
        "AXSheet" | "AXDialog" => Role::Dialog,
        "AXPopUpButton" | "AXComboBox" => Role::ComboBox,
        "AXButton" | "AXMenuButton" | "AXDisclosureTriangle" => Role::Button,
        "AXCheckBox" => Role::CheckBox,
        "AXRadioButton" => Role::RadioButton,
        "AXTextField" | "AXSearchField" => Role::TextField,
        "AXTextArea" => Role::TextArea,
        "AXStaticText" => Role::StaticText,
        "AXList" | "AXOutline" => Role::List,
        "AXOutlineRow" | "AXRow" | "AXCell" => Role::ListItem,
        "AXLink" => Role::Link,
        "AXMenu" => Role::Menu,
        "AXMenuBar" => Role::MenuBar,
        "AXMenuItem" | "AXMenuBarItem" => Role::MenuItem,
        "AXTabGroup" => Role::TabGroup,
        "AXTable" => Role::Table,
        "AXSlider" => Role::Slider,
        "AXProgressIndicator" => Role::ProgressBar,
        "AXHeading" => Role::Heading,
        "AXWebArea" => Role::WebArea,
        "AXToolbar" => Role::Toolbar,
        "AXImage" => Role::Image,
        "AXGroup" => Role::Group,
        _ => Role::Unknown,
    }
}

#[repr(C)]
struct NativeReaderSnapshot {
    pid: i32,
    launch_epoch_ms: u64,
    element_hash: u64,
    is_protected: bool,
    has_text: bool,
    enabled: bool,
    focused: bool,
    checked: i8,
    selected: i8,
    expanded: i8,
    in_menu_bar: bool,
    in_menu: bool,
    has_submenu: bool,
    in_web_area: bool,
    in_dialog: bool,
    ime_composing: bool,
    level: u8,
    pos_in_set: u32,
    size_of_set: u32,
    app_name: [u16; MAX_META],
    app_name_len: usize,
    window_title: [u16; MAX_META],
    window_title_len: usize,
    role: [u16; MAX_META],
    role_len: usize,
    subrole: [u16; MAX_META],
    subrole_len: usize,
    name: [u16; MAX_META],
    name_len: usize,
    description: [u16; MAX_META],
    description_len: usize,
    text_units: [u16; MAX_TEXT_UNITS],
    text_count: usize,
    sel_start: usize,
    sel_length: usize,
    has_line: bool,
    line_start: usize,
    line_length: usize,
}

type ObserverCallback = extern "C" fn(u32, u64, *mut c_void);
type CtxDropCallback = extern "C" fn(*mut c_void);
type SpeechEventCallback = extern "C" fn(u32, u64, u64, u64, *mut c_void);
type VoiceEnumCallback =
    extern "C" fn(*const c_char, *const c_char, *const c_char, u8, bool, bool, bool, *mut c_void);
type TapKeyCallback = extern "C" fn(u16, u64, bool, bool, u32, *mut c_void) -> bool;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct RawBufferSynthResult {
    applied_rate: f32,
    applied_volume: f32,
    sample_rate: u32,
    pcm_frames: u64,
    pcm_bytes: u64,
    submit_us: u64,
    first_pcm_us: u64,
    first_output_buffer_us: u64,
    synth_us: u64,
    non_silent_frames: u64,
    rms_energy_milli: u32,
    chunks_delivered: u32,
    device_epoch: u64,
    completed: bool,
    cancelled: bool,
}

/// Native macOS `AVSpeechSynthesizer` silent-to-memory / isolated-capture
/// synthesis receipt (`-writeUtterance:toBufferCallback:`). Proves real voice
/// rendering, rate/volume readback, separated 5-stage timing, and non-silent
/// waveform energy without emitting audible sound.
#[derive(Clone, Debug, PartialEq)]
pub struct SilentBufferReceipt {
    pub voice_id: String,
    pub applied_rate_milli: u32,
    pub applied_volume_milli: u32,
    pub sample_rate: u32,
    pub pcm_frames: u64,
    pub pcm_bytes: u64,
    pub submit_us: u64,
    pub first_pcm_us: u64,
    pub first_output_buffer_us: u64,
    pub synth_us: u64,
    pub non_silent_frames: u64,
    pub rms_energy_milli: u32,
    pub chunks_delivered: u32,
    pub device_epoch: u64,
}

extern "C" {
    fn aa_macos_app_launch_epoch_ms(pid: i32) -> u64;
    fn aa_macos_is_pid_frontmost(expected_pid: i32) -> bool;
    fn aa_macos_frontmost_pid() -> i32;
    fn aa_macos_live_focus_identity(
        expected_pid: i32,
        expected_launch_ms: u64,
        out_element_hash: *mut u64,
    ) -> bool;
    fn aa_macos_scoped_read(
        pid: i32,
        expected_launch_ms: u64,
        require_foreground: bool,
        out: *mut NativeReaderSnapshot,
    ) -> i32;
    fn aa_macos_observer_start(
        pid: i32,
        cb: ObserverCallback,
        ctx_drop: CtxDropCallback,
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn aa_macos_observer_is_alive(handle: *mut c_void) -> bool;
    fn aa_macos_observer_stop(handle: *mut c_void) -> bool;
    fn aa_macos_voice_exists(voice_utf8: *const u8, voice_len: usize) -> bool;
    fn aa_macos_speech_create(cb: SpeechEventCallback, ctx: *mut c_void) -> *mut c_void;
    fn aa_macos_speech_speak(
        handle: *mut c_void,
        text_utf8: *const u8,
        text_len: usize,
        voice_utf8: *const u8,
        voice_len: usize,
        rate: f32,
        volume: f32,
        pitch: f32,
        interrupt: bool,
        generation: u64,
        mark: u64,
        out_applied_rate: *mut f32,
        out_applied_volume: *mut f32,
    ) -> bool;
    fn aa_macos_speech_stop(handle: *mut c_void) -> bool;
    fn aa_macos_speech_device_epoch(handle: *mut c_void) -> u64;
    fn aa_macos_speech_notify_device_change(handle: *mut c_void) -> bool;
    fn aa_macos_speech_suspend(handle: *mut c_void) -> bool;
    fn aa_macos_speech_resume(handle: *mut c_void) -> bool;
    fn aa_macos_speech_recover(handle: *mut c_void) -> bool;
    fn aa_macos_speech_synthesize_buffer(
        handle: *mut c_void,
        text_utf8: *const u8,
        text_len: usize,
        voice_utf8: *const u8,
        voice_len: usize,
        rate: f32,
        volume: f32,
        pitch: f32,
        interrupt: bool,
        timeout_ms: u32,
        out_res: *mut RawBufferSynthResult,
    ) -> bool;
    fn aa_macos_speech_is_speaking(handle: *mut c_void) -> bool;
    fn aa_macos_pump_runloop_ms(ms: u32);
    fn aa_macos_speech_destroy(handle: *mut c_void) -> bool;
    fn aa_macos_list_voices(cb: VoiceEnumCallback, ctx: *mut c_void);
    fn aa_macos_tap_start(
        cb: TapKeyCallback,
        ctx_drop: CtxDropCallback,
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn aa_macos_tap_is_alive(handle: *mut c_void) -> bool;
    fn aa_macos_tap_disable(handle: *mut c_void);
    fn aa_macos_tap_stop(handle: *mut c_void) -> bool;
    fn aa_macos_scoped_web_tree(
        pid: i32,
        expected_launch_ms: u64,
        require_foreground: bool,
        out_nodes: *mut RawCWebNode,
        max_nodes: usize,
        out_count: *mut usize,
        out_doc_hash: *mut u64,
    ) -> i32;
    fn aa_macos_enable_browser_ax(pid: i32) -> bool;
    fn aa_macos_scoped_press(pid: i32, expected_launch_ms: u64, target_element_hash: u64) -> bool;
    fn aa_macos_scoped_focus_element(
        pid: i32,
        expected_launch_ms: u64,
        target_element_hash: u64,
    ) -> bool;
    fn aa_macos_local_time(
        year_out: *mut i32,
        month_out: *mut u32,
        day_out: *mut u32,
        hour_out: *mut u32,
        minute_out: *mut u32,
        second_out: *mut u32,
    ) -> bool;
    fn aa_macos_review_clear();
    fn aa_macos_review_focused(
        pid: i32,
        expected_launch_ms: u64,
        require_foreground: bool,
        out: *mut RawCReviewNode,
    ) -> i32;
    fn aa_macos_review_step(
        pid: i32,
        expected_launch_ms: u64,
        require_foreground: bool,
        from_hash: u64,
        dir: u32,
        out: *mut RawCReviewNode,
    ) -> i32;
    fn aa_macos_review_activate(
        pid: i32,
        expected_launch_ms: u64,
        require_foreground: bool,
        target_hash: u64,
    ) -> i32;
}

const MAX_WEB_NODES: usize = 1024;

#[repr(C)]
struct RawCWebNode {
    parent_idx: i32,
    element_hash: u64,
    heading_level: u8,
    is_protected: bool,
    focused: bool,
    enabled: bool,
    checked: i8,
    selected: i8,
    expanded: i8,
    pressed: bool,
    is_modal: bool,
    live_politeness: u8,
    row_index: u32,
    col_index: u32,
    row_span: u16,
    col_span: u16,
    row_count: u32,
    col_count: u32,
    role: [u16; 128],
    role_len: usize,
    subrole: [u16; 128],
    subrole_len: usize,
    dom_id: [u16; 128],
    dom_id_len: usize,
    url: [u16; 256],
    url_len: usize,
    name: [u16; 512],
    name_len: usize,
    value: [u16; 512],
    value_len: usize,
}

impl Default for RawCWebNode {
    fn default() -> Self {
        Self {
            parent_idx: -1,
            element_hash: 0,
            heading_level: 0,
            is_protected: false,
            focused: false,
            enabled: true,
            checked: -1,
            selected: -1,
            expanded: -1,
            pressed: false,
            is_modal: false,
            live_politeness: 0,
            row_index: 0,
            col_index: 0,
            row_span: 0,
            col_span: 0,
            row_count: 0,
            col_count: 0,
            role: [0; 128],
            role_len: 0,
            subrole: [0; 128],
            subrole_len: 0,
            dom_id: [0; 128],
            dom_id_len: 0,
            url: [0; 256],
            url_len: 0,
            name: [0; 512],
            name_len: 0,
            value: [0; 512],
            value_len: 0,
        }
    }
}

#[repr(C)]
struct RawCReviewNode {
    element_hash: u64,
    is_protected: bool,
    enabled: bool,
    focused: bool,
    actionable: bool,
    has_children: bool,
    checked: i8,
    selected: i8,
    expanded: i8,
    pressed: bool,
    pos_in_set: u32,
    size_of_set: u32,
    role: [u16; 128],
    role_len: usize,
    subrole: [u16; 128],
    subrole_len: usize,
    name: [u16; MAX_META],
    name_len: usize,
    value: [u16; MAX_META],
    value_len: usize,
    description: [u16; MAX_META],
    description_len: usize,
}

impl Default for RawCReviewNode {
    fn default() -> Self {
        Self {
            element_hash: 0,
            is_protected: false,
            enabled: true,
            focused: false,
            actionable: false,
            has_children: false,
            checked: -1,
            selected: -1,
            expanded: -1,
            pressed: false,
            pos_in_set: 0,
            size_of_set: 0,
            role: [0; 128],
            role_len: 0,
            subrole: [0; 128],
            subrole_len: 0,
            name: [0; MAX_META],
            name_len: 0,
            value: [0; MAX_META],
            value_len: 0,
            description: [0; MAX_META],
            description_len: 0,
        }
    }
}

/// Verified, content-redacted snapshot of a target application's `AXWebArea`.
#[derive(Clone, Debug)]
pub struct WebTreeSnapshot {
    pub pid: i32,
    pub launch_epoch_ms: u64,
    pub doc_hash: u64,
    pub nodes: Vec<crate::web_tree::RawWebNode>,
}

/// Acquire a bounded, password-redacted `AXWebArea` tree from `pid`.
pub fn scoped_web_tree(
    pid: i32,
    expected_launch_ms: u64,
    require_foreground: bool,
) -> Result<WebTreeSnapshot, ReaderError> {
    if pid <= 0 {
        return Err(ReaderError::WrongTarget);
    }
    let mut raw: Vec<RawCWebNode> = (0..MAX_WEB_NODES).map(|_| RawCWebNode::default()).collect();
    let mut count: usize = 0;
    let mut doc_hash: u64 = 0;
    // SAFETY: `raw` is heap-allocated with length MAX_WEB_NODES; out pointers are valid.
    let status = unsafe {
        aa_macos_scoped_web_tree(
            pid,
            expected_launch_ms,
            require_foreground,
            raw.as_mut_ptr(),
            raw.len(),
            &mut count,
            &mut doc_hash,
        )
    };
    match status {
        0 => {}
        1 => return Err(ReaderError::PermissionDenied),
        2 => return Err(ReaderError::Protected),
        3 => return Err(ReaderError::WrongTarget),
        4 => return Err(ReaderError::Stale),
        5 => return Err(ReaderError::Oversize),
        6 => return Err(ReaderError::Malformed),
        8 => return Err(ReaderError::InvalidVoice),
        _ => return Err(ReaderError::Unavailable),
    }
    let actual_count = count.min(raw.len());
    let mut nodes = Vec::with_capacity(actual_count);
    for item in raw.iter().take(actual_count) {
        let parent_idx = usize::try_from(item.parent_idx).ok();
        let role = decode_utf16_opt(&item.role, item.role_len).unwrap_or_default();
        let subrole = decode_utf16_opt(&item.subrole, item.subrole_len);
        let name = if item.is_protected {
            None
        } else {
            decode_utf16_opt(&item.name, item.name_len)
        };
        let value = if item.is_protected {
            None
        } else {
            decode_utf16_opt(&item.value, item.value_len)
        };
        let dom_id = if item.is_protected {
            None
        } else {
            decode_utf16_opt(&item.dom_id, item.dom_id_len)
        };
        let url = if item.is_protected {
            None
        } else {
            decode_utf16_opt(&item.url, item.url_len)
        };
        nodes.push(crate::web_tree::RawWebNode {
            parent_idx,
            element_hash: item.element_hash,
            role,
            subrole,
            heading_level: item.heading_level,
            is_protected: item.is_protected,
            focused: item.focused,
            enabled: item.enabled,
            checked: match item.checked {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            selected: match item.selected {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            expanded: match item.expanded {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            pressed: !item.is_protected && item.pressed,
            is_modal: !item.is_protected && item.is_modal,
            live_politeness: if item.is_protected {
                0
            } else {
                item.live_politeness
            },
            row_index: if item.is_protected { 0 } else { item.row_index },
            col_index: if item.is_protected { 0 } else { item.col_index },
            row_span: if item.is_protected { 0 } else { item.row_span },
            col_span: if item.is_protected { 0 } else { item.col_span },
            row_count: if item.is_protected { 0 } else { item.row_count },
            col_count: if item.is_protected { 0 } else { item.col_count },
            dom_id,
            url,
            name,
            value,
        });
    }
    Ok(WebTreeSnapshot {
        pid,
        launch_epoch_ms: expected_launch_ms,
        doc_hash,
        nodes,
    })
}

/// Enable opt-in browser accessibility (`AXManualAccessibility`) on a
/// Chromium/Electron process so `AXWebArea` exposes semantic web content.
pub fn enable_browser_ax(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: bounded 100 ms read/write AX attribute on target pid.
    unsafe { aa_macos_enable_browser_ax(pid) }
}

/// Perform a scoped, target-verified `AXPress` on a non-protected web element.
pub fn scoped_press(pid: i32, expected_launch_ms: u64, element_hash: u64) -> bool {
    if pid <= 0 || expected_launch_ms == 0 || element_hash == 0 {
        return false;
    }
    // SAFETY: synchronous FFI call bounded to 500 ms with live foreground/incarnation revalidation.
    unsafe { aa_macos_scoped_press(pid, expected_launch_ms, element_hash) }
}

/// Move keyboard focus semantically (`AXFocused = true`) onto a non-protected
/// web control (such as an `<input>` when entering Forms mode from Browse mode).
pub fn scoped_focus_element(pid: i32, expected_launch_ms: u64, element_hash: u64) -> bool {
    if pid <= 0 || expected_launch_ms == 0 || element_hash == 0 {
        return false;
    }
    // SAFETY: synchronous FFI call bounded to 500 ms with live foreground/incarnation revalidation.
    unsafe { aa_macos_scoped_focus_element(pid, expected_launch_ms, element_hash) }
}

/// macOS local wall-clock implementation backed by POSIX `localtime_r`.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacClock;

impl allaloud_core::clock::Clock for MacClock {
    fn now(&self) -> allaloud_core::clock::LocalDateTime {
        let (mut y, mut mo, mut d, mut h, mut mi, mut s) = (1970i32, 1u32, 1u32, 0u32, 0u32, 0u32);
        // SAFETY: valid stack out-pointers; `localtime_r` is thread-safe.
        if unsafe { aa_macos_local_time(&mut y, &mut mo, &mut d, &mut h, &mut mi, &mut s) } {
            allaloud_core::clock::LocalDateTime {
                year: y,
                month: mo,
                day: d,
                hour: h,
                minute: mi,
                second: s,
            }
        } else {
            allaloud_core::clock::LocalDateTime::from_unix_ms(0, 0)
        }
    }

    fn formats(&self) -> allaloud_core::clock::LocaleFormats {
        allaloud_core::clock::LocaleFormats::en_us()
    }
}

/// Clear the single cached native AX review handle.
pub fn review_clear() {
    // SAFETY: mutex-protected release in Objective-C.
    unsafe { aa_macos_review_clear() }
}

fn convert_raw_review_node(
    pid: u32,
    launch_epoch_ms: u64,
    raw: &RawCReviewNode,
) -> allaloud_runtime::object_review::ReviewObject {
    let role_str = decode_utf16_opt(&raw.role, raw.role_len).unwrap_or_default();
    let subrole = decode_utf16_opt(&raw.subrole, raw.subrole_len);
    let role = crate::web_tree::map_ax_web_role(&role_str, subrole.as_deref(), 0, None);
    let states = allaloud_core::aom::NodeStates {
        focused: raw.focused,
        disabled: !raw.enabled,
        checked: match raw.checked {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        selected: match raw.selected {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        expanded: match raw.expanded {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        pressed: !raw.is_protected && raw.pressed,
        ..allaloud_core::aom::NodeStates::default()
    };
    let pos = (raw.pos_in_set > 0 && raw.size_of_set > 0)
        .then_some((raw.pos_in_set as usize, raw.size_of_set as usize));
    allaloud_runtime::object_review::ReviewObject {
        id: allaloud_runtime::object_review::ReviewObjectId {
            app_pid: pid,
            launch_epoch_ms,
            native_id: raw.element_hash,
            runtime_id: Vec::new(),
        },
        role,
        name: if raw.is_protected {
            None
        } else {
            decode_utf16_opt(&raw.name, raw.name_len)
        },
        value: if raw.is_protected {
            None
        } else {
            decode_utf16_opt(&raw.value, raw.value_len)
        },
        description: if raw.is_protected {
            None
        } else {
            decode_utf16_opt(&raw.description, raw.description_len)
        },
        states,
        position_in_set: pos,
        is_protected: raw.is_protected,
        actionable: !raw.is_protected && raw.actionable,
        has_children: !raw.is_protected && raw.has_children,
    }
    .sanitized()
}

fn map_review_status(status: i32) -> allaloud_runtime::object_review::ReviewError {
    use allaloud_runtime::object_review::ReviewError;
    match status {
        2 => ReviewError::Protected,
        3 | 4 => ReviewError::Stale,
        9 => ReviewError::Boundary,
        _ => ReviewError::Unavailable,
    }
}

pub fn review_focused_object(
    pid: i32,
    expected_launch_ms: u64,
    require_foreground: bool,
) -> Result<
    allaloud_runtime::object_review::ReviewObject,
    allaloud_runtime::object_review::ReviewError,
> {
    let Ok(pid_u32) = u32::try_from(pid) else {
        return Err(allaloud_runtime::object_review::ReviewError::NoTarget);
    };
    let mut raw = Box::<RawCReviewNode>::default();
    // SAFETY: boxed out struct valid for synchronous bounded FFI call.
    let status = unsafe {
        aa_macos_review_focused(pid, expected_launch_ms, require_foreground, raw.as_mut())
    };
    if status != 0 {
        return Err(map_review_status(status));
    }
    Ok(convert_raw_review_node(pid_u32, expected_launch_ms, &raw))
}

pub fn review_step_object(
    pid: i32,
    expected_launch_ms: u64,
    require_foreground: bool,
    from_hash: u64,
    dir: allaloud_runtime::object_review::ReviewMove,
) -> Result<
    allaloud_runtime::object_review::ReviewObject,
    allaloud_runtime::object_review::ReviewError,
> {
    use allaloud_runtime::object_review::ReviewMove;
    let Ok(pid_u32) = u32::try_from(pid) else {
        return Err(allaloud_runtime::object_review::ReviewError::NoTarget);
    };
    let code = match dir {
        ReviewMove::Current | ReviewMove::SyncToFocus | ReviewMove::Activate => 0,
        ReviewMove::Parent => 1,
        ReviewMove::FirstChild => 2,
        ReviewMove::NextSibling => 3,
        ReviewMove::PrevSibling => 4,
        ReviewMove::NextObject => 5,
        ReviewMove::PrevObject => 6,
    };
    let mut raw = Box::<RawCReviewNode>::default();
    // SAFETY: boxed out struct valid for synchronous bounded FFI call.
    let status = unsafe {
        aa_macos_review_step(
            pid,
            expected_launch_ms,
            require_foreground,
            from_hash,
            code,
            raw.as_mut(),
        )
    };
    if status != 0 {
        return Err(map_review_status(status));
    }
    Ok(convert_raw_review_node(pid_u32, expected_launch_ms, &raw))
}

pub fn review_activate_object(
    pid: i32,
    expected_launch_ms: u64,
    require_foreground: bool,
    target_hash: u64,
) -> Result<bool, allaloud_runtime::object_review::ReviewError> {
    // SAFETY: synchronous bounded FFI call revalidating protection and foreground.
    let status = unsafe {
        aa_macos_review_activate(pid, expected_launch_ms, require_foreground, target_hash)
    };
    match status {
        0 => Ok(true),
        7 => Ok(false),
        other => Err(map_review_status(other)),
    }
}

fn decode_utf16_opt(buf: &[u16], len: usize) -> Option<String> {
    if len == 0 {
        return None;
    }
    let slice = buf.get(..len)?;
    let s = String::from_utf16_lossy(slice);
    (!s.is_empty()).then_some(s)
}

pub fn app_launch_epoch_ms(pid: i32) -> Option<u64> {
    if pid <= 0 {
        return None;
    }
    // SAFETY: pure read-only NSRunningApplication/sysctl lookup.
    let ts = unsafe { aa_macos_app_launch_epoch_ms(pid) };
    (ts != 0).then_some(ts)
}

pub fn is_pid_frontmost(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: live bounded AX frontmost check (never uses cached NSWorkspace).
    unsafe { aa_macos_is_pid_frontmost(pid) }
}

pub fn frontmost_pid() -> Option<i32> {
    // SAFETY: pure read-only NSWorkspace frontmostApplication lookup.
    let pid = unsafe { aa_macos_frontmost_pid() };
    (pid > 0).then_some(pid)
}

/// Fast bounded live focused AX element identity check (50 ms AX timeout).
/// Returns `Some(element_hash)` ONLY when Accessibility is trusted, secure input
/// is inactive, `expected_pid` + `expected_launch_ms` is frontmost, and the
/// focused AX element is owned and non-protected.
pub fn live_focus_identity(expected_pid: i32, expected_launch_ms: u64) -> Option<u64> {
    if expected_pid <= 0 || expected_launch_ms == 0 {
        return None;
    }
    let mut hash: u64 = 0;
    // SAFETY: out pointer is valid and exclusively borrowed for synchronous FFI call.
    let ok = unsafe { aa_macos_live_focus_identity(expected_pid, expected_launch_ms, &mut hash) };
    (ok && hash != 0).then_some(hash)
}

pub fn pump_runloop_ms(ms: u32) {
    // SAFETY: services current thread's NSRunLoop for bounded `ms`.
    unsafe { aa_macos_pump_runloop_ms(ms) };
}

pub fn voice_exists(voice_id: &str) -> bool {
    if voice_id.is_empty() {
        return false;
    }
    // SAFETY: UTF-8 slice valid for synchronous call.
    unsafe { aa_macos_voice_exists(voice_id.as_ptr(), voice_id.len()) }
}

pub fn scoped_read(
    pid: i32,
    expected_launch_ms: u64,
    require_foreground: bool,
) -> Result<AppSnapshot, ReaderError> {
    if pid <= 0 {
        return Err(ReaderError::WrongTarget);
    }
    let mut raw = Box::new(NativeReaderSnapshot {
        pid: 0,
        launch_epoch_ms: 0,
        element_hash: 0,
        is_protected: false,
        has_text: false,
        enabled: false,
        focused: false,
        checked: -1,
        selected: -1,
        expanded: -1,
        in_menu_bar: false,
        in_menu: false,
        has_submenu: false,
        in_web_area: false,
        in_dialog: false,
        ime_composing: false,
        level: 0,
        pos_in_set: 0,
        size_of_set: 0,
        app_name: [0; MAX_META],
        app_name_len: 0,
        window_title: [0; MAX_META],
        window_title_len: 0,
        role: [0; MAX_META],
        role_len: 0,
        subrole: [0; MAX_META],
        subrole_len: 0,
        name: [0; MAX_META],
        name_len: 0,
        description: [0; MAX_META],
        description_len: 0,
        text_units: [0; MAX_TEXT_UNITS],
        text_count: 0,
        sel_start: 0,
        sel_length: 0,
        has_line: false,
        line_start: 0,
        line_length: 0,
    });
    // SAFETY: raw is exclusively owned and valid for the synchronous FFI call.
    let status =
        unsafe { aa_macos_scoped_read(pid, expected_launch_ms, require_foreground, raw.as_mut()) };
    match status {
        0 => {}
        1 => return Err(ReaderError::PermissionDenied),
        2 => return Err(ReaderError::Protected),
        3 => return Err(ReaderError::WrongTarget),
        4 => return Err(ReaderError::Stale),
        5 => return Err(ReaderError::Oversize),
        6 => return Err(ReaderError::Malformed),
        8 => return Err(ReaderError::InvalidVoice),
        _ => return Err(ReaderError::Unavailable),
    }
    let text = if raw.has_text && !raw.is_protected {
        let units = raw
            .text_units
            .get(..raw.text_count)
            .ok_or(ReaderError::Oversize)?;
        let s = String::from_utf16(units).map_err(|_| ReaderError::Malformed)?;
        let line = raw.has_line.then_some((raw.line_start, raw.line_length));
        Some(
            context_with_line(s, raw.sel_start, raw.sel_length, line)
                .ok_or(ReaderError::Malformed)?,
        )
    } else {
        None
    };
    Ok(AppSnapshot {
        pid: raw.pid,
        launch_epoch_ms: raw.launch_epoch_ms,
        element_hash: raw.element_hash,
        is_protected: raw.is_protected,
        app_name: decode_utf16_opt(&raw.app_name, raw.app_name_len),
        window_title: decode_utf16_opt(&raw.window_title, raw.window_title_len),
        role: decode_utf16_opt(&raw.role, raw.role_len).unwrap_or_default(),
        subrole: decode_utf16_opt(&raw.subrole, raw.subrole_len),
        name: decode_utf16_opt(&raw.name, raw.name_len),
        description: decode_utf16_opt(&raw.description, raw.description_len),
        enabled: raw.enabled,
        focused: raw.focused,
        checked: match raw.checked {
            0 => Some(Toggled::Off),
            1 => Some(Toggled::On),
            2 => Some(Toggled::Mixed),
            _ => None,
        },
        selected: match raw.selected {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        expanded: match raw.expanded {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        in_menu_bar: raw.in_menu_bar,
        in_menu: raw.in_menu,
        has_submenu: raw.has_submenu,
        in_web_area: raw.in_web_area,
        in_dialog: raw.in_dialog,
        ime_composing: raw.ime_composing,
        level: (raw.level > 0).then_some(raw.level),
        pos_in_set: (raw.pos_in_set > 0).then_some(raw.pos_in_set as usize),
        size_of_set: (raw.size_of_set > 0).then_some(raw.size_of_set as usize),
        text,
    })
}

pub fn list_voices() -> Vec<VoiceDescriptor> {
    extern "C" fn on_voice(
        id: *const c_char,
        name: *const c_char,
        lang: *const c_char,
        quality_code: u8,
        verified_local: bool,
        is_novelty: bool,
        is_personal: bool,
        ctx: *mut c_void,
    ) {
        if id.is_null() || name.is_null() || lang.is_null() || ctx.is_null() {
            return;
        }
        // SAFETY: pointers are valid NUL-terminated UTF-8 strings for this callback.
        let out = unsafe { &mut *(ctx as *mut Vec<VoiceDescriptor>) };
        let id = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
        let name = unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned();
        let language = unsafe { CStr::from_ptr(lang) }
            .to_string_lossy()
            .into_owned();
        out.push(VoiceDescriptor {
            id,
            name,
            language,
            quality: VoiceQuality::from_raw(quality_code),
            verified_local,
            is_novelty,
            is_personal,
        });
    }
    let mut voices = Vec::new();
    // SAFETY: callback runs synchronously on this thread with exclusive pointer to `voices`.
    unsafe { aa_macos_list_voices(on_voice, (&mut voices as *mut Vec<VoiceDescriptor>).cast()) };
    voices
}

// ---------------------------------------------------------------------------
// Scoped AXObserver wrapper (all 5 subscriptions required)
// ---------------------------------------------------------------------------

struct ObserverContext {
    tx: std::sync::mpsc::SyncSender<AxNotification>,
    wake: Option<WakeSignal>,
    seq: AtomicU64,
    dropped: Arc<AtomicU64>,
}

pub struct ScopedAxObserver {
    handle: *mut c_void,
    dropped: Arc<AtomicU64>,
}

// SAFETY: handle is refcounted in C and boundedly retired on stop_bounded / Drop.
unsafe impl Send for ScopedAxObserver {}

impl ScopedAxObserver {
    pub fn start(
        pid: i32,
        tx: std::sync::mpsc::SyncSender<AxNotification>,
    ) -> Result<Self, ReaderError> {
        Self::start_with_wake(pid, tx, None)
    }

    pub fn start_with_wake(
        pid: i32,
        tx: std::sync::mpsc::SyncSender<AxNotification>,
        wake: Option<WakeSignal>,
    ) -> Result<Self, ReaderError> {
        if pid <= 0 {
            return Err(ReaderError::WrongTarget);
        }
        extern "C" fn on_event(kind: u32, timestamp_ms: u64, ctx: *mut c_void) {
            if ctx.is_null() {
                return;
            }
            // SAFETY: ctx lives until refcount reaches 0 in C (after worker exit).
            let state = unsafe { &*(ctx as *const ObserverContext) };
            let kind = match kind {
                1 => AxEventKind::FocusedUIElementChanged,
                2 => AxEventKind::FocusedWindowChanged,
                3 => AxEventKind::TitleChanged,
                4 => AxEventKind::SelectedTextChanged,
                5 => AxEventKind::ValueChanged,
                6 => AxEventKind::SelectedItemsChanged,
                7 => AxEventKind::MenuOpened,
                8 => AxEventKind::MenuClosed,
                9 => AxEventKind::MenuItemSelected,
                10 => AxEventKind::LiveRegionChanged,
                11 => AxEventKind::LoadComplete,
                12 => AxEventKind::LayoutChanged,
                _ => return,
            };
            let sequence = state.seq.fetch_add(1, Ordering::Relaxed) + 1;
            if state
                .tx
                .try_send(AxNotification {
                    kind,
                    timestamp_ms,
                    sequence,
                })
                .is_err()
            {
                state.dropped.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(ref w) = state.wake {
                w.notify();
            }
        }
        extern "C" fn drop_ctx(ctx: *mut c_void) {
            if !ctx.is_null() {
                // SAFETY: called exactly once when C refcount drops to 0.
                let _ = unsafe { Box::from_raw(ctx as *mut ObserverContext) };
            }
        }
        let dropped = Arc::new(AtomicU64::new(0));
        let ctx = Box::into_raw(Box::new(ObserverContext {
            tx,
            wake,
            seq: AtomicU64::new(0),
            dropped: Arc::clone(&dropped),
        }));
        // SAFETY: C takes ownership of ctx via drop_ctx unless pthread_create itself fails.
        let handle = unsafe { aa_macos_observer_start(pid, on_event, drop_ctx, ctx.cast()) };
        if handle.is_null() {
            return Err(ReaderError::Unavailable);
        }
        Ok(Self { handle, dropped })
    }

    pub fn is_alive(&self) -> bool {
        !self.handle.is_null() && unsafe { aa_macos_observer_is_alive(self.handle) }
    }

    pub fn dropped_events(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Bounded retirement (at most 2 s). Returns `true` iff worker exited cleanly;
    /// `false` indicates a hung worker (context remains safely refcounted in C).
    pub fn stop_bounded(mut self) -> bool {
        if self.handle.is_null() {
            return true;
        }
        let handle = self.handle;
        self.handle = std::ptr::null_mut();
        // SAFETY: bounded wait + refcounted release in C.
        unsafe { aa_macos_observer_stop(handle) }
    }
}

impl Drop for ScopedAxObserver {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            let handle = self.handle;
            self.handle = std::ptr::null_mut();
            // SAFETY: bounded wait + refcounted release in C.
            let _ = unsafe { aa_macos_observer_stop(handle) };
        }
    }
}

// ---------------------------------------------------------------------------
// Strict-voice generation-fenced AVSpeechSynthesizer driver
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct SpeechMetrics {
    pub started: u64,
    pub finished: u64,
    pub cancelled: u64,
    pub errors: u64,
    pub stale_callbacks_ignored: u64,
    pub onset_ms_samples: Vec<u64>,
    pub applied_rate_milli: Option<u32>,
    pub applied_volume_milli: Option<u32>,
}

/// Logical speech rate (-10..=10) and volume (0..=100) matching shared AllAloud settings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpeechTuning {
    pub rate: i16,
    pub volume: u8,
}

impl Default for SpeechTuning {
    fn default() -> Self {
        Self {
            rate: 0,
            volume: 100,
        }
    }
}

/// Map logical AllAloud rate (-10..=10) to Apple AVSpeechUtterance rate (0.25..=0.75,
/// centered at AVSpeechUtteranceDefaultSpeechRate = 0.50).
pub fn map_logical_rate_to_avspeech(rate: i16) -> f32 {
    let clamped = f32::from(rate.clamp(-10, 10));
    (0.50 + clamped * 0.025).clamp(0.25, 0.75)
}

/// Map logical AllAloud volume (0..=100) to Apple AVSpeechUtterance volume (0.0..=1.0).
pub fn map_logical_volume_to_avspeech(volume: u8) -> f32 {
    (f32::from(volume.min(100)) / 100.0).clamp(0.0, 1.0)
}

struct SpeechShared {
    queue: Mutex<Queue>,
    busy: AtomicBool,
    metrics: Mutex<SpeechMetrics>,
    live_events: Mutex<std::collections::VecDeque<(u32, u64, u64)>>,
    wake: Mutex<Option<WakeSignal>>,
}

/// Verified local voice IDs for opt-in script-based EN/HE/RU switching.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptVoices {
    pub en: String,
    pub he: String,
    pub ru: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScriptLang {
    En,
    He,
    Ru,
}

fn char_script_lang(c: char) -> Option<ScriptLang> {
    match c {
        '\u{0590}'..='\u{05FF}' => Some(ScriptLang::He),
        '\u{0400}'..='\u{04FF}' => Some(ScriptLang::Ru),
        'A'..='Z' | 'a'..='z' => Some(ScriptLang::En),
        _ => None,
    }
}

/// Split mixed EN/HE/RU text into ordered `(voice_id, segment)` runs while
/// keeping neutral whitespace/punctuation attached to the active run.
pub fn split_script_runs(text: &str, voices: &ScriptVoices) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut current_lang: Option<ScriptLang> = None;
    let mut buf = String::new();
    let voice_for = |lang: ScriptLang| -> String {
        match lang {
            ScriptLang::En => voices.en.clone(),
            ScriptLang::He => voices.he.clone(),
            ScriptLang::Ru => voices.ru.clone(),
        }
    };
    for ch in text.chars() {
        if let Some(lang) = char_script_lang(ch) {
            if let Some(prev) = current_lang {
                if prev != lang && !buf.trim().is_empty() {
                    out.push((voice_for(prev), std::mem::take(&mut buf)));
                }
            }
            current_lang = Some(lang);
        }
        buf.push(ch);
    }
    if !buf.trim().is_empty() {
        let lang = current_lang.unwrap_or(ScriptLang::En);
        out.push((voice_for(lang), buf));
    }
    out
}

pub struct NativeSpeechDriver {
    handle: *mut c_void,
    shared: Arc<SpeechShared>,
    ctx: *mut Arc<SpeechShared>,
    voice: Option<String>,
    script_voices: Option<ScriptVoices>,
    canonical_resolution: Option<allaloud_runtime::speech::multilingual::SafeProfileResolution>,
    allow_safe_fallback: bool,
    source_revision: u64,
    rate_logical: i16,
    volume_logical: u8,
    rate: f32,
    volume: f32,
    pitch: f32,
    next_mark: u64,
}

// SAFETY: AVSpeech calls are serialized on the internal GCD serial queue.
unsafe impl Send for NativeSpeechDriver {}

impl NativeSpeechDriver {
    pub fn start(voice: Option<String>) -> Result<Self, ReaderError> {
        if let Some(ref id) = voice {
            if !voice_exists(id) {
                return Err(ReaderError::InvalidVoice);
            }
        }
        let shared = Arc::new(SpeechShared {
            queue: Mutex::new(Queue::default()),
            busy: AtomicBool::new(false),
            metrics: Mutex::new(SpeechMetrics::default()),
            live_events: Mutex::new(std::collections::VecDeque::with_capacity(64)),
            wake: Mutex::new(None),
        });
        let ctx = Box::into_raw(Box::new(Arc::clone(&shared)));
        extern "C" fn on_speech_event(
            kind: u32,
            generation: u64,
            mark: u64,
            onset_ms: u64,
            ctx: *mut c_void,
        ) {
            if ctx.is_null() {
                return;
            }
            // SAFETY: ctx outlives the AVSpeechSynthesizer delegate.
            let shared = unsafe { &*(ctx as *const Arc<SpeechShared>) };
            if let Ok(mut evs) = shared.live_events.lock() {
                if evs.len() < 256 {
                    evs.push_back((kind, generation, mark));
                }
            }
            if let Ok(guard) = shared.wake.lock() {
                if let Some(ref w) = *guard {
                    w.notify();
                }
            }
            let current_gen = shared.queue.lock().map(|q| q.generation()).unwrap_or(0);
            let is_current = generation == current_gen;
            if let Ok(mut m) = shared.metrics.lock() {
                if !is_current {
                    m.stale_callbacks_ignored = m.stale_callbacks_ignored.saturating_add(1);
                } else {
                    match kind {
                        1 => {
                            m.started = m.started.saturating_add(1);
                            m.onset_ms_samples.push(onset_ms);
                        }
                        2 => m.finished = m.finished.saturating_add(1),
                        3 => m.cancelled = m.cancelled.saturating_add(1),
                        _ => {}
                    }
                }
            }
            if (kind == 2 || kind == 3) && is_current {
                shared.busy.store(false, Ordering::Release);
                if let Ok(mut q) = shared.queue.lock() {
                    let _ = q.report_mark(generation, mark);
                }
            }
        }
        // SAFETY: ctx lives until after aa_macos_speech_destroy clears the delegate.
        let handle = unsafe { aa_macos_speech_create(on_speech_event, ctx.cast()) };
        if handle.is_null() {
            let _ = unsafe { Box::from_raw(ctx) };
            return Err(ReaderError::Unavailable);
        }
        Ok(Self {
            handle,
            shared,
            ctx,
            voice,
            script_voices: None,
            canonical_resolution: None,
            allow_safe_fallback: false,
            source_revision: 1,
            rate_logical: 0,
            volume_logical: 100,
            rate: map_logical_rate_to_avspeech(0),
            volume: map_logical_volume_to_avspeech(100),
            pitch: 1.0,
            next_mark: 1,
        })
    }

    /// Apply explicit logical speech tuning (-10..=10 rate, 0..=100 volume).
    pub fn set_tuning(&mut self, tuning: SpeechTuning) {
        self.rate_logical = tuning.rate.clamp(-10, 10);
        self.volume_logical = tuning.volume.min(100);
        self.rate = map_logical_rate_to_avspeech(self.rate_logical);
        self.volume = map_logical_volume_to_avspeech(self.volume_logical);
        if let Some(ref mut res) = self.canonical_resolution {
            if let Some(ref mut def) = res.default_voice {
                def.rate = self.rate_logical;
            }
            for slot in res.language_voices.iter_mut().flatten() {
                slot.rate = self.rate_logical;
            }
        }
    }

    /// Start from a canonical persisted [`allaloud_core::settings::VoiceSettings`]
    /// profile, resolving against the live macOS `AVSpeechSynthesisVoice`
    /// catalog via `allaloud-runtime::speech::multilingual` and verifying local
    /// availability before any audio output.
    pub fn start_from_settings(
        settings: &allaloud_core::settings::VoiceSettings,
        allow_safe_fallback: bool,
    ) -> Result<
        (
            Self,
            Vec<allaloud_runtime::speech::multilingual::VoiceFallbackNotice>,
        ),
        ReaderError,
    > {
        if !(-10..=10).contains(&settings.rate) || settings.volume > 100 {
            return Err(ReaderError::Malformed);
        }
        let catalog = crate::catalog::enumerate_native_catalog();
        let default_rate = i16::try_from(settings.rate).unwrap_or(0);
        let resolution = allaloud_runtime::speech::multilingual::resolve_with_safe_fallback(
            settings.multilingual.as_ref(),
            settings.voice.as_deref(),
            default_rate,
            allaloud_core::settings::multilingual::Provider::MacAvSpeech,
            &catalog,
            1,
            allow_safe_fallback,
        )
        .map_err(|_| ReaderError::InvalidVoice)?;

        if resolution.mode != allaloud_core::settings::multilingual::Mode::Off {
            for binding in resolution.language_voices.iter().flatten() {
                if !voice_exists(&binding.opaque_id) {
                    return Err(ReaderError::InvalidVoice);
                }
            }
            if !allow_safe_fallback
                && resolution
                    .statuses
                    .iter()
                    .any(|s| *s != allaloud_runtime::speech::multilingual::VoiceStatus::Ready)
                && resolution.fallback_language.is_none()
            {
                return Err(ReaderError::InvalidVoice);
            }
        }
        let default_voice_id = resolution
            .default_voice
            .as_ref()
            .map(|v| v.opaque_id.clone());
        if let Some(ref id) = default_voice_id {
            if !voice_exists(id) {
                return Err(ReaderError::InvalidVoice);
            }
        } else if settings.voice.is_some() {
            return Err(ReaderError::InvalidVoice);
        }

        let notices = resolution.fallback_notices.clone();
        let mut drv = Self::start(default_voice_id)?;
        drv.rate_logical = default_rate;
        drv.volume_logical = u8::try_from(settings.volume.min(100)).unwrap_or(100);
        drv.rate = map_logical_rate_to_avspeech(drv.rate_logical);
        drv.volume = map_logical_volume_to_avspeech(drv.volume_logical);
        drv.canonical_resolution = Some(resolution);
        drv.allow_safe_fallback = allow_safe_fallback;
        Ok((drv, notices))
    }

    /// Reload canonical `VoiceSettings` live: immediately stops active speech
    /// (bumping the queue generation so stale callbacks are ignored) and
    /// re-resolves against the live native catalog.
    pub fn reload_settings(
        &mut self,
        settings: &allaloud_core::settings::VoiceSettings,
        allow_safe_fallback: bool,
    ) -> Result<Vec<allaloud_runtime::speech::multilingual::VoiceFallbackNotice>, ReaderError> {
        if !(-10..=10).contains(&settings.rate) || settings.volume > 100 {
            return Err(ReaderError::Malformed);
        }
        let _ = self.stop();
        let catalog = crate::catalog::enumerate_native_catalog();
        let default_rate = i16::try_from(settings.rate).unwrap_or(0);
        let next_gen = self
            .canonical_resolution
            .as_ref()
            .map_or(1, |r| r.generation.saturating_add(1).max(1));
        let resolution = allaloud_runtime::speech::multilingual::resolve_with_safe_fallback(
            settings.multilingual.as_ref(),
            settings.voice.as_deref(),
            default_rate,
            allaloud_core::settings::multilingual::Provider::MacAvSpeech,
            &catalog,
            next_gen,
            allow_safe_fallback,
        )
        .map_err(|_| ReaderError::InvalidVoice)?;
        for binding in resolution.language_voices.iter().flatten() {
            if !voice_exists(&binding.opaque_id) {
                return Err(ReaderError::InvalidVoice);
            }
        }
        let notices = resolution.fallback_notices.clone();
        self.voice = resolution
            .default_voice
            .as_ref()
            .map(|v| v.opaque_id.clone());
        self.rate_logical = default_rate;
        self.volume_logical = u8::try_from(settings.volume.min(100)).unwrap_or(100);
        self.rate = map_logical_rate_to_avspeech(self.rate_logical);
        self.volume = map_logical_volume_to_avspeech(self.volume_logical);
        self.canonical_resolution = Some(resolution);
        self.allow_safe_fallback = allow_safe_fallback;
        Ok(notices)
    }

    /// Start with strictly verified local EN/HE/RU voices using the canonical
    /// `allaloud-language` profile planner on the single `AVSpeechSynthesizer` owner.
    pub fn start_multilingual(voices: ScriptVoices) -> Result<Self, ReaderError> {
        if !voice_exists(&voices.en) || !voice_exists(&voices.he) || !voice_exists(&voices.ru) {
            return Err(ReaderError::InvalidVoice);
        }
        let settings = allaloud_runtime::speech::multilingual::canonical_multilingual_settings(
            allaloud_core::settings::multilingual::Provider::MacAvSpeech,
            allaloud_core::settings::multilingual::Mode::Auto,
            allaloud_core::settings::multilingual::Language::English,
            Some(allaloud_core::settings::multilingual::Language::English),
            Some(&voices.en),
            Some(&voices.he),
            Some(&voices.ru),
            0,
            0,
            0,
            100,
        );
        let (mut drv, _) = Self::start_from_settings(&settings, false)?;
        drv.script_voices = Some(voices);
        Ok(drv)
    }

    pub fn speak(&mut self, text: &str, interrupt: bool) -> bool {
        let clean = text.replace(['\u{001d}', '\u{001e}'], "");
        if clean.trim().is_empty() {
            return true;
        }
        self.source_revision = self.source_revision.saturating_add(1).max(1);
        let segments: Vec<(Option<String>, i16, u8, String)> =
            if let Some(ref res) = self.canonical_resolution {
                match crate::catalog::plan_segments_for_resolution(
                    &clean,
                    res,
                    self.volume_logical,
                    self.source_revision,
                    self.allow_safe_fallback,
                ) {
                    Some(planned) => planned
                        .into_iter()
                        .map(|s| (Some(s.voice_id), s.rate, s.volume, s.text))
                        .collect(),
                    None => {
                        self.record_error();
                        return false;
                    }
                }
            } else if let Some(ref sv) = self.script_voices {
                split_script_runs(&clean, sv)
                    .into_iter()
                    .map(|(v, s)| (Some(v), self.rate_logical, self.volume_logical, s))
                    .collect()
            } else {
                vec![(
                    self.voice.clone(),
                    self.rate_logical,
                    self.volume_logical,
                    clean,
                )]
            };
        let mut all_ok = true;
        for (idx, (voice_opt, seg_rate, seg_vol, seg)) in segments.into_iter().enumerate() {
            let mark = self.next_mark;
            self.next_mark = self.next_mark.saturating_add(1);
            let seg_interrupt = interrupt && idx == 0;
            let pushed = self.shared.queue.lock().is_ok_and(|mut q| {
                q.push(Message::Speak(Utterance {
                    text: seg,
                    voice: voice_opt,
                    rate: i32::from(seg_rate),
                    volume: u16::from(seg_vol),
                    pitch: 0,
                    interrupt: seg_interrupt,
                    mark: Some(mark),
                }))
            });
            if !pushed {
                self.record_error();
                all_ok = false;
                break;
            }
        }
        self.pump() && all_ok
    }

    pub fn stop(&mut self) -> bool {
        let _ = self
            .shared
            .queue
            .lock()
            .map(|mut q| q.push(Message::Control(0)));
        self.pump()
    }

    /// Stop active AVSpeech output immediately and return the native cancel
    /// acknowledgement duration in microseconds.
    pub fn cancel_ack_us(&mut self) -> Result<u64, ReaderError> {
        let t0 = std::time::Instant::now();
        let _ = self
            .shared
            .queue
            .lock()
            .map(|mut q| q.push(Message::Control(0)));
        self.shared.busy.store(false, Ordering::Release);
        // SAFETY: handle is valid for Self's lifetime.
        let ok = unsafe { aa_macos_speech_stop(self.handle) };
        let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
        if ok {
            Ok(us)
        } else {
            self.record_error();
            Err(ReaderError::Unavailable)
        }
    }

    /// Monotonic audio-output device generation tracked by the CoreAudio listener.
    pub fn device_epoch(&self) -> u64 {
        // SAFETY: handle is valid for Self's lifetime.
        unsafe { aa_macos_speech_device_epoch(self.handle) }
    }

    /// Handle an audio-device change by bumping `device_epoch` and stopping stale speech.
    pub fn notify_device_change(&mut self) -> Result<(), ReaderError> {
        self.shared.busy.store(false, Ordering::Release);
        // SAFETY: handle is valid for Self's lifetime.
        if unsafe { aa_macos_speech_notify_device_change(self.handle) } {
            Ok(())
        } else {
            self.record_error();
            Err(ReaderError::Unavailable)
        }
    }

    pub fn suspend(&mut self) -> Result<(), ReaderError> {
        self.shared.busy.store(false, Ordering::Release);
        // SAFETY: handle is valid for Self's lifetime.
        if unsafe { aa_macos_speech_suspend(self.handle) } {
            Ok(())
        } else {
            self.record_error();
            Err(ReaderError::Unavailable)
        }
    }

    pub fn resume(&mut self) -> Result<(), ReaderError> {
        // SAFETY: handle is valid for Self's lifetime.
        if unsafe { aa_macos_speech_resume(self.handle) } {
            Ok(())
        } else {
            self.record_error();
            Err(ReaderError::Unavailable)
        }
    }

    /// Recreate the underlying `AVSpeechSynthesizer` cleanly after a runtime/device fault.
    pub fn recover(&mut self) -> Result<(), ReaderError> {
        self.shared.busy.store(false, Ordering::Release);
        // SAFETY: handle is valid for Self's lifetime.
        if unsafe { aa_macos_speech_recover(self.handle) } {
            Ok(())
        } else {
            self.record_error();
            Err(ReaderError::Unavailable)
        }
    }

    /// Speak one utterance directly with an exact verified local voice ID and
    /// caller-supplied `(output_epoch, stream_id)` tags so delegate callbacks
    /// bridge cleanly back into `MultilingualSpeechPipeline`.
    #[allow(clippy::too_many_arguments)]
    pub fn speak_direct_with_voice(
        &mut self,
        text: &str,
        voice_id: &str,
        logical_rate: i16,
        logical_volume: u16,
        interrupt: bool,
        output_epoch: u64,
        stream_id: u64,
    ) -> Result<(u32, u32), ReaderError> {
        if !(-10..=10).contains(&logical_rate) || logical_volume > 100 {
            return Err(ReaderError::Malformed);
        }
        let clean = text.replace(['\u{001d}', '\u{001e}'], "");
        if clean.trim().is_empty() {
            return Err(ReaderError::Malformed);
        }
        if !voice_exists(voice_id) {
            return Err(ReaderError::InvalidVoice);
        }
        let av_rate = map_logical_rate_to_avspeech(logical_rate);
        let av_vol = map_logical_volume_to_avspeech(u8::try_from(logical_volume).unwrap_or(100));
        let mut applied_rate = 0.0f32;
        let mut applied_volume = 0.0f32;
        // SAFETY: valid UTF-8 slices and out pointers live through the synchronous call.
        let ok = unsafe {
            aa_macos_speech_speak(
                self.handle,
                clean.as_ptr(),
                clean.len(),
                voice_id.as_ptr(),
                voice_id.len(),
                av_rate,
                av_vol,
                self.pitch,
                interrupt,
                output_epoch,
                stream_id,
                &mut applied_rate,
                &mut applied_volume,
            )
        };
        if !ok {
            self.record_error();
            return Err(ReaderError::Unavailable);
        }
        let rate_milli = (applied_rate * 1000.0).round().max(0.0) as u32;
        let vol_milli = (applied_volume * 1000.0).round().max(0.0) as u32;
        if let Ok(mut m) = self.shared.metrics.lock() {
            m.applied_rate_milli = Some(rate_milli);
            m.applied_volume_milli = Some(vol_milli);
        }
        Ok((rate_milli, vol_milli))
    }

    /// Register an event-driven wake signal notified on every native
    /// `AVSpeechSynthesizerDelegate` callback (start/finish/cancel) so Say All
    /// and callback processing wake immediately without polling.
    pub fn set_wake(&self, wake: WakeSignal) {
        if let Ok(mut guard) = self.shared.wake.lock() {
            *guard = Some(wake);
        }
    }

    /// Pop the next live `AVSpeechSynthesizerDelegate` event `(kind, output_epoch, stream_id)`.
    pub fn pop_live_event(&self) -> Option<(u32, u64, u64)> {
        self.shared.live_events.lock().ok()?.pop_front()
    }

    /// Synthesize one utterance strictly into memory PCM buffers using Apple's
    /// native `AVSpeechSynthesizer -writeUtterance:toBufferCallback:`. Produces
    /// ZERO audible output while verifying real voice selection, rate/volume
    /// readback, and non-zero native PCM synthesis.
    pub fn synthesize_silent_buffer(
        &mut self,
        text: &str,
        voice_id: &str,
        logical_rate: i16,
        logical_volume: u16,
        interrupt: bool,
        timeout_ms: u32,
    ) -> Result<SilentBufferReceipt, ReaderError> {
        if !(-10..=10).contains(&logical_rate) || logical_volume > 100 {
            return Err(ReaderError::Malformed);
        }
        let clean = text.replace(['\u{001d}', '\u{001e}'], "");
        if clean.trim().is_empty() {
            return Err(ReaderError::Malformed);
        }
        if !voice_exists(voice_id) {
            return Err(ReaderError::InvalidVoice);
        }
        let av_rate = map_logical_rate_to_avspeech(logical_rate);
        let av_vol = map_logical_volume_to_avspeech(u8::try_from(logical_volume).unwrap_or(100));
        let mut raw = RawBufferSynthResult::default();
        // SAFETY: UTF-8 slices and out_res live through the synchronous call.
        let ok = unsafe {
            aa_macos_speech_synthesize_buffer(
                self.handle,
                clean.as_ptr(),
                clean.len(),
                voice_id.as_ptr(),
                voice_id.len(),
                av_rate,
                av_vol,
                self.pitch,
                interrupt,
                timeout_ms,
                &mut raw,
            )
        };
        if !ok || !raw.completed || raw.pcm_frames == 0 || raw.pcm_bytes == 0 {
            self.record_error();
            return Err(ReaderError::Unavailable);
        }
        let applied_rate_milli = (raw.applied_rate * 1000.0).round().max(0.0) as u32;
        let applied_volume_milli = (raw.applied_volume * 1000.0).round().max(0.0) as u32;
        if let Ok(mut m) = self.shared.metrics.lock() {
            m.started = m.started.saturating_add(1);
            m.finished = m.finished.saturating_add(1);
            m.applied_rate_milli = Some(applied_rate_milli);
            m.applied_volume_milli = Some(applied_volume_milli);
        }
        Ok(SilentBufferReceipt {
            voice_id: voice_id.to_owned(),
            applied_rate_milli,
            applied_volume_milli,
            sample_rate: raw.sample_rate,
            pcm_frames: raw.pcm_frames,
            pcm_bytes: raw.pcm_bytes,
            submit_us: raw.submit_us,
            first_pcm_us: raw.first_pcm_us,
            first_output_buffer_us: raw.first_output_buffer_us,
            synth_us: raw.synth_us,
            non_silent_frames: raw.non_silent_frames,
            rms_energy_milli: raw.rms_energy_milli,
            chunks_delivered: raw.chunks_delivered,
            device_epoch: raw.device_epoch,
        })
    }

    fn record_error(&self) {
        if let Ok(mut m) = self.shared.metrics.lock() {
            m.errors = m.errors.saturating_add(1);
        }
    }

    pub fn pump(&mut self) -> bool {
        let busy = self.shared.busy.load(Ordering::Acquire);
        let (msg, generation) = match self.shared.queue.lock() {
            Ok(mut q) => (q.pop_ready(busy), q.generation()),
            Err(_) => {
                self.record_error();
                return false;
            }
        };
        let Some(msg) = msg else {
            return true;
        };
        match msg {
            Message::Control(0) => {
                self.shared.busy.store(false, Ordering::Release);
                // SAFETY: handle is valid for Self's lifetime.
                let ok = unsafe { aa_macos_speech_stop(self.handle) };
                if !ok {
                    self.record_error();
                }
                ok
            }
            Message::Control(_) => true,
            Message::Speak(utt) => {
                self.shared.busy.store(true, Ordering::Release);
                let (v_ptr, v_len) = match utt.voice.as_deref() {
                    Some(v) => (v.as_ptr(), v.len()),
                    None => (std::ptr::null(), 0),
                };
                // SAFETY: UTF-8 slices live through synchronous GCD dispatch.
                let mut applied_rate: f32 = 0.0;
                let mut applied_volume: f32 = 0.0;
                let utt_rate = map_logical_rate_to_avspeech(
                    i16::try_from(utt.rate).unwrap_or(self.rate_logical),
                );
                let utt_volume = map_logical_volume_to_avspeech(
                    u8::try_from(utt.volume.min(100)).unwrap_or(self.volume_logical),
                );
                let ok = unsafe {
                    aa_macos_speech_speak(
                        self.handle,
                        utt.text.as_ptr(),
                        utt.text.len(),
                        v_ptr,
                        v_len,
                        utt_rate,
                        utt_volume,
                        self.pitch,
                        utt.interrupt,
                        generation,
                        utt.mark.unwrap_or(0),
                        &mut applied_rate,
                        &mut applied_volume,
                    )
                };
                if ok {
                    if let Ok(mut m) = self.shared.metrics.lock() {
                        m.applied_rate_milli =
                            Some((applied_rate * 1000.0).round().max(0.0) as u32);
                        m.applied_volume_milli =
                            Some((applied_volume * 1000.0).round().max(0.0) as u32);
                    }
                } else {
                    self.shared.busy.store(false, Ordering::Release);
                    self.record_error();
                }
                ok
            }
        }
    }

    pub fn is_speaking(&self) -> bool {
        // SAFETY: handle is valid for Self's lifetime.
        unsafe { aa_macos_speech_is_speaking(self.handle) }
    }

    pub fn has_pending_or_active(&self) -> bool {
        let queued = self
            .shared
            .queue
            .lock()
            .map(|q| !q.is_empty())
            .unwrap_or(false);
        self.shared.busy.load(Ordering::Acquire) || queued || self.is_speaking()
    }

    pub fn metrics(&self) -> SpeechMetrics {
        self.shared
            .metrics
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default()
    }

    pub fn shutdown(mut self) -> bool {
        let idle = if !self.handle.is_null() {
            // SAFETY: stops synth, waits up to 2s for idle, clears delegate, frees handle.
            let ok = unsafe { aa_macos_speech_destroy(self.handle) };
            self.handle = std::ptr::null_mut();
            ok
        } else {
            true
        };
        if !self.ctx.is_null() {
            // SAFETY: delegate was cleared in aa_macos_speech_destroy.
            let _ = unsafe { Box::from_raw(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
        idle
    }
}

impl Drop for NativeSpeechDriver {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: stops synth and clears delegate before freeing ctx.
            let _ = unsafe { aa_macos_speech_destroy(self.handle) };
            self.handle = std::ptr::null_mut();
        }
        if !self.ctx.is_null() {
            // SAFETY: delegate cleared above.
            let _ = unsafe { Box::from_raw(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
    }
}

// ---------------------------------------------------------------------------
// Coherent focused-element TapAuthority + bounded opt-in fail-open CGEventTap
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TapSnapshot {
    pub admitted: bool,
    pub pid: i32,
    pub launch_epoch_ms: u64,
    pub element_hash: u64,
    pub generation: u64,
    pub browse_mode: bool,
    pub forms_mode: bool,
}

/// Coherently published focused-element tap authority (no torn reads).
pub struct TapAuthority {
    state: Mutex<TapSnapshot>,
}

impl Default for TapAuthority {
    fn default() -> Self {
        Self::new()
    }
}

impl TapAuthority {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(TapSnapshot {
                admitted: false,
                pid: 0,
                launch_epoch_ms: 0,
                element_hash: 0,
                generation: 1,
                browse_mode: false,
                forms_mode: false,
            }),
        }
    }

    pub fn snapshot(&self) -> TapSnapshot {
        match self.state.lock() {
            Ok(g) => *g,
            Err(p) => *p.into_inner(),
        }
    }

    pub fn admit(&self, pid: i32, launch_epoch_ms: u64, element_hash: u64) -> u64 {
        if pid <= 0 || launch_epoch_ms == 0 || element_hash == 0 {
            return self.revoke();
        }
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let changed = !guard.admitted
            || guard.pid != pid
            || guard.launch_epoch_ms != launch_epoch_ms
            || guard.element_hash != element_hash;
        let next_gen = if changed {
            guard.generation.saturating_add(1)
        } else {
            guard.generation
        };
        *guard = TapSnapshot {
            admitted: true,
            pid,
            launch_epoch_ms,
            element_hash,
            generation: next_gen,
            browse_mode: if changed { false } else { guard.browse_mode },
            forms_mode: if changed { false } else { guard.forms_mode },
        };
        next_gen
    }

    pub fn set_web_mode(&self, browse_mode: bool, forms_mode: bool) {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if guard.admitted {
            guard.browse_mode = browse_mode;
            guard.forms_mode = forms_mode;
        } else {
            guard.browse_mode = false;
            guard.forms_mode = false;
        }
    }

    pub fn revoke(&self) -> u64 {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let next_gen = guard.generation.saturating_add(1);
        *guard = TapSnapshot {
            admitted: false,
            pid: 0,
            launch_epoch_ms: 0,
            element_hash: 0,
            generation: next_gen,
            browse_mode: false,
            forms_mode: false,
        };
        next_gen
    }

    pub fn generation(&self) -> u64 {
        self.snapshot().generation
    }

    /// Nonblocking focused-element verification for tap admission.
    pub fn verify_live(
        &self,
        live_pid: i32,
        live_launch_ms: u64,
        live_element_hash: u64,
    ) -> Option<u64> {
        let guard = self.state.try_lock().ok()?;
        if guard.admitted
            && live_pid > 0
            && live_launch_ms != 0
            && live_element_hash != 0
            && guard.pid == live_pid
            && guard.launch_epoch_ms == live_launch_ms
            && guard.element_hash == live_element_hash
        {
            Some(guard.generation)
        } else {
            None
        }
    }

    /// Strict pre-execution verification: requires exact generation AND exact
    /// focused element identity. A refresh on a different element advances
    /// generation and changes `element_hash`, rejecting old queued commands.
    pub fn verify_exact(
        &self,
        expected_generation: u64,
        expected_pid: i32,
        expected_launch_ms: u64,
        expected_element_hash: u64,
    ) -> bool {
        let Ok(guard) = self.state.try_lock() else {
            return false;
        };
        guard.admitted
            && guard.generation == expected_generation
            && guard.pid == expected_pid
            && guard.launch_epoch_ms == expected_launch_ms
            && guard.element_hash == expected_element_hash
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TapSignalKind {
    Command(crate::commands::Command),
    Browse(crate::commands::BrowseCommand),
    PassiveEdit(u16, u64),
    PassiveTypedChar(u16, u64, char),
    PassiveClipboard(allaloud_runtime::l10n::ClipboardAction),
    ControlInterrupt,
    EmergencyStop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TapSignal {
    pub generation: u64,
    pub element_hash: u64,
    pub kind: TapSignalKind,
}

struct TapContext {
    policy: Mutex<TapPolicy>,
    authority: Arc<TapAuthority>,
    tx: std::sync::mpsc::SyncSender<TapSignal>,
    wake: Option<WakeSignal>,
}

pub struct ScopedEventTap {
    handle: *mut c_void,
}

// SAFETY: handle is refcounted in C and boundedly retired on stop_bounded / Drop.
unsafe impl Send for ScopedEventTap {}

impl ScopedEventTap {
    pub fn start(
        authority: Arc<TapAuthority>,
        tx: std::sync::mpsc::SyncSender<TapSignal>,
    ) -> Result<Self, ReaderError> {
        Self::start_with_wake(authority, tx, None)
    }

    pub fn start_with_wake(
        authority: Arc<TapAuthority>,
        tx: std::sync::mpsc::SyncSender<TapSignal>,
        wake: Option<WakeSignal>,
    ) -> Result<Self, ReaderError> {
        extern "C" fn on_key(
            keycode: u16,
            flags: u64,
            is_down: bool,
            is_repeat: bool,
            unicode_char: u32,
            ctx: *mut c_void,
        ) -> bool {
            if ctx.is_null() {
                return false;
            }
            // SAFETY: ctx lives until C refcount drops to 0 after worker exit.
            let state = unsafe { &*(ctx as *const TapContext) };

            // 1. Independent lock-free Emergency Stop (Ctrl+Shift+Cmd+Escape):
            // zero Mach IPC, revokes tap authority immediately, always pass-through.
            if is_down && crate::commands::is_emergency_stop(keycode, flags) {
                let gen = state.authority.revoke();
                let _ = state.tx.try_send(TapSignal {
                    generation: gen,
                    element_hash: 0,
                    kind: TapSignalKind::EmergencyStop,
                });
                if let Some(ref w) = state.wake {
                    w.notify();
                }
                return false;
            }

            // 2. Bare Control always interrupts speech & Say All immediately, zero Mach IPC.
            if is_down && crate::commands::is_control_interrupt(keycode, flags) {
                let gen = state.authority.generation();
                let _ = state.tx.try_send(TapSignal {
                    generation: gen,
                    element_hash: 0,
                    kind: TapSignalKind::ControlInterrupt,
                });
                if let Some(ref w) = state.wake {
                    w.notify();
                }
                return false;
            }

            let Ok(mut policy) = state.policy.try_lock() else {
                return false;
            };
            let snap = match state.authority.state.try_lock() {
                Ok(g) => *g,
                Err(_) => {
                    policy.clear();
                    return false;
                }
            };
            if !snap.admitted
                || snap.pid <= 0
                || snap.launch_epoch_ms == 0
                || snap.element_hash == 0
            {
                policy.clear();
                return false;
            }

            // 3. Key-up pairing for keys previously consumed on key-down (no AX IPC needed).
            if !is_down {
                if policy.is_browse_consumed(keycode) {
                    return policy.handle_browse(keycode, false, is_repeat, || false);
                }
                if policy.is_command_consumed(keycode) {
                    return policy.handle(keycode, false, is_repeat, || false);
                }
                return false;
            }

            // 4. Explicit AllAloud command chord (Ctrl+Shift+Cmd+...): verify live
            // non-protected target before consuming.
            if let Some(cmd) = crate::commands::Command::from_native(keycode, flags) {
                let Some(live_hash) = live_focus_identity(snap.pid, snap.launch_epoch_ms) else {
                    policy.clear();
                    return false;
                };
                let Some(gen) =
                    state
                        .authority
                        .verify_live(snap.pid, snap.launch_epoch_ms, live_hash)
                else {
                    policy.clear();
                    return false;
                };
                return policy.handle(keycode, true, is_repeat, || {
                    let sent = state
                        .tx
                        .try_send(TapSignal {
                            generation: gen,
                            element_hash: live_hash,
                            kind: TapSignalKind::Command(cmd),
                        })
                        .is_ok();
                    if sent {
                        if let Some(ref w) = state.wake {
                            w.notify();
                        }
                    }
                    sent
                });
            }

            // 5. Active web Browse/Forms command (e.g. H/U/B/F/T/Up/Down/Enter or
            // Escape exiting Forms mode): verify live non-protected target before consuming.
            if snap.browse_mode || snap.forms_mode {
                if let Some(bcmd) =
                    crate::commands::BrowseCommand::from_native(keycode, flags, snap.forms_mode)
                {
                    let Some(live_hash) = live_focus_identity(snap.pid, snap.launch_epoch_ms)
                    else {
                        policy.clear();
                        return false;
                    };
                    let Some(gen) =
                        state
                            .authority
                            .verify_live(snap.pid, snap.launch_epoch_ms, live_hash)
                    else {
                        policy.clear();
                        return false;
                    };
                    let consumed = policy.handle_browse(keycode, true, is_repeat, || {
                        let sent = state
                            .tx
                            .try_send(TapSignal {
                                generation: gen,
                                element_hash: live_hash,
                                kind: TapSignalKind::Browse(bcmd),
                            })
                            .is_ok();
                        if sent {
                            if let Some(ref w) = state.wake {
                                w.notify();
                            }
                        }
                        sent
                    });
                    if consumed {
                        return true;
                    }
                }
            }

            // 6. Ordinary pass-through clipboard cues, editing & typing echo (ZERO synchronous
            // AX Mach IPC; NEVER consumes any ordinary key; IsSecureEventInputEnabled() already gated in C).
            if let Some(action) = crate::commands::passive_clipboard_action(keycode, flags) {
                if state
                    .tx
                    .try_send(TapSignal {
                        generation: snap.generation,
                        element_hash: snap.element_hash,
                        kind: TapSignalKind::PassiveClipboard(action),
                    })
                    .is_ok()
                {
                    if let Some(ref w) = state.wake {
                        w.notify();
                    }
                }
                return false;
            }
            if crate::commands::passive_edit(keycode, flags).is_some() {
                if state
                    .tx
                    .try_send(TapSignal {
                        generation: snap.generation,
                        element_hash: snap.element_hash,
                        kind: TapSignalKind::PassiveEdit(keycode, flags),
                    })
                    .is_ok()
                {
                    if let Some(ref w) = state.wake {
                        w.notify();
                    }
                }
                return false;
            }
            if unicode_char != 0 {
                if let Some(ch) = char::from_u32(unicode_char) {
                    if !ch.is_control()
                        && state
                            .tx
                            .try_send(TapSignal {
                                generation: snap.generation,
                                element_hash: snap.element_hash,
                                kind: TapSignalKind::PassiveTypedChar(keycode, flags, ch),
                            })
                            .is_ok()
                    {
                        if let Some(ref w) = state.wake {
                            w.notify();
                        }
                    }
                }
            }
            false
        }
        extern "C" fn drop_ctx(ctx: *mut c_void) {
            if !ctx.is_null() {
                // SAFETY: called exactly once when C refcount drops to 0.
                let _ = unsafe { Box::from_raw(ctx as *mut TapContext) };
            }
        }
        let ctx = Box::into_raw(Box::new(TapContext {
            policy: Mutex::new(TapPolicy::default()),
            authority,
            tx,
            wake,
        }));
        // SAFETY: C takes ownership of ctx via drop_ctx.
        let handle = unsafe { aa_macos_tap_start(on_key, drop_ctx, ctx.cast()) };
        if handle.is_null() {
            return Err(ReaderError::PermissionDenied);
        }
        Ok(Self { handle })
    }

    pub fn is_alive(&self) -> bool {
        !self.handle.is_null() && unsafe { aa_macos_tap_is_alive(self.handle) }
    }

    pub fn emergency_disable(&self) {
        if !self.handle.is_null() {
            // SAFETY: lock-protected disable; never touches freed tap handle.
            unsafe { aa_macos_tap_disable(self.handle) };
        }
    }

    /// Bounded retirement (at most 2 s). Returns `true` iff tap worker exited cleanly.
    pub fn stop_bounded(mut self) -> bool {
        if self.handle.is_null() {
            return true;
        }
        let handle = self.handle;
        self.handle = std::ptr::null_mut();
        // SAFETY: bounded wait + refcounted release in C.
        unsafe { aa_macos_tap_stop(handle) }
    }
}

impl Drop for ScopedEventTap {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            let handle = self.handle;
            self.handle = std::ptr::null_mut();
            // SAFETY: bounded wait + refcounted release in C.
            let _ = unsafe { aa_macos_tap_stop(handle) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_pid_rejected_before_native_call() {
        assert_eq!(
            scoped_read(0, 0, true).err(),
            Some(ReaderError::WrongTarget)
        );
        assert_eq!(
            scoped_read(-5, 0, false).err(),
            Some(ReaderError::WrongTarget)
        );
        assert_eq!(app_launch_epoch_ms(0), None);
    }

    #[test]
    fn invalid_explicit_voice_is_rejected_without_fallback() {
        assert!(!voice_exists(""));
        assert!(!voice_exists("com.allaloud.nonexistent.voice.9999"));
        let res = NativeSpeechDriver::start(Some("com.allaloud.nonexistent.voice.9999".into()));
        assert_eq!(res.err(), Some(ReaderError::InvalidVoice));
    }

    #[test]
    fn tap_authority_enforces_focused_element_and_rejects_cross_element_refresh() {
        let auth = TapAuthority::new();
        assert_eq!(auth.verify_live(42, 9001, 100), None);
        // Zero element hash or launch epoch cannot be admitted.
        let _ = auth.admit(42, 9001, 0);
        assert_eq!(auth.verify_live(42, 9001, 100), None);

        // Admit element A (hash 100) in app pid 42.
        let g1 = auth.admit(42, 9001, 100);
        assert_eq!(auth.verify_live(42, 9001, 100), Some(g1));
        assert!(auth.verify_exact(g1, 42, 9001, 100));
        // Same app PID, different focused element B (hash 200) fails open!
        assert_eq!(auth.verify_live(42, 9001, 200), None);
        // Different app PID fails open!
        assert_eq!(auth.verify_live(99, 9001, 100), None);
        // Different launch incarnation fails open!
        assert_eq!(auth.verify_live(42, 9002, 100), None);

        // A subsequent successful refresh on element B (hash 200) advances generation
        // and MUST NOT authorize a previously queued command stamped for (g1, hash 100).
        let g2 = auth.admit(42, 9001, 200);
        assert!(g2 > g1);
        assert!(!auth.verify_exact(g1, 42, 9001, 100));
        assert!(!auth.verify_exact(g1, 42, 9001, 200));
        assert!(auth.verify_exact(g2, 42, 9001, 200));

        // Revocation invalidates element B too.
        let g3 = auth.revoke();
        assert!(g3 > g2);
        assert!(!auth.verify_exact(g2, 42, 9001, 200));
        assert_eq!(auth.verify_live(42, 9001, 200), None);
    }

    #[test]
    fn invalid_observer_pid_fails_boundedly_without_hanging() {
        let (tx, _rx) = std::sync::mpsc::sync_channel(4);
        assert_eq!(
            ScopedAxObserver::start(0, tx.clone()).err(),
            Some(ReaderError::WrongTarget)
        );
        assert_eq!(
            ScopedAxObserver::start(999_999, tx).err(),
            Some(ReaderError::Unavailable)
        );
    }

    #[test]
    fn protected_snapshot_redacts_all_content_on_focus_conversion() {
        let snap = AppSnapshot {
            pid: 42,
            launch_epoch_ms: 12345,
            element_hash: 777,
            is_protected: true,
            app_name: Some("Fixture".into()),
            window_title: Some("Login".into()),
            role: "AXTextField".into(),
            subrole: Some("AXSecureTextField".into()),
            name: Some("secret-label".into()),
            description: Some("secret-desc".into()),
            enabled: true,
            focused: true,
            checked: None,
            selected: None,
            expanded: None,
            in_menu_bar: false,
            in_menu: false,
            has_submenu: false,
            in_web_area: false,
            in_dialog: false,
            ime_composing: false,
            level: None,
            pos_in_set: None,
            size_of_set: None,
            text: crate::text::context("should-not-leak".into(), 0, 0),
        };
        let focus = snap.to_focus_event(1);
        assert!(focus.password);
        assert!(focus.content_denied);
        assert_eq!(focus.name, None);
        assert_eq!(focus.description, None);
        assert_eq!(focus.value, None);
        assert_eq!(focus.text, None);
    }

    #[test]
    fn process_incarnation_is_canonical_and_stable_across_polls() {
        let pid = i32::try_from(std::process::id()).unwrap_or(0);
        assert!(pid > 0);
        let first = app_launch_epoch_ms(pid);
        let second = app_launch_epoch_ms(pid);
        assert!(first.is_some());
        assert_eq!(first, second);
    }

    #[test]
    fn runloop_pump_returns_boundedly_for_cli_speech_delivery() {
        let start = std::time::Instant::now();
        pump_runloop_ms(5);
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn tap_authority_rejects_rapid_app_switch_pid_reincarnation_and_aba_focus_change() {
        let auth = TapAuthority::new();
        // Initial admission on PID 100, launch 5000, element 111.
        let g1 = auth.admit(100, 5000, 111);
        assert!(auth.verify_exact(g1, 100, 5000, 111));

        // PID reincarnation: same PID 100, new launch epoch 6000 MUST NOT match g1.
        assert_eq!(auth.verify_live(100, 6000, 111), None);
        assert!(!auth.verify_exact(g1, 100, 6000, 111));

        // Rapid app switch: PID 200 becomes frontmost -> revoke -> switch back to PID 100.
        let g_rev = auth.revoke();
        assert!(g_rev > g1);
        assert_eq!(auth.verify_live(100, 5000, 111), None);
        let g2 = auth.admit(100, 5000, 111);
        assert!(g2 > g_rev);
        // Old queued command from g1 MUST still be rejected even after returning to element 111.
        assert!(!auth.verify_exact(g1, 100, 5000, 111));
        assert!(auth.verify_exact(g2, 100, 5000, 111));

        // Focus A -> B -> A between admission and execution: g2 is invalidated.
        let g3 = auth.admit(100, 5000, 222);
        let g4 = auth.admit(100, 5000, 111);
        assert!(g4 > g3 && g3 > g2);
        assert!(!auth.verify_exact(g2, 100, 5000, 111));
        assert!(auth.verify_exact(g4, 100, 5000, 111));

        // Permission revocation / AX timeout (invalid/zero identity) revokes and fails open.
        let g5 = auth.admit(0, 0, 0);
        assert!(g5 > g4);
        assert!(!auth.snapshot().admitted);
        assert!(!auth.verify_exact(g4, 100, 5000, 111));
    }

    #[test]
    fn split_script_runs_routes_mixed_en_he_ru_without_dropping_neutral_text() {
        let voices = ScriptVoices {
            en: "en".into(),
            he: "he".into(),
            ru: "ru".into(),
        };
        let runs = split_script_runs("Hello world. שלום עולם. Привет мир!", &voices);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs.first().map(|(v, _)| v.as_str()), Some("en"));
        assert_eq!(runs.get(1).map(|(v, _)| v.as_str()), Some("he"));
        assert_eq!(runs.get(2).map(|(v, _)| v.as_str()), Some("ru"));
    }

    #[test]
    fn voice_quality_mapping_and_catalog_metadata() {
        assert_eq!(VoiceQuality::from_raw(1), VoiceQuality::Default);
        assert_eq!(VoiceQuality::from_raw(2), VoiceQuality::Enhanced);
        assert_eq!(VoiceQuality::from_raw(3), VoiceQuality::Premium);
        assert_eq!(VoiceQuality::from_raw(99), VoiceQuality::Default);
        assert_eq!(VoiceQuality::Default.as_str(), "default");
        assert_eq!(VoiceQuality::Enhanced.as_str(), "enhanced");
        assert_eq!(VoiceQuality::Premium.as_str(), "premium");
        // Hermetic native catalog check: AVSpeechSynthesisVoice enumeration returns
        // entries with non-empty opaque identifiers and BCP-47 language tags.
        let voices = list_voices();
        for v in &voices {
            assert!(!v.id.is_empty());
            assert!(!v.language.is_empty());
        }
    }

    #[test]
    fn speech_tuning_maps_logical_rate_and_volume_monotonically() {
        let slow = map_logical_rate_to_avspeech(-10);
        let mid = map_logical_rate_to_avspeech(0);
        let fast = map_logical_rate_to_avspeech(10);
        assert!((slow - 0.25).abs() < 0.001);
        assert!((mid - 0.50).abs() < 0.001);
        assert!((fast - 0.75).abs() < 0.001);
        assert_eq!(map_logical_rate_to_avspeech(-50), slow);
        assert_eq!(map_logical_rate_to_avspeech(50), fast);
        assert!((map_logical_volume_to_avspeech(0) - 0.0).abs() < 0.001);
        assert!((map_logical_volume_to_avspeech(50) - 0.5).abs() < 0.001);
        assert!((map_logical_volume_to_avspeech(100) - 1.0).abs() < 0.001);
        assert_eq!(
            map_logical_volume_to_avspeech(250),
            map_logical_volume_to_avspeech(100)
        );
    }
}
