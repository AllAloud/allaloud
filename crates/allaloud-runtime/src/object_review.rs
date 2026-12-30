//! Platform-independent hierarchical object & review cursor navigation model.
//!
//! Cleanly separates the screen reader's review cursor from OS keyboard focus:
//! - Moving the review cursor (`Parent`, `FirstChild`, `NextSibling`,
//!   `PrevSibling`, `NextObject`, `PrevObject`) inspects bounded single-step
//!   accessibility neighbors without moving keyboard focus or scanning the
//!   entire accessibility tree.
//! - Deliberate `Activate` invokes the platform's semantic default action
//!   (`AXPress` on macOS, UIA `do_default_action` on Windows) only on a
//!   verified non-protected live object.
//! - Pre-read privacy is enforced at both the native adapter boundary and via
//!   defense-in-depth sanitization here: protected controls never retain or
//!   speak names, values, descriptions, or children and refuse activation.
//! - App switches, window changes, and disappeared/stale handles invalidate
//!   the review cursor cleanly and recover to the live non-protected focus.
//!
//! Neutral crate invariant: zero OS handles, zero platform `cfg` gates, zero
//! panicking unwraps or indexing.

use allaloud_core::aom::{NodeStates, Role};

use crate::lifecycle::AppIdentity;

/// Process-incarnation-bound identity for a reviewed accessibility object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewObjectId {
    pub app_pid: u32,
    pub launch_epoch_ms: u64,
    /// Platform-stable element identity hash (AX `CFHash`/mixed hash on macOS;
    /// UIA fingerprint on Windows). Must be non-zero for live objects.
    pub native_id: u64,
    /// Optional UIA RuntimeId sequence for exact re-lookup and semantic action
    /// on Windows without scanning the full tree.
    pub runtime_id: Vec<i32>,
}

impl ReviewObjectId {
    pub fn is_valid(&self) -> bool {
        self.app_pid != 0 && self.launch_epoch_ms != 0 && self.native_id != 0
    }
}

/// Sanitized, bounded snapshot of one reviewed accessibility object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewObject {
    pub id: ReviewObjectId,
    pub role: Role,
    pub name: Option<String>,
    pub value: Option<String>,
    pub description: Option<String>,
    pub states: NodeStates,
    pub position_in_set: Option<(usize, usize)>,
    pub is_protected: bool,
    pub actionable: bool,
    pub has_children: bool,
}

impl ReviewObject {
    /// Enforce defense-in-depth redaction so protected controls can never carry
    /// sensitive text, labels, values, or activation capability.
    pub fn sanitized(mut self) -> Self {
        if self.is_protected {
            self.name = None;
            self.value = None;
            self.description = None;
            self.actionable = false;
            self.has_children = false;
        }
        self
    }

    /// Format a concise, natural spoken summary of this reviewed object:
    /// name, role, state, value, set position, and description.
    pub fn announcement(&self) -> String {
        if self.is_protected {
            return "Protected control".to_owned();
        }
        let mut parts: Vec<String> = Vec::with_capacity(6);
        let trimmed_name = self
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(name) = trimmed_name {
            parts.push(name.to_owned());
        }
        let role_text = role_spoken_label(&self.role);
        if !role_text.is_empty() && !(self.role == Role::Text && trimmed_name.is_some()) {
            parts.push(role_text);
        }
        if self.states.mixed {
            parts.push("mixed".to_owned());
        } else if let Some(checked) = self.states.checked {
            parts.push(if checked { "checked" } else { "not checked" }.to_owned());
        }
        if self.states.pressed {
            parts.push("pressed".to_owned());
        }
        if let Some(expanded) = self.states.expanded {
            parts.push(if expanded { "expanded" } else { "collapsed" }.to_owned());
        }
        if self.states.selected == Some(true) {
            parts.push("selected".to_owned());
        }
        if self.states.disabled {
            parts.push("unavailable".to_owned());
        }
        if let Some(val) = self
            .value
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty() && Some(*v) != trimmed_name)
        {
            if !matches!(self.role, Role::CheckBox | Role::RadioButton) {
                parts.push(val.to_owned());
            }
        }
        if let Some((pos, total)) = self.position_in_set {
            if pos > 0 && total > 0 && pos <= total {
                parts.push(format!("{pos} of {total}"));
            }
        }
        if let Some(desc) = self
            .description
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty() && Some(*d) != trimmed_name)
        {
            if self.value.as_deref().map(str::trim) != Some(desc) {
                parts.push(desc.to_owned());
            }
        }
        if parts.is_empty() {
            "Unnamed element".to_owned()
        } else {
            parts.join(", ")
        }
    }

    /// Concise label for activation confirmation (`"Submit"` or `"button"`).
    pub fn short_label(&self) -> String {
        if self.is_protected {
            return "protected control".to_owned();
        }
        if let Some(name) = self
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return name.to_owned();
        }
        let role_text = role_spoken_label(&self.role);
        if role_text.is_empty() {
            "element".to_owned()
        } else {
            role_text
        }
    }
}

