//! Portable model boundary. Synthetic replay exercises the exact conversion used on macOS.
use allaloud_core::event::FocusEvent;
use xa11y_core::ElementData;

pub fn focus(
    element: &ElementData,
    pid: i32,
    application_name: Option<String>,
    window_title: Option<String>,
    window_generation: u64,
    password: bool,
) -> FocusEvent {
    // Defense in depth only. Native acquisition must independently deny
    // protected or unknown content before obtaining ElementData.
    let password = password || element.states.password;
    let mut focus = if password {
        FocusEvent::new(allaloud_model::element::role(element.role, None))
    } else {
        allaloud_model::element::focus_event(element)
    };
    focus.app = application_name.clone();
    focus.window_title = window_title.or(application_name);
    focus.platform.window_id = Some(format!("mac:{pid}:{window_generation}"));
    focus.password = password;
    if password {
        focus.value = None;
        focus.text = None;
        // A mislabeled AX password control must not leak its value through name/description.
        focus.name = None;
        focus.description = None;
    }
    focus
}

#[cfg(test)]
mod tests {
    use super::*;
    use xa11y_core::{Role, Toggled};

    #[test]
    fn synthetic_focus_replay_uses_the_shared_announcer() {
        let mut button = ElementData::for_role(Role::Button);
        button.name = Some("Open".into());
        button.states.focused = true;
        let event = focus(
            &button,
            27,
            Some("Fixture".into()),
            Some("Test window".into()),
            2,
            false,
        );
        assert_eq!(event.role, allaloud_core::Role::Button);
        assert_eq!(event.window_title.as_deref(), Some("Test window"));
        assert_eq!(event.platform.window_id.as_deref(), Some("mac:27:2"));
        let spoken = allaloud_core::native_focus::say_focus(&event).to_lowercase();
        assert!(spoken.contains("open"), "{spoken}");
        assert!(spoken.contains("button"), "{spoken}");

        let mut checkbox = ElementData::for_role(Role::CheckBox);
        checkbox.name = Some("Enable".into());
        checkbox.states.checked = Some(Toggled::On);
        checkbox.states.enabled = false;
        let event = focus(&checkbox, 27, None, None, 2, false);
        assert_eq!(event.states.checked, Some(true));
        assert!(event.states.disabled);
    }

    #[test]
    fn password_value_and_name_never_enter_engine() {
        let mut field = ElementData::for_role(Role::TextField);
        field.name = Some("secret".into());
        field.value = Some("secret".into());
        let event = focus(&field, 27, None, None, 2, true);
        assert!(event.password);
        assert_eq!(event.name, None);
        assert_eq!(event.value, None);
        assert_eq!(event.text, None);
        assert!(!allaloud_core::native_focus::say_focus(&event).contains("secret"));
        // A provider flag must not be overridden by a false caller flag.
        field.states.password = true;
        let event = focus(&field, 27, None, None, 2, false);
        assert!(event.password);
        assert_eq!(event.name, None);
        assert_eq!(event.value, None);
    }
}
