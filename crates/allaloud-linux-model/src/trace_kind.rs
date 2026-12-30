//! Application-owned historical trace event schema. Document completion is not a
//! native xa11y 0.17.1 event; only a completed application read may construct it.
use serde::{Deserialize, Serialize};
use xa11y_core::{EventKind, StateFlag};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TraceEventKind {
    FocusChanged,
    ValueChanged,
    NameChanged,
    StateChanged { flag: StateFlag, value: bool },
    StructureChanged,
    WindowOpened,
    WindowClosed,
    WindowActivated,
    WindowDeactivated,
    SelectionChanged,
    MenuOpened,
    MenuClosed,
    TextChanged,
    TextSelectionChanged,
    Announcement,
    DocumentLoaded,
}

impl TraceEventKind {
    /// Never infer document completion from a native structure or focus event.
    /// Unknown future events must be explicitly admitted rather than forged.
    pub fn from_provider(kind: &EventKind) -> Option<Self> {
        Some(match kind {
            EventKind::FocusChanged => Self::FocusChanged,
            EventKind::ValueChanged => Self::ValueChanged,
            EventKind::NameChanged => Self::NameChanged,
            EventKind::StateChanged { flag, value } => Self::StateChanged {
                flag: *flag,
                value: *value,
            },
            EventKind::StructureChanged => Self::StructureChanged,
            EventKind::WindowOpened => Self::WindowOpened,
            EventKind::WindowClosed => Self::WindowClosed,
            EventKind::WindowActivated => Self::WindowActivated,
            EventKind::WindowDeactivated => Self::WindowDeactivated,
            EventKind::SelectionChanged => Self::SelectionChanged,
            EventKind::MenuOpened => Self::MenuOpened,
            EventKind::MenuClosed => Self::MenuClosed,
            EventKind::TextChanged => Self::TextChanged,
            EventKind::TextSelectionChanged => Self::TextSelectionChanged,
            EventKind::Announcement => Self::Announcement,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historical_load_is_distinct_from_native_invalidation() -> Result<(), serde_json::Error> {
        let load = serde_json::from_str::<TraceEventKind>(r#""DocumentLoaded""#)?;
        assert_eq!(load, TraceEventKind::DocumentLoaded);
        assert_eq!(serde_json::to_string(&load)?, r#""DocumentLoaded""#);
        assert_eq!(
            TraceEventKind::from_provider(&EventKind::StructureChanged),
            Some(TraceEventKind::StructureChanged)
        );
        Ok(())
    }
    #[test]
    fn recorded_native_variants_preserve_wire_shape() -> Result<(), serde_json::Error> {
        let native = EventKind::StateChanged {
            flag: StateFlag::Checked,
            value: true,
        };
        let captured = TraceEventKind::StateChanged {
            flag: StateFlag::Checked,
            value: true,
        };
        assert_eq!(
            TraceEventKind::from_provider(&native),
            Some(captured.clone())
        );
        assert_eq!(
            serde_json::to_string(&native)?,
            serde_json::to_string(&captured)?
        );
        Ok(())
    }
}
