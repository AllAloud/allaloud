//! Explicit pilot bindings. No normal typing, application shortcuts or VoiceOver keys.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Focus,
    Title,
    Silence,
    Exit,
}

#[cfg(any(target_os = "macos", test))]
impl Command {
    pub fn from_native(code: u16, flags: u64) -> Option<Self> {
        // Only Control+Command+Shift, with no Option. Ignore caps lock and keypad flags.
        const MODIFIERS: u64 = (1 << 17) | (1 << 18) | (1 << 19) | (1 << 20);
        const CHORD: u64 = (1 << 17) | (1 << 18) | (1 << 20);
        if flags & MODIFIERS != CHORD {
            return None;
        }
        match code {
            48 => Some(Self::Focus),   // Tab
            17 => Some(Self::Title),   // T
            49 => Some(Self::Silence), // Space
            53 => Some(Self::Exit),    // Escape
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHORD: u64 = (1 << 17) | (1 << 18) | (1 << 20);
    #[test]
    fn only_exact_pilot_chords() {
        assert_eq!(Command::from_native(48, CHORD), Some(Command::Focus));
        assert_eq!(Command::from_native(17, CHORD), Some(Command::Title));
        assert_eq!(Command::from_native(49, CHORD), Some(Command::Silence));
        assert_eq!(Command::from_native(53, CHORD), Some(Command::Exit));
        assert_eq!(Command::from_native(48, 0), None);
        assert_eq!(Command::from_native(48, 1 << 17), None);
        assert_eq!(Command::from_native(48, (1 << 18) | (1 << 19)), None);
        assert_eq!(Command::from_native(48, CHORD | (1 << 19)), None);
        assert_eq!(Command::from_native(0, CHORD), None);
    }
}
