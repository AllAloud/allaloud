//! Shared JSON-line protocol admission for the scoped AppKit flat renderer.
//! No new application IPC schema. Unsupported Windows-oriented surfaces
//! are rejected, never silently misrepresented as working native controls.
use allaloud_ui_model::{Control, ControlKind, DialogSpec, FromUi, ToUi, Value};
use std::collections::{BTreeMap, HashSet};
use std::io::{self, BufRead};

pub const MAX_FRAME_BYTES: usize = 256 * 1024;
const MAX_CONTROLS: usize = 128;
const MAX_OPTIONS: usize = 512;
const MAX_LIST_ITEMS: usize = 2048;
const MAX_SHORTCUTS: usize = 8;
const MAX_OPEN_DIALOGS: usize = 4;
const MAX_TEXT_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireError {
    UnsupportedDialog(u32),
    Busy(u32),
    Unsupported,
    Stale,
    InvalidUpdate,
}

fn bounded(text: &str) -> bool {
    text.len() <= MAX_TEXT_BYTES && !text.contains('\0')
}

/// Windows access-key markup is not a macOS accelerator. Preserve escaped
/// ampersands and all Unicode, without displaying a literal mnemonic marker.
pub fn native_label(label: &str) -> String {
    let mut chars = label.chars().peekable();
    let mut out = String::with_capacity(label.len());
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                chars.next();
                out.push('&');
            } else if chars.peek().is_none_or(|next| next.is_whitespace()) {
                out.push('&');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn options_valid(options: &[String], selected: usize) -> bool {
    !options.is_empty()
        && options.len() <= MAX_OPTIONS
        && selected < options.len()
        && options.iter().all(|option| bounded(option))
}

fn list_items_valid(items: &[String], selected: usize) -> bool {
    items.len() <= MAX_LIST_ITEMS
        && (items.is_empty() && selected == 0 || selected < items.len())
        && items.iter().all(|item| bounded(item))
}

fn kind_valid(kind: &ControlKind) -> bool {
    match kind {
        ControlKind::Group | ControlKind::CheckBox { .. } | ControlKind::Button { .. } => true,
        ControlKind::Choice { options, selected } => options_valid(options, *selected),
        ControlKind::ListBox { items, selected } => list_items_valid(items, *selected),
        ControlKind::Slider { min, max, value } => min <= value && value <= max,
        ControlKind::Text { text }
        | ControlKind::Message { text }
        | ControlKind::Note { text }
        | ControlKind::Edit { text }
        | ControlKind::SearchBox { text } => bounded(text),
        // No fake or placeholder representation of a tree, table, wizard
        // or specialized Windows dialog control in this increment.
        _ => false,
    }
}

fn normalize_dialog(mut dialog: DialogSpec) -> Result<DialogSpec, WireError> {
    let refusal = WireError::UnsupportedDialog(dialog.id);
    if dialog.id == 0
        || !bounded(&dialog.title)
        || dialog.controls.is_empty()
        || dialog.controls.len() > MAX_CONTROLS
        || dialog.keys.len() > MAX_SHORTCUTS
    {
        return Err(refusal);
    }
    let mut ids = HashSet::new();
    let mut defaults = 0usize;
    for control in &mut dialog.controls {
        if control.id.is_empty()
            || !bounded(&control.id)
            || !ids.insert(control.id.clone())
            || !bounded(&control.label)
            || control.hidden
            || !kind_valid(&control.kind)
        {
            return Err(refusal);
        }
        if matches!(control.kind, ControlKind::Button { default: true }) {
            defaults += 1;
        }
        control.label = native_label(&control.label);
    }
    for shortcut in &dialog.keys {
        if shortcut.key.is_empty()
            || !bounded(&shortcut.key)
            || !ids.contains(&shortcut.control)
            || shortcut
                .from
                .as_deref()
                .is_some_and(|from| !ids.contains(from))
        {
            return Err(refusal);
        }
    }
    if defaults > 1 {
        return Err(refusal);
    }
    Ok(dialog)
}

fn change_value(control: &mut Control, value: &Value) -> bool {
    match (&mut control.kind, value) {
        (ControlKind::CheckBox { checked }, Value::Checked(v)) => *checked = *v,
        (ControlKind::Choice { options, selected }, Value::Selected(v)) if *v < options.len() => {
            *selected = *v;
        }
        (ControlKind::ListBox { items, selected }, Value::Selected(v)) if *v < items.len() => {
            *selected = *v;
        }
        (ControlKind::Slider { min, max, value }, Value::Number(v)) if *v >= *min && *v <= *max => {
            *value = *v;
        }
        (
            ControlKind::Text { text }
            | ControlKind::Message { text }
            | ControlKind::Note { text }
            | ControlKind::Edit { text }
            | ControlKind::SearchBox { text },
            Value::Text(v),
        ) if bounded(v) => *text = v.clone(),
        _ => return false,
    }
    true
}

fn interactive(control: &Control) -> bool {
    control.enabled
        && matches!(
            control.kind,
            ControlKind::CheckBox { .. }
                | ControlKind::Choice { .. }
                | ControlKind::ListBox { .. }
                | ControlKind::Slider { .. }
                | ControlKind::Button { .. }
                | ControlKind::Edit { .. }
                | ControlKind::SearchBox { .. }
        )
}

/// Actual supported state: Control Center (`id == 1`) plus at most one
/// concurrent floating web tool panel (`id >= 100`), bounded to `MAX_OPEN_DIALOGS`.
#[derive(Default)]
pub struct WireState {
    dialogs: BTreeMap<u32, DialogSpec>,
}

impl WireState {
    pub fn active(&self) -> Option<u32> {
        self.dialogs.keys().next().copied()
    }

    pub fn is_open(&self, id: u32) -> bool {
        self.dialogs.contains_key(&id)
    }

    fn control_mut(&mut self, id: u32, control: &str) -> Result<&mut Control, WireError> {
        self.dialogs
            .get_mut(&id)
            .and_then(|dialog| dialog.controls.iter_mut().find(|c| c.id == control))
            .ok_or(WireError::Stale)
    }

    pub fn incoming(&mut self, message: ToUi) -> Result<ToUi, WireError> {
        match message {
            ToUi::DialogShow { dialog } => {
                if let Some(existing) = self.dialogs.get(&dialog.id) {
                    return Ok(ToUi::DialogShow {
                        dialog: existing.clone(),
                    });
                }
                // Preserve strict single-dialog busy check for low IDs (1..99),
                // while allowing floating tool dialogs (`id >= 100`) alongside
                // the Control Center up to `MAX_OPEN_DIALOGS`.
                let competing_low = dialog.id < 100 && self.dialogs.keys().any(|&k| k < 100);
                if competing_low || self.dialogs.len() >= MAX_OPEN_DIALOGS {
                    return Err(WireError::Busy(dialog.id));
                }
                let dialog = normalize_dialog(dialog)?;
                self.dialogs.insert(dialog.id, dialog.clone());
                Ok(ToUi::DialogShow { dialog })
            }
            ToUi::DialogSet { id, control, value } => {
                if !change_value(self.control_mut(id, &control)?, &value) {
                    return Err(WireError::InvalidUpdate);
                }
                Ok(ToUi::DialogSet { id, control, value })
            }
            ToUi::DialogItems {
                id,
                control,
                items,
                selected,
            } => {
                let target = self.control_mut(id, &control)?;
                match target.kind {
                    ControlKind::Choice { .. } => {
                        if !options_valid(&items, selected) {
                            return Err(WireError::InvalidUpdate);
                        }
                        target.kind = ControlKind::Choice {
                            options: items.clone(),
                            selected,
                        };
                    }
                    ControlKind::ListBox { .. } => {
                        if !list_items_valid(&items, selected) {
                            return Err(WireError::InvalidUpdate);
                        }
                        target.kind = ControlKind::ListBox {
                            items: items.clone(),
                            selected,
                        };
                    }
                    _ => return Err(WireError::InvalidUpdate),
                }
                Ok(ToUi::DialogItems {
                    id,
                    control,
                    items,
                    selected,
                })
            }
            ToUi::DialogEnable {
                id,
                control,
                enabled,
            } => {
                self.control_mut(id, &control)?.enabled = enabled;
                Ok(ToUi::DialogEnable {
                    id,
                    control,
                    enabled,
                })
            }
            ToUi::DialogLabel { id, control, label } => {
                if !bounded(&label) {
                    return Err(WireError::InvalidUpdate);
                }
                let label = native_label(&label);
                self.control_mut(id, &control)?.label = label.clone();
                Ok(ToUi::DialogLabel { id, control, label })
            }
            ToUi::DialogFocus { id, control } => {
                if !interactive(self.control_mut(id, &control)?) {
                    return Err(WireError::InvalidUpdate);
                }
                Ok(ToUi::DialogFocus { id, control })
            }
            ToUi::DialogDefault { id, control } => {
                let target = self.control_mut(id, &control)?;
                if !matches!(target.kind, ControlKind::Button { .. }) {
                    return Err(WireError::InvalidUpdate);
                }
                if let Some(dialog) = self.dialogs.get_mut(&id) {
                    for entry in &mut dialog.controls {
                        if let ControlKind::Button { default } = &mut entry.kind {
                            *default = entry.id == control;
                        }
                    }
                }
                Ok(ToUi::DialogDefault { id, control })
            }
            ToUi::DialogClose { id } if self.dialogs.remove(&id).is_some() => {
                Ok(ToUi::DialogClose { id })
            }
            ToUi::MainWindowShow { window }
                if bounded(&window.title)
                    && window.lines.len() <= MAX_CONTROLS
                    && window.lines.iter().all(|line| bounded(line)) =>
            {
                // Settings and Quit are the only mapped native menu actions;
                // the Windows-oriented menu hierarchy is not rendered.
                Ok(ToUi::MainWindowShow { window })
            }
            ToUi::WizardShow { wizard } => Err(WireError::UnsupportedDialog(wizard.id)),
            _ => Err(WireError::Unsupported),
        }
    }

    /// Accept native control events only for current visible/enabled controls,
    /// matching their type and range. Old closed-window callbacks fail closed.
    pub fn outgoing(&mut self, event: &FromUi) -> bool {
        match event {
            FromUi::DialogShown { id } => self.dialogs.contains_key(id),
            FromUi::DialogClosed { id } => self.dialogs.remove(id).is_some(),
            FromUi::DialogChanged { id, control, value } => {
                self.control_mut(*id, control).is_ok_and(|target| {
                    interactive(target)
                        && !matches!(target.kind, ControlKind::Button { .. })
                        && change_value(target, value)
                })
            }
            FromUi::DialogPressed { id, control } => {
                self.control_mut(*id, control).is_ok_and(|target| {
                    interactive(target) && matches!(target.kind, ControlKind::Button { .. })
                })
            }
            FromUi::MainMenuCommand { id } => matches!(id.as_str(), "settings_center" | "exit"),
            _ => false,
        }
    }
}

/// Bounded line framing. No unbounded allocation or diagnostic copy of raw
/// protocol frames. EOF terminates the independent helper.
pub fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    loop {
        let data = reader.fill_buf()?;
        if data.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "incomplete UI frame",
            ));
        }
        let end = data.iter().position(|&byte| byte == b'\n');
        let count = end.map_or(data.len(), |pos| pos + 1);
        if bytes.len().saturating_add(count) > MAX_FRAME_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "UI frame limit"));
        }
        bytes.extend_from_slice(
            data.get(..count).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid UI frame limit")
            })?,
        );
        reader.consume(count);
        if end.is_some() {
            return String::from_utf8(bytes).map(Some).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid UI frame encoding")
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn spec() -> DialogSpec {
        DialogSpec {
            id: 1,
            title: "Preferences".into(),
            controls: vec![Control {
                id: "rate".into(),
                label: "&Rate && volume".into(),
                kind: ControlKind::Slider {
                    min: -10,
                    max: 10,
                    value: 0,
                },
                enabled: true,
                hidden: false,
            }],
            keys: vec![],
        }
    }

    #[test]
    fn native_labels_preserve_escaped_ampersands_and_unicode() {
        assert_eq!(native_label("&Rate && א"), "Rate & א");
    }

    #[test]
    fn valid_dialog_rejects_stale_busy_out_of_range_and_disabled_events() {
        let mut wire = WireState::default();
        assert!(wire.incoming(ToUi::DialogShow { dialog: spec() }).is_ok());
        let mut other = spec();
        other.id = 2;
        assert!(matches!(
            wire.incoming(ToUi::DialogShow { dialog: other }),
            Err(WireError::Busy(2))
        ));
        let changed = |id, n| FromUi::DialogChanged {
            id,
            control: "rate".into(),
            value: Value::Number(n),
        };
        assert!(!wire.outgoing(&changed(2, 1)));
        assert!(!wire.outgoing(&changed(1, 11)));
        assert!(wire.outgoing(&changed(1, -2)));
        assert!(wire
            .incoming(ToUi::DialogEnable {
                id: 1,
                control: "rate".into(),
                enabled: false
            })
            .is_ok());
        assert!(!wire.outgoing(&changed(1, 2)));
        assert!(wire.outgoing(&FromUi::DialogClosed { id: 1 }));
        assert!(!wire.outgoing(&changed(1, 0)));
    }

    #[test]
    fn unsupported_tree_and_duplicate_ids_fail_without_partial_dialog() {
        let mut wire = WireState::default();
        let mut invalid = spec();
        if let Some(control) = invalid.controls.first_mut() {
            control.kind = ControlKind::Tree {
                items: vec![],
                selected: 0,
            };
        }
        assert!(matches!(
            wire.incoming(ToUi::DialogShow { dialog: invalid }),
            Err(WireError::UnsupportedDialog(1))
        ));
        assert_eq!(wire.active(), None);
        let mut duplicate = spec();
        duplicate.controls.extend(spec().controls);
        assert!(wire
            .incoming(ToUi::DialogShow { dialog: duplicate })
            .is_err());
        assert_eq!(wire.active(), None);
    }

    #[test]
    fn menu_commands_are_not_an_arbitrary_engine_command_channel() {
        let mut wire = WireState::default();
        for id in ["settings_center", "exit"] {
            assert!(wire.outgoing(&FromUi::MainMenuCommand { id: id.into() }));
        }
        assert!(!wire.outgoing(&FromUi::MainMenuCommand {
            id: "start_reader".into()
        }));
    }

    #[test]
    fn frames_are_bounded_and_truncated_input_is_rejected() -> io::Result<()> {
        let mut valid = Cursor::new(b"{}\n");
        assert_eq!(read_frame(&mut valid)?, Some("{}\n".into()));
        assert_eq!(read_frame(&mut valid)?, None);
        assert!(read_frame(&mut Cursor::new(b"{}")).is_err());
        assert!(read_frame(&mut Cursor::new(vec![b'a'; MAX_FRAME_BYTES + 1])).is_err());
        Ok(())
    }

    #[test]
    fn floating_tool_dialog_with_search_box_and_list_box_coexists_with_control_center() {
        let mut wire = WireState::default();
        assert!(wire.incoming(ToUi::DialogShow { dialog: spec() }).is_ok());

        let tool = DialogSpec {
            id: 100,
            title: "AllAloud Elements List".into(),
            controls: vec![
                Control {
                    id: "elements.filter".into(),
                    label: "Filter".into(),
                    kind: ControlKind::SearchBox {
                        text: String::new(),
                    },
                    enabled: true,
                    hidden: false,
                },
                Control {
                    id: "elements.list".into(),
                    label: "Elements".into(),
                    kind: ControlKind::ListBox {
                        items: vec!["H1: Welcome".into(), "H2: Table".into()],
                        selected: 0,
                    },
                    enabled: true,
                    hidden: false,
                },
                Control {
                    id: "ok".into(),
                    label: "Jump".into(),
                    kind: ControlKind::Button { default: true },
                    enabled: true,
                    hidden: false,
                },
            ],
            keys: vec![allaloud_ui_model::DialogShortcut {
                key: "Down".into(),
                control: "elements.list".into(),
                from: Some("elements.filter".into()),
            }],
        };
        assert!(wire.incoming(ToUi::DialogShow { dialog: tool }).is_ok());
        assert!(wire.is_open(1));
        assert!(wire.is_open(100));

        assert!(wire.outgoing(&FromUi::DialogChanged {
            id: 100,
            control: "elements.filter".into(),
            value: Value::Text("table".into()),
        }));
        assert!(wire
            .incoming(ToUi::DialogItems {
                id: 100,
                control: "elements.list".into(),
                items: vec!["H2: Table".into()],
                selected: 0,
            })
            .is_ok());
        assert!(wire
            .incoming(ToUi::DialogItems {
                id: 100,
                control: "elements.list".into(),
                items: Vec::new(),
                selected: 0,
            })
            .is_ok());
        assert!(wire.incoming(ToUi::DialogClose { id: 100 }).is_ok());
        assert!(!wire.is_open(100));
        assert!(wire.is_open(1));
    }
}
