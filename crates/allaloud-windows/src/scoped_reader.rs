//! Scoped native Windows acquisition for supervised sessions.
//! Verifies exact process incarnation (PID + creation FILETIME), foreground HWND
//! and focused HWND ownership (no fallback on failed GetGUIThreadInfo), explicit
//! native edit class allowlist, pre/post-read protection revalidation, and
//! bounded SendMessageTimeoutW calls (no unbounded synchronous SendMessageW and
//! no fabricated caret zero on malformed UTF-16 selections).
use crate::hook::target_gate::{self, TargetAuthority};
use crate::uia_bridge::native_window_text_allowed;
use allaloud_core::aom::NodeStates;
use allaloud_core::event::{
    AccessibilityEvent, FocusEvent, LiveRegionEvent, Politeness, Role, TextContext,
};
use allaloud_runtime::lifecycle::AppIdentity;
use allaloud_runtime::object_review::{
    ObjectReviewPort, ReviewError, ReviewMove, ReviewObject, ReviewObjectId,
};
use allaloud_runtime::{
    bounded_event_channel, BoundedEventIngress, BoundedEventReceiver, IngressOutcome, LatencyRing,
    LatencySummary, SessionGate, DEFAULT_EVENT_CAPACITY,
};
use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::BSTR;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    AutomationElementMode_Full, TreeScope_Element, UIA_AriaRolePropertyId,
    UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_FullDescriptionPropertyId, UIA_HasKeyboardFocusPropertyId, UIA_HeadingLevelPropertyId,
    UIA_HelpTextPropertyId, UIA_IsEnabledPropertyId, UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsPasswordPropertyId, UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId, UIA_NamePropertyId, UIA_NativeWindowHandlePropertyId,
    UIA_PositionInSetPropertyId, UIA_ProcessIdPropertyId, UIA_RuntimeIdPropertyId,
    UIA_SelectionItemIsSelectedPropertyId, UIA_SizeOfSetPropertyId, UIA_SliderControlTypeId,
    UIA_SpinnerControlTypeId, UIA_ToggleToggleStatePropertyId, UIA_ValueValuePropertyId,
    UIA_PROPERTY_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowTextW, GetWindowThreadProcessId,
    SendMessageTimeoutW, GUITHREADINFO, SMTO_ABORTIFHUNG, SMTO_NORMAL, WM_GETTEXT,
    WM_GETTEXTLENGTH,
};

const MAX_SCOPED_TEXT_CHARS: usize = 16_384;
const SEND_MSG_TIMEOUT_MS: u32 = 150;

/// Immutable process incarnation witness (PID + kernel creation timestamp).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessIncarnation {
    pub pid: u32,
    pub creation_time_100ns: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScopedError {
    WrongTarget,
    StaleIncarnation,
    UnknownFocus,
    Protected,
    Timeout,
    Malformed,
    Unavailable,
}

/// Content-free snapshot of a verified scoped observation.
#[derive(Clone, Debug)]
pub struct ScopedObservation {
    pub pid: u32,
    pub hwnd_raw: isize,
    pub focus_hwnd_raw: isize,
    pub window_title: String,
    pub control_class: String,
    pub is_protected: bool,
    pub text: Option<TextContext>,
    pub explorer_focus: Option<FocusEvent>,
    pub read_ms: u64,
}

/// Rich, pre-read-private interactive UIA focus + text snapshot for live
/// desktop reading (Start Menu, Taskbar, menus, Explorer, Notepad classic &
/// Windows 11 RichEditD2DPT, dialogs, and modern UIA apps).
#[derive(Clone, Debug)]
pub struct InteractiveFocusObservation {
    pub pid: u32,
    pub fg_hwnd_raw: isize,
    pub focus_hwnd_raw: isize,
    pub focus_fingerprint: u64,
    pub focus_runtime_id: Option<String>,
    pub window_title: String,
    pub is_protected: bool,
    pub is_menu: bool,
    pub in_document: bool,
    pub focus_event: FocusEvent,
    pub text: Option<TextContext>,
}

/// Verified, password-redacted UIA web document snapshot scoped to a target process.
#[derive(Clone, Debug)]
pub struct ScopedWebSnapshot {
    pub pid: u32,
    pub hwnd_raw: isize,
    pub window_title: String,
    pub doc_hash: u64,
    pub root: allaloud_core::AomNode,
    pub node_count: usize,
    pub protected_redacted: usize,
    pub live_regions: Vec<LiveRegionEvent>,
    pub active_dialog: Option<String>,
    pub active_dialogs: Vec<(String, String)>,
    pub walk_ms: u64,
}

fn hash_aom_summary(node: &allaloud_core::AomNode, depth: usize, seed: &mut u64) {
    const FNV_PRIME: u64 = 1_099_511_628_211;
    let mix = |s: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *s = (*s ^ u64::from(b)).wrapping_mul(FNV_PRIME);
        }
    };
    if let Some(ref name) = node.name {
        mix(seed, name.as_bytes());
    }
    mix(seed, &(node.children.len() as u64).to_le_bytes());
    if depth < 4 {
        for child in node.children.iter().take(24) {
            hash_aom_summary(child, depth + 1, seed);
        }
    }
}

fn sanitize_web_aom(node: &mut allaloud_core::AomNode) -> (usize, usize) {
    let mut nodes = 1usize;
    let mut redacted = 0usize;
    let is_pw = node.attributes.get("password").is_some_and(|v| v == "true");
    if is_pw {
        node.name = None;
        node.value = None;
        node.children.clear();
        return (nodes, 1);
    }
    for child in &mut node.children {
        let (cn, cr) = sanitize_web_aom(child);
        nodes = nodes.saturating_add(cn);
        redacted = redacted.saturating_add(cr);
    }
    (nodes, redacted)
}

fn collect_uia_text(node: &allaloud_windows_model::uia_snapshot::UiaNode, out: &mut Vec<String>) {
    if node.is_password || node.content_denied {
        return;
    }
    if let Some(ref name) = node.name {
        let t = name.trim();
        if !t.is_empty() && !out.iter().any(|p| p == t) {
            out.push(t.to_owned());
        }
    }
    for child in &node.children {
        collect_uia_text(child, out);
    }
}

/// Extract non-protected ARIA live regions (`live_setting` 1 = Polite, 2 = Assertive)
/// from a captured `UiaNode` tree. Password/denied subtrees are never inspected.
pub fn extract_uia_live_regions(
    root: &allaloud_windows_model::uia_snapshot::UiaNode,
) -> Vec<LiveRegionEvent> {
    fn walk(
        node: &allaloud_windows_model::uia_snapshot::UiaNode,
        depth: usize,
        out: &mut Vec<LiveRegionEvent>,
    ) {
        if depth > 48 || node.is_password || node.content_denied {
            return;
        }
        if let Some(setting) = node.live_setting.filter(|&v| v == 1 || v == 2) {
            let politeness = if setting == 2 {
                Politeness::Assertive
            } else {
                Politeness::Polite
            };
            let mut parts = Vec::new();
            collect_uia_text(node, &mut parts);
            let text = parts.join(" ");
            if !text.trim().is_empty() {
                let region_id = node
                    .automation_id
                    .clone()
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        node.runtime_id.as_ref().map(|rid| {
                            let joined: Vec<String> = rid.iter().map(i32::to_string).collect();
                            format!("uia-live-{}", joined.join(","))
                        })
                    });
                let mut ev = LiveRegionEvent::new(text, politeness);
                ev.region_id = region_id;
                out.push(ev);
            }
        }
        for child in &node.children {
            walk(child, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

/// Locate all open non-protected web modal dialogs inside a `UiaNode` tree in
/// outermost-to-innermost document order as `(dialog_id, title)`.
pub fn find_uia_active_dialogs(
    root: &allaloud_windows_model::uia_snapshot::UiaNode,
) -> Vec<(String, String)> {
    fn walk(
        node: &allaloud_windows_model::uia_snapshot::UiaNode,
        depth: usize,
        out: &mut Vec<(String, String)>,
    ) {
        if depth > 48 || node.is_password || node.content_denied || out.len() >= 8 {
            return;
        }
        let is_dlg = node.is_dialog == Some(true)
            || node.aria_role.as_deref().is_some_and(|r| {
                r.eq_ignore_ascii_case("dialog") || r.eq_ignore_ascii_case("alertdialog")
            });
        if is_dlg {
            let title = node
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    node.children.iter().find_map(|child| {
                        (child.heading_level.is_some()
                            && !child.is_password
                            && !child.content_denied)
                            .then(|| {
                                child
                                    .name
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_owned)
                            })
                            .flatten()
                    })
                })
                .unwrap_or_else(|| "Dialog".to_owned());
            let id = node
                .automation_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    node.runtime_id.as_ref().map(|rid| {
                        let joined: Vec<String> = rid.iter().map(i32::to_string).collect();
                        format!("uia-dlg-{}", joined.join(","))
                    })
                })
                .unwrap_or_else(|| format!("uia-dlg-depth-{depth}-{}", out.len()));
            out.push((id, title));
        }
        for child in &node.children {
            walk(child, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

/// Locate the title of the innermost open non-protected web modal dialog inside a `UiaNode` tree.
pub fn find_uia_active_dialog(
    root: &allaloud_windows_model::uia_snapshot::UiaNode,
) -> Option<String> {
    find_uia_active_dialogs(root).pop().map(|(_, title)| title)
}

/// Acquire a bounded, password-redacted UIA document tree (e.g. Microsoft Edge)
/// scoped strictly to `expected` process incarnation and live foreground window.
pub fn observe_scoped_web_document(
    expected: ProcessIncarnation,
    require_foreground: bool,
) -> Result<ScopedWebSnapshot, ScopedError> {
    crate::com::init_mta();
    let t0 = Instant::now();
    if process_incarnation(expected.pid) != Some(expected) {
        return Err(ScopedError::StaleIncarnation);
    }
    // SAFETY: read-only foreground window query.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return Err(ScopedError::WrongTarget);
    }
    let mut fg_pid = 0u32;
    // SAFETY: read-only window owner query.
    unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
    if require_foreground && fg_pid != expected.pid {
        return Err(ScopedError::WrongTarget);
    }

    let snap = crate::uia_capture::capture_foreground_document_quick()
        .map_err(|_| ScopedError::Unavailable)?;

    // Post-walk authority revalidation: reject stale results if target changed.
    if process_incarnation(expected.pid) != Some(expected) {
        return Err(ScopedError::StaleIncarnation);
    }
    // SAFETY: read-only foreground check.
    let fg_after = unsafe { GetForegroundWindow() };
    if require_foreground && fg_after != fg {
        return Err(ScopedError::WrongTarget);
    }

    let live_regions = extract_uia_live_regions(&snap.root);
    let active_dialogs = find_uia_active_dialogs(&snap.root);
    let active_dialog = active_dialogs.last().map(|(_, title)| title.clone());
    let window_title = snap.provenance.window_title.clone();
    let mut root = allaloud_windows_model::uia_snapshot::to_aom(&snap.root);
    let (node_count, protected_redacted) = sanitize_web_aom(&mut root);
    let mut doc_hash: u64 = 14_695_981_039_346_656_037u64 ^ (fg.0 as usize as u64);
    hash_aom_summary(&root, 0, &mut doc_hash);
    Ok(ScopedWebSnapshot {
        pid: expected.pid,
        hwnd_raw: fg.0 as isize,
        window_title,
        doc_hash,
        root,
        node_count,
        protected_redacted,
        live_regions,
        active_dialog,
        active_dialogs,
        walk_ms: t0.elapsed().as_millis() as u64,
    })
}

/// Move keyboard focus semantically (`SetFocus`) onto a verified, non-protected
/// UIA web control (such as an `<input>` when entering Forms mode from Browse mode).
pub fn focus_scoped_web_node(
    expected: ProcessIncarnation,
    require_foreground: bool,
    runtime_id: &[i32],
) -> bool {
    if runtime_id.is_empty() || process_incarnation(expected.pid) != Some(expected) {
        return false;
    }
    crate::com::init_mta();
    // SAFETY: read-only foreground window & owner check.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return false;
    }
    let mut fg_pid = 0u32;
    // SAFETY: read-only window owner query.
    unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
    if require_foreground && fg_pid != expected.pid {
        return false;
    }
    let Ok(uia) = crate::uia_capture::automation() else {
        return false;
    };
    // SAFETY: fg is a valid live HWND owned by expected.pid.
    let Ok(root_el) = (unsafe { uia.ElementFromHandle(fg) }) else {
        return false;
    };
    let Some(el) = crate::uia_bridge::find_by_runtime_id(&uia, &root_el, runtime_id) else {
        return false;
    };
    if !crate::uia_bridge::text_acquisition_allowed(&el) {
        return false;
    }
    if process_incarnation(expected.pid) != Some(expected) {
        return false;
    }
    // SAFETY: read-only foreground check + semantic SetFocus on verified element.
    if require_foreground && unsafe { GetForegroundWindow() } != fg {
        return false;
    }
    // SAFETY: verified non-protected live element.
    unsafe { el.SetFocus() }.is_ok()
}

