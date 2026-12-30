//! Explicit pilot bindings and narrowly scoped, always-pass-through editing observations.
use okur_core::input::{Key, KeyEvent, Modifiers};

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
    pub fn from_code(code: u16) -> Option<Self> {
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
        115 if !option => Key::Home,
        119 if !option => Key::End,
        116 if !option => Key::PageUp,
        121 if !option => Key::PageDown,
        36 if !option && !shift => Key::Enter,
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

/// Whether a macOS key event is a bare Control press used to interrupt speech
/// (always pass-through, never consumed).
pub fn is_control_interrupt(code: u16, flags: u64) -> bool {
    const CTRL: u64 = 1 << 18;
    const OTHER: u64 = (1 << 17) | (1 << 19) | (1 << 20);
    (code == 59 || code == 62) && (flags & CTRL != 0) && (flags & OTHER == 0)
}

/// Whether a macOS key event is the lock-free Emergency Stop chord
/// (`Ctrl+Shift+Cmd+Escape`, always fails open).
pub fn is_emergency_stop(code: u16, flags: u64) -> bool {
    Command::from_native(code, flags) == Some(Command::Exit)
}

/// Build an always-pass-through `KeyEvent` carrying an already-verified
/// ordinary (non-protected, non-Secure-Input) typed character for `TypingEcho`.
pub fn passive_typed_key(code: u16, flags: u64, ch: char) -> Option<KeyEvent> {
    if flags & ((1 << 18) | (1 << 20)) != 0 || ch.is_control() {
        return None;
    }
    let shift = flags & (1 << 17) != 0;
    let key = if ch == ' ' {
        Key::Space
    } else if ch.is_ascii_alphabetic() {
        Key::Alpha(ch.to_ascii_uppercase())
    } else if let Some(d) = ch.to_digit(10).and_then(|d| u8::try_from(d).ok()) {
        Key::Digit(d)
    } else {
        Key::Other(u32::from(code))
    };
    let mut ev = KeyEvent::new(
        key,
        Modifiers {
            shift,
            ..Modifiers::none()
        },
        true,
    );
    ev.text = Some(ch);
    Some(ev)
}

/// Virtual-buffer browse-mode commands admitted ONLY when `TapAuthority` marks
/// an active, verified, non-protected web document in browse mode (never while
/// typing in forms mode or native edits, except Escape to exit forms mode).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrowseCommand {
    NextLine,
    PrevLine,
    Heading { reverse: bool },
    Link { reverse: bool },
    Landmark { reverse: bool },
    Form { reverse: bool },
    Edit { reverse: bool },
    Button { reverse: bool },
    List { reverse: bool },
    Table { reverse: bool },
    Paragraph { reverse: bool },
    Activate,
    ExitFormsMode,
}

impl BrowseCommand {
    /// Slot index (0..16) for key-down/key-up pairing in `TapPolicy`.
    pub fn slot(code: u16) -> Option<u32> {
        match code {
            125 => Some(0), // DownArrow
            126 => Some(1), // UpArrow
            4 => Some(2),   // H
            32 => Some(3),  // U
            3 => Some(4),   // F
            11 => Some(5),  // B
            37 => Some(6),  // L
            35 => Some(7),  // P
            36 => Some(8),  // Return
            53 => Some(9),  // Escape
            15 => Some(10), // R (Landmark/Region)
            17 => Some(11), // T (Table)
            14 => Some(12), // E (Edit)
            _ => None,
        }
    }

    /// Translate a native macOS keycode+flags into a browse command.
    /// Rejects any Command, Control, or Option modifier so native shortcuts
    /// (Cmd+L, Cmd+W, Cmd+Q, Cmd+Tab, etc.) always pass through untouched.
    pub fn from_native(code: u16, flags: u64, forms_mode: bool) -> Option<Self> {
        const FORBIDDEN: u64 = (1 << 18) | (1 << 19) | (1 << 20); // Ctrl | Opt | Cmd
        if flags & FORBIDDEN != 0 {
            return None;
        }
        let shift = flags & (1 << 17) != 0;
        if forms_mode {
            return (code == 53 && !shift).then_some(Self::ExitFormsMode);
        }
        match code {
            125 if !shift => Some(Self::NextLine),
            126 if !shift => Some(Self::PrevLine),
            4 => Some(Self::Heading { reverse: shift }),
            32 => Some(Self::Link { reverse: shift }),
            15 => Some(Self::Landmark { reverse: shift }),
            3 => Some(Self::Form { reverse: shift }),
            14 => Some(Self::Edit { reverse: shift }),
            11 => Some(Self::Button { reverse: shift }),
            37 => Some(Self::List { reverse: shift }),
            17 => Some(Self::Table { reverse: shift }),
            35 => Some(Self::Paragraph { reverse: shift }),
            36 if !shift => Some(Self::Activate),
            53 if !shift => Some(Self::ExitFormsMode),
            _ => None,
        }
    }

