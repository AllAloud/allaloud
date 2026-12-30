//! Explicit macOS AllAloud bindings, object-review chords, web browse commands,
//! and strictly always-pass-through editing/typing observations.
use allaloud_core::input::{Key, KeyEvent, Modifiers};
use allaloud_runtime::l10n::ClipboardAction;
use allaloud_runtime::object_review::ReviewMove;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Command {
    Focus = 0,
    Title = 1,
    Window = 2,
    Silence = 3,
    Exit = 4,
    Character = 5,
    Word = 6,
    Line = 7,
    Paragraph = 8,
    Selection = 9,
    SayAll = 10,
    ReviewPrevSibling = 11,
    ReviewNextSibling = 12,
    ReviewParent = 13,
    ReviewFirstChild = 14,
    ReviewNextObject = 15,
    ReviewPrevObject = 16,
    ReviewCurrent = 17,
    ReviewActivate = 18,
    ReviewSyncFocus = 19,
    CommandHelp = 20,
    ToggleBrowseMode = 21,
    RateFaster = 22,
    RateSlower = 23,
    TimeOrDate = 24,
    PageSummary = 25,
    ElementsList = 26,
    VirtualFind = 27,
    FindNext = 28,
    FindPrev = 29,
    TogglePause = 30,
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
            48 => Some(Self::Focus),              // Tab
            17 => Some(Self::Title),              // T
            11 => Some(Self::Window),             // B
            49 => Some(Self::Silence),            // Space
            53 => Some(Self::Exit),               // Escape
            43 => Some(Self::Character),          // Comma
            40 => Some(Self::Word),               // K
            34 => Some(Self::Line),               // I
            35 => Some(Self::Paragraph),          // P
            1 => Some(Self::Selection),           // S
            0 => Some(Self::SayAll),              // A
            123 => Some(Self::ReviewPrevSibling), // Left
            124 => Some(Self::ReviewNextSibling), // Right
            126 => Some(Self::ReviewParent),      // Up
            125 => Some(Self::ReviewFirstChild),  // Down
            45 => Some(Self::ReviewNextObject),   // N
            9 => Some(Self::ReviewPrevObject),    // V
            31 => Some(Self::ReviewCurrent),      // O
            36 => Some(Self::ReviewActivate),     // Return
            51 => Some(Self::ReviewSyncFocus),    // Delete/Backspace
            4 => Some(Self::CommandHelp),         // H
            6 => Some(Self::ToggleBrowseMode),    // Z
            30 => Some(Self::RateFaster),         // ]
            33 => Some(Self::RateSlower),         // [
            2 => Some(Self::TimeOrDate),          // D
            5 => Some(Self::PageSummary),         // G
            14 => Some(Self::ElementsList),       // E
            3 => Some(Self::VirtualFind),         // F
            38 => Some(Self::FindNext),           // J
            32 => Some(Self::FindPrev),           // U
            46 => Some(Self::TogglePause),        // M
            _ => None,
        }
    }

    pub fn review_move(self) -> Option<ReviewMove> {
        match self {
            Self::ReviewPrevSibling => Some(ReviewMove::PrevSibling),
            Self::ReviewNextSibling => Some(ReviewMove::NextSibling),
            Self::ReviewParent => Some(ReviewMove::Parent),
            Self::ReviewFirstChild => Some(ReviewMove::FirstChild),
            Self::ReviewNextObject => Some(ReviewMove::NextObject),
            Self::ReviewPrevObject => Some(ReviewMove::PrevObject),
            Self::ReviewCurrent => Some(ReviewMove::Current),
            Self::ReviewActivate => Some(ReviewMove::Activate),
            Self::ReviewSyncFocus => Some(ReviewMove::SyncToFocus),
            _ => None,
        }
    }

    pub fn needs_text(self) -> bool {
        matches!(
            self,
            Self::Character
                | Self::Word
                | Self::Line
                | Self::Paragraph
                | Self::Selection
                | Self::SayAll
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
            Self::Exit
            | Self::ReviewPrevSibling
            | Self::ReviewNextSibling
            | Self::ReviewParent
            | Self::ReviewFirstChild
            | Self::ReviewNextObject
            | Self::ReviewPrevObject
            | Self::ReviewCurrent
            | Self::ReviewActivate
            | Self::ReviewSyncFocus
            | Self::CommandHelp
            | Self::ToggleBrowseMode
            | Self::RateFaster
            | Self::RateSlower
            | Self::TimeOrDate
            | Self::PageSummary
            | Self::ElementsList
            | Self::VirtualFind
            | Self::FindNext
            | Self::FindPrev
            | Self::TogglePause => return None,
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

/// Translate native macOS navigation/deletion events; always passed through
/// unchanged to the OS and focused application.
/// Option+Left/Right maps to word movement (`Ctrl+Left/Right`) and
/// Option+Up/Down maps to paragraph movement (`Ctrl+Up/Down`).
pub fn passive_edit(code: u16, flags: u64) -> Option<KeyEvent> {
    let shift = flags & (1 << 17) != 0;
    let option = flags & (1 << 19) != 0;
    if flags & ((1 << 18) | (1 << 20)) != 0 {
        return None;
    }
    let key = match code {
        123 => Key::LeftArrow,
        124 => Key::RightArrow,
        125 => Key::DownArrow,
        126 => Key::UpArrow,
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

/// Map an unmodified `Command+{C,X,V,A,Z}` shortcut to a privacy-safe
/// clipboard/edit cue. Always pass-through (NEVER consumed by the tap).
pub fn passive_clipboard_action(code: u16, flags: u64) -> Option<ClipboardAction> {
    const SHIFT: u64 = 1 << 17;
    const CTRL: u64 = 1 << 18;
    const ALT: u64 = 1 << 19;
    const CMD: u64 = 1 << 20;
    const MODS: u64 = SHIFT | CTRL | ALT | CMD;
    if flags & MODS != CMD {
        return None;
    }
    match code {
        8 => Some(ClipboardAction::Copy),      // C
        7 => Some(ClipboardAction::Cut),       // X
        9 => Some(ClipboardAction::Paste),     // V
        0 => Some(ClipboardAction::SelectAll), // A
        6 => Some(ClipboardAction::Undo),      // Z
        _ => None,
    }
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
    NextChar,
    PrevChar,
    LineStart,
    LineEnd,
    PageUp,
    PageDown,
    Heading { reverse: bool },
    HeadingLevel { level: u8, reverse: bool },
    Link { reverse: bool },
    VisitedLink { reverse: bool },
    Landmark { reverse: bool },
    MainLandmark,
    Form { reverse: bool },
    Edit { reverse: bool },
    Button { reverse: bool },
    CheckBox { reverse: bool },
    ComboBox { reverse: bool },
    List { reverse: bool },
    ListItem { reverse: bool },
    Table { reverse: bool },
    TableCellLeft,
    TableCellRight,
    TableCellUp,
    TableCellDown,
    TableRowStart,
    TableRowEnd,
    TableColumnTop,
    TableColumnBottom,
    TableFirstCell,
    TableLastCell,
    TableCurrentCell,
    Paragraph { reverse: bool },
    Activate,
    SpaceActivate,
    ExitFormsMode,
}

impl BrowseCommand {
    /// Slot index (0..32) for key-down/key-up pairing in `TapPolicy`.
    pub fn slot(code: u16) -> Option<u32> {
        match code {
            125 => Some(0), // DownArrow
            126 => Some(1), // UpArrow
            123 => Some(2), // LeftArrow
            124 => Some(3), // RightArrow
            115 => Some(4), // Home
            119 => Some(5), // End
            116 => Some(6), // PageUp
            121 => Some(7), // PageDown
            4 => Some(8),   // H
            32 => Some(9),  // U (Unvisited link)
            9 => Some(10),  // V (Visited link)
            3 => Some(11),  // F (Form field)
            14 => Some(12), // E (Edit)
            11 => Some(13), // B (Button)
            7 => Some(14),  // X (Checkbox)
            8 => Some(15),  // C (Combobox)
            37 => Some(16), // L (List)
            34 => Some(17), // I (List item)
            17 => Some(18), // T (Table)
            15 => Some(19), // R (Landmark)
            12 => Some(20), // Q (Main landmark)
            35 => Some(21), // P (Paragraph)
            36 => Some(22), // Return
            49 => Some(23), // Space
            53 => Some(24), // Escape
            18 => Some(25), // 1
            19 => Some(26), // 2
            20 => Some(27), // 3
            21 => Some(28), // 4
            23 => Some(29), // 5
            22 => Some(30), // 6
            _ => None,
        }
    }

    /// Translate a native macOS keycode+flags into a browse command.
    /// Rejects any Command shortcut (Cmd+L, Cmd+W, Cmd+Q, Cmd+Tab, Cmd+R, etc.)
    /// so browser and OS shortcuts ALWAYS pass through untouched.
    pub fn from_native(code: u16, flags: u64, forms_mode: bool) -> Option<Self> {
        const SHIFT: u64 = 1 << 17;
        const CTRL: u64 = 1 << 18;
        const OPT: u64 = 1 << 19;
        const CMD: u64 = 1 << 20;
        if flags & CMD != 0 {
            return None;
        }
        let shift = flags & SHIFT != 0;
        let ctrl = flags & CTRL != 0;
        let opt = flags & OPT != 0;
        if forms_mode {
            return (!ctrl && !opt && !shift && code == 53).then_some(Self::ExitFormsMode);
        }
        // Ctrl+Option table navigation in browse mode:
        // - Ctrl+Option+Arrows: adjacent cell
        // - Ctrl+Option+Shift+Arrows: row start/end, column top/bottom
        // - Ctrl+Option+Home/End: first/last cell
        // - Ctrl+Option+C or Ctrl+Option+5: announce current cell
        if ctrl && opt {
            if shift {
                return match code {
                    123 => Some(Self::TableRowStart),
                    124 => Some(Self::TableRowEnd),
                    126 => Some(Self::TableColumnTop),
                    125 => Some(Self::TableColumnBottom),
                    _ => None,
                };
            }
            return match code {
                123 => Some(Self::TableCellLeft),
                124 => Some(Self::TableCellRight),
                125 => Some(Self::TableCellDown),
                126 => Some(Self::TableCellUp),
                115 => Some(Self::TableFirstCell),
                119 => Some(Self::TableLastCell),
                8 | 23 => Some(Self::TableCurrentCell), // C or 5
                _ => None,
            };
        }
        if ctrl || opt {
            return None;
        }
        match code {
            125 if !shift => Some(Self::NextLine),
            126 if !shift => Some(Self::PrevLine),
            124 if !shift => Some(Self::NextChar),
            123 if !shift => Some(Self::PrevChar),
            115 if !shift => Some(Self::LineStart),
            119 if !shift => Some(Self::LineEnd),
            116 if !shift => Some(Self::PageUp),
            121 if !shift => Some(Self::PageDown),
            4 => Some(Self::Heading { reverse: shift }),
            18 => Some(Self::HeadingLevel {
                level: 1,
                reverse: shift,
            }),
            19 => Some(Self::HeadingLevel {
                level: 2,
                reverse: shift,
            }),
            20 => Some(Self::HeadingLevel {
                level: 3,
                reverse: shift,
            }),
            21 => Some(Self::HeadingLevel {
                level: 4,
                reverse: shift,
            }),
            23 => Some(Self::HeadingLevel {
                level: 5,
                reverse: shift,
            }),
            22 => Some(Self::HeadingLevel {
                level: 6,
                reverse: shift,
            }),
            32 => Some(Self::Link { reverse: shift }),
            9 => Some(Self::VisitedLink { reverse: shift }),
            15 => Some(Self::Landmark { reverse: shift }),
            12 => Some(Self::MainLandmark),
            3 => Some(Self::Form { reverse: shift }),
            14 => Some(Self::Edit { reverse: shift }),
            11 => Some(Self::Button { reverse: shift }),
            7 => Some(Self::CheckBox { reverse: shift }),
            8 => Some(Self::ComboBox { reverse: shift }),
            37 => Some(Self::List { reverse: shift }),
            34 => Some(Self::ListItem { reverse: shift }),
            17 => Some(Self::Table { reverse: shift }),
            35 => Some(Self::Paragraph { reverse: shift }),
            36 if !shift => Some(Self::Activate),
            49 if !shift => Some(Self::SpaceActivate),
            53 if !shift => Some(Self::ExitFormsMode),
            _ => None,
        }
    }

    pub fn engine_key(self) -> KeyEvent {
        let m = |shift: bool| Modifiers {
            shift,
            ..Modifiers::none()
        };
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::none()
        };
        let ctrl_alt_shift = Modifiers {
            ctrl: true,
            alt: true,
            shift: true,
            ..Modifiers::none()
        };
        match self {
            Self::NextLine => KeyEvent::new(Key::DownArrow, Modifiers::none(), true),
            Self::PrevLine => KeyEvent::new(Key::UpArrow, Modifiers::none(), true),
            Self::NextChar => KeyEvent::new(Key::RightArrow, Modifiers::none(), true),
            Self::PrevChar => KeyEvent::new(Key::LeftArrow, Modifiers::none(), true),
            Self::LineStart => KeyEvent::new(Key::Home, Modifiers::none(), true),
            Self::LineEnd => KeyEvent::new(Key::End, Modifiers::none(), true),
            Self::PageUp => KeyEvent::new(Key::PageUp, Modifiers::none(), true),
            Self::PageDown => KeyEvent::new(Key::PageDown, Modifiers::none(), true),
            Self::Heading { reverse } => KeyEvent::new(Key::Alpha('H'), m(reverse), true),
            Self::HeadingLevel { level, reverse } => {
                KeyEvent::new(Key::Digit(level), m(reverse), true)
            }
            Self::Link { reverse } => KeyEvent::new(Key::Alpha('U'), m(reverse), true),
            Self::VisitedLink { reverse } => KeyEvent::new(Key::Alpha('V'), m(reverse), true),
            Self::Landmark { reverse } => KeyEvent::new(Key::Alpha('R'), m(reverse), true),
            Self::MainLandmark => KeyEvent::new(Key::Alpha('Q'), Modifiers::none(), true),
            Self::Form { reverse } => KeyEvent::new(Key::Alpha('F'), m(reverse), true),
            Self::Edit { reverse } => KeyEvent::new(Key::Alpha('E'), m(reverse), true),
            Self::Button { reverse } => KeyEvent::new(Key::Alpha('B'), m(reverse), true),
            Self::CheckBox { reverse } => KeyEvent::new(Key::Alpha('X'), m(reverse), true),
            Self::ComboBox { reverse } => KeyEvent::new(Key::Alpha('C'), m(reverse), true),
            Self::List { reverse } => KeyEvent::new(Key::Alpha('L'), m(reverse), true),
            Self::ListItem { reverse } => KeyEvent::new(Key::Alpha('I'), m(reverse), true),
            Self::Table { reverse } => KeyEvent::new(Key::Alpha('T'), m(reverse), true),
            Self::TableCellLeft => KeyEvent::new(Key::LeftArrow, ctrl_alt, true),
            Self::TableCellRight => KeyEvent::new(Key::RightArrow, ctrl_alt, true),
            Self::TableCellUp => KeyEvent::new(Key::UpArrow, ctrl_alt, true),
            Self::TableCellDown => KeyEvent::new(Key::DownArrow, ctrl_alt, true),
            Self::TableRowStart => KeyEvent::new(Key::LeftArrow, ctrl_alt_shift, true),
            Self::TableRowEnd => KeyEvent::new(Key::RightArrow, ctrl_alt_shift, true),
            Self::TableColumnTop => KeyEvent::new(Key::UpArrow, ctrl_alt_shift, true),
            Self::TableColumnBottom => KeyEvent::new(Key::DownArrow, ctrl_alt_shift, true),
            Self::TableFirstCell => KeyEvent::new(Key::Home, ctrl_alt, true),
            Self::TableLastCell => KeyEvent::new(Key::End, ctrl_alt, true),
            Self::TableCurrentCell => KeyEvent::new(Key::Numpad5, ctrl_alt, true),
            Self::Paragraph { reverse } => KeyEvent::new(Key::Alpha('P'), m(reverse), true),
            Self::Activate => KeyEvent::new(Key::Enter, Modifiers::none(), true),
            Self::SpaceActivate => KeyEvent::new(Key::Space, Modifiers::none(), true),
            Self::ExitFormsMode => KeyEvent::new(Key::Escape, Modifiers::none(), true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHORD: u64 = (1 << 17) | (1 << 18) | (1 << 20);

    #[test]
    fn only_exact_allaloud_chords_match() {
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
            (123, Command::ReviewPrevSibling),
            (124, Command::ReviewNextSibling),
            (126, Command::ReviewParent),
            (125, Command::ReviewFirstChild),
            (45, Command::ReviewNextObject),
            (9, Command::ReviewPrevObject),
            (31, Command::ReviewCurrent),
            (36, Command::ReviewActivate),
            (51, Command::ReviewSyncFocus),
            (4, Command::CommandHelp),
            (6, Command::ToggleBrowseMode),
            (30, Command::RateFaster),
            (33, Command::RateSlower),
            (2, Command::TimeOrDate),
            (5, Command::PageSummary),
            (14, Command::ElementsList),
            (3, Command::VirtualFind),
            (38, Command::FindNext),
            (32, Command::FindPrev),
        ] {
            assert_eq!(Command::from_native(code, CHORD), Some(command));
            // CapsLock bit (1 << 16) must not break AllAloud chords or hijack bare keys.
            assert_eq!(Command::from_native(code, CHORD | (1 << 16)), Some(command));
            assert_eq!(Command::from_native(code, 1 << 16), None);
            assert_eq!(Command::from_native(code, 0), None);
            assert_eq!(Command::from_native(code, CHORD | (1 << 19)), None);
        }
        // Browser Cmd+F / Cmd+G must NEVER match Command::VirtualFind or FindNext.
        assert_eq!(Command::from_native(3, 1 << 20), None);
        assert_eq!(Command::from_native(5, 1 << 20), None);
        assert_eq!(Command::from_native(48, 1 << 17), None);
        assert_eq!(Command::from_native(48, (1 << 18) | (1 << 19)), None);
        assert!(!Command::Focus.needs_text());
        assert!(Command::Line.needs_text());
        assert_eq!(
            Command::ReviewParent.review_move(),
            Some(ReviewMove::Parent)
        );
        assert_eq!(
            Command::ReviewActivate.review_move(),
            Some(ReviewMove::Activate)
        );
    }

    #[test]
    fn passive_macos_navigation_maps_to_shared_edit_semantics() {
        use allaloud_core::editing::EditKey;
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
        // Option+Up/Down map to paragraph movement without consuming keys.
        let para_down = passive_edit(125, 1 << 19);
        assert!(para_down
            .as_ref()
            .is_some_and(|e| e.modifiers.ctrl && e.key == Key::DownArrow));
        // Home/End/PageUp/PageDown/Return are all supported pass-through edits.
        assert!(passive_edit(115, 0).is_some());
        assert!(passive_edit(119, 0).is_some());
        assert!(passive_edit(116, 0).is_some());
        assert!(passive_edit(121, 0).is_some());
        assert!(passive_edit(36, 0).is_some());
        assert!(passive_edit(0, 0).is_none()); // printable input uses passive_typed_key
        assert!(passive_edit(123, 1 << 20).is_none()); // Command+arrow preserved
    }

    #[test]
    fn browse_commands_preserve_shortcuts_and_ordinary_forms_typing() {
        assert_eq!(
            BrowseCommand::from_native(4, 0, false),
            Some(BrowseCommand::Heading { reverse: false })
        );
        assert_eq!(
            BrowseCommand::from_native(4, 1 << 17, false),
            Some(BrowseCommand::Heading { reverse: true })
        );
        assert_eq!(
            BrowseCommand::from_native(19, 0, false),
            Some(BrowseCommand::HeadingLevel {
                level: 2,
                reverse: false
            })
        );
        assert_eq!(
            BrowseCommand::from_native(32, 0, false),
            Some(BrowseCommand::Link { reverse: false })
        );
        assert_eq!(
            BrowseCommand::from_native(124, (1 << 18) | (1 << 19), false),
            Some(BrowseCommand::TableCellRight)
        );
        assert_eq!(
            BrowseCommand::from_native(124, (1 << 17) | (1 << 18) | (1 << 19), false),
            Some(BrowseCommand::TableRowEnd)
        );
        assert_eq!(
            BrowseCommand::from_native(115, (1 << 18) | (1 << 19), false),
            Some(BrowseCommand::TableFirstCell)
        );
        assert_eq!(
            BrowseCommand::from_native(119, (1 << 18) | (1 << 19), false),
            Some(BrowseCommand::TableLastCell)
        );
        assert_eq!(
            BrowseCommand::from_native(8, (1 << 18) | (1 << 19), false),
            Some(BrowseCommand::TableCurrentCell)
        );
        assert_eq!(
            BrowseCommand::from_native(49, 0, false),
            Some(BrowseCommand::SpaceActivate)
        );
        // Native Command shortcuts MUST pass through untouched.
        assert_eq!(BrowseCommand::from_native(15, 1 << 20, false), None); // Cmd+R
        assert_eq!(BrowseCommand::from_native(17, 1 << 20, false), None); // Cmd+T
        assert_eq!(BrowseCommand::from_native(4, 1 << 20, false), None); // Cmd+H
        assert_eq!(BrowseCommand::from_native(3, 1 << 20, false), None); // Cmd+F
        assert_eq!(BrowseCommand::from_native(37, 1 << 20, false), None); // Cmd+L
                                                                          // In forms mode, ALL ordinary letters/arrows pass through untouched; only Escape exits.
        assert_eq!(BrowseCommand::from_native(4, 0, true), None);
        assert_eq!(BrowseCommand::from_native(3, 0, true), None);
        assert_eq!(BrowseCommand::from_native(36, 0, true), None);
        assert_eq!(BrowseCommand::from_native(49, 0, true), None);
        assert_eq!(
            BrowseCommand::from_native(53, 0, true),
            Some(BrowseCommand::ExitFormsMode)
        );
    }
}
