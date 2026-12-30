//! Shared platform-neutral controllers for AllAloud's interactive web tool
//! dialogs:
//! - **Elements List** (Headings, Links, Landmarks, Form Controls, Buttons, Tables)
//! - **Virtual Find in Page** (Unicode/RTL in-memory search over admitted lines)
//!
//! Neutral runtime module: zero OS handles, zero platform `cfg`, zero panics.
//! Both macOS (AppKit via `allaloud-macos-ui`) and Windows (Win32 `#32770` via
//! `AllAloudUI.exe`) render the exact `DialogSpec` emitted here and deliver
//! standard `FromUi` events back through `NativeReaderRuntime`.

use std::collections::HashMap;

use allaloud_core::aom::{AomNode, Role};
use allaloud_core::cursor::normalize_search_text;
use allaloud_core::VirtualCursor;
use allaloud_ui_model::{Control, ControlKind, DialogShortcut, DialogSpec};
pub use allaloud_ui_model::{FromUi, ToUi, Value};

/// Serialize a batch of `ToUi` messages for negative-control canary audit tests.
pub fn serialize_to_ui_for_audit(messages: &[ToUi]) -> String {
    messages
        .iter()
        .filter_map(|m| allaloud_ui_model::encode(m).ok())
        .collect::<Vec<_>>()
        .join("\n")
}

use crate::document_sync::DocumentIdentity;
use crate::l10n::{FindWrap, UiLocale};
use crate::lifecycle::AppIdentity;

/// Base dialog ID reserved for web tool dialogs so they never collide with the
/// Control Center (`id = 1..99`).
pub const TOOL_DIALOG_ID_BASE: u32 = 100;

/// Maximum number of elements collected into a single Elements List snapshot.
const MAX_ELEMENTS_PER_CATEGORY: usize = 2_000;

/// Maximum displayed label length inside a list row (in characters).
const MAX_LABEL_CHARS: usize = 160;

pub const CTRL_ELEM_CATEGORY: &str = "elements.category";
pub const CTRL_ELEM_FILTER: &str = "elements.filter";
pub const CTRL_ELEM_COUNT: &str = "elements.count";
pub const CTRL_ELEM_LIST: &str = "elements.list";
pub const CTRL_ELEM_ACTIVATE: &str = "elements.activate";

pub const CTRL_FIND_QUERY: &str = "find.query";
pub const CTRL_FIND_CASE: &str = "find.case";
pub const CTRL_FIND_STATUS: &str = "find.status";
pub const CTRL_FIND_PREV: &str = "find.prev";

/// Categories offered in the AllAloud Elements List dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElementCategory {
    Headings = 0,
    Links = 1,
    Landmarks = 2,
    FormControls = 3,
    Buttons = 4,
    Tables = 5,
}

impl ElementCategory {
    pub const ALL: [Self; 6] = [
        Self::Headings,
        Self::Links,
        Self::Landmarks,
        Self::FormControls,
        Self::Buttons,
        Self::Tables,
    ];

    pub fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn is_activatable(self) -> bool {
        matches!(self, Self::Links | Self::FormControls | Self::Buttons)
    }
}

/// Action requested of the host platform after handling a web tool UI event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebToolAction {
    None,
    /// Move native keyboard focus to the resolved target without activating it
    /// (e.g., jumping from Elements List).
    FocusNative {
        macos_element_hash: Option<u64>,
        runtime_id: Option<String>,
        enter_forms: bool,
    },
    /// Deliberately activate the resolved target via semantic AX/UIA action
    /// (only when the user explicitly clicks Activate).
    ActivateNative {
        macos_element_hash: Option<u64>,
        runtime_id: Option<String>,
    },
    /// Restore focus cleanly to the host window after Cancel/Escape.
    RestorePriorFocus,
}

/// Result returned by opening or updating a web tool dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebToolOutput {
    pub ui_messages: Vec<ToUi>,
    pub spoken: Option<String>,
    pub action: WebToolAction,
}

impl WebToolOutput {
    pub fn empty() -> Self {
        Self {
            ui_messages: Vec::new(),
            spoken: None,
            action: WebToolAction::None,
        }
    }
}

/// One non-protected element collected from an admitted virtual document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementsListEntry {
    pub category: ElementCategory,
    pub label: String,
    pub search_text: String,
    pub dom_id: Option<String>,
    pub macos_element_hash: Option<String>,
    pub runtime_id: Option<String>,
    pub role: Role,
    pub raw_name: Option<String>,
    pub occurrence_in_role_name: usize,
    pub total_in_role_name: usize,
    pub snapshot_node_id: usize,
    pub snapshot_offset: usize,
    pub snapshot_doc_revision: u64,
    pub enters_forms: bool,
    pub activatable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DialogScope {
    app: AppIdentity,
    app_epoch: u64,
    doc_identity: Option<DocumentIdentity>,
    doc_revision: u64,
    modal_range: Option<(usize, usize)>,
    prior_offset: usize,
    prior_node_id: Option<usize>,
}

#[derive(Debug, Clone)]
struct ElementsListSession {
    dialog_id: u32,
    locale: UiLocale,
    scope: DialogScope,
    category: ElementCategory,
    filter: String,
    entries_by_category: [Vec<ElementsListEntry>; 6],
    filtered_indices: Vec<usize>,
    selected_filtered: usize,
}

#[derive(Debug, Clone)]
struct VirtualFindSession {
    dialog_id: u32,
    locale: UiLocale,
    scope: DialogScope,
    query: String,
    case_sensitive: bool,
    last_match_count: usize,
}

#[derive(Debug, Clone)]
enum ActiveToolDialog {
    ElementsList(ElementsListSession),
    VirtualFind(VirtualFindSession),
}

/// Content-free accounting for Elements List and Virtual Find operations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebToolMetrics {
    pub elements_list_opened: u64,
    pub elements_jumps: u64,
    pub elements_activations: u64,
    pub elements_stale_refusals: u64,
    pub elements_protected_omitted: u64,
    pub find_dialogs_opened: u64,
    pub find_searches: u64,
    pub find_matches_jumped: u64,
    pub find_wraps: u64,
    pub find_no_matches: u64,
}

/// Manages at most one active web tool dialog (Elements List or Virtual Find)
/// plus remembered Virtual Find query state for direct Find Next / Previous.
#[derive(Debug)]
pub struct WebToolDialogHost {
    next_id: u32,
    active: Option<ActiveToolDialog>,
    last_find_query: String,
    last_find_case_sensitive: bool,
    metrics: WebToolMetrics,
}

impl Default for WebToolDialogHost {
    fn default() -> Self {
        Self {
            next_id: TOOL_DIALOG_ID_BASE,
            active: None,
            last_find_query: String::new(),
            last_find_case_sensitive: false,
            metrics: WebToolMetrics::default(),
        }
    }
}

impl WebToolDialogHost {
    pub fn active_dialog_id(&self) -> Option<u32> {
        match self.active.as_ref()? {
            ActiveToolDialog::ElementsList(s) => Some(s.dialog_id),
            ActiveToolDialog::VirtualFind(s) => Some(s.dialog_id),
        }
    }

    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub fn is_elements_list_open(&self) -> bool {
        matches!(self.active, Some(ActiveToolDialog::ElementsList(_)))
    }