    pub fn engine_key(self) -> KeyEvent {
        let m = |shift: bool| Modifiers {
            shift,
            ..Modifiers::none()
        };
        match self {
            Self::NextLine => KeyEvent::new(Key::DownArrow, Modifiers::none(), true),
            Self::PrevLine => KeyEvent::new(Key::UpArrow, Modifiers::none(), true),
            Self::Heading { reverse } => KeyEvent::new(Key::Alpha('H'), m(reverse), true),
            Self::Link { reverse } => KeyEvent::new(Key::Alpha('U'), m(reverse), true),
            Self::Landmark { reverse } => KeyEvent::new(Key::Alpha('R'), m(reverse), true),
            Self::Form { reverse } => KeyEvent::new(Key::Alpha('F'), m(reverse), true),
            Self::Edit { reverse } => KeyEvent::new(Key::Alpha('E'), m(reverse), true),
            Self::Button { reverse } => KeyEvent::new(Key::Alpha('B'), m(reverse), true),
            Self::List { reverse } => KeyEvent::new(Key::Alpha('L'), m(reverse), true),
            Self::Table { reverse } => KeyEvent::new(Key::Alpha('T'), m(reverse), true),
            Self::Paragraph { reverse } => KeyEvent::new(Key::Alpha('P'), m(reverse), true),
            Self::Activate => KeyEvent::new(Key::Enter, Modifiers::none(), true),
            Self::ExitFormsMode => KeyEvent::new(Key::Escape, Modifiers::none(), true),
        }
    }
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

    #[test]
    fn browse_commands_preserve_shortcuts_and_ordinary_forms_typing() {
        // Browse mode maps H/Shift+H, U, F, B, L, P, Down, Up, Return, Escape.
        assert_eq!(
            BrowseCommand::from_native(4, 0, false),
            Some(BrowseCommand::Heading { reverse: false })
        );
        assert_eq!(
            BrowseCommand::from_native(4, 1 << 17, false),
            Some(BrowseCommand::Heading { reverse: true })
        );
        assert_eq!(
            BrowseCommand::from_native(32, 0, false),
            Some(BrowseCommand::Link { reverse: false })
        );
        assert_eq!(
            BrowseCommand::from_native(3, 0, false),
            Some(BrowseCommand::Form { reverse: false })
        );
        assert_eq!(
            BrowseCommand::from_native(15, 0, false),
            Some(BrowseCommand::Landmark { reverse: false })
        );
        assert_eq!(
            BrowseCommand::from_native(17, 1 << 17, false),
            Some(BrowseCommand::Table { reverse: true })
        );
        assert_eq!(
            BrowseCommand::from_native(14, 0, false),
            Some(BrowseCommand::Edit { reverse: false })
        );
        assert_eq!(
            BrowseCommand::from_native(36, 0, false),
            Some(BrowseCommand::Activate)
        );
        // Native Command/Ctrl/Option shortcuts MUST pass through untouched.
        assert_eq!(BrowseCommand::from_native(15, 1 << 20, false), None); // Cmd+R
        assert_eq!(BrowseCommand::from_native(17, 1 << 20, false), None); // Cmd+T
        assert_eq!(BrowseCommand::from_native(4, 1 << 20, false), None); // Cmd+H
        assert_eq!(BrowseCommand::from_native(3, 1 << 20, false), None); // Cmd+F
        assert_eq!(BrowseCommand::from_native(37, 1 << 20, false), None); // Cmd+L
                                                                          // In forms mode, ALL ordinary letters pass through untouched; only Escape exits forms mode.
        assert_eq!(BrowseCommand::from_native(4, 0, true), None);
        assert_eq!(BrowseCommand::from_native(3, 0, true), None);
        assert_eq!(BrowseCommand::from_native(36, 0, true), None);
        assert_eq!(
            BrowseCommand::from_native(53, 0, true),
            Some(BrowseCommand::ExitFormsMode)
        );
    }
}