/// Concise spoken name for an `allaloud_core::aom::Role`.
pub fn role_spoken_label(role: &Role) -> String {
    match role {
        Role::Document => "document".to_owned(),
        Role::Heading { level } => {
            if *level > 0 {
                format!("heading level {level}")
            } else {
                "heading".to_owned()
            }
        }
        Role::Paragraph => "paragraph".to_owned(),
        Role::Text => "text".to_owned(),
        Role::Link { .. } => "link".to_owned(),
        Role::Button => "button".to_owned(),
        Role::MenuButton => "menu button".to_owned(),
        Role::SplitButton => "split button".to_owned(),
        Role::CheckBox => "check box".to_owned(),
        Role::RadioButton => "radio button".to_owned(),
        Role::Edit => "edit".to_owned(),
        Role::ComboBox => "combo box".to_owned(),
        Role::List => "list".to_owned(),
        Role::ListItem => "list item".to_owned(),
        Role::Tree => "tree".to_owned(),
        Role::TreeItem => "tree item".to_owned(),
        Role::Table => "table".to_owned(),
        Role::TableRow => "row".to_owned(),
        Role::TableCell => "cell".to_owned(),
        Role::TabList => "tab list".to_owned(),
        Role::Tab => "tab".to_owned(),
        Role::TabPanel => "tab panel".to_owned(),
        Role::Dialog => "dialog".to_owned(),
        Role::AlertDialog => "alert dialog".to_owned(),
        Role::MenuBar => "menu bar".to_owned(),
        Role::MenuItem => "menu item".to_owned(),
        Role::ToolBar => "toolbar".to_owned(),
        Role::Slider => "slider".to_owned(),
        Role::ProgressBar => "progress bar".to_owned(),
        Role::Image => "graphic".to_owned(),
        Role::BlockQuote => "quote".to_owned(),
        Role::Separator => "separator".to_owned(),
        Role::Landmark { landmark_type } => {
            if landmark_type.trim().is_empty() {
                "region".to_owned()
            } else {
                format!("{landmark_type} region")
            }
        }
        Role::Window => "window".to_owned(),
        Role::Group => "group".to_owned(),
        Role::IFrame => "frame".to_owned(),
        Role::Math => "math".to_owned(),
        Role::Generic => String::new(),
    }
}

/// Object/review navigation command independent of OS keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewMove {
    /// Re-read the current reviewed object (or sync to focus if unset).
    Current,
    /// Reset review cursor to the current system keyboard focus.
    SyncToFocus,
    /// Move to parent container object.
    Parent,
    /// Move to first accessible child object.
    FirstChild,
    /// Move to next sibling object.
    NextSibling,
    /// Move to previous sibling object.
    PrevSibling,
    /// Move to next accessible object in preorder traversal.
    NextObject,
    /// Move to previous accessible object in reverse-preorder traversal.
    PrevObject,
    /// Deliberately activate the reviewed object via semantic platform action.
    Activate,
}