/// Activate a verified, non-protected UIA web element by RuntimeId inside the
/// currently owned foreground window. Never activates stale or cross-app nodes.
pub fn activate_scoped_web_node(
    expected: ProcessIncarnation,
    require_foreground: bool,
    runtime_id: &[i32],
) -> bool {
    if runtime_id.is_empty() || process_incarnation(expected.pid) != Some(expected) {
        return false;
    }
    crate::com::init_mta();
    // SAFETY: read-only foreground window & owner check.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return false;
    }
    let mut fg_pid = 0u32;
    // SAFETY: read-only window owner query.
    unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
    if require_foreground && fg_pid != expected.pid {
        return false;
    }
    let Ok(uia) = crate::uia_capture::automation() else {
        return false;
    };
    // SAFETY: fg is a valid live HWND owned by expected.pid.
    let Ok(root_el) = (unsafe { uia.ElementFromHandle(fg) }) else {
        return false;
    };
    let Some(el) = crate::uia_bridge::find_by_runtime_id(&uia, &root_el, runtime_id) else {
        return false;
    };
    if !crate::uia_bridge::text_acquisition_allowed(&el) {
        return false;
    }
    // Revalidate incarnation & foreground immediately before action.
    if process_incarnation(expected.pid) != Some(expected) {
        return false;
    }
    // SAFETY: read-only foreground check.
    if require_foreground && unsafe { GetForegroundWindow() } != fg {
        return false;
    }
    crate::uia_bridge::do_default_action(&el).is_ok()
}

/// Acquire rich UIA focus metadata for non-edit targets (such as File Explorer
/// items, selection state, and folder names) scoped strictly to `expected`.
fn observe_scoped_uia_focus(
    expected: ProcessIncarnation,
    fg: HWND,
    window_class: &str,
    window_title: &str,
    require_foreground: bool,
) -> Option<FocusEvent> {
    crate::com::init_mta();
    let uia = crate::uia_capture::automation().ok()?;
    let chain = crate::uia_capture::focus_chain(&uia);
    if chain.is_empty() {
        return None;
    }
    if process_incarnation(expected.pid) != Some(expected) {
        return None;
    }
    // SAFETY: read-only foreground check.
    if require_foreground && unsafe { GetForegroundWindow() } != fg {
        return None;
    }
    let mut ev = allaloud_windows_model::event_trace::focus_event_from_chain(
        &chain,
        Some(window_class),
        (!window_title.is_empty()).then_some(window_title),
    )?;
    if ev.password || ev.content_denied {
        ev.password = true;
        ev.content_denied = true;
        ev.name = None;
        ev.value = None;
        ev.text = None;
    }
    Some(ev)
}

fn fnv1a_mix(seed: &mut u64, bytes: &[u8]) {
    const FNV_PRIME: u64 = 1_099_511_628_211;
    for &b in bytes {
        *seed = (*seed ^ u64::from(b)).wrapping_mul(FNV_PRIME);
    }
}

fn uia_focus_fingerprint(
    fg_raw: isize,
    focus_raw: isize,
    leaf: &allaloud_windows_model::uia_snapshot::UiaNode,
) -> u64 {
    let mut h: u64 = 14_695_981_039_346_656_037u64;
    fnv1a_mix(&mut h, &(fg_raw as u64).to_le_bytes());
    fnv1a_mix(&mut h, &(focus_raw as u64).to_le_bytes());
    fnv1a_mix(&mut h, &leaf.control_type.to_le_bytes());
    if let Some(ref rid) = leaf.runtime_id {
        for &part in rid {
            fnv1a_mix(&mut h, &part.to_le_bytes());
        }
    }
    if let Some(ref name) = leaf.name {
        fnv1a_mix(&mut h, name.as_bytes());
    }
    if let Some(ref aid) = leaf.automation_id {
        fnv1a_mix(&mut h, aid.as_bytes());
    }
    if let Some(pos) = leaf.position_in_set {
        fnv1a_mix(&mut h, &pos.to_le_bytes());
    }
    if h == 0 {
        1
    } else {
        h
    }
}

