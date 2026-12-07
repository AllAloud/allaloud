pub mod windows;

#[cfg(test)]
mod tests {
    #[test]
    fn passive_and_legacy_configurations_are_explicit_and_separate() {
        use okur_runtime::{hook::SharedHookMode, KeyboardHook};
        let legacy = super::windows::WindowsKeyboardHook::new();
        let mut passive = super::windows::WindowsKeyboardHook::new_passive();
        assert_eq!(legacy.shared_hook_mode(), SharedHookMode::Legacy);
        assert_eq!(passive.shared_hook_mode(), SharedHookMode::Passive);
        assert!(passive.supports_shared_admission());
        assert!(passive
            .start(Box::new(|_| okur_core::input::KeyAction::PassThrough))
            .is_err());
        assert!(!passive.is_active());
    }

    #[test]
    fn test_create_keyboard_hook() {
        use okur_runtime::KeyboardHook;
        let hook = super::windows::WindowsKeyboardHook::new();
        assert!(!hook.is_active());
    }
}