/// Typed failure modes returned by thin native object-review adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewError {
    /// No active application or focusable target exists.
    NoTarget,
    /// Reached a structural boundary (root, leaf, first/last sibling).
    Boundary,
    /// Target or destination is protected/password/Secure Input; refused pre-read.
    Protected,
    /// Target process incarnation or foreground changed.
    Stale,
    /// Previously reviewed object disappeared from the live accessibility tree.
    Gone,
    /// Target object does not expose a semantic default action.
    Unsupported,
    /// Native provider call failed or timed out.
    Unavailable,
}

/// Thin native adapter contract implemented by macOS AX and Windows UIA.
/// Implementations MUST perform bounded single-step queries (never full-tree
/// scans per keypress) and MUST check pre-read sensitivity before reading
/// names, values, descriptions, or descendants.
pub trait ObjectReviewPort {
    fn focused_object(&mut self, app: &AppIdentity) -> Result<ReviewObject, ReviewError>;

    fn step(
        &mut self,
        app: &AppIdentity,
        from: &ReviewObjectId,
        dir: ReviewMove,
    ) -> Result<ReviewObject, ReviewError>;

    fn activate(&mut self, app: &AppIdentity, target: &ReviewObjectId)
        -> Result<bool, ReviewError>;
}

/// Content-free counters tracking review navigation reliability.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectReviewMetrics {
    pub moves: u64,
    pub boundary_hits: u64,
    pub activations: u64,
    pub stale_recoveries: u64,
    pub protected_refusals: u64,
}

/// Outcome of executing one [`ReviewMove`] through [`ObjectReviewCursor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewOutcome {
    pub announcement: String,
    pub moved: bool,
    pub activated: bool,
    pub recovered_stale: bool,
    pub protected_refused: bool,
    pub current: Option<ReviewObject>,
}

/// Platform-independent object review cursor cleanly separated from OS focus.
#[derive(Debug, Default)]
pub struct ObjectReviewCursor {
    current: Option<ReviewObject>,
    app_epoch: u64,
    window_key: Option<String>,
    metrics: ObjectReviewMetrics,
}

impl ObjectReviewCursor {
    pub fn current(&self) -> Option<&ReviewObject> {
        self.current.as_ref()
    }

    pub fn app_epoch(&self) -> u64 {
        self.app_epoch
    }

    pub fn metrics(&self) -> &ObjectReviewMetrics {
        &self.metrics
    }

    /// Clear review state completely (app switch, protected focus, stop).
    pub fn invalidate(&mut self) {
        self.current = None;
        self.app_epoch = 0;
        self.window_key = None;
    }

    /// Notify the review cursor of a focus update's `(app_epoch, window_key)`.
    /// Intra-window focus moves leave an active review cursor untouched so
    /// review navigation stays independent of system focus; cross-app or
    /// cross-window transitions clear stale handles automatically.
    pub fn on_window_context(&mut self, app_epoch: u64, window_key: Option<&str>) {
        if self.current.is_none() {
            self.app_epoch = app_epoch;
            self.window_key = window_key.map(str::to_owned);
            return;
        }
        let app_changed = self.app_epoch != app_epoch;
        let window_changed = match (&self.window_key, window_key) {
            (Some(old), Some(new)) => old != new,
            _ => false,
        };
        if app_changed || window_changed {
            self.current = None;
            self.app_epoch = app_epoch;
            self.window_key = window_key.map(str::to_owned);
        } else if self.window_key.is_none() {
            self.window_key = window_key.map(str::to_owned);
        }
    }