/// Observe live interactive Windows UIA focus (menus, Start Menu, Taskbar,
/// File Explorer, Notepad classic & Win11 RichEditD2DPT, dialogs, and modern
/// controls) while strictly enforcing pre-read password/protected refusal and
/// process-incarnation verification.
pub fn observe_live_interactive_focus(
    expected: ProcessIncarnation,
    require_foreground: bool,
) -> Result<InteractiveFocusObservation, ScopedError> {
    let current = process_incarnation(expected.pid).ok_or_else(|| {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        ScopedError::StaleIncarnation
    })?;
    if current != expected {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::StaleIncarnation);
    }

    // SAFETY: read-only Win32 foreground window & owner PID queries.
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::WrongTarget);
    }
    let mut fg_pid: u32 = 0;
    // SAFETY: valid out-pointer for PID.
    let fg_tid = unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
    if require_foreground && fg_pid != expected.pid {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::WrongTarget);
    }

    let focus_hwnd = focused_hwnd_for_thread(fg_tid).unwrap_or(fg);

    // Pre-acquisition Win32 password/protection gate BEFORE any UIA or title read.
    if (focus_hwnd != fg && !native_window_text_allowed(focus_hwnd))
        || !crate::uia_bridge::focused_native_window_allowed()
    {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        return Err(ScopedError::Protected);
    }

    crate::com::init_mta();
    let window_class = read_class_name(fg).unwrap_or_default();
    let focus_class = read_class_name(focus_hwnd).unwrap_or_default();
    let window_title = read_window_title(fg);

    if let Ok(uia) = crate::uia_capture::automation() {
        let chain = crate::uia_capture::focus_chain(&uia);
        if process_incarnation(expected.pid) != Some(expected) {
            let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
            return Err(ScopedError::StaleIncarnation);
        }
        // SAFETY: read-only foreground check.
        if require_foreground && unsafe { GetForegroundWindow() } != fg {
            let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
            return Err(ScopedError::WrongTarget);
        }
        if let Some(leaf) = chain.last() {
            if leaf.is_password || leaf.content_denied {
                let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
                return Err(ScopedError::Protected);
            }
            let mut fe = allaloud_windows_model::event_trace::focus_event_from_chain(
                &chain,
                (!window_class.is_empty()).then_some(window_class.as_str()),
                (!window_title.is_empty()).then_some(window_title.as_str()),
            )
            .unwrap_or_else(|| FocusEvent::new(Role::Generic));
            if fe.password || fe.content_denied {
                let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
                return Err(ScopedError::Protected);
            }
            if fe.name.is_none() && !window_title.is_empty() {
                fe.name = Some(window_title.clone());
            }
            if is_admitted_native_edit_class(&focus_class)
                && matches!(fe.role, Role::Edit | Role::Document)
            {
                fe.plain_edit = !is_richedit_class(&focus_class);
            }

            let is_menu =
                fe.in_menu || fe.in_menu_bar || matches!(fe.role, Role::MenuItem | Role::MenuBar);
            let in_document = chain
                .iter()
                .any(|n| n.control_type == UIA_DocumentControlTypeId.0);
            let is_text_target = matches!(fe.role, Role::Edit | Role::Document | Role::ComboBox)
                || is_admitted_native_edit_class(&focus_class);

            let text = if is_text_target {
                let read = crate::text_context::read_focused(&uia).or_else(|| {
                    if focus_hwnd != fg && is_admitted_native_edit_class(&focus_class) {
                        read_native_edit_text(focus_hwnd, is_richedit_class(&focus_class)).ok()
                    } else {
                        None
                    }
                });
                // Post-read protection revalidation before returning text.
                if (focus_hwnd != fg && !native_window_text_allowed(focus_hwnd))
                    || !crate::uia_bridge::focused_native_window_allowed()
                {
                    let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
                    return Err(ScopedError::Protected);
                }
                read
            } else {
                None
            };
            fe.text = text.clone();

            let focus_fingerprint =
                uia_focus_fingerprint(fg.0 as isize, focus_hwnd.0 as isize, leaf);
            let focus_runtime_id = leaf.runtime_id.as_ref().filter(|v| !v.is_empty()).map(|v| {
                v.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            });
            return Ok(InteractiveFocusObservation {
                pid: expected.pid,
                fg_hwnd_raw: fg.0 as isize,
                focus_hwnd_raw: focus_hwnd.0 as isize,
                focus_fingerprint,
                focus_runtime_id,
                window_title,
                is_protected: false,
                is_menu,
                in_document,
                focus_event: fe,
                text,
            });
        }
    }

    // Fallback to scoped Win32 observation if UIA focus_chain returned empty.
    let obs = observe_scoped(expected, require_foreground)?;
    if obs.is_protected {
        return Err(ScopedError::Protected);
    }
    let mut fe = obs
        .explorer_focus
        .unwrap_or_else(|| FocusEvent::new(Role::Edit));
    if fe.name.is_none() && !obs.window_title.is_empty() {
        fe.name = Some(obs.window_title.clone());
    }
    fe.text = obs.text.clone();
    let is_menu = fe.in_menu || fe.in_menu_bar || matches!(fe.role, Role::MenuItem | Role::MenuBar);
    let fp = (obs.focus_hwnd_raw as u64).max(1);
    Ok(InteractiveFocusObservation {
        pid: obs.pid,
        fg_hwnd_raw: obs.hwnd_raw,
        focus_hwnd_raw: obs.focus_hwnd_raw,
        focus_fingerprint: fp,
        focus_runtime_id: None,
        window_title: obs.window_title,
        is_protected: false,
        is_menu,
        in_document: false,
        focus_event: fe,
        text: obs.text,
    })
}

/// Query exact kernel process creation time for `pid`.
pub fn process_incarnation(pid: u32) -> Option<ProcessIncarnation> {
    if pid == 0 {
        return None;
    }
    // SAFETY: read-only PROCESS_QUERY_LIMITED_INFORMATION handle, closed immediately.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return None;
        }
        let ts = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        (ts != 0).then_some(ProcessIncarnation {
            pid,
            creation_time_100ns: ts,
        })
    }
}

/// Explicit allowlist of standard native Win32 edit classes whose ES_PASSWORD
/// style and EM_GETSEL/WM_GETTEXT contracts are known. Never match arbitrary
/// class names merely containing the substring "EDIT".
pub fn is_admitted_native_edit_class(class: &str) -> bool {
    let upper = class.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "EDIT" | "RICHEDIT20W" | "RICHEDIT50W" | "RICHEDIT60W" | "RICHEDITD2DPT" | "SCINTILLA"
    )
}

/// RichEdit 2.0+ controls (including Windows 11 Notepad's `RichEditD2DPT`)
/// count line breaks as a single `\r` code unit in `EM_GETSEL`, while
/// `WM_GETTEXT` returns `\r\n` (2 code units). Normalizing `\r\n` to `\n`
/// aligns `EM_GETSEL` offsets to the exact line and character.
pub fn is_richedit_class(class: &str) -> bool {
    let upper = class.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "RICHEDIT20W" | "RICHEDIT50W" | "RICHEDIT60W" | "RICHEDITD2DPT"
    )
}

fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: initialized stack buffer, bounded length.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    let Ok(n) = usize::try_from(len) else {
        return String::new();
    };
    buf.get(..n)
        .map(String::from_utf16_lossy)
        .unwrap_or_default()
}

fn read_class_name(hwnd: HWND) -> Option<String> {
    let mut buf = [0u16; 128];
    // SAFETY: initialized stack buffer, bounded length.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    let n = usize::try_from(len).ok()?;
    if n == 0 || n >= buf.len() {
        return None;
    }
    Some(String::from_utf16_lossy(buf.get(..n)?))
}

fn send_bounded(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Result<usize, ScopedError> {
    let mut result: usize = 0;
    // SAFETY: SendMessageTimeoutW bounds execution to SEND_MSG_TIMEOUT_MS and aborts if hung.
    let status = unsafe {
        SendMessageTimeoutW(
            hwnd,
            msg,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG | SMTO_NORMAL,
            SEND_MSG_TIMEOUT_MS,
            Some(&mut result),
        )
    };
    if status.0 == 0 {
        return Err(ScopedError::Timeout);
    }
    Ok(result)
}

#[cfg(test)]
fn parse_edit_selection(
    text: String,
    sel_start_utf16: usize,
    sel_end_utf16: usize,
) -> Result<TextContext, ScopedError> {
    parse_edit_selection_with_mode(text, sel_start_utf16, sel_end_utf16, false)
}

fn parse_edit_selection_with_mode(
    text: String,
    sel_start_utf16: usize,
    sel_end_utf16: usize,
    is_richedit: bool,
) -> Result<TextContext, ScopedError> {
    if sel_start_utf16 > sel_end_utf16 {
        return Err(ScopedError::Malformed);
    }
    let normalized = if is_richedit {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    let start_scalar =
        utf16_to_scalar(&normalized, sel_start_utf16).ok_or(ScopedError::Malformed)?;
    let end_scalar = utf16_to_scalar(&normalized, sel_end_utf16).ok_or(ScopedError::Malformed)?;
    let selection = (start_scalar != end_scalar).then_some((start_scalar, end_scalar));
    Ok(TextContext {
        text: normalized,
        caret: end_scalar,
        selection,
        font: None,
        word: None,
        misspelled: Vec::new(),
        structure: None,
        line: None,
    })
}

/// Read bounded text and caret from a verified non-protected native edit HWND
/// using bounded SendMessageTimeoutW. Rejects timeouts, hangs, and malformed
/// UTF-16 selections instead of fabricating caret 0.
fn read_native_edit_text(hwnd: HWND, is_richedit: bool) -> Result<TextContext, ScopedError> {
    const EM_GETSEL: u32 = 0x00B0;

    if !native_window_text_allowed(hwnd) {
        return Err(ScopedError::Protected);
    }
    let count = send_bounded(hwnd, WM_GETTEXTLENGTH, WPARAM(0), LPARAM(0))?;
    if count > MAX_SCOPED_TEXT_CHARS {
        return Err(ScopedError::Malformed);
    }
    let mut buf = vec![0u16; count.saturating_add(1)];
    let copied = send_bounded(
        hwnd,
        WM_GETTEXT,
        WPARAM(buf.len()),
        LPARAM(buf.as_mut_ptr() as isize),
    )?;
    if copied > count {
        return Err(ScopedError::Malformed);
    }
    let units = buf.get(..copied).ok_or(ScopedError::Malformed)?;
    let text = String::from_utf16(units).map_err(|_| ScopedError::Malformed)?;

    let mut sel_start: u32 = 0;
    let mut sel_end: u32 = 0;
    let _ = send_bounded(
        hwnd,
        EM_GETSEL,
        WPARAM(&mut sel_start as *mut u32 as usize),
        LPARAM(&mut sel_end as *mut u32 as isize),
    )?;

    if !native_window_text_allowed(hwnd) {
        return Err(ScopedError::Protected);
    }
    parse_edit_selection_with_mode(text, sel_start as usize, sel_end as usize, is_richedit)
}

fn utf16_to_scalar(text: &str, target_units: usize) -> Option<usize> {
    let mut units = 0usize;
    let mut scalars = 0usize;
    for ch in text.chars() {
        if units == target_units {
            return Some(scalars);
        }
        units = units.checked_add(ch.len_utf16())?;
        if units > target_units {
            return None;
        }
        scalars += 1;
    }
    (units == target_units).then_some(scalars)
}

fn focused_hwnd_for_thread(tid: u32) -> Option<HWND> {
    if tid == 0 {
        return None;
    }
    let mut gui = GUITHREADINFO {
        cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).ok()?,
        ..GUITHREADINFO::default()
    };
    // SAFETY: cbSize initialized; strictly requires non-null hwndFocus (no fallback to fg).
    if unsafe { GetGUIThreadInfo(tid, &mut gui) }.is_err() || gui.hwndFocus.0.is_null() {
        return None;
    }
    Some(gui.hwndFocus)
}

/// Fast non-content live focus revalidation before executing a queued command.
/// Confirms that the current foreground HWND, focused child HWND, process
/// incarnation, and non-protected status still match `expected` and the
/// coherently admitted `expected_generation`.
pub fn revalidate_live_command_target(
    expected: ProcessIncarnation,
    require_foreground: bool,
    expected_generation: u64,
) -> bool {
    if process_incarnation(expected.pid) != Some(expected) {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return false;
    }
    // SAFETY: read-only foreground window query.
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return false;
    }
    let mut fg_pid: u32 = 0;
    // SAFETY: valid out-pointer for PID.
    let fg_tid = unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
    if require_foreground && fg_pid != expected.pid {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return false;
    }
    let Some(focus_hwnd) = focused_hwnd_for_thread(fg_tid) else {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        return false;
    };
    let mut focus_pid: u32 = 0;
    // SAFETY: verify focus HWND belongs to the exact target PID.
    unsafe {
        let _ = GetWindowThreadProcessId(focus_hwnd, Some(&mut focus_pid));
    }
    if focus_pid != expected.pid {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return false;
    }
    let allowed = native_window_text_allowed(focus_hwnd);
    if !allowed {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        return false;
    }
    target_gate::verify_live_target(
        fg.0 as isize,
        focus_hwnd.0 as isize,
        expected.pid,
        expected.creation_time_100ns,
        allowed,
    ) == Some(expected_generation)
}