    pub fn is_virtual_find_open(&self) -> bool {
        matches!(self.active, Some(ActiveToolDialog::VirtualFind(_)))
    }

    pub fn last_find_query(&self) -> &str {
        &self.last_find_query
    }

    pub fn metrics(&self) -> &WebToolMetrics {
        &self.metrics
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id.max(TOOL_DIALOG_ID_BASE);
        self.next_id = id.checked_add(1).unwrap_or(TOOL_DIALOG_ID_BASE);
        id
    }

    /// Close any open web tool dialog without moving the cursor (used on app
    /// switch, document switch, Emergency Stop, or session stop).
    pub fn close_active(&mut self) -> Vec<ToUi> {
        let Some(prev) = self.active.take() else {
            return Vec::new();
        };
        let id = match prev {
            ActiveToolDialog::ElementsList(s) => s.dialog_id,
            ActiveToolDialog::VirtualFind(s) => s.dialog_id,
        };
        vec![ToUi::DialogClose { id }]
    }

    /// Open (or replace any prior tool dialog with) the Elements List bound to
    /// the current active document, epoch, and modal scope.
    #[allow(clippy::too_many_arguments)]
    pub fn open_elements_list(
        &mut self,
        app: AppIdentity,
        app_epoch: u64,
        doc_identity: Option<DocumentIdentity>,
        doc_revision: u64,
        cursor: &VirtualCursor,
        initial_category: ElementCategory,
        locale: UiLocale,
    ) -> WebToolOutput {
        let mut ui_messages = self.close_active();
        let dialog_id = self.alloc_id();
        let modal_range = cursor.active_modal_range();
        let (entries_by_category, protected_omitted) =
            collect_elements_by_category(cursor, doc_revision, modal_range);
        self.metrics.elements_list_opened = self.metrics.elements_list_opened.saturating_add(1);
        self.metrics.elements_protected_omitted = self
            .metrics
            .elements_protected_omitted
            .saturating_add(protected_omitted as u64);

        let mut session = ElementsListSession {
            dialog_id,
            locale,
            scope: DialogScope {
                app,
                app_epoch,
                doc_identity,
                doc_revision,
                modal_range,
                prior_offset: cursor.offset,
                prior_node_id: cursor.current_node_id,
            },
            category: initial_category,
            filter: String::new(),
            entries_by_category,
            filtered_indices: Vec::new(),
            selected_filtered: 0,
        };
        session.recompute_filter();
        let spec = session.build_dialog_spec();
        let spoken = format!(
            "{}. {}",
            locale.elements_list_title(),
            session.count_summary()
        );
        ui_messages.push(ToUi::DialogShow { dialog: spec });
        self.active = Some(ActiveToolDialog::ElementsList(session));
        WebToolOutput {
            ui_messages,
            spoken: Some(spoken),
            action: WebToolAction::None,
        }
    }

    /// Open (or replace any prior tool dialog with) the Virtual Find in Page
    /// dialog bound to the current document, epoch, and modal scope.
    #[allow(clippy::too_many_arguments)]
    pub fn open_virtual_find(
        &mut self,
        app: AppIdentity,
        app_epoch: u64,
        doc_identity: Option<DocumentIdentity>,
        doc_revision: u64,
        cursor: &VirtualCursor,
        locale: UiLocale,
    ) -> WebToolOutput {
        let mut ui_messages = self.close_active();
        let dialog_id = self.alloc_id();
        let modal_range = cursor.active_modal_range();
        let query = self.last_find_query.clone();
        let case_sensitive = self.last_find_case_sensitive;
        let last_match_count = if query.trim().is_empty() {
            0
        } else {
            cursor.find_matching_lines(&query, case_sensitive).len()
        };
        self.metrics.find_dialogs_opened = self.metrics.find_dialogs_opened.saturating_add(1);

        let session = VirtualFindSession {
            dialog_id,
            locale,
            scope: DialogScope {
                app,
                app_epoch,
                doc_identity,
                doc_revision,
                modal_range,
                prior_offset: cursor.offset,
                prior_node_id: cursor.current_node_id,
            },
            query,
            case_sensitive,
            last_match_count,
        };
        let spec = session.build_dialog_spec();
        let spoken = if session.query.trim().is_empty() {
            format!("{}. {}", locale.find_dialog_title(), locale.find_no_query())
        } else {
            format!(
                "{}. {}",
                locale.find_dialog_title(),
                locale.find_match_count_live(session.last_match_count)
            )
        };
        ui_messages.push(ToUi::DialogShow { dialog: spec });
        self.active = Some(ActiveToolDialog::VirtualFind(session));
        WebToolOutput {
            ui_messages,
            spoken: Some(spoken),
            action: WebToolAction::None,
        }
    }

    /// Execute direct Virtual Find Next (`forward = true`) or Find Previous
    /// (`forward = false`) over the active admitted `VirtualCursor` without
    /// opening the dialog. Never touches protected fields or background content
    /// outside an active modal dialog.
    pub fn find_in_page(
        &mut self,
        cursor: &mut VirtualCursor,
        query: Option<&str>,
        case_sensitive: Option<bool>,
        forward: bool,
        locale: UiLocale,
    ) -> WebToolOutput {
        if let Some(q) = query {
            self.last_find_query = q.to_owned();
        }
        if let Some(cs) = case_sensitive {
            self.last_find_case_sensitive = cs;
        }
        let needle = self.last_find_query.clone();
        if needle.trim().is_empty() {
            return WebToolOutput {
                ui_messages: Vec::new(),
                spoken: Some(locale.find_no_query().to_owned()),
                action: WebToolAction::None,
            };
        }
        self.metrics.find_searches = self.metrics.find_searches.saturating_add(1);
        let matches = cursor.find_matching_lines(&needle, self.last_find_case_sensitive);
        if matches.is_empty() {
            self.metrics.find_no_matches = self.metrics.find_no_matches.saturating_add(1);
            return WebToolOutput {
                ui_messages: Vec::new(),
                spoken: Some(locale.find_no_match(&needle)),
                action: WebToolAction::None,
            };
        }

        let current_offset = cursor.offset;
        let (target_idx, wrap) = if forward {
            match matches.iter().position(|(_, off, _)| *off > current_offset) {
                Some(idx) => (idx, FindWrap::None),
                None => (0, FindWrap::WrappedToTop),
            }
        } else {
            match matches
                .iter()
                .rposition(|(_, off, _)| *off < current_offset)
            {
                Some(idx) => (idx, FindWrap::None),
                None => (matches.len().saturating_sub(1), FindWrap::WrappedToBottom),
            }
        };

        let Some((_, target_offset, line_context)) = matches.get(target_idx) else {
            return WebToolOutput::empty();
        };
        cursor.offset = *target_offset;
        cursor.current_node_id = cursor.buffer.node_at_offset(*target_offset).map(|n| n.id);
        self.metrics.find_matches_jumped = self.metrics.find_matches_jumped.saturating_add(1);
        if wrap != FindWrap::None {
            self.metrics.find_wraps = self.metrics.find_wraps.saturating_add(1);
        }
        let spoken = locale.find_match_announcement(
            target_idx.saturating_add(1),
            matches.len(),
            wrap,
            line_context,
        );
        WebToolOutput {
            ui_messages: Vec::new(),
            spoken: Some(spoken),
            action: WebToolAction::None,
        }
    }