    /// Execute a single bounded review command via `port`.
    pub fn execute(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        port: &mut impl ObjectReviewPort,
        cmd: ReviewMove,
    ) -> ReviewOutcome {
        if self.app_epoch != app_epoch {
            self.current = None;
            self.app_epoch = app_epoch;
            self.window_key = None;
        }

        match cmd {
            ReviewMove::SyncToFocus => self.sync_to_focus(app, app_epoch, port, false),
            ReviewMove::Current => {
                let Some(cur_id) = self.current.as_ref().map(|c| c.id.clone()) else {
                    return self.sync_to_focus(app, app_epoch, port, false);
                };
                match port.step(app, &cur_id, ReviewMove::Current) {
                    Ok(raw) => {
                        let obj = raw.sanitized();
                        if obj.is_protected {
                            self.metrics.protected_refusals =
                                self.metrics.protected_refusals.saturating_add(1);
                            self.current = None;
                            return ReviewOutcome {
                                announcement: "Protected control".to_owned(),
                                moved: false,
                                activated: false,
                                recovered_stale: false,
                                protected_refused: true,
                                current: None,
                            };
                        }
                        let text = obj.announcement();
                        self.current = Some(obj.clone());
                        ReviewOutcome {
                            announcement: text,
                            moved: false,
                            activated: false,
                            recovered_stale: false,
                            protected_refused: false,
                            current: Some(obj),
                        }
                    }
                    Err(ReviewError::Protected) => {
                        self.metrics.protected_refusals =
                            self.metrics.protected_refusals.saturating_add(1);
                        self.current = None;
                        ReviewOutcome {
                            announcement: "Protected control".to_owned(),
                            moved: false,
                            activated: false,
                            recovered_stale: false,
                            protected_refused: true,
                            current: None,
                        }
                    }
                    Err(ReviewError::Gone | ReviewError::Stale) => {
                        self.recover_from_stale(app, app_epoch, port)
                    }
                    Err(_) => ReviewOutcome {
                        announcement: "Review object unavailable".to_owned(),
                        moved: false,
                        activated: false,
                        recovered_stale: false,
                        protected_refused: false,
                        current: self.current.clone(),
                    },
                }
            }
            ReviewMove::Activate => {
                let Some(cur) = self.current.clone() else {
                    return ReviewOutcome {
                        announcement: "No reviewed object to activate".to_owned(),
                        moved: false,
                        activated: false,
                        recovered_stale: false,
                        protected_refused: false,
                        current: None,
                    };
                };
                if cur.is_protected {
                    self.metrics.protected_refusals =
                        self.metrics.protected_refusals.saturating_add(1);
                    self.current = None;
                    return ReviewOutcome {
                        announcement: "Cannot activate protected control".to_owned(),
                        moved: false,
                        activated: false,
                        recovered_stale: false,
                        protected_refused: true,
                        current: None,
                    };
                }
                let label = cur.short_label();
                match port.activate(app, &cur.id) {
                    Ok(true) => {
                        self.metrics.activations = self.metrics.activations.saturating_add(1);
                        ReviewOutcome {
                            announcement: format!("Activated {label}"),
                            moved: false,
                            activated: true,
                            recovered_stale: false,
                            protected_refused: false,
                            current: Some(cur),
                        }
                    }
                    Ok(false) | Err(ReviewError::Unsupported) => ReviewOutcome {
                        announcement: format!("Cannot activate {label}"),
                        moved: false,
                        activated: false,
                        recovered_stale: false,
                        protected_refused: false,
                        current: Some(cur),
                    },
                    Err(ReviewError::Protected) => {
                        self.metrics.protected_refusals =
                            self.metrics.protected_refusals.saturating_add(1);
                        self.current = None;
                        ReviewOutcome {
                            announcement: "Cannot activate protected control".to_owned(),
                            moved: false,
                            activated: false,
                            recovered_stale: false,
                            protected_refused: true,
                            current: None,
                        }
                    }
                    Err(ReviewError::Gone | ReviewError::Stale) => {
                        self.recover_from_stale(app, app_epoch, port)
                    }
                    Err(_) => ReviewOutcome {
                        announcement: format!("Activation failed for {label}"),
                        moved: false,
                        activated: false,
                        recovered_stale: false,
                        protected_refused: false,
                        current: Some(cur),
                    },
                }
            }
            dir @ (ReviewMove::Parent
            | ReviewMove::FirstChild
            | ReviewMove::NextSibling
            | ReviewMove::PrevSibling
            | ReviewMove::NextObject
            | ReviewMove::PrevObject) => {
                if self.current.is_none() {
                    let init = self.sync_to_focus(app, app_epoch, port, false);
                    if init.protected_refused || init.current.is_none() {
                        return init;
                    }
                }
                if dir == ReviewMove::FirstChild
                    && self.current.as_ref().is_some_and(|c| c.is_protected)
                {
                    self.metrics.protected_refusals =
                        self.metrics.protected_refusals.saturating_add(1);
                    return ReviewOutcome {
                        announcement: "Protected control".to_owned(),
                        moved: false,
                        activated: false,
                        recovered_stale: false,
                        protected_refused: true,
                        current: self.current.clone(),
                    };
                }
                let Some(cur_id) = self.current.as_ref().map(|c| c.id.clone()) else {
                    return ReviewOutcome {
                        announcement: "No reviewable focus".to_owned(),
                        moved: false,
                        activated: false,
                        recovered_stale: false,
                        protected_refused: false,
                        current: None,
                    };
                };
                match port.step(app, &cur_id, dir) {
                    Ok(raw) => {
                        let obj = raw.sanitized();
                        if obj.is_protected {
                            self.metrics.protected_refusals =
                                self.metrics.protected_refusals.saturating_add(1);
                            // Advance onto the strictly redacted placeholder (zero text/name/value,
                            // actionable=false, has_children=false) so users can continue stepping
                            // past a password field to reach subsequent controls instead of being trapped.
                            self.current = Some(obj.clone());
                            return ReviewOutcome {
                                announcement: "Protected control".to_owned(),
                                moved: true,
                                activated: false,
                                recovered_stale: false,
                                protected_refused: true,
                                current: Some(obj),
                            };
                        }
                        self.metrics.moves = self.metrics.moves.saturating_add(1);
                        let text = obj.announcement();
                        self.current = Some(obj.clone());
                        ReviewOutcome {
                            announcement: text,
                            moved: true,
                            activated: false,
                            recovered_stale: false,
                            protected_refused: false,
                            current: Some(obj),
                        }
                    }
                    Err(ReviewError::Boundary) => {
                        self.metrics.boundary_hits = self.metrics.boundary_hits.saturating_add(1);
                        ReviewOutcome {
                            announcement: boundary_message(dir).to_owned(),
                            moved: false,
                            activated: false,
                            recovered_stale: false,
                            protected_refused: false,
                            current: self.current.clone(),
                        }
                    }
                    Err(ReviewError::Protected) => {
                        self.metrics.protected_refusals =
                            self.metrics.protected_refusals.saturating_add(1);
                        ReviewOutcome {
                            announcement: "Protected control".to_owned(),
                            moved: false,
                            activated: false,
                            recovered_stale: false,
                            protected_refused: true,
                            current: self.current.clone(),
                        }
                    }
                    Err(ReviewError::Gone | ReviewError::Stale) => {
                        self.recover_from_stale(app, app_epoch, port)
                    }
                    Err(_) => ReviewOutcome {
                        announcement: "Object unavailable".to_owned(),
                        moved: false,
                        activated: false,
                        recovered_stale: false,
                        protected_refused: false,
                        current: self.current.clone(),
                    },
                }
            }
        }
    }