/// Perform one strictly scoped observation of `expected` process incarnation.
/// Revalidates exact foreground HWND, focused HWND, process incarnation, and
/// non-protected status before AND after content acquisition.
pub fn observe_scoped(
    expected: ProcessIncarnation,
    require_foreground: bool,
) -> Result<ScopedObservation, ScopedError> {
    let t0 = Instant::now();
    let current = process_incarnation(expected.pid).ok_or_else(|| {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        ScopedError::StaleIncarnation
    })?;
    if current != expected {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::StaleIncarnation);
    }

    // SAFETY: read-only foreground window query.
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::WrongTarget);
    }
    let mut fg_pid: u32 = 0;
    // SAFETY: valid out-pointer for PID.
    let fg_tid = unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
    if require_foreground && fg_pid != expected.pid {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::WrongTarget);
    }

    // Reject failed GetGUIThreadInfo or missing focused HWND (no fallback to fg).
    let Some(focus_hwnd) = focused_hwnd_for_thread(fg_tid) else {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        return Err(ScopedError::UnknownFocus);
    };

    let mut focus_pid: u32 = 0;
    // SAFETY: verify focus HWND belongs to the exact target PID.
    unsafe {
        let _ = GetWindowThreadProcessId(focus_hwnd, Some(&mut focus_pid));
    }
    if focus_pid != expected.pid {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::WrongTarget);
    }

    // Pre-acquisition privacy gate BEFORE reading any text or title.
    if !native_window_text_allowed(focus_hwnd) {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        return Err(ScopedError::Protected);
    }

    let Some(control_class) = read_class_name(focus_hwnd) else {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        return Err(ScopedError::UnknownFocus);
    };
    let window_title = read_window_title(fg);

    let text = if is_admitted_native_edit_class(&control_class) {
        match read_native_edit_text(focus_hwnd, is_richedit_class(&control_class)) {
            Ok(ctx) => Some(ctx),
            Err(err) => {
                let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
                return Err(err);
            }
        }
    } else {
        None
    };

    // Final post-read revalidation: incarnation, foreground HWND, focused HWND, and protection.
    let after = process_incarnation(expected.pid).ok_or_else(|| {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        ScopedError::StaleIncarnation
    })?;
    if after != expected {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::StaleIncarnation);
    }
    if require_foreground {
        // SAFETY: verify foreground did not change during the read.
        let fg_after = unsafe { GetForegroundWindow() };
        if fg_after != fg {
            let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
            return Err(ScopedError::WrongTarget);
        }
    }
    if focused_hwnd_for_thread(fg_tid) != Some(focus_hwnd) {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        return Err(ScopedError::UnknownFocus);
    }
    if !native_window_text_allowed(focus_hwnd) {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        return Err(ScopedError::Protected);
    }

    let explorer_focus = if !is_admitted_native_edit_class(&control_class) {
        let fg_class = read_class_name(fg).unwrap_or_else(|| control_class.clone());
        observe_scoped_uia_focus(expected, fg, &fg_class, &window_title, require_foreground)
    } else {
        None
    };

    let _ = target_gate::admit_target(
        expected.pid,
        expected.creation_time_100ns,
        fg.0 as isize,
        focus_hwnd.0 as isize,
    );
    Ok(ScopedObservation {
        pid: expected.pid,
        hwnd_raw: fg.0 as isize,
        focus_hwnd_raw: focus_hwnd.0 as isize,
        window_title,
        control_class,
        is_protected: false,
        text,
        explorer_focus,
        read_ms: t0.elapsed().as_millis() as u64,
    })
}

impl ScopedObservation {
    pub fn to_focus_event(&self) -> FocusEvent {
        if let Some(ref rich) = self.explorer_focus {
            let mut ev = rich.clone();
            ev.platform.window_id = Some(format!(
                "win:{}:{}:{}",
                self.pid, self.hwnd_raw, self.focus_hwnd_raw
            ));
            if ev.platform.top_window_class.is_none() {
                ev.platform.top_window_class = Some(self.control_class.clone());
            }
            if ev.platform.window_class.is_none() {
                ev.platform.window_class = Some(self.control_class.clone());
            }
            if self.is_protected {
                ev.password = true;
                ev.content_denied = true;
                ev.name = None;
                ev.value = None;
                ev.text = None;
            }
            return ev;
        }
        let role = if is_admitted_native_edit_class(&self.control_class) {
            Role::Edit
        } else {
            Role::Window
        };
        let mut ev = FocusEvent::new(role);
        ev.window_title = (!self.window_title.is_empty()).then(|| self.window_title.clone());
        ev.multi_line = is_admitted_native_edit_class(&self.control_class);
        ev.platform.window_id = Some(format!(
            "win:{}:{}:{}",
            self.pid, self.hwnd_raw, self.focus_hwnd_raw
        ));
        ev.platform.element_class = Some(self.control_class.clone());
        if self.is_protected {
            ev.password = true;
            ev.content_denied = true;
            ev.text = None;
            ev.value = None;
        } else {
            ev.text = self.text.clone();
        }
        ev
    }
}

/// Bounded scoped reader harness pairing [`SessionGate`], [`BoundedEventIngress`],
/// and latency accounting.
pub struct ScopedSessionHarness {
    pub gate: Arc<SessionGate>,
    pub ingress: BoundedEventIngress,
    pub rx: BoundedEventReceiver,
    pub latencies: LatencyRing,
    pub reads: u64,
    pub protected_refusals: u64,
    pub unknown_focus_refusals: u64,
    pub wrong_target_refusals: u64,
    pub timeout_errors: u64,
}

impl ScopedSessionHarness {
    pub fn new(session_id: u64) -> Self {
        let gate = SessionGate::new(session_id);
        let (ingress, rx) = bounded_event_channel(Arc::clone(&gate), DEFAULT_EVENT_CAPACITY);
        Self {
            gate,
            ingress,
            rx,
            latencies: LatencyRing::new(512),
            reads: 0,
            protected_refusals: 0,
            unknown_focus_refusals: 0,
            wrong_target_refusals: 0,
            timeout_errors: 0,
        }
    }

    pub fn poll_once(
        &mut self,
        expected: ProcessIncarnation,
        require_foreground: bool,
    ) -> Result<IngressOutcome, ScopedError> {
        match observe_scoped(expected, require_foreground) {
            Ok(obs) => {
                self.reads = self.reads.saturating_add(1);
                self.latencies.push(obs.read_ms);
                let gen = self.gate.generation();
                let doc = self.gate.document_epoch();
                Ok(self
                    .ingress
                    .admit(gen, doc, AccessibilityEvent::Focus(obs.to_focus_event())))
            }
            Err(ScopedError::Protected) => {
                self.protected_refusals = self.protected_refusals.saturating_add(1);
                let _ = self.gate.advance_generation();
                Err(ScopedError::Protected)
            }
            Err(ScopedError::UnknownFocus) => {
                self.unknown_focus_refusals = self.unknown_focus_refusals.saturating_add(1);
                let _ = self.gate.advance_generation();
                Err(ScopedError::UnknownFocus)
            }
            Err(ScopedError::Timeout) => {
                self.timeout_errors = self.timeout_errors.saturating_add(1);
                let _ = self.gate.advance_generation();
                Err(ScopedError::Timeout)
            }
            Err(err) => {
                self.wrong_target_refusals = self.wrong_target_refusals.saturating_add(1);
                let _ = self.gate.advance_generation();
                Err(err)
            }
        }
    }

    pub fn latency_summary(&self) -> LatencySummary {
        self.latencies.summary()
    }
}

/// Maximum lifetime of an epoch-bound cached UIA element handle before
/// forcing a fresh verified lookup.
const REVIEW_CACHE_TTL: Duration = Duration::from_secs(2);

/// Content-free pre-read privacy properties fetched in a single `TreeScope_Element`
/// round-trip BEFORE any Name, Value, Description, or HelpText is ever requested.
const REVIEW_PRIVACY_PRECHECK_PROPS: &[UIA_PROPERTY_ID] = &[
    UIA_ProcessIdPropertyId,
    UIA_ControlTypePropertyId,
    UIA_IsPasswordPropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_RuntimeIdPropertyId,
];

/// Safe metadata properties fetched in a single `TreeScope_Element` `BuildUpdatedCache`
/// call ONLY after [`REVIEW_PRIVACY_PRECHECK_PROPS`] confirms the element belongs to
/// the scoped app and is NOT protected/password. Explicitly omits `Value`/`RangeValue`.
const REVIEW_SAFE_META_PROPS: &[UIA_PROPERTY_ID] = &[
    UIA_NamePropertyId,
    UIA_AriaRolePropertyId,
    UIA_HeadingLevelPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_PositionInSetPropertyId,
    UIA_SizeOfSetPropertyId,
    UIA_FullDescriptionPropertyId,
    UIA_HelpTextPropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
];

