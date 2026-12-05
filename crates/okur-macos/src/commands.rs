//! Explicit pilot bindings and narrowly scoped, always-pass-through editing observations.
#[cfg(any(target_os = "macos", test))]
use okur_core::input::{Key, KeyEvent, Modifiers};

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Command {
    Focus,
    Title,
    Window,
    Silence,
    Exit,
    Character,
    Word,
    Line,
    Paragraph,
    Selection,
    SayAll,
}
#[cfg(any(target_os = "macos", test))]
impl Command {
    pub fn from_native(code: u16, flags: u64) -> Option<Self> {
        const MODIFIERS: u64 = (1 << 17) | (1 << 18) | (1 << 19) | (1 << 20);
        const CHORD: u64 = (1 << 17) | (1 << 18) | (1 << 20);
        if flags & MODIFIERS != CHORD {
            return None;
        }
        Self::from_code(code)
    }

    /// Single source of truth for command keys and the tap pairing policy.
    pub(crate) fn from_code(code: u16) -> Option<Self> {
        match code {
            48 => Some(Self::Focus),
            17 => Some(Self::Title),
            11 => Some(Self::Window),
            49 => Some(Self::Silence),
            53 => Some(Self::Exit),
            43 => Some(Self::Character),
            40 => Some(Self::Word),
            34 => Some(Self::Line),
            35 => Some(Self::Paragraph),
            1 => Some(Self::Selection),
            0 => Some(Self::SayAll),
            _ => None,
        }
    }
    pub fn needs_text(self) -> bool {
        !matches!(
            self,
            Self::Focus | Self::Title | Self::Window | Self::Silence | Self::Exit
        )
    }
    pub fn engine_key(self) -> Option<KeyEvent> {
        let mut m = Modifiers {
            insert: true,
            caps_lock: true,
            scroll_lock: true,
            ..Modifiers::none()
        };
        let key = match self {
            Self::Focus => Key::Tab,
            Self::Title => Key::Alpha('T'),
            Self::Window => Key::Alpha('B'),
            Self::Silence => {
                m = Modifiers::none();
                Key::Control
            }
            Self::Exit => return None,
            Self::Character => {
                m = Modifiers::none();
                Key::Numpad5
            }
            Self::Word => Key::Numpad5,
            Self::Line => Key::UpArrow,
            Self::Paragraph => {
                m = Modifiers {
                    ctrl: true,
                    ..Modifiers::none()
                };
                Key::Numpad5
            }
            Self::Selection => {
                m.shift = true;
                Key::DownArrow
            }
            Self::SayAll => Key::DownArrow,
        };
        Some(KeyEvent::new(key, m, true))
    }
}

/// Translate only native navigation/deletion events; no printable characters or raw text.
/// Option+left/right maps to the shared engine's Ctrl+word semantic, not an injected key.
/// The event must always reach the OS unchanged.
#[cfg(any(target_os = "macos", test))]
pub fn passive_edit(code: u16, flags: u64) -> Option<KeyEvent> {
    let shift = flags & (1 << 17) != 0;
    let option = flags & (1 << 19) != 0;
    if flags & ((1 << 18) | (1 << 20)) != 0 {
        return None;
    }
    let key = match code {
        123 => Key::LeftArrow,
        124 => Key::RightArrow,
        125 if !option => Key::DownArrow,
        126 if !option => Key::UpArrow,
        51 if !shift => Key::Backspace,
        117 if !option && !shift => Key::Delete,
        _ => return None,
    };
    Some(KeyEvent::new(
        key,
        Modifiers {
            shift,
            ctrl: option,
            ..Modifiers::none()
        },
        true,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHORD: u64 = (1 << 17) | (1 << 18) | (1 << 20);
    #[test]
    fn only_exact_pilot_chords() {
        for (code, command) in [
            (48, Command::Focus),
            (17, Command::Title),
            (11, Command::Window),
            (49, Command::Silence),
            (53, Command::Exit),
            (43, Command::Character),
            (40, Command::Word),
            (34, Command::Line),
            (35, Command::Paragraph),
            (1, Command::Selection),
            (0, Command::SayAll),
        ] {
            assert_eq!(Command::from_native(code, CHORD), Some(command));
            assert_eq!(Command::from_native(code, 0), None);
            assert_eq!(Command::from_native(code, CHORD | (1 << 19)), None);
            assert_eq!(command.engine_key().is_none(), command == Command::Exit);
        }
        assert_eq!(Command::from_native(48, 1 << 17), None);
        assert_eq!(Command::from_native(48, (1 << 18) | (1 << 19)), None);
        assert!(!Command::Focus.needs_text());
        assert!(Command::Line.needs_text());
    }
    #[test]
    fn passive_macos_navigation_maps_to_shared_edit_semantics() {
        use okur_core::editing::EditKey;
        for (code, flags, expected) in [
            (123, 0, EditKey::Character),
            (124, 1 << 19, EditKey::Word),
            (123, (1 << 17) | (1 << 19), EditKey::SelectWord),
            (126, 0, EditKey::Line),
            (51, 0, EditKey::DeleteBackward),
            (51, 1 << 19, EditKey::DeleteWordBackward),
        ] {
            assert_eq!(
                passive_edit(code, flags).as_ref().and_then(EditKey::of),
                Some(expected)
            );
        }
        assert!(passive_edit(0, 0).is_none()); // printable input never observed
        assert!(passive_edit(123, 1 << 20).is_none()); // Command+arrow preserved
        assert!(passive_edit(126, 1 << 19).is_none()); // paragraph movement not yet mapped
    }
}
