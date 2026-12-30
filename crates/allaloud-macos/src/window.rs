//! Reuse shared Say Window semantics; native data never enters a second engine.
use allaloud_core::window_walk::{ControlKind, WindowControl};
use std::sync::atomic::{AtomicU64, Ordering};
use xa11y_core::{ElementData, Role, Toggled};

#[derive(Default)]
pub struct WindowRequests {
    current: AtomicU64,
    requested: AtomicU64,
}
impl WindowRequests {
    pub fn publish(&self, generation: u64) {
        let old = self.current.swap(generation, Ordering::AcqRel);
        if old != generation {
            self.requested.store(0, Ordering::Release);
        }
    }
    pub fn request(&self) -> bool {
        let generation = self.current.load(Ordering::Acquire);
        if generation == 0 {
            return false;
        }
        self.requested.store(generation, Ordering::Release);
        true
    }
    pub fn take(&self, generation: u64) -> bool {
        let requested = self.requested.swap(0, Ordering::AcqRel);
        requested != 0
            && requested == generation
            && self.current.load(Ordering::Acquire) == generation
    }
}

pub fn controls(elements: &[ElementData]) -> Vec<WindowControl> {
    elements
        .iter()
        .filter_map(|element| {
            if !element.states.enabled || !element.states.visible || element.states.password {
                return None;
            }
            let kind = match element.role {
                Role::Window | Role::Dialog => ControlKind::Window,
                Role::Button => ControlKind::Button,
                Role::CheckBox | Role::Switch => ControlKind::CheckBox,
                Role::RadioButton => ControlKind::RadioButton,
                Role::TextField | Role::TextArea => ControlKind::Edit,
                Role::StaticText => ControlKind::Text,
                Role::ComboBox => ControlKind::ComboBox,
                Role::List => ControlKind::List,
                Role::ListItem => ControlKind::ListItem,
                Role::Link => ControlKind::Link,
                Role::Menu => ControlKind::Menu,
                Role::MenuBar => ControlKind::MenuBar,
                Role::MenuItem => ControlKind::MenuItem,
                Role::Tab => ControlKind::TabItem,
                Role::TabGroup => ControlKind::Tab,
                Role::Table => ControlKind::Table,
                Role::Slider => ControlKind::Slider,
                Role::ProgressBar => ControlKind::ProgressBar,
                Role::TreeItem => ControlKind::TreeItem,
                Role::Heading => ControlKind::Header,
                Role::WebArea => ControlKind::Document,
                Role::Toolbar => ControlKind::ToolBar,
                Role::Image => ControlKind::Image,
                _ => return None,
            };
            let name = if kind == ControlKind::Edit {
                String::new()
            } else {
                element.name.clone().unwrap_or_default()
            };
            let mut control = WindowControl::new(kind, name);
            control.checked = match element.states.checked {
                Some(Toggled::On) => Some(true),
                Some(Toggled::Off) => Some(false),
                _ => None,
            };
            control.selected = element.states.selected;
            control.expanded = element.states.expanded;
            // Never expose any value through this boundary.
            Some(control)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_window_requests_are_discarded() {
        let requests = WindowRequests::default();
        assert!(!requests.request());
        requests.publish(1);
        assert!(requests.request());
        requests.publish(2);
        assert!(!requests.take(2));
        assert!(requests.request());
        assert!(requests.take(2));
        assert!(!requests.take(2));
        requests.publish(0);
        assert!(!requests.request());
    }
    #[test]
    fn window_uses_shared_announcements_and_redacts_edits() {
        let mut button = ElementData::for_role(Role::Button);
        button.name = Some("Open sample".into());
        let mut edit = ElementData::for_role(Role::TextField);
        edit.name = Some("private label".into());
        edit.value = Some("private value".into());
        let mut protected = ElementData::for_role(Role::StaticText);
        protected.name = Some("private mislabeled secret".into());
        protected.states.password = true;
        let output = controls(&[button, edit, protected]);
        let spoken = allaloud_core::window_walk::say(&output).render();
        assert!(spoken.contains("Open sample"));
        assert!(!spoken.contains("private"));
        assert_eq!(output.len(), 2);
    }
}