struct CachedReviewHandle {
    app_pid: u32,
    launch_epoch_ms: u64,
    fg_hwnd_raw: isize,
    runtime_id: Vec<i32>,
    is_protected: bool,
    has_children: bool,
    cached_at: Instant,
    handle: Box<dyn Any>,
}

fn get_or_init_erased<T: Clone + 'static, E>(
    slot: &mut Option<Box<dyn Any>>,
    init: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if let Some(val) = slot.as_ref().and_then(|b| b.downcast_ref::<T>()) {
        return Ok(val.clone());
    }
    let created = init()?;
    *slot = Some(Box::new(created.clone()));
    Ok(created)
}

fn downcast_erased_like<T: Clone + 'static>(slot: &dyn Any, _witness: &T) -> Option<T> {
    slot.downcast_ref::<T>().cloned()
}

/// Bounded, single-step, pre-read-private Windows UIA object-review adapter
/// implementing [`ObjectReviewPort`]. Caches the UIA client, ControlView walker,
/// content-free privacy/metadata `CacheRequest`s, and one epoch-bound live UIA
/// element handle keyed by `(app_pid, launch_epoch_ms, fg_hwnd_raw, runtime_id)`
/// with strict pre-read privacy and immediate stale-handle invalidation.
pub struct WindowsObjectReviewAdapter {
    require_foreground: bool,
    uia_reads: Option<Arc<AtomicU64>>,
    cached_uia: Option<Box<dyn Any>>,
    cached_walker: Option<Box<dyn Any>>,
    cached_privacy_req: Option<Box<dyn Any>>,
    cached_meta_req: Option<Box<dyn Any>>,
    cached_handle: Option<CachedReviewHandle>,
    cache_hits: u64,
    cache_misses: u64,
    stale_invalidations: u64,
}

impl WindowsObjectReviewAdapter {
    pub fn new(require_foreground: bool, uia_reads: Option<Arc<AtomicU64>>) -> Self {
        Self {
            require_foreground,
            uia_reads,
            cached_uia: None,
            cached_walker: None,
            cached_privacy_req: None,
            cached_meta_req: None,
            cached_handle: None,
            cache_hits: 0,
            cache_misses: 0,
            stale_invalidations: 0,
        }
    }

    /// Drop any cached live element handle immediately (e.g. on app switch,
    /// focus exit, window change, or protected-control transition).
    pub fn clear_cache(&mut self) {
        self.cached_handle = None;
    }

    pub fn cache_hits(&self) -> u64 {
        self.cache_hits
    }

    pub fn cache_misses(&self) -> u64 {
        self.cache_misses
    }

    pub fn stale_invalidations(&self) -> u64 {
        self.stale_invalidations
    }

    fn count_call(&self) {
        if let Some(ref c) = self.uia_reads {
            c.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn verify_app_and_fg(&mut self, app: &AppIdentity) -> Result<HWND, ReviewError> {
        let inc = process_incarnation(app.pid).ok_or_else(|| {
            self.clear_cache();
            ReviewError::Stale
        })?;
        if inc.creation_time_100ns != app.launch_epoch_ms {
            self.clear_cache();
            return Err(ReviewError::Stale);
        }
        // SAFETY: read-only foreground window query.
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_invalid() || fg.0.is_null() {
            self.clear_cache();
            return Err(ReviewError::NoTarget);
        }
        if self.require_foreground {
            let mut fg_pid = 0u32;
            // SAFETY: valid out-pointer for PID.
            unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
            if fg_pid != app.pid {
                self.clear_cache();
                return Err(ReviewError::Stale);
            }
        }
        if let Some(ref entry) = self.cached_handle {
            if entry.app_pid != app.pid
                || entry.launch_epoch_ms != app.launch_epoch_ms
                || entry.fg_hwnd_raw != fg.0 as isize
                || entry.cached_at.elapsed() >= REVIEW_CACHE_TTL
            {
                self.cached_handle = None;
                self.stale_invalidations = self.stale_invalidations.saturating_add(1);
            }
        }
        Ok(fg)
    }

    fn store_cached_handle<T: 'static>(
        &mut self,
        app: &AppIdentity,
        fg: HWND,
        runtime_id: Vec<i32>,
        is_protected: bool,
        has_children: bool,
        el: T,
    ) {
        self.cached_handle = Some(CachedReviewHandle {
            app_pid: app.pid,
            launch_epoch_ms: app.launch_epoch_ms,
            fg_hwnd_raw: fg.0 as isize,
            runtime_id,
            is_protected,
            has_children,
            cached_at: Instant::now(),
            handle: Box::new(el),
        });
    }
}

fn hash_runtime_id(rid: &[i32]) -> u64 {
    let mut h: u64 = 14_695_981_039_346_656_037u64;
    for &part in rid {
        fnv1a_mix(&mut h, &part.to_le_bytes());
    }
    if h == 0 {
        1
    } else {
        h
    }
}

fn is_leaf_review_control_type(control_type: i32) -> bool {
    // Button (50000), CheckBox (50002), Edit (50004), Image (50006),
    // RadioButton (50013), Slider (50015), Text (50020).
    matches!(
        control_type,
        50000 | 50002 | 50004 | 50006 | 50013 | 50015 | 50020
    )
}

fn is_value_bearing_review_control(control_type: i32) -> bool {
    control_type == UIA_EditControlTypeId.0
        || control_type == UIA_ComboBoxControlTypeId.0
        || control_type == UIA_SliderControlTypeId.0
        || control_type == UIA_SpinnerControlTypeId.0
}

impl ObjectReviewPort for WindowsObjectReviewAdapter {
    fn focused_object(&mut self, app: &AppIdentity) -> Result<ReviewObject, ReviewError> {
        crate::com::init_mta();
        let fg = self.verify_app_and_fg(app)?;
        self.count_call();

        let uia = get_or_init_erased(&mut self.cached_uia, || {
            crate::uia_capture::automation().map_err(|_| ReviewError::Unavailable)
        })?;
        let walker = get_or_init_erased(&mut self.cached_walker, || {
            // SAFETY: valid COM automation client.
            unsafe { uia.ControlViewWalker() }.map_err(|_| ReviewError::Unavailable)
        })?;
        let privacy_req = get_or_init_erased(&mut self.cached_privacy_req, || {
            // SAFETY: building content-free pre-read privacy cache request.
            unsafe {
                let req = uia
                    .CreateCacheRequest()
                    .map_err(|_| ReviewError::Unavailable)?;
                for &p in REVIEW_PRIVACY_PRECHECK_PROPS {
                    req.AddProperty(p).map_err(|_| ReviewError::Unavailable)?;
                }
                req.SetTreeScope(TreeScope_Element)
                    .map_err(|_| ReviewError::Unavailable)?;
                req.SetAutomationElementMode(AutomationElementMode_Full)
                    .map_err(|_| ReviewError::Unavailable)?;
                Ok(req)
            }
        })?;
        let meta_req = get_or_init_erased(&mut self.cached_meta_req, || {
            // SAFETY: building safe non-value metadata cache request.
            unsafe {
                let req = uia
                    .CreateCacheRequest()
                    .map_err(|_| ReviewError::Unavailable)?;
                for &p in REVIEW_SAFE_META_PROPS {
                    req.AddProperty(p).map_err(|_| ReviewError::Unavailable)?;
                }
                req.SetTreeScope(TreeScope_Element)
                    .map_err(|_| ReviewError::Unavailable)?;
                req.SetAutomationElementMode(AutomationElementMode_Full)
                    .map_err(|_| ReviewError::Unavailable)?;
                Ok(req)
            }
        })?;

        // 1. Single cross-process COM call: focused element + content-free privacy batch.
        // SAFETY: read-only focused element query with content-free privacy request.
        let el = unsafe { uia.GetFocusedElementBuildCache(&privacy_req) }
            .map_err(|_| ReviewError::NoTarget)?;
        let el_pid = unsafe { el.GetCachedPropertyValueEx(UIA_ProcessIdPropertyId, true) }
            .ok()
            .and_then(|v| i32::try_from(&v).ok())
            .and_then(|p| u32::try_from(p).ok())
            .unwrap_or(0);
        if el_pid != app.pid {
            self.clear_cache();
            return Err(ReviewError::Stale);
        }

        // Pre-read privacy check BEFORE reading Name, Value, or FullDescription.
        let control_type = unsafe { el.GetCachedPropertyValueEx(UIA_ControlTypePropertyId, true) }
            .ok()
            .and_then(|v| i32::try_from(&v).ok())
            .unwrap_or(0);
        let password_opt = unsafe { el.GetCachedPropertyValueEx(UIA_IsPasswordPropertyId, true) }
            .ok()
            .and_then(|v| crate::uia_bridge::password_property(&v));
        let hwnd_raw =
            unsafe { el.GetCachedPropertyValueEx(UIA_NativeWindowHandlePropertyId, true) }
                .ok()
                .and_then(|v| i32::try_from(&v).ok())
                .unwrap_or(0);
        let hwnd = HWND(hwnd_raw as isize as *mut core::ffi::c_void);
        let hwnd_ok = hwnd.0.is_null() || native_window_text_allowed(hwnd);
        let sensitive = control_type == UIA_EditControlTypeId.0
            || control_type == UIA_ComboBoxControlTypeId.0
            || control_type == UIA_DocumentControlTypeId.0;
        if password_opt == Some(true) || !hwnd_ok || (sensitive && password_opt != Some(false)) {
            self.clear_cache();
            return Err(ReviewError::Protected);
        }

        let rid = unsafe { el.GetCachedPropertyValueEx(UIA_RuntimeIdPropertyId, true) }
            .ok()
            .and_then(|v| crate::uia_bridge::cached_runtime_id(&v))
            .or_else(|| crate::uia_bridge::runtime_id(&el))
            .ok_or(ReviewError::Stale)?;
        let native_id = hash_runtime_id(&rid);

        // 2. Single cross-process COM round-trip for all safe metadata properties.
        // SAFETY: verified non-protected live element belonging to app.pid.
        let meta_el = unsafe { el.BuildUpdatedCache(&meta_req) }.map_err(|_| ReviewError::Stale)?;
        let c_str = |id| -> Option<String> {
            unsafe { meta_el.GetCachedPropertyValueEx(id, true) }
                .ok()
                .and_then(|v| BSTR::try_from(&v).ok())
                .map(|b| b.to_string())
                .filter(|s| !s.trim().is_empty())
        };
        let c_int = |id| -> Option<i32> {
            unsafe { meta_el.GetCachedPropertyValueEx(id, true) }
                .ok()
                .and_then(|v| i32::try_from(&v).ok())
        };
        let c_bool = |id| -> Option<bool> {
            unsafe { meta_el.GetCachedPropertyValueEx(id, true) }
                .ok()
                .and_then(|v| bool::try_from(&v).ok())
        };

        let name = c_str(UIA_NamePropertyId);
        let value = if is_value_bearing_review_control(control_type)
            && crate::uia_bridge::text_acquisition_allowed(&el)
        {
            unsafe { el.GetCurrentPropertyValueEx(UIA_ValueValuePropertyId, true) }
                .ok()
                .and_then(|v| BSTR::try_from(&v).ok())
                .map(|b| b.to_string())
                .filter(|s| !s.trim().is_empty())
        } else {
            None
        };
        let description =
            c_str(UIA_FullDescriptionPropertyId).or_else(|| c_str(UIA_HelpTextPropertyId));
        let uia_node = allaloud_windows_model::uia_snapshot::UiaNode {
            control_type,
            aria_role: c_str(UIA_AriaRolePropertyId),
            heading_level: c_int(UIA_HeadingLevelPropertyId),
            is_enabled: c_bool(UIA_IsEnabledPropertyId).unwrap_or(true),
            ..Default::default()
        };
        let role = allaloud_windows_model::uia_snapshot::to_aom(&uia_node).role;
        let checked = match c_int(UIA_ToggleToggleStatePropertyId) {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        };
        let expanded = match c_int(UIA_ExpandCollapseExpandCollapseStatePropertyId) {
            Some(0) => Some(false),
            Some(1) | Some(2) => Some(true),
            _ => None,
        };
        let selected = c_bool(UIA_SelectionItemIsSelectedPropertyId);
        let pos = match (
            c_int(UIA_PositionInSetPropertyId).filter(|&v| v > 0),
            c_int(UIA_SizeOfSetPropertyId).filter(|&v| v > 0),
        ) {
            (Some(p), Some(s)) => Some((p as usize, s as usize)),
            _ => None,
        };
        let actionable = c_bool(UIA_IsInvokePatternAvailablePropertyId) == Some(true)
            || c_bool(UIA_IsTogglePatternAvailablePropertyId) == Some(true)
            || c_bool(UIA_IsSelectionItemPatternAvailablePropertyId) == Some(true);
        let has_children = !is_leaf_review_control_type(control_type)
            && unsafe { walker.GetFirstChildElement(&el) }.is_ok();
        let states = NodeStates {
            focused: c_bool(UIA_HasKeyboardFocusPropertyId).unwrap_or(false),
            disabled: !uia_node.is_enabled,
            checked,
            selected,
            expanded,
            ..NodeStates::default()
        };
        self.store_cached_handle(app, fg, rid.clone(), false, has_children, el);
        Ok(ReviewObject {
            id: ReviewObjectId {
                app_pid: app.pid,
                launch_epoch_ms: app.launch_epoch_ms,
                native_id,
                runtime_id: rid,
            },
            role,
            name,
            value,
            description,
            states,
            position_in_set: pos,
            is_protected: false,
            actionable,
            has_children,
        }
        .sanitized())
    }