    fn sync_to_focus(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        port: &mut impl ObjectReviewPort,
        stale_prefix: bool,
    ) -> ReviewOutcome {
        self.app_epoch = app_epoch;
        match port.focused_object(app) {
            Ok(raw) => {
                let obj = raw.sanitized();
                if obj.is_protected {
                    self.metrics.protected_refusals =
                        self.metrics.protected_refusals.saturating_add(1);
                    self.current = None;
                    return ReviewOutcome {
                        announcement: "Protected control".to_owned(),
                        moved: false,
                        activated: false,
                        recovered_stale: stale_prefix,
                        protected_refused: true,
                        current: None,
                    };
                }
                let text = obj.announcement();
                let announcement = if stale_prefix {
                    format!("Object no longer available. {text}")
                } else {
                    text
                };
                self.current = Some(obj.clone());
                ReviewOutcome {
                    announcement,
                    moved: true,
                    activated: false,
                    recovered_stale: stale_prefix,
                    protected_refused: false,
                    current: Some(obj),
                }
            }
            Err(ReviewError::Protected) => {
                self.metrics.protected_refusals = self.metrics.protected_refusals.saturating_add(1);
                self.current = None;
                ReviewOutcome {
                    announcement: "Protected control".to_owned(),
                    moved: false,
                    activated: false,
                    recovered_stale: stale_prefix,
                    protected_refused: true,
                    current: None,
                }
            }
            Err(_) => {
                self.current = None;
                ReviewOutcome {
                    announcement: if stale_prefix {
                        "Object no longer available.".to_owned()
                    } else {
                        "No reviewable focus".to_owned()
                    },
                    moved: false,
                    activated: false,
                    recovered_stale: stale_prefix,
                    protected_refused: false,
                    current: None,
                }
            }
        }
    }