    /// Handle a `FromUi` event targeted at an active web tool dialog (`id >= 100`).
    /// Returns `None` if `event` does not belong to the active tool dialog.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_ui_event(
        &mut self,
        event: &FromUi,
        current_app: Option<&AppIdentity>,
        current_app_epoch: u64,
        current_doc_identity: Option<&DocumentIdentity>,
        current_doc_revision: u64,
        in_virtual_buffer: bool,
        cursor: &mut VirtualCursor,
    ) -> Option<WebToolOutput> {
        let active_id = self.active_dialog_id()?;
        let event_id = match event {
            FromUi::DialogChanged { id, .. }
            | FromUi::DialogPressed { id, .. }
            | FromUi::DialogClosed { id }
            | FromUi::DialogShown { id }
            | FromUi::DialogMenuChosen { id, .. }
            | FromUi::DialogKey { id, .. } => *id,
            _ => return None,
        };
        if event_id != active_id {
            return None;
        }

        let active = self.active.take()?;

        match active {
            ActiveToolDialog::ElementsList(mut session) => {
                let (keep, output) = self.handle_elements_event(
                    &mut session,
                    event,
                    current_app,
                    current_app_epoch,
                    current_doc_identity,
                    current_doc_revision,
                    in_virtual_buffer,
                    cursor,
                );
                if keep {
                    self.active = Some(ActiveToolDialog::ElementsList(session));
                }
                Some(output)
            }
            ActiveToolDialog::VirtualFind(mut session) => {
                let (keep, output) = self.handle_find_event(
                    &mut session,
                    event,
                    current_app,
                    current_app_epoch,
                    current_doc_identity,
                    in_virtual_buffer,
                    cursor,
                );
                if keep {
                    self.active = Some(ActiveToolDialog::VirtualFind(session));
                }
                Some(output)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_elements_event(
        &mut self,
        session: &mut ElementsListSession,
        event: &FromUi,
        current_app: Option<&AppIdentity>,
        current_app_epoch: u64,
        current_doc_identity: Option<&DocumentIdentity>,
        current_doc_revision: u64,
        in_virtual_buffer: bool,
        cursor: &mut VirtualCursor,
    ) -> (bool, WebToolOutput) {
        let id = session.dialog_id;
        match event {
            FromUi::DialogChanged { control, value, .. } => {
                if control == CTRL_ELEM_CATEGORY {
                    if let Value::Selected(idx) = value {
                        if let Some(cat) = ElementCategory::from_index(*idx) {
                            session.category = cat;
                            session.recompute_filter();
                            let spoken = session.count_summary();
                            return (
                                true,
                                WebToolOutput {
                                    ui_messages: session.sync_list_messages(),
                                    spoken: Some(spoken),
                                    action: WebToolAction::None,
                                },
                            );
                        }
                    }
                } else if control == CTRL_ELEM_FILTER {
                    if let Value::Text(text) = value {
                        session.filter = text.clone();
                        session.recompute_filter();
                        let spoken = session.count_summary();
                        return (
                            true,
                            WebToolOutput {
                                ui_messages: session.sync_list_messages(),
                                spoken: Some(spoken),
                                action: WebToolAction::None,
                            },
                        );
                    }
                } else if control == CTRL_ELEM_LIST {
                    if let Value::Selected(idx) = value {
                        if *idx < session.filtered_indices.len() {
                            session.selected_filtered = *idx;
                            let spoken = session.selected_entry().map(|e| {
                                format!(
                                    "{}, {} of {}",
                                    e.label,
                                    idx + 1,
                                    session.filtered_indices.len()
                                )
                            });
                            return (
                                true,
                                WebToolOutput {
                                    ui_messages: vec![ToUi::DialogEnable {
                                        id,
                                        control: CTRL_ELEM_ACTIVATE.into(),
                                        enabled: session.can_activate_selected(),
                                    }],
                                    spoken,
                                    action: WebToolAction::None,
                                },
                            );
                        }
                    }
                }
                (true, WebToolOutput::empty())
            }
            FromUi::DialogPressed { control, .. }
                if control == "ok" || control == CTRL_ELEM_ACTIVATE =>
            {
                let activate = control == CTRL_ELEM_ACTIVATE;
                let scope_valid = in_virtual_buffer
                    && current_app == Some(&session.scope.app)
                    && current_app_epoch == session.scope.app_epoch
                    && current_doc_identity == session.scope.doc_identity.as_ref()
                    && modal_scope_still_compatible(
                        session.scope.modal_range,
                        cursor.active_modal_range(),
                    );

                let Some(entry) = session.selected_entry().cloned() else {
                    return (
                        true,
                        WebToolOutput {
                            ui_messages: Vec::new(),
                            spoken: Some(session.count_summary()),
                            action: WebToolAction::None,
                        },
                    );
                };

                if !scope_valid {
                    self.metrics.elements_stale_refusals =
                        self.metrics.elements_stale_refusals.saturating_add(1);
                    return (
                        false,
                        WebToolOutput {
                            ui_messages: vec![ToUi::DialogClose { id }],
                            spoken: Some(session.locale.elements_stale_refused().to_owned()),
                            action: WebToolAction::None,
                        },
                    );
                }

                let Some(resolved) =
                    resolve_entry_in_live_buffer(&entry, cursor, current_doc_revision)
                else {
                    self.metrics.elements_stale_refusals =
                        self.metrics.elements_stale_refusals.saturating_add(1);
                    return (
                        false,
                        WebToolOutput {
                            ui_messages: vec![ToUi::DialogClose { id }],
                            spoken: Some(session.locale.elements_stale_refused().to_owned()),
                            action: WebToolAction::None,
                        },
                    );
                };

                cursor.offset = resolved.offset;
                cursor.current_node_id = Some(resolved.node_id);

                let macos_hash = resolved
                    .macos_element_hash
                    .as_deref()
                    .and_then(|s| s.parse::<u64>().ok());

                if activate && entry.activatable {
                    self.metrics.elements_activations =
                        self.metrics.elements_activations.saturating_add(1);
                    (
                        false,
                        WebToolOutput {
                            ui_messages: vec![ToUi::DialogClose { id }],
                            spoken: Some(session.locale.elements_activated(&entry.label)),
                            action: WebToolAction::ActivateNative {
                                macos_element_hash: macos_hash,
                                runtime_id: resolved.runtime_id,
                            },
                        },
                    )
                } else {
                    self.metrics.elements_jumps = self.metrics.elements_jumps.saturating_add(1);
                    (
                        false,
                        WebToolOutput {
                            ui_messages: vec![ToUi::DialogClose { id }],
                            spoken: Some(session.locale.elements_jumped(&entry.label)),
                            action: WebToolAction::FocusNative {
                                macos_element_hash: macos_hash,
                                runtime_id: resolved.runtime_id,
                                enter_forms: false,
                            },
                        },
                    )
                }
            }
            FromUi::DialogPressed { control, .. } if control == "cancel" => {
                restore_prior_cursor_if_same_scope(
                    &session.scope,
                    current_app,
                    current_app_epoch,
                    current_doc_identity,
                    in_virtual_buffer,
                    cursor,
                );
                (
                    false,
                    WebToolOutput {
                        ui_messages: vec![ToUi::DialogClose { id }],
                        spoken: Some(session.locale.elements_cancelled().to_owned()),
                        action: WebToolAction::RestorePriorFocus,
                    },
                )
            }
            FromUi::DialogClosed { .. } => {
                restore_prior_cursor_if_same_scope(
                    &session.scope,
                    current_app,
                    current_app_epoch,
                    current_doc_identity,
                    in_virtual_buffer,
                    cursor,
                );
                (
                    false,
                    WebToolOutput {
                        ui_messages: Vec::new(),
                        spoken: Some(session.locale.elements_cancelled().to_owned()),
                        action: WebToolAction::RestorePriorFocus,
                    },
                )
            }
            _ => (true, WebToolOutput::empty()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_find_event(
        &mut self,
        session: &mut VirtualFindSession,
        event: &FromUi,
        current_app: Option<&AppIdentity>,
        current_app_epoch: u64,
        current_doc_identity: Option<&DocumentIdentity>,
        in_virtual_buffer: bool,
        cursor: &mut VirtualCursor,
    ) -> (bool, WebToolOutput) {
        let id = session.dialog_id;
        match event {
            FromUi::DialogChanged { control, value, .. } => {
                if control == CTRL_FIND_QUERY {
                    if let Value::Text(text) = value {
                        session.query = text.clone();
                        self.last_find_query = text.clone();
                    }
                } else if control == CTRL_FIND_CASE {
                    if let Value::Checked(checked) = value {
                        session.case_sensitive = *checked;
                        self.last_find_case_sensitive = *checked;
                    }
                } else {
                    return (true, WebToolOutput::empty());
                }

                let scope_valid = in_virtual_buffer
                    && current_app == Some(&session.scope.app)
                    && current_app_epoch == session.scope.app_epoch
                    && current_doc_identity == session.scope.doc_identity.as_ref();
                if !scope_valid {
                    return (
                        false,
                        WebToolOutput {
                            ui_messages: vec![ToUi::DialogClose { id }],
                            spoken: Some(session.locale.find_document_changed().to_owned()),
                            action: WebToolAction::None,
                        },
                    );
                }

                let status_text = if session.query.trim().is_empty() {
                    session.last_match_count = 0;
                    session.locale.find_no_query().to_owned()
                } else {
                    let count = cursor
                        .find_matching_lines(&session.query, session.case_sensitive)
                        .len();
                    session.last_match_count = count;
                    session.locale.find_match_count_live(count)
                };
                let has_query = !session.query.trim().is_empty();
                (
                    true,
                    WebToolOutput {
                        ui_messages: vec![
                            ToUi::DialogSet {
                                id,
                                control: CTRL_FIND_STATUS.into(),
                                value: Value::Text(status_text),
                            },
                            ToUi::DialogEnable {
                                id,
                                control: "ok".into(),
                                enabled: has_query,
                            },
                            ToUi::DialogEnable {
                                id,
                                control: CTRL_FIND_PREV.into(),
                                enabled: has_query,
                            },
                        ],
                        spoken: None,
                        action: WebToolAction::None,
                    },
                )
            }
            FromUi::DialogPressed { control, .. }
                if control == "ok" || control == CTRL_FIND_PREV =>
            {
                let forward = control == "ok";
                let scope_valid = in_virtual_buffer
                    && current_app == Some(&session.scope.app)
                    && current_app_epoch == session.scope.app_epoch
                    && current_doc_identity == session.scope.doc_identity.as_ref();
                if !scope_valid {
                    return (
                        false,
                        WebToolOutput {
                            ui_messages: vec![ToUi::DialogClose { id }],
                            spoken: Some(session.locale.find_document_changed().to_owned()),
                            action: WebToolAction::None,
                        },
                    );
                }

                if session.query.trim().is_empty() {
                    return (
                        true,
                        WebToolOutput {
                            ui_messages: Vec::new(),
                            spoken: Some(session.locale.find_no_query().to_owned()),
                            action: WebToolAction::None,
                        },
                    );
                }

                let query = session.query.clone();
                let cs = session.case_sensitive;
                let mut out =
                    self.find_in_page(cursor, Some(&query), Some(cs), forward, session.locale);
                // Close dialog on match so user is immediately back in the page at the match;
                // stay open on no-match so user can edit their search query cleanly.
                let matched = !cursor.find_matching_lines(&query, cs).is_empty();
                if matched {
                    out.ui_messages.push(ToUi::DialogClose { id });
                    out.action = WebToolAction::RestorePriorFocus;
                    (false, out)
                } else {
                    out.ui_messages.push(ToUi::DialogSet {
                        id,
                        control: CTRL_FIND_STATUS.into(),
                        value: Value::Text(session.locale.find_no_match(&query)),
                    });
                    (true, out)
                }
            }
            FromUi::DialogPressed { control, .. } if control == "cancel" => {
                restore_prior_cursor_if_same_scope(
                    &session.scope,
                    current_app,
                    current_app_epoch,
                    current_doc_identity,
                    in_virtual_buffer,
                    cursor,
                );
                (
                    false,
                    WebToolOutput {
                        ui_messages: vec![ToUi::DialogClose { id }],
                        spoken: Some(session.locale.find_cancelled().to_owned()),
                        action: WebToolAction::RestorePriorFocus,
                    },
                )
            }
            FromUi::DialogClosed { .. } => {
                restore_prior_cursor_if_same_scope(
                    &session.scope,
                    current_app,
                    current_app_epoch,
                    current_doc_identity,
                    in_virtual_buffer,
                    cursor,
                );
                (
                    false,
                    WebToolOutput {
                        ui_messages: Vec::new(),
                        spoken: Some(session.locale.find_cancelled().to_owned()),
                        action: WebToolAction::RestorePriorFocus,
                    },
                )
            }
            _ => (true, WebToolOutput::empty()),
        }
    }
}

impl ElementsListSession {
    fn active_entries(&self) -> &[ElementsListEntry] {
        self.entries_by_category
            .get(self.category.index())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn recompute_filter(&mut self) {
        let needle = normalize_search_text(&self.filter, false);
        let cat_idx = self.category.index();
        self.filtered_indices.clear();
        if let Some(entries) = self.entries_by_category.get(cat_idx) {
            for (idx, entry) in entries.iter().enumerate() {
                if needle.is_empty() || entry.search_text.contains(&needle) {
                    self.filtered_indices.push(idx);
                }
            }
        }
        self.selected_filtered = 0;
    }

    fn selected_entry(&self) -> Option<&ElementsListEntry> {
        let raw_idx = *self.filtered_indices.get(self.selected_filtered)?;
        self.active_entries().get(raw_idx)
    }

    fn can_activate_selected(&self) -> bool {
        self.selected_entry().is_some_and(|e| e.activatable)
    }

    fn filtered_labels(&self) -> Vec<String> {
        let entries = self.active_entries();
        self.filtered_indices
            .iter()
            .filter_map(|&idx| entries.get(idx).map(|e| e.label.clone()))
            .collect()
    }

    fn count_summary(&self) -> String {
        let total = self.active_entries().len();
        let shown = self.filtered_indices.len();
        let filtered = !self.filter.trim().is_empty();
        self.locale
            .elements_count_summary(self.category.index(), shown, total, filtered)
    }

    fn sync_list_messages(&self) -> Vec<ToUi> {
        let items = self.filtered_labels();
        let has_items = !items.is_empty();
        vec![
            ToUi::DialogSet {
                id: self.dialog_id,
                control: CTRL_ELEM_COUNT.into(),
                value: Value::Text(self.count_summary()),
            },
            ToUi::DialogItems {
                id: self.dialog_id,
                control: CTRL_ELEM_LIST.into(),
                items,
                selected: 0,
            },
            ToUi::DialogEnable {
                id: self.dialog_id,
                control: "ok".into(),
                enabled: has_items,
            },
            ToUi::DialogEnable {
                id: self.dialog_id,
                control: CTRL_ELEM_ACTIVATE.into(),
                enabled: self.can_activate_selected(),
            },
        ]
    }

    fn build_dialog_spec(&self) -> DialogSpec {
        let items = self.filtered_labels();
        let has_items = !items.is_empty();
        let category_options: Vec<String> = self
            .locale
            .elements_category_names()
            .into_iter()
            .map(str::to_owned)
            .collect();
        DialogSpec {
            id: self.dialog_id,
            title: self.locale.elements_list_title().to_owned(),
            controls: vec![
                ctrl(
                    CTRL_ELEM_CATEGORY,
                    self.locale.elements_label_category(),
                    ControlKind::Choice {
                        options: category_options,
                        selected: self.category.index(),
                    },
                    true,
                ),
                ctrl(
                    CTRL_ELEM_FILTER,
                    self.locale.elements_label_filter(),
                    ControlKind::SearchBox {
                        text: self.filter.clone(),
                    },
                    true,
                ),
                ctrl(
                    CTRL_ELEM_COUNT,
                    self.locale.elements_label_count(),
                    ControlKind::Text {
                        text: self.count_summary(),
                    },
                    true,
                ),
                ctrl(
                    CTRL_ELEM_LIST,
                    self.locale.elements_label_results(),
                    ControlKind::ListBox { items, selected: 0 },
                    true,
                ),
                ctrl(
                    "ok",
                    self.locale.elements_label_jump(),
                    ControlKind::Button { default: true },
                    has_items,
                ),
                ctrl(
                    CTRL_ELEM_ACTIVATE,
                    self.locale.elements_label_activate(),
                    ControlKind::Button { default: false },
                    self.can_activate_selected(),
                ),
                ctrl(
                    "cancel",
                    self.locale.elements_label_close(),
                    ControlKind::Button { default: false },
                    true,
                ),
            ],
            keys: vec![DialogShortcut {
                key: "Down".into(),
                control: CTRL_ELEM_LIST.into(),
                from: Some(CTRL_ELEM_FILTER.into()),
            }],
        }
    }
}

impl VirtualFindSession {
    fn build_dialog_spec(&self) -> DialogSpec {
        let has_query = !self.query.trim().is_empty();
        let status = if has_query {
            self.locale.find_match_count_live(self.last_match_count)
        } else {
            self.locale.find_no_query().to_owned()
        };
        DialogSpec {
            id: self.dialog_id,
            title: self.locale.find_dialog_title().to_owned(),
            controls: vec![
                ctrl(
                    CTRL_FIND_QUERY,
                    self.locale.find_label_query(),
                    ControlKind::SearchBox {
                        text: self.query.clone(),
                    },
                    true,
                ),
                ctrl(
                    CTRL_FIND_CASE,
                    self.locale.find_label_case_sensitive(),
                    ControlKind::CheckBox {
                        checked: self.case_sensitive,
                    },
                    true,
                ),
                ctrl(
                    CTRL_FIND_STATUS,
                    self.locale.find_label_status(),
                    ControlKind::Text { text: status },
                    true,
                ),
                ctrl(
                    "ok",
                    self.locale.find_label_next(),
                    ControlKind::Button { default: true },
                    has_query,
                ),
                ctrl(
                    CTRL_FIND_PREV,
                    self.locale.find_label_prev(),
                    ControlKind::Button { default: false },
                    has_query,
                ),
                ctrl(
                    "cancel",
                    self.locale.find_label_cancel(),
                    ControlKind::Button { default: false },
                    true,
                ),
            ],
            keys: Vec::new(),
        }
    }
}

fn ctrl(id: &str, label: &str, kind: ControlKind, enabled: bool) -> Control {
    Control {
        id: id.into(),
        label: label.into(),
        kind,
        enabled,
        hidden: false,
    }
}

fn is_protected_node(node: &AomNode) -> bool {
    node.attributes.get("password").is_some_and(|v| v == "true")
        || node
            .attributes
            .get("content_denied")
            .is_some_and(|v| v == "true")
}

fn within_modal(offset: usize, modal_range: Option<(usize, usize)>) -> bool {
    match modal_range {
        Some((start, end)) => offset >= start && offset <= end,
        None => true,
    }
}

fn modal_scope_still_compatible(
    captured: Option<(usize, usize)>,
    current: Option<(usize, usize)>,
) -> bool {
    // Allow same-modal mutation (both Some) or non-modal (both None),
    // but refuse crossing from background page into a newly opened modal or vice versa.
    captured.is_some() == current.is_some()
}

fn restore_prior_cursor_if_same_scope(
    scope: &DialogScope,
    current_app: Option<&AppIdentity>,
    current_app_epoch: u64,
    current_doc_identity: Option<&DocumentIdentity>,
    in_virtual_buffer: bool,
    cursor: &mut VirtualCursor,
) {
    if !in_virtual_buffer
        || current_app != Some(&scope.app)
        || current_app_epoch != scope.app_epoch
        || current_doc_identity != scope.doc_identity.as_ref()
    {
        return;
    }
    let max_offset = cursor.buffer.text.len();
    cursor.offset = scope.prior_offset.min(max_offset);
    cursor.current_node_id = scope
        .prior_node_id
        .filter(|&nid| cursor.buffer.node(nid).is_some())
        .or_else(|| cursor.buffer.node_at_offset(cursor.offset).map(|n| n.id));
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let mut out = String::new();
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn classify_category(role: &Role) -> Option<(ElementCategory, bool)> {
    match role {
        Role::Heading { .. } => Some((ElementCategory::Headings, false)),
        Role::Link { .. } => Some((ElementCategory::Links, false)),
        Role::Landmark { .. } => Some((ElementCategory::Landmarks, false)),
        Role::Edit
        | Role::CheckBox
        | Role::RadioButton
        | Role::ComboBox
        | Role::Slider
        | Role::Tab => Some((ElementCategory::FormControls, true)),
        Role::Button | Role::SplitButton => Some((ElementCategory::Buttons, false)),
        Role::Table => Some((ElementCategory::Tables, false)),
        _ => None,
    }
}

fn role_tag(role: &Role) -> String {
    match role {
        Role::Heading { level } => format!("heading level {level}"),
        Role::Link { .. } => "link".to_owned(),
        Role::Landmark { landmark_type } => {
            if landmark_type.trim().is_empty() {
                "landmark".to_owned()
            } else {
                landmark_type.trim().to_owned()
            }
        }
        Role::Edit => "edit".to_owned(),
        Role::CheckBox => "check box".to_owned(),
        Role::RadioButton => "radio button".to_owned(),
        Role::ComboBox => "combo box".to_owned(),
        Role::Slider => "slider".to_owned(),
        Role::Tab => "tab".to_owned(),
        Role::Button => "button".to_owned(),
        Role::SplitButton => "split button".to_owned(),
        Role::Table => "table".to_owned(),
        _ => "element".to_owned(),
    }
}

fn readable_node_name(cursor: &VirtualCursor, node: &AomNode) -> Option<String> {
    if is_protected_node(node) {
        return None;
    }
    if let Some(n) = node
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(truncate_chars(n, MAX_LABEL_CHARS));
    }
    if let Some(t) = node
        .text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(truncate_chars(t, MAX_LABEL_CHARS));
    }
    // Fall back to the rendered non-protected line text belonging to this node.
    if let Some(line) = cursor
        .buffer
        .lines
        .iter()
        .find(|l| l.node_id == node.id && !l.text.trim().is_empty())
    {
        return Some(truncate_chars(&line.text, MAX_LABEL_CHARS));
    }
    None
}

fn collect_elements_by_category(
    cursor: &VirtualCursor,
    doc_revision: u64,
    modal_range: Option<(usize, usize)>,
) -> ([Vec<ElementsListEntry>; 6], usize) {
    let mut buckets: [Vec<ElementsListEntry>; 6] = [
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ];
    let mut protected_omitted = 0usize;

    // Collect table dimensions indexed by buffer offset so table items display real dimensions.
    let mut table_dims_by_offset: HashMap<usize, (usize, usize, bool)> = HashMap::new();
    for (table, &offset) in cursor
        .buffer
        .tables
        .iter()
        .zip(cursor.buffer.table_offsets.iter())
    {
        table_dims_by_offset.insert(
            offset,
            (
                table.total_rows(),
                table.total_cols(),
                table.has_coordinates(),
            ),
        );
    }

    struct RawCollectedElement {
        cat: ElementCategory,
        enters_forms: bool,
        node_id: usize,
        offset: usize,
        role: Role,
        raw_name: Option<String>,
        base_label: String,
        dom_id: Option<String>,
        macos_element_hash: Option<String>,
        runtime_id: Option<String>,
    }

    // Track (category, role_tag, raw_name) occurrence counts so duplicates stay disambiguated.
    let mut role_name_totals: HashMap<(usize, String, String), usize> = HashMap::new();
    let mut raw_collected: Vec<RawCollectedElement> = Vec::new();

    for node in cursor.buffer.nodes() {
        if is_protected_node(node) {
            protected_omitted = protected_omitted.saturating_add(1);
            continue;
        }
        let Some((cat, enters_forms)) = classify_category(&node.role) else {
            continue;
        };
        let Some(offset) = cursor.buffer.start_of(node.id) else {
            continue;
        };
        if !within_modal(offset, modal_range) {
            continue;
        }

        let raw_name = readable_node_name(cursor, node);
        let tag = role_tag(&node.role);
        let base_label = match (&node.role, raw_name.as_deref()) {
            (Role::Heading { level }, Some(name)) => format!("H{level}: {name}"),
            (Role::Heading { level }, None) => format!("H{level}: (unnamed heading)"),
            (Role::Table, name_opt) => {
                let dims = table_dims_by_offset.get(&offset).copied();
                let dim_text = match dims {
                    Some((r, c, true)) => format!("{r} rows by {c} columns"),
                    _ => "coordinates unavailable".to_owned(),
                };
                match name_opt {
                    Some(name) => format!("{name} ({dim_text})"),
                    None => format!("Table ({dim_text})"),
                }
            }
            (_, Some(name)) => format!("{name} ({tag})"),
            (_, None) => format!("({tag})"),
        };

        let key = (cat.index(), tag, raw_name.clone().unwrap_or_default());
        let total_entry = role_name_totals.entry(key).or_insert(0);
        *total_entry = total_entry.saturating_add(1);

        let dom_id = node
            .attributes
            .get("dom_id")
            .or_else(|| node.attributes.get("id"))
            .cloned()
            .filter(|s| !s.trim().is_empty());
        let macos_element_hash = node
            .attributes
            .get("macos_element_hash")
            .cloned()
            .filter(|s| !s.trim().is_empty());
        let runtime_id = node
            .attributes
            .get("uia_runtime_id")
            .or_else(|| node.attributes.get("runtime_id"))
            .cloned()
            .filter(|s| !s.trim().is_empty());

        raw_collected.push(RawCollectedElement {
            cat,
            enters_forms,
            node_id: node.id,
            offset,
            role: node.role.clone(),
            raw_name,
            base_label,
            dom_id,
            macos_element_hash,
            runtime_id,
        });
    }

    let mut seen_occurrence: HashMap<(usize, String, String), usize> = HashMap::new();
    for RawCollectedElement {
        cat,
        enters_forms,
        node_id,
        offset,
        role,
        raw_name,
        base_label,
        dom_id,
        macos_element_hash,
        runtime_id,
    } in raw_collected
    {
        let Some(bucket) = buckets.get_mut(cat.index()) else {
            continue;
        };
        if bucket.len() >= MAX_ELEMENTS_PER_CATEGORY {
            continue;
        }
        let key = (
            cat.index(),
            role_tag(&role),
            raw_name.clone().unwrap_or_default(),
        );
        let occ = {
            let e = seen_occurrence.entry(key.clone()).or_insert(0);
            let cur = *e;
            *e = e.saturating_add(1);
            cur
        };
        let total_same = role_name_totals.get(&key).copied().unwrap_or(1);
        let display_label = if total_same > 1 {
            format!("{base_label} [{} of {total_same}]", occ + 1)
        } else {
            base_label
        };
        let search_text = normalize_search_text(&display_label, false);
        bucket.push(ElementsListEntry {
            category: cat,
            label: display_label,
            search_text,
            dom_id,
            macos_element_hash,
            runtime_id,
            role,
            raw_name,
            occurrence_in_role_name: occ,
            total_in_role_name: total_same,
            snapshot_node_id: node_id,
            snapshot_offset: offset,
            snapshot_doc_revision: doc_revision,
            enters_forms,
            activatable: cat.is_activatable(),
        });
    }

    (buckets, protected_omitted)
}

struct ResolvedElement {
    node_id: usize,
    offset: usize,
    macos_element_hash: Option<String>,
    runtime_id: Option<String>,
}

fn resolve_entry_in_live_buffer(
    entry: &ElementsListEntry,
    cursor: &VirtualCursor,
    current_doc_revision: u64,
) -> Option<ResolvedElement> {
    let modal_range = cursor.active_modal_range();
    let wrap = |node: &AomNode| -> Option<ResolvedElement> {
        if is_protected_node(node) {
            return None;
        }
        let offset = cursor.buffer.start_of(node.id)?;
        if !within_modal(offset, modal_range) {
            return None;
        }
        Some(ResolvedElement {
            node_id: node.id,
            offset,
            macos_element_hash: node.attributes.get("macos_element_hash").cloned(),
            runtime_id: node
                .attributes
                .get("uia_runtime_id")
                .or_else(|| node.attributes.get("runtime_id"))
                .cloned(),
        })
    };

    // 1. Exact stable DOM ID (must be unique inside active modal scope).
    if let Some(ref want_dom) = entry.dom_id {
        let mut hits = cursor.buffer.nodes().filter(|n| {
            !is_protected_node(n)
                && n.attributes
                    .get("dom_id")
                    .or_else(|| n.attributes.get("id"))
                    .is_some_and(|v| v == want_dom)
                && cursor
                    .buffer
                    .start_of(n.id)
                    .is_some_and(|off| within_modal(off, modal_range))
        });
        if let (Some(only), None) = (hits.next(), hits.next()) {
            return wrap(only);
        }
        // Explicitly refuse if the stable DOM ID disappeared or became ambiguous!
        return None;
    }

    // 2. Exact native runtime ID (must be unique).
    if let Some(ref want_rid) = entry.runtime_id {
        let mut hits = cursor.buffer.nodes().filter(|n| {
            !is_protected_node(n)
                && n.attributes
                    .get("uia_runtime_id")
                    .or_else(|| n.attributes.get("runtime_id"))
                    .is_some_and(|v| v == want_rid)
                && cursor
                    .buffer
                    .start_of(n.id)
                    .is_some_and(|off| within_modal(off, modal_range))
        });
        if let (Some(only), None) = (hits.next(), hits.next()) {
            return wrap(only);
        }
        return None;
    }

    // 3. Exact macOS element hash (must be unique).
    if let Some(ref want_hash) = entry.macos_element_hash {
        let mut hits = cursor.buffer.nodes().filter(|n| {
            !is_protected_node(n)
                && n.attributes
                    .get("macos_element_hash")
                    .is_some_and(|v| v == want_hash)
                && cursor
                    .buffer
                    .start_of(n.id)
                    .is_some_and(|off| within_modal(off, modal_range))
        });
        if let (Some(only), None) = (hits.next(), hits.next()) {
            return wrap(only);
        }
        return None;
    }

    // 4. Same document revision: snapshot node ID is exact.
    if current_doc_revision == entry.snapshot_doc_revision {
        if let Some(node) = cursor.buffer.node(entry.snapshot_node_id) {
            if node.role == entry.role {
                return wrap(node);
            }
        }
        return None;
    }

    // 5. After DOM mutation without stable IDs: match by (role, name) ONLY if
    //    uniquely identifiable (total == 1, or exact unchanged duplicate count).
    let matching: Vec<&AomNode> = cursor
        .buffer
        .nodes()
        .filter(|n| {
            !is_protected_node(n)
                && n.role == entry.role
                && readable_node_name(cursor, n) == entry.raw_name
                && cursor
                    .buffer
                    .start_of(n.id)
                    .is_some_and(|off| within_modal(off, modal_range))
        })
        .collect();
    if matching.len() == 1 {
        return matching.first().and_then(|n| wrap(n));
    }
    if matching.len() == entry.total_in_role_name {
        return matching
            .get(entry.occurrence_in_role_name)
            .and_then(|n| wrap(n));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use allaloud_core::VirtualBuffer;

    fn sample_app() -> AppIdentity {
        AppIdentity {
            pid: 777,
            launch_epoch_ms: 100,
            app_id: "Edge".into(),
        }
    }

    fn build_rich_page() -> AomNode {
        let mut root = AomNode::new(1, Role::Document).with_name("Everyday Web Beta");
        root.attributes
            .insert("url".into(), "https://beta.local/home".into());

        let mut nav = AomNode::new(
            2,
            Role::Landmark {
                landmark_type: "navigation".into(),
            },
        )
        .with_name("Primary Navigation");
        let mut link1 = AomNode::new(
            3,
            Role::Link {
                href: Some("https://beta.local/docs".into()),
            },
        )
        .with_name("Learn More");
        link1.attributes.insert("dom_id".into(), "link-docs".into());
        let mut link2 = AomNode::new(
            4,
            Role::Link {
                href: Some("https://beta.local/faq".into()),
            },
        )
        .with_name("Learn More");
        link2.attributes.insert("dom_id".into(), "link-faq".into());
        nav.children.push(link1);
        nav.children.push(link2);

        let mut h1 = AomNode::new(5, Role::Heading { level: 1 }).with_name("Welcome שלום Привет");
        h1.attributes.insert("dom_id".into(), "h1-main".into());

        let mut edit = AomNode::new(6, Role::Edit).with_name("Display Name");
        edit.attributes.insert("dom_id".into(), "inp-name".into());

        let mut pwd = AomNode::new(7, Role::Edit)
            .with_name("TOP_SECRET_PWD_CANARY")
            .with_value("PASS_CANARY_999");
        pwd.attributes.insert("password".into(), "true".into());
        pwd.attributes.insert("dom_id".into(), "inp-pwd".into());

        let mut btn = AomNode::new(8, Role::Button).with_name("Save Profile");
        btn.attributes.insert("dom_id".into(), "btn-save".into());
        btn.attributes
            .insert("macos_element_hash".into(), "8888".into());
        btn.attributes
            .insert("uia_runtime_id".into(), "42,8".into());

        let mut table = AomNode::new(9, Role::Table).with_name("Quarterly Budget");
        let mut row = AomNode::new(10, Role::TableRow);
        row.children
            .push(AomNode::new(11, Role::TableCell).with_text("Quarter"));
        row.children
            .push(AomNode::new(12, Role::TableCell).with_text("Amount"));
        table.children.push(row);

        root.children = vec![nav, h1, edit, pwd, btn, table];
        root
    }

    #[test]
    fn elements_list_filters_jumps_activates_cancels_survives_mutation_and_redacts_passwords(
    ) -> Result<(), &'static str> {
        let app = sample_app();
        let page = build_rich_page();
        let doc_id = DocumentIdentity::from_root(&app, "tab-1", None, &page);
        let mut cursor = VirtualCursor::new(VirtualBuffer::from_aom(&page));
        let mut host = WebToolDialogHost::default();

        // Open on Links category.
        let _open = host.open_elements_list(
            app.clone(),
            1,
            Some(doc_id.clone()),
            1,
            &cursor,
            ElementCategory::Links,
            UiLocale::En,
        );
        assert!(host.is_elements_list_open());
        let dialog_id = host.active_dialog_id().unwrap_or(0);
        assert!(dialog_id >= TOOL_DIALOG_ID_BASE);
        assert_eq!(host.metrics().elements_protected_omitted, 1);

        // Verify password canary NEVER appears in any category!
        for cat in ElementCategory::ALL {
            let out = host.handle_ui_event(
                &FromUi::DialogChanged {
                    id: dialog_id,
                    control: CTRL_ELEM_CATEGORY.into(),
                    value: Value::Selected(cat.index()),
                },
                Some(&app),
                1,
                Some(&doc_id),
                1,
                true,
                &mut cursor,
            );
            let Some(out) = out else {
                continue;
            };
            let json = serde_json::to_string(&out.ui_messages).unwrap_or_default();
            assert!(!json.contains("TOP_SECRET_PWD_CANARY"), "{json}");
            assert!(!json.contains("PASS_CANARY_999"), "{json}");
        }

        // Switch back to Links: two duplicate "Learn More" links must be disambiguated [1 of 2], [2 of 2].
        let Some(links_out) = host.handle_ui_event(
            &FromUi::DialogChanged {
                id: dialog_id,
                control: CTRL_ELEM_CATEGORY.into(),
                value: Value::Selected(ElementCategory::Links.index()),
            },
            Some(&app),
            1,
            Some(&doc_id),
            1,
            true,
            &mut cursor,
        ) else {
            return Err("expected links event handled");
        };
        let items = links_out
            .ui_messages
            .iter()
            .find_map(|m| match m {
                ToUi::DialogItems { items, .. } => Some(items.clone()),
                _ => None,
            })
            .unwrap_or_default();
        assert_eq!(items.len(), 2);
        assert!(
            items.first().is_some_and(|s| s.contains("[1 of 2]")),
            "{items:?}"
        );
        assert!(
            items.get(1).is_some_and(|s| s.contains("[2 of 2]")),
            "{items:?}"
        );

        // Select second "Learn More" link and mutate the DOM (inserting a banner before it).
        let _ = host.handle_ui_event(
            &FromUi::DialogChanged {
                id: dialog_id,
                control: CTRL_ELEM_LIST.into(),
                value: Value::Selected(1),
            },
            Some(&app),
            1,
            Some(&doc_id),
            1,
            true,
            &mut cursor,
        );
        let mut mutated = build_rich_page();
        mutated.children.insert(
            0,
            AomNode::new(99, Role::Heading { level: 2 }).with_name("Breaking Banner"),
        );
        cursor = VirtualCursor::new(VirtualBuffer::from_aom(&mutated));

        // Press Jump ("ok") -> resolves link-faq by stable dom_id, NEVER activates!
        let Some(jump) = host.handle_ui_event(
            &FromUi::DialogPressed {
                id: dialog_id,
                control: "ok".into(),
            },
            Some(&app),
            1,
            Some(&doc_id),
            2,
            true,
            &mut cursor,
        ) else {
            return Err("expected jump handled");
        };
        assert!(!host.is_open());
        assert!(matches!(jump.action, WebToolAction::FocusNative { .. }));
        assert_eq!(
            cursor
                .current_node()
                .and_then(|n| n.attributes.get("dom_id"))
                .map(String::as_str),
            Some("link-faq")
        );

        // Open on Buttons, press Activate explicitly -> returns ActivateNative with hash & runtime_id.
        let _ = host.open_elements_list(
            app.clone(),
            1,
            Some(doc_id.clone()),
            2,
            &cursor,
            ElementCategory::Buttons,
            UiLocale::En,
        );
        let dlg2 = host.active_dialog_id().unwrap_or(0);
        let Some(act) = host.handle_ui_event(
            &FromUi::DialogPressed {
                id: dlg2,
                control: CTRL_ELEM_ACTIVATE.into(),
            },
            Some(&app),
            1,
            Some(&doc_id),
            2,
            true,
            &mut cursor,
        ) else {
            return Err("expected activate handled");
        };
        assert_eq!(
            act.action,
            WebToolAction::ActivateNative {
                macos_element_hash: Some(8888),
                runtime_id: Some("42,8".into()),
            }
        );

        // Open and Cancel restores prior cursor offset cleanly.
        let prior_offset = cursor.offset;
        let _ = host.open_elements_list(
            app.clone(),
            1,
            Some(doc_id.clone()),
            2,
            &cursor,
            ElementCategory::Headings,
            UiLocale::En,
        );
        let dlg3 = host.active_dialog_id().unwrap_or(0);
        let Some(cancel) = host.handle_ui_event(
            &FromUi::DialogPressed {
                id: dlg3,
                control: "cancel".into(),
            },
            Some(&app),
            1,
            Some(&doc_id),
            2,
            true,
            &mut cursor,
        ) else {
            return Err("expected cancel handled");
        };
        assert_eq!(cancel.action, WebToolAction::RestorePriorFocus);
        assert_eq!(cursor.offset, prior_offset);

        // Cross-tab refusal: open on doc_id, attempt jump when current_doc_identity changed!
        let _ = host.open_elements_list(
            app.clone(),
            1,
            Some(doc_id),
            2,
            &cursor,
            ElementCategory::Headings,
            UiLocale::En,
        );
        let dlg4 = host.active_dialog_id().unwrap_or(0);
        let other_doc = DocumentIdentity {
            app_pid: app.pid,
            launch_epoch_ms: app.launch_epoch_ms,
            window_id: "tab-2".into(),
            normalized_url: Some("https://beta.local/other".into()),
            root_stable_id: None,
        };
        let Some(refused) = host.handle_ui_event(
            &FromUi::DialogPressed {
                id: dlg4,
                control: "ok".into(),
            },
            Some(&app),
            1,
            Some(&other_doc),
            3,
            true,
            &mut cursor,
        ) else {
            return Err("expected cross-tab refusal handled");
        };
        assert_eq!(refused.action, WebToolAction::None);
        assert!(refused
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("no longer available")));
        assert_eq!(host.metrics().elements_stale_refusals, 1);
        Ok(())
    }

    #[test]
    fn virtual_find_supports_unicode_rtl_wrap_cancel_and_never_searches_passwords(
    ) -> Result<(), &'static str> {
        let app = sample_app();
        let page = build_rich_page();
        let doc_id = DocumentIdentity::from_root(&app, "tab-1", None, &page);
        let mut cursor = VirtualCursor::new(VirtualBuffer::from_aom(&page));
        let mut host = WebToolDialogHost::default();

        // Password canary must NEVER match.
        let secret = host.find_in_page(
            &mut cursor,
            Some("TOP_SECRET_PWD_CANARY"),
            Some(false),
            true,
            UiLocale::En,
        );
        assert!(secret
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("No matches")));

        // Hebrew + Russian search succeeds directly in memory.
        let he = host.find_in_page(&mut cursor, Some("שלום"), Some(false), true, UiLocale::He);
        assert!(he
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("התאמה 1 מתוך 1")));
        cursor.move_to_start();
        let ru = host.find_in_page(&mut cursor, Some("привет"), Some(false), true, UiLocale::Ru);
        assert!(ru
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("Совпадение 1 из 1")));

        // Duplicate "Learn More" -> forward, next, wrap to top, backward wrap to bottom.
        cursor.move_to_start();
        let f1 = host.find_in_page(
            &mut cursor,
            Some("learn more"),
            Some(false),
            true,
            UiLocale::En,
        );
        assert!(f1
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("Match 1 of 2")));
        let f2 = host.find_in_page(&mut cursor, None, None, true, UiLocale::En);
        assert!(f2
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("Match 2 of 2")));
        let f3 = host.find_in_page(&mut cursor, None, None, true, UiLocale::En);
        assert!(f3
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("Wrapped to top") && s.contains("Match 1 of 2")));
        let b1 = host.find_in_page(&mut cursor, None, None, false, UiLocale::En);
        assert!(b1
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("Wrapped to bottom") && s.contains("Match 2 of 2")));
        assert_eq!(host.metrics().find_wraps, 2);

        // Dialog cancel restores exact prior cursor offset.
        let saved_offset = cursor.offset;
        let _ = host.open_virtual_find(
            app.clone(),
            1,
            Some(doc_id.clone()),
            1,
            &cursor,
            UiLocale::En,
        );
        let dlg = host.active_dialog_id().unwrap_or(0);
        let _ = host.handle_ui_event(
            &FromUi::DialogChanged {
                id: dlg,
                control: CTRL_FIND_QUERY.into(),
                value: Value::Text("Budget".into()),
            },
            Some(&app),
            1,
            Some(&doc_id),
            1,
            true,
            &mut cursor,
        );
        let Some(cancel) = host.handle_ui_event(
            &FromUi::DialogPressed {
                id: dlg,
                control: "cancel".into(),
            },
            Some(&app),
            1,
            Some(&doc_id),
            1,
            true,
            &mut cursor,
        ) else {
            return Err("expected cancel handled");
        };
        assert_eq!(cancel.action, WebToolAction::RestorePriorFocus);
        assert_eq!(cursor.offset, saved_offset);
        Ok(())
    }
}