    fn step(
        &mut self,
        app: &AppIdentity,
        from: &ReviewObjectId,
        direction: ReviewMove,
    ) -> Result<ReviewObject, ReviewError> {
        crate::com::init_mta();
        let fg = self.verify_app_and_fg(app)?;
        if from.app_pid != app.pid
            || from.launch_epoch_ms != app.launch_epoch_ms
            || from.runtime_id.is_empty()
        {
            self.clear_cache();
            return Err(ReviewError::Stale);
        }
        self.count_call();

        let uia = get_or_init_erased(&mut self.cached_uia, || {
            crate::uia_capture::automation().map_err(|_| ReviewError::Unavailable)
        })?;
        let walker = get_or_init_erased(&mut self.cached_walker, || {
            // SAFETY: valid COM automation client.
            unsafe { uia.ControlViewWalker() }.map_err(|_| ReviewError::Unavailable)
        })?;
        let privacy_req = get_or_init_erased(&mut self.cached_privacy_req, || {
            // SAFETY: building content-free pre-read privacy cache request.
            unsafe {
                let req = uia
                    .CreateCacheRequest()
                    .map_err(|_| ReviewError::Unavailable)?;
                for &p in REVIEW_PRIVACY_PRECHECK_PROPS {
                    req.AddProperty(p).map_err(|_| ReviewError::Unavailable)?;
                }
                req.SetTreeScope(TreeScope_Element)
                    .map_err(|_| ReviewError::Unavailable)?;
                req.SetAutomationElementMode(AutomationElementMode_Full)
                    .map_err(|_| ReviewError::Unavailable)?;
                Ok(req)
            }
        })?;
        let meta_req = get_or_init_erased(&mut self.cached_meta_req, || {
            // SAFETY: building safe non-value metadata cache request.
            unsafe {
                let req = uia
                    .CreateCacheRequest()
                    .map_err(|_| ReviewError::Unavailable)?;
                for &p in REVIEW_SAFE_META_PROPS {
                    req.AddProperty(p).map_err(|_| ReviewError::Unavailable)?;
                }
                req.SetTreeScope(TreeScope_Element)
                    .map_err(|_| ReviewError::Unavailable)?;
                req.SetAutomationElementMode(AutomationElementMode_Full)
                    .map_err(|_| ReviewError::Unavailable)?;
                Ok(req)
            }
        })?;

        // Resolve `cur` from epoch-bound cache first; on any walker error we
        // verify live `CurrentProcessId()` to distinguish stale disappearance
        // from a real tree boundary and invalidate immediately.
        let mut cached_cur_protected: Option<bool> = None;
        let mut cached_cur_has_children: Option<bool> = None;
        let mut from_cache = false;
        let cache_key_matches = self.cached_handle.as_ref().is_some_and(|e| {
            e.app_pid == app.pid
                && e.launch_epoch_ms == app.launch_epoch_ms
                && e.fg_hwnd_raw == fg.0 as isize
                && e.runtime_id == from.runtime_id
                && e.cached_at.elapsed() < REVIEW_CACHE_TTL
        });

        let cur = if cache_key_matches {
            let candidate = self
                .cached_handle
                .as_ref()
                .map(|entry| (&entry.handle, entry.is_protected, entry.has_children));
            let mut hit_el = None;
            if let Some((boxed, prot, hc)) = candidate {
                fn try_load_handle<T: Clone + 'static>(
                    boxed: &dyn Any,
                    _type_witness: fn() -> Option<T>,
                ) -> Option<T> {
                    boxed.downcast_ref::<T>().cloned()
                }
                if let Some(el) = try_load_handle(boxed.as_ref(), || {
                    crate::uia_capture::automation()
                        .ok()
                        .and_then(|u| unsafe { u.GetFocusedElement() }.ok())
                }) {
                    self.cache_hits = self.cache_hits.saturating_add(1);
                    cached_cur_protected = Some(prot);
                    cached_cur_has_children = Some(hc);
                    from_cache = true;
                    hit_el = Some(el);
                }
            }
            if let Some(el) = hit_el {
                el
            } else {
                self.cache_misses = self.cache_misses.saturating_add(1);
                // SAFETY: valid live HWND owned by app.pid.
                let root_el =
                    unsafe { uia.ElementFromHandle(fg) }.map_err(|_| ReviewError::Stale)?;
                crate::uia_bridge::find_by_runtime_id(&uia, &root_el, &from.runtime_id)
                    .ok_or(ReviewError::Stale)?
            }
        } else {
            self.cache_misses = self.cache_misses.saturating_add(1);
            // SAFETY: valid live HWND owned by app.pid.
            let root_el = unsafe { uia.ElementFromHandle(fg) }.map_err(|_| ReviewError::Stale)?;
            crate::uia_bridge::find_by_runtime_id(&uia, &root_el, &from.runtime_id)
                .ok_or(ReviewError::Stale)?
        };

        macro_rules! in_app {
            ($cand:expr) => {{
                // SAFETY: read-only process ID check.
                unsafe { ($cand).CurrentProcessId() }
                    .ok()
                    .and_then(|p| u32::try_from(p).ok())
                    == Some(app.pid)
            }};
        }

        // Helper distinguishing stale/gone cached element from genuine tree boundary.
        macro_rules! classify_miss {
            () => {{
                if from_cache && !in_app!(cur) {
                    self.cached_handle = None;
                    self.stale_invalidations = self.stale_invalidations.saturating_add(1);
                    ReviewError::Stale
                } else {
                    ReviewError::Boundary
                }
            }};
        }