    fn recover_from_stale(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        port: &mut impl ObjectReviewPort,
    ) -> ReviewOutcome {
        self.metrics.stale_recoveries = self.metrics.stale_recoveries.saturating_add(1);
        self.current = None;
        self.sync_to_focus(app, app_epoch, port, true)
    }
}

fn boundary_message(dir: ReviewMove) -> &'static str {
    match dir {
        ReviewMove::Parent => "No parent",
        ReviewMove::FirstChild => "No child",
        ReviewMove::NextSibling => "No next sibling",
        ReviewMove::PrevSibling => "No previous sibling",
        ReviewMove::NextObject => "End of objects",
        ReviewMove::PrevObject => "Start of objects",
        ReviewMove::Current | ReviewMove::SyncToFocus | ReviewMove::Activate => "Boundary",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct TreePort {
        nodes: HashMap<u64, ReviewObject>,
        parent: HashMap<u64, u64>,
        children: HashMap<u64, Vec<u64>>,
        order: Vec<u64>,
        focus_id: u64,
        activated: Vec<u64>,
    }

    impl TreePort {
        fn sample() -> Self {
            let id = |n: u64| ReviewObjectId {
                app_pid: 100,
                launch_epoch_ms: 999,
                native_id: n,
                runtime_id: vec![42, n as i32],
            };
            let mut nodes = HashMap::new();
            nodes.insert(
                1,
                ReviewObject {
                    id: id(1),
                    role: Role::Window,
                    name: Some("Beta Window".into()),
                    value: None,
                    description: None,
                    states: NodeStates::default(),
                    position_in_set: None,
                    is_protected: false,
                    actionable: false,
                    has_children: true,
                },
            );
            nodes.insert(
                2,
                ReviewObject {
                    id: id(2),
                    role: Role::Button,
                    name: Some("Save".into()),
                    value: None,
                    description: None,
                    states: NodeStates::default(),
                    position_in_set: Some((1, 3)),
                    is_protected: false,
                    actionable: true,
                    has_children: false,
                },
            );
            let cb_states = NodeStates {
                checked: Some(true),
                ..NodeStates::default()
            };
            nodes.insert(
                3,
                ReviewObject {
                    id: id(3),
                    role: Role::CheckBox,
                    name: Some("Offline diagnostics".into()),
                    value: None,
                    description: None,
                    states: cb_states,
                    position_in_set: Some((2, 3)),
                    is_protected: false,
                    actionable: true,
                    has_children: false,
                },
            );
            nodes.insert(
                4,
                ReviewObject {
                    id: id(4),
                    role: Role::Edit,
                    name: Some("CANARY_REVIEW_SECRET".into()),
                    value: Some("CANARY_REVIEW_VALUE".into()),
                    description: Some("CANARY_REVIEW_DESC".into()),
                    states: NodeStates::default(),
                    position_in_set: Some((3, 4)),
                    is_protected: true,
                    actionable: true,
                    has_children: false,
                },
            );
            nodes.insert(
                5,
                ReviewObject {
                    id: id(5),
                    role: Role::Button,
                    name: Some("Sign In".into()),
                    value: None,
                    description: None,
                    states: NodeStates::default(),
                    position_in_set: Some((4, 4)),
                    is_protected: false,
                    actionable: true,
                    has_children: false,
                },
            );
            let mut parent = HashMap::new();
            parent.insert(2, 1);
            parent.insert(3, 1);
            parent.insert(4, 1);
            parent.insert(5, 1);
            let mut children = HashMap::new();
            children.insert(1, vec![2, 3, 4, 5]);
            Self {
                nodes,
                parent,
                children,
                order: vec![1, 2, 3, 4, 5],
                focus_id: 2,
                activated: Vec::new(),
            }
        }
    }

    impl ObjectReviewPort for TreePort {
        fn focused_object(&mut self, _app: &AppIdentity) -> Result<ReviewObject, ReviewError> {
            self.nodes
                .get(&self.focus_id)
                .cloned()
                .ok_or(ReviewError::NoTarget)
        }

        fn step(
            &mut self,
            _app: &AppIdentity,
            from: &ReviewObjectId,
            dir: ReviewMove,
        ) -> Result<ReviewObject, ReviewError> {
            if !self.nodes.contains_key(&from.native_id) {
                return Err(ReviewError::Gone);
            }
            let next_id = match dir {
                ReviewMove::Current => from.native_id,
                ReviewMove::Parent => *self
                    .parent
                    .get(&from.native_id)
                    .ok_or(ReviewError::Boundary)?,
                ReviewMove::FirstChild => *self
                    .children
                    .get(&from.native_id)
                    .and_then(|c| c.first())
                    .ok_or(ReviewError::Boundary)?,
                ReviewMove::NextSibling => {
                    let p = *self
                        .parent
                        .get(&from.native_id)
                        .ok_or(ReviewError::Boundary)?;
                    let sibs = self.children.get(&p).ok_or(ReviewError::Boundary)?;
                    let idx = sibs
                        .iter()
                        .position(|&x| x == from.native_id)
                        .ok_or(ReviewError::Gone)?;
                    *sibs.get(idx + 1).ok_or(ReviewError::Boundary)?
                }
                ReviewMove::PrevSibling => {
                    let p = *self
                        .parent
                        .get(&from.native_id)
                        .ok_or(ReviewError::Boundary)?;
                    let sibs = self.children.get(&p).ok_or(ReviewError::Boundary)?;
                    let idx = sibs
                        .iter()
                        .position(|&x| x == from.native_id)
                        .ok_or(ReviewError::Gone)?;
                    if idx == 0 {
                        return Err(ReviewError::Boundary);
                    }
                    *sibs.get(idx - 1).ok_or(ReviewError::Boundary)?
                }
                ReviewMove::NextObject => {
                    let idx = self
                        .order
                        .iter()
                        .position(|&x| x == from.native_id)
                        .ok_or(ReviewError::Gone)?;
                    *self.order.get(idx + 1).ok_or(ReviewError::Boundary)?
                }
                ReviewMove::PrevObject => {
                    let idx = self
                        .order
                        .iter()
                        .position(|&x| x == from.native_id)
                        .ok_or(ReviewError::Gone)?;
                    if idx == 0 {
                        return Err(ReviewError::Boundary);
                    }
                    *self.order.get(idx - 1).ok_or(ReviewError::Boundary)?
                }
                ReviewMove::SyncToFocus | ReviewMove::Activate => from.native_id,
            };
            self.nodes.get(&next_id).cloned().ok_or(ReviewError::Gone)
        }

        fn activate(
            &mut self,
            _app: &AppIdentity,
            target: &ReviewObjectId,
        ) -> Result<bool, ReviewError> {
            let obj = self.nodes.get(&target.native_id).ok_or(ReviewError::Gone)?;
            if obj.is_protected {
                return Err(ReviewError::Protected);
            }
            if !obj.actionable {
                return Err(ReviewError::Unsupported);
            }
            self.activated.push(target.native_id);
            Ok(true)
        }
    }

    fn test_app() -> AppIdentity {
        AppIdentity {
            pid: 100,
            launch_epoch_ms: 999,
            app_id: "beta-app".into(),
        }
    }

    #[test]
    fn object_review_navigates_hierarchy_activates_protects_and_recovers_from_gone() {
        let mut port = TreePort::sample();
        let mut cursor = ObjectReviewCursor::default();
        let app = test_app();

        // Sync to focused button (id 2).
        let out = cursor.execute(&app, 1, &mut port, ReviewMove::Current);
        assert!(out.announcement.contains("Save"));
        assert!(out.announcement.contains("button"));
        assert!(out.announcement.contains("1 of 3"));

        // Move to next sibling (checkbox id 3) WITHOUT changing system focus (still 2).
        let out = cursor.execute(&app, 1, &mut port, ReviewMove::NextSibling);
        assert!(out.moved);
        assert!(out.announcement.contains("Offline diagnostics"));
        assert!(out.announcement.contains("check box"));
        assert!(out.announcement.contains("checked"));
        assert_eq!(port.focus_id, 2);

        // Deliberate activation runs on reviewed object 3, not system focus 2.
        let out = cursor.execute(&app, 1, &mut port, ReviewMove::Activate);
        assert!(out.activated);
        assert_eq!(port.activated, vec![3]);

        // Moving onto protected sibling (id 4) refuses pre-read and leaks ZERO canary text,
        // refuses FirstChild/Activate, AND still allows stepping past it to sibling 5 ("Sign In").
        let out = cursor.execute(&app, 1, &mut port, ReviewMove::NextSibling);
        assert!(out.protected_refused);
        assert_eq!(out.announcement, "Protected control");
        assert!(!out.announcement.contains("CANARY_REVIEW"));
        assert!(cursor
            .current()
            .is_some_and(|c| c.is_protected && c.name.is_none() && c.value.is_none()));
        let child_refused = cursor.execute(&app, 1, &mut port, ReviewMove::FirstChild);
        assert!(child_refused.protected_refused);
        let past_pw = cursor.execute(&app, 1, &mut port, ReviewMove::NextSibling);
        assert!(past_pw.moved && !past_pw.protected_refused);
        assert!(past_pw.announcement.contains("Sign In"));

        // Parent -> Window (id 1), then Parent boundary -> "No parent".
        let out = cursor.execute(&app, 1, &mut port, ReviewMove::Parent);
        assert!(out.moved);
        assert!(out.announcement.contains("Beta Window"));
        let out = cursor.execute(&app, 1, &mut port, ReviewMove::Parent);
        assert!(!out.moved);
        assert_eq!(out.announcement, "No parent");

        // FirstChild -> id 2, NextSibling -> id 3, then remove id 3 dynamically!
        let _ = cursor.execute(&app, 1, &mut port, ReviewMove::FirstChild);
        let _ = cursor.execute(&app, 1, &mut port, ReviewMove::NextSibling);
        assert_eq!(cursor.current().map(|c| c.id.native_id), Some(3));
        port.nodes.remove(&3);
        let out = cursor.execute(&app, 1, &mut port, ReviewMove::Current);
        assert!(out.recovered_stale);
        assert!(out.announcement.contains("Object no longer available"));
        assert!(out.announcement.contains("Save"));
        assert_eq!(cursor.current().map(|c| c.id.native_id), Some(2));

        // Window change invalidates review cursor cleanly; intra-window focus does NOT.
        cursor.on_window_context(1, Some("win-A"));
        assert!(cursor.current().is_some());
        cursor.on_window_context(1, Some("win-A"));
        assert!(cursor.current().is_some());
        cursor.on_window_context(1, Some("win-B"));
        assert!(cursor.current().is_none());
    }
}