        // Pre-step check: never descend into children of a protected element or
        // Win32 ComboBox internal chrome (Edit / Open button) during NextObject.
        let cur_is_combo =
            unsafe { cur.GetCurrentPropertyValueEx(UIA_ControlTypePropertyId, true) }
                .ok()
                .and_then(|v| i32::try_from(&v).ok())
                == Some(UIA_ComboBoxControlTypeId.0);
        let cur_protected = if let Some(prot) = cached_cur_protected {
            prot
        } else {
            let cur_password =
                unsafe { cur.GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true) }
                    .ok()
                    .and_then(|v| crate::uia_bridge::password_property(&v));
            let cur_hwnd_ok = unsafe { cur.CurrentNativeWindowHandle() }
                .ok()
                .is_some_and(|h| h.0.is_null() || native_window_text_allowed(h));
            cur_password == Some(true) || !cur_hwnd_ok
        };

        // Single-hop step fetching content-free privacy properties in the SAME COM call!
        let target = match direction {
            ReviewMove::Current | ReviewMove::SyncToFocus | ReviewMove::Activate => {
                unsafe { cur.BuildUpdatedCache(&privacy_req) }.map_err(|_| {
                    self.cached_handle = None;
                    self.stale_invalidations = self.stale_invalidations.saturating_add(1);
                    ReviewError::Stale
                })?
            }
            ReviewMove::Parent => unsafe { walker.GetParentElementBuildCache(&cur, &privacy_req) }
                .map_err(|_| classify_miss!())?,
            ReviewMove::FirstChild => {
                if cur_protected {
                    return Err(ReviewError::Protected);
                }
                if cached_cur_has_children == Some(false) {
                    if from_cache && !in_app!(cur) {
                        self.cached_handle = None;
                        self.stale_invalidations = self.stale_invalidations.saturating_add(1);
                        return Err(ReviewError::Stale);
                    }
                    return Err(ReviewError::Boundary);
                }
                unsafe { walker.GetFirstChildElementBuildCache(&cur, &privacy_req) }
                    .map_err(|_| classify_miss!())?
            }
            ReviewMove::NextSibling => {
                unsafe { walker.GetNextSiblingElementBuildCache(&cur, &privacy_req) }
                    .map_err(|_| classify_miss!())?
            }
            ReviewMove::PrevSibling => {
                unsafe { walker.GetPreviousSiblingElementBuildCache(&cur, &privacy_req) }
                    .map_err(|_| classify_miss!())?
            }
            ReviewMove::NextObject => {
                let try_child =
                    !cur_protected && !cur_is_combo && cached_cur_has_children != Some(false);
                let first_child = if try_child {
                    unsafe { walker.GetFirstChildElementBuildCache(&cur, &privacy_req) }
                        .ok()
                        .filter(|c| {
                            unsafe { c.GetCachedPropertyValueEx(UIA_ProcessIdPropertyId, true) }
                                .ok()
                                .and_then(|v| i32::try_from(&v).ok())
                                .and_then(|p| u32::try_from(p).ok())
                                == Some(app.pid)
                        })
                } else {
                    None
                };
                if let Some(c) = first_child {
                    c
                } else if let Ok(s) =
                    unsafe { walker.GetNextSiblingElementBuildCache(&cur, &privacy_req) }
                {
                    s
                } else {
                    if from_cache && !in_app!(cur) {
                        self.cached_handle = None;
                        self.stale_invalidations = self.stale_invalidations.saturating_add(1);
                        return Err(ReviewError::Stale);
                    }
                    let mut anc = cur;
                    let mut found = None;
                    for _ in 0..24 {
                        let Ok(p) = (unsafe { walker.GetParentElement(&anc) }) else {
                            break;
                        };
                        if !in_app!(p) {
                            break;
                        }
                        if let Ok(ns) =
                            unsafe { walker.GetNextSiblingElementBuildCache(&p, &privacy_req) }
                        {
                            found = Some(ns);
                            break;
                        }
                        anc = p;
                    }
                    found.ok_or(ReviewError::Boundary)?
                }
            }
            ReviewMove::PrevObject => {
                if let Ok(mut prev) = unsafe { walker.GetPreviousSiblingElement(&cur) } {
                    if !in_app!(prev) {
                        return Err(ReviewError::Boundary);
                    }
                    for _ in 0..24 {
                        let pw = unsafe {
                            prev.GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
                        }
                        .ok()
                        .and_then(|v| crate::uia_bridge::password_property(&v));
                        if pw == Some(true) {
                            break;
                        }
                        match unsafe { walker.GetLastChildElement(&prev) } {
                            Ok(last) if in_app!(last) => prev = last,
                            _ => break,
                        }
                    }
                    unsafe { prev.BuildUpdatedCache(&privacy_req) }
                        .map_err(|_| ReviewError::Stale)?
                } else {
                    unsafe { walker.GetParentElementBuildCache(&cur, &privacy_req) }
                        .map_err(|_| classify_miss!())?
                }
            }
        };

        // Verify ownership & pre-read privacy from the content-free cached batch
        // BEFORE reading Name, Value, or Description!
        let target_pid = unsafe { target.GetCachedPropertyValueEx(UIA_ProcessIdPropertyId, true) }
            .ok()
            .and_then(|v| i32::try_from(&v).ok())
            .and_then(|p| u32::try_from(p).ok())
            .unwrap_or(0);
        if target_pid != app.pid {
            return Err(ReviewError::Boundary);
        }

        let control_type =
            unsafe { target.GetCachedPropertyValueEx(UIA_ControlTypePropertyId, true) }
                .ok()
                .and_then(|v| i32::try_from(&v).ok())
                .unwrap_or(0);
        let password_opt =
            unsafe { target.GetCachedPropertyValueEx(UIA_IsPasswordPropertyId, true) }
                .ok()
                .and_then(|v| crate::uia_bridge::password_property(&v));
        let hwnd_raw =
            unsafe { target.GetCachedPropertyValueEx(UIA_NativeWindowHandlePropertyId, true) }
                .ok()
                .and_then(|v| i32::try_from(&v).ok())
                .unwrap_or(0);
        let hwnd = HWND(hwnd_raw as isize as *mut core::ffi::c_void);
        let hwnd_ok = hwnd.0.is_null() || native_window_text_allowed(hwnd);
        let sensitive = control_type == UIA_EditControlTypeId.0
            || control_type == UIA_ComboBoxControlTypeId.0
            || control_type == UIA_DocumentControlTypeId.0;
        let rid = unsafe { target.GetCachedPropertyValueEx(UIA_RuntimeIdPropertyId, true) }
            .ok()
            .and_then(|v| crate::uia_bridge::cached_runtime_id(&v))
            .or_else(|| crate::uia_bridge::runtime_id(&target))
            .unwrap_or_else(|| {
                // Win32 MSAA-proxied fragments (e.g. ListBox items, TreeView nodes)
                // can omit RuntimeId; synthesize a deterministic non-empty fallback ID
                // so object review caches the live COM handle instead of falsely
                // returning ReviewError::Stale and resetting to focus.
                let seq = self
                    .uia_reads
                    .as_ref()
                    .map_or(0, |c| c.load(Ordering::Relaxed) as i32);
                vec![-1, app.pid as i32, control_type, hwnd_raw, seq]
            });
        let native_id = hash_runtime_id(&rid);

        if password_opt == Some(true) || !hwnd_ok || (sensitive && password_opt != Some(false)) {
            // Cache the protected handle solely so stepping PAST it does not require
            // a full-window tree scan; FirstChild and Activate strictly refuse it.
            self.store_cached_handle(app, fg, rid.clone(), true, false, target);
            return Ok(ReviewObject {
                id: ReviewObjectId {
                    app_pid: app.pid,
                    launch_epoch_ms: app.launch_epoch_ms,
                    native_id,
                    runtime_id: rid,
                },
                role: Role::Edit,
                name: None,
                value: None,
                description: None,
                states: NodeStates::default(),
                position_in_set: None,
                is_protected: true,
                actionable: false,
                has_children: false,
            }
            .sanitized());
        }

        // Single cross-process COM round-trip for all safe metadata properties!
        // SAFETY: verified non-protected element owned by app.pid.
        let meta_el =
            unsafe { target.BuildUpdatedCache(&meta_req) }.map_err(|_| ReviewError::Stale)?;
        let c_str = |id| -> Option<String> {
            unsafe { meta_el.GetCachedPropertyValueEx(id, true) }
                .ok()
                .and_then(|v| BSTR::try_from(&v).ok())
                .map(|b| b.to_string())
                .filter(|s| !s.trim().is_empty())
        };
        let c_int = |id| -> Option<i32> {
            unsafe { meta_el.GetCachedPropertyValueEx(id, true) }
                .ok()
                .and_then(|v| i32::try_from(&v).ok())
        };
        let c_bool = |id| -> Option<bool> {
            unsafe { meta_el.GetCachedPropertyValueEx(id, true) }
                .ok()
                .and_then(|v| bool::try_from(&v).ok())
        };

        let name = c_str(UIA_NamePropertyId);
        let value = if is_value_bearing_review_control(control_type)
            && crate::uia_bridge::text_acquisition_allowed(&target)
        {
            unsafe { target.GetCurrentPropertyValueEx(UIA_ValueValuePropertyId, true) }
                .ok()
                .and_then(|v| BSTR::try_from(&v).ok())
                .map(|b| b.to_string())
                .filter(|s| !s.trim().is_empty())
        } else {
            None
        };
        let description =
            c_str(UIA_FullDescriptionPropertyId).or_else(|| c_str(UIA_HelpTextPropertyId));
        let uia_node = allaloud_windows_model::uia_snapshot::UiaNode {
            control_type,
            aria_role: c_str(UIA_AriaRolePropertyId),
            heading_level: c_int(UIA_HeadingLevelPropertyId),
            is_enabled: c_bool(UIA_IsEnabledPropertyId).unwrap_or(true),
            ..Default::default()
        };
        let role = allaloud_windows_model::uia_snapshot::to_aom(&uia_node).role;
        let checked = match c_int(UIA_ToggleToggleStatePropertyId) {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        };
        let expanded = match c_int(UIA_ExpandCollapseExpandCollapseStatePropertyId) {
            Some(0) => Some(false),
            Some(1) | Some(2) => Some(true),
            _ => None,
        };
        let selected = c_bool(UIA_SelectionItemIsSelectedPropertyId);
        let pos = match (
            c_int(UIA_PositionInSetPropertyId).filter(|&v| v > 0),
            c_int(UIA_SizeOfSetPropertyId).filter(|&v| v > 0),
        ) {
            (Some(p), Some(s)) => Some((p as usize, s as usize)),
            _ => None,
        };
        let actionable = c_bool(UIA_IsInvokePatternAvailablePropertyId) == Some(true)
            || c_bool(UIA_IsTogglePatternAvailablePropertyId) == Some(true)
            || c_bool(UIA_IsSelectionItemPatternAvailablePropertyId) == Some(true);
        let has_children = !is_leaf_review_control_type(control_type)
            && unsafe { walker.GetFirstChildElement(&target) }.is_ok();
        let states = NodeStates {
            focused: c_bool(UIA_HasKeyboardFocusPropertyId).unwrap_or(false),
            disabled: !uia_node.is_enabled,
            checked,
            selected,
            expanded,
            ..NodeStates::default()
        };
        self.store_cached_handle(app, fg, rid.clone(), false, has_children, target);
        Ok(ReviewObject {
            id: ReviewObjectId {
                app_pid: app.pid,
                launch_epoch_ms: app.launch_epoch_ms,
                native_id,
                runtime_id: rid,
            },
            role,
            name,
            value,
            description,
            states,
            position_in_set: pos,
            is_protected: false,
            actionable,
            has_children,
        }
        .sanitized())
    }

    fn activate(
        &mut self,
        app: &AppIdentity,
        target: &ReviewObjectId,
    ) -> Result<bool, ReviewError> {
        crate::com::init_mta();
        let fg = self.verify_app_and_fg(app)?;
        if target.app_pid != app.pid
            || target.launch_epoch_ms != app.launch_epoch_ms
            || target.runtime_id.is_empty()
        {
            self.clear_cache();
            return Err(ReviewError::Stale);
        }
        self.count_call();

        let uia = get_or_init_erased(&mut self.cached_uia, || {
            crate::uia_capture::automation().map_err(|_| ReviewError::Unavailable)
        })?;

        let cache_key_matches = self.cached_handle.as_ref().is_some_and(|e| {
            e.app_pid == app.pid
                && e.launch_epoch_ms == app.launch_epoch_ms
                && e.fg_hwnd_raw == fg.0 as isize
                && e.runtime_id == target.runtime_id
                && e.cached_at.elapsed() < REVIEW_CACHE_TTL
        });

        let mut resolved = None;
        if cache_key_matches {
            if let Some(ref entry) = self.cached_handle {
                if entry.is_protected {
                    return Err(ReviewError::Protected);
                }
                if let Ok(root_witness) = unsafe { uia.ElementFromHandle(fg) } {
                    if let Some(el) = downcast_erased_like(entry.handle.as_ref(), &root_witness) {
                        let live_pid = unsafe { el.CurrentProcessId() }
                            .ok()
                            .and_then(|p| u32::try_from(p).ok());
                        if live_pid == Some(app.pid)
                            && crate::uia_bridge::runtime_id(&el).as_deref()
                                == Some(target.runtime_id.as_slice())
                        {
                            self.cache_hits = self.cache_hits.saturating_add(1);
                            resolved = Some(el);
                        } else {
                            self.cached_handle = None;
                            self.stale_invalidations = self.stale_invalidations.saturating_add(1);
                        }
                    }
                }
            }
        }
        let el = match resolved {
            Some(el) => el,
            None => {
                self.cache_misses = self.cache_misses.saturating_add(1);
                // SAFETY: valid live HWND owned by app.pid.
                let root_el =
                    unsafe { uia.ElementFromHandle(fg) }.map_err(|_| ReviewError::Stale)?;
                crate::uia_bridge::find_by_runtime_id(&uia, &root_el, &target.runtime_id)
                    .ok_or(ReviewError::Stale)?
            }
        };

        // Pre-action privacy check (always live before invoking any action!).
        let password_opt = unsafe { el.GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true) }
            .ok()
            .and_then(|v| crate::uia_bridge::password_property(&v));
        let hwnd_ok = unsafe { el.CurrentNativeWindowHandle() }
            .ok()
            .is_some_and(|h| h.0.is_null() || native_window_text_allowed(h));
        if password_opt == Some(true) || !hwnd_ok {
            return Err(ReviewError::Protected);
        }
        let _ = self.verify_app_and_fg(app)?;
        Ok(crate::uia_bridge::do_default_action(&el).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admitted_edit_class_allowlist_rejects_arbitrary_edit_substrings() {
        for ok in [
            "Edit",
            "EDIT",
            "RichEdit20W",
            "RichEdit50W",
            "RichEditD2DPT",
            "Scintilla",
        ] {
            assert!(is_admitted_native_edit_class(ok), "expected admit: {ok}");
        }
        for bad in [
            "",
            "MyCustomEditor",
            "PasswordEditBox",
            "CreditCardEdit",
            "Chrome_WidgetWin_1",
            "DirectUIHWND",
        ] {
            assert!(
                !is_admitted_native_edit_class(bad),
                "expected reject: {bad}"
            );
        }
    }

    #[test]
    fn malformed_unicode_selection_never_fabricates_caret_zero() {
        let s = "A😀e\u{0301} שלום Привет";
        // Interior of surrogate pair (UTF-16 unit 2) must fail, not return caret 0.
        assert_eq!(
            parse_edit_selection(s.to_owned(), 2, 2).err(),
            Some(ScopedError::Malformed)
        );
        // Out-of-bounds selection must fail.
        assert_eq!(
            parse_edit_selection(s.to_owned(), 0, 999).err(),
            Some(ScopedError::Malformed)
        );
        // Inverted selection must fail.
        assert_eq!(
            parse_edit_selection(s.to_owned(), 4, 1).err(),
            Some(ScopedError::Malformed)
        );
        // Valid UTF-16 range maps cleanly to scalar offsets.
        let valid = parse_edit_selection(s.to_owned(), 1, 3);
        assert!(valid.is_ok());
        if let Ok(ctx) = valid {
            assert_eq!(ctx.caret, 2);
            assert_eq!(ctx.selection, Some((1, 2)));
        }
    }

    #[test]
    fn bounded_send_message_rejects_invalid_hwnd_without_hanging() {
        let res = send_bounded(
            HWND(std::ptr::null_mut()),
            WM_GETTEXTLENGTH,
            WPARAM(0),
            LPARAM(0),
        );
        assert_eq!(res, Err(ScopedError::Timeout));
    }

    #[test]
    fn richedit_crlf_em_getsel_offsets_land_on_exact_lines_en_he_ru() {
        assert!(is_richedit_class("RichEditD2DPT"));
        assert!(!is_richedit_class("Edit"));
        // Windows 11 Notepad (RichEditD2DPT): WM_GETTEXT returns \r\n, while
        // EM_GETSEL counts each line break as 1 code unit (\r).
        for (doc, l1, l2, l3) in [
            (
                "First English line.\r\nSecond English line.\r\nThird English line.\r\n",
                "First English line.",
                "Second English line.",
                "Third English line.",
            ),
            (
                "שורה ראשונה.\r\nשורה שנייה.\r\nשורה שלישית.\r\n",
                "שורה ראשונה.",
                "שורה שנייה.",
                "שורה שלישית.",
            ),
            (
                "Первая строка.\r\nВторая строка.\r\nТретья строка.\r\n",
                "Первая строка.",
                "Вторая строка.",
                "Третья строка.",
            ),
        ] {
            let line2_pos = l1.encode_utf16().count() + 1;
            let line3_pos = line2_pos + l2.encode_utf16().count() + 1;
            let c1 = parse_edit_selection_with_mode(doc.to_owned(), 0, 0, true);
            let c2 = parse_edit_selection_with_mode(doc.to_owned(), line2_pos, line2_pos, true);
            let c3 = parse_edit_selection_with_mode(doc.to_owned(), line3_pos, line3_pos, true);
            assert!(c1.is_ok() && c2.is_ok() && c3.is_ok());
            if let (Ok(t1), Ok(t2), Ok(t3)) = (c1, c2, c3) {
                let line_at = |ctx: &TextContext| -> String {
                    let chars: Vec<char> = ctx.text.chars().collect();
                    let start = chars
                        .get(..ctx.caret)
                        .and_then(|s| s.iter().rposition(|&c| c == '\n'))
                        .map_or(0, |p| p + 1);
                    let end = chars
                        .get(ctx.caret..)
                        .and_then(|s| s.iter().position(|&c| c == '\n'))
                        .map_or(chars.len(), |p| ctx.caret + p);
                    chars
                        .get(start..end)
                        .map(|s| s.iter().collect())
                        .unwrap_or_default()
                };
                assert_eq!(line_at(&t1), l1);
                assert_eq!(line_at(&t2), l2);
                assert_eq!(line_at(&t3), l3);
            }
        }
    }

    #[test]
    fn current_process_has_nonzero_incarnation_and_pid_zero_fails() {
        assert_eq!(process_incarnation(0), None);
        let me = process_incarnation(std::process::id());
        assert!(me.is_some());
        if let Some(inc) = me {
            assert_eq!(inc.pid, std::process::id());
            assert!(inc.creation_time_100ns > 0);
        }
    }
}
