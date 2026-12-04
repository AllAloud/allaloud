//! Semantic identity is the inherited Command, not a native key code.
//! Profile construction/validation is off the keyboard callback.

use okur_core::command::{registered_static_command, static_command_for, Command, Element};
use okur_core::input::{Key, KeyEvent, Modifiers};
use okur_core::semantic_contract::{ProcessIncarnation, ProviderInstanceId, Scope, SessionId};
use okur_core::settings::KeyboardSettings;

const MAX_OVERRIDES: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingContext {
    ExplicitReader,
    /// An explicit reader chord that overrides the global explicit binding
    /// only in the independently attested mode. Unknown is never valid.
    ExplicitIn(ReaderMode),
    /// Runtime application incarnation, not a mutable title, PID, URL,
    /// or permanent application preference. Resolve preferences off-hook.
    ExplicitApplication(ApplicationBindingScope, Option<ReaderMode>),
    BrowseDocument,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ApplicationBindingScope {
    pub session: SessionId,
    pub provider: ProviderInstanceId,
    pub process: ProcessIncarnation,
}

impl ApplicationBindingScope {
    pub fn from_scope(scope: Scope) -> Option<Self> {
        if !scope.is_well_formed() {
            return None;
        }
        Some(Self {
            session: scope.session,
            provider: scope.provider?,
            process: scope.process?,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReaderMode {
    BrowseDocument,
    NativeFocus,
    Menu,
    Dialog,
    Terminal,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileBase {
    /// Preserve inherited desktop/laptop semantics for unoverridden gestures.
    InheritedCompatibility,
    /// Native owners may supply a platform-specific or alternative map.
    /// No accidental fallback to Windows-oriented legacy gestures.
    ExplicitOnly,
}

/// Presets are semantic binding tables, not native qualification claims.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfilePreset {
    CompatibilityDesktop,
    CompatibilityLaptop,
    NvdaStyleDesktopCandidate,
    NvdaStyleLaptopCandidate,
    MacNativeCandidate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Gesture {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl Gesture {
    fn normalized(mut self) -> Self {
        if let Key::Alpha(c) = self.key {
            self.key = Key::Alpha(c.to_ascii_uppercase());
        }
        self
    }

    fn of(event: &KeyEvent) -> Self {
        Self {
            key: event.key,
            modifiers: event.modifiers,
        }
        .normalized()
    }
}

pub struct BindingOverride {
    pub gesture: Gesture,
    pub context: BindingContext,
    pub command: Command,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileError {
    TooManyBindings,
    Duplicate,
    UnsafeGesture,
    UnsupportedCommand,
    InvalidRevision,
}

#[derive(Clone, Copy)]
struct Binding {
    gesture: Gesture,
    context: BindingContext,
    command: &'static Command,
}

/// Immutable after validation. Replacement is coupled to a new activation
/// ticket by CommandAdmission. The native owner still classifies OS-reserved,
/// injected and composing events before asking this pure resolver.
pub struct CommandProfile {
    pub(crate) revision: u64,
    pub(crate) binding_revision: u64,
    pub(crate) keyboard: KeyboardSettings,
    base: ProfileBase,
    overrides: Vec<Binding>,
}

impl CommandProfile {
    pub fn new(
        revision: u64,
        binding_revision: u64,
        keyboard: KeyboardSettings,
        overrides: Vec<BindingOverride>,
    ) -> Result<Self, ProfileError> {
        Self::with_base(
            revision,
            binding_revision,
            keyboard,
            ProfileBase::InheritedCompatibility,
            overrides,
        )
    }

    pub fn with_base(
        revision: u64,
        binding_revision: u64,
        keyboard: KeyboardSettings,
        base: ProfileBase,
        overrides: Vec<BindingOverride>,
    ) -> Result<Self, ProfileError> {
        if revision == 0 || binding_revision == 0 {
            return Err(ProfileError::InvalidRevision);
        }
        if overrides.len() > MAX_OVERRIDES {
            return Err(ProfileError::TooManyBindings);
        }
        let mut validated: Vec<Binding> = Vec::with_capacity(overrides.len());
        for item in overrides {
            let gesture = item.gesture.normalized();
            let m = gesture.modifiers;
            if m.win
                || (m.ctrl && m.alt)
                || matches!(
                    gesture.key,
                    Key::Control
                        | Key::Alt
                        | Key::Shift
                        | Key::Windows
                        | Key::Insert
                        | Key::CapsLock
                        | Key::ScrollLock
                        | Key::Other(_)
                )
                || (m.insert && gesture.key == Key::F(4))
                // Overrides describe normalized logical chords. ScrollLock
                // is normalized to insert; CapsLock survives only for the
                // inherited laptop-specific bindings.
                || m.scroll_lock
                || (m.caps_lock && (!m.insert || !keyboard.is_okur_key(Key::CapsLock)))
                || matches!(item.context, BindingContext::ExplicitIn(ReaderMode::Unknown)
                    | BindingContext::ExplicitApplication(_, Some(ReaderMode::Unknown)))
                || (item.context != BindingContext::BrowseDocument && !m.insert)
                || (item.context == BindingContext::BrowseDocument
                    && (m.insert || m.caps_lock || m.ctrl || m.alt || !safe_browse_key(gesture.key)))
            {
                return Err(ProfileError::UnsafeGesture);
            }
            let command =
                registered_static_command(&item.command).ok_or(ProfileError::UnsupportedCommand)?;
            if item.context == BindingContext::BrowseDocument && !browse_command(command) {
                return Err(ProfileError::UnsafeGesture);
            }
            if validated
                .iter()
                .any(|binding| binding.gesture == gesture && binding.context == item.context)
            {
                return Err(ProfileError::Duplicate);
            }
            validated.push(Binding {
                gesture,
                context: item.context,
                command,
            });
        }
        Ok(Self {
            revision,
            binding_revision,
            keyboard,
            base,
            overrides: validated,
        })
    }

    /// Independently specified candidate presets: three shared reading
    /// commands to establish profile identity and extension precedence.
    /// The native agent maps the physical reader modifier to logical
    /// Insert/CapsLock; this does not install a global OS shortcut.
    pub fn preset(
        revision: u64,
        binding_revision: u64,
        preset: ProfilePreset,
        mut overrides: Vec<BindingOverride>,
    ) -> Result<Self, ProfileError> {
        use okur_core::settings::KeyboardLayout;
        let (base, layout, line) = match preset {
            ProfilePreset::CompatibilityDesktop => (
                ProfileBase::InheritedCompatibility,
                KeyboardLayout::Desktop,
                None,
            ),
            ProfilePreset::CompatibilityLaptop => (
                ProfileBase::InheritedCompatibility,
                KeyboardLayout::Laptop,
                None,
            ),
            ProfilePreset::NvdaStyleDesktopCandidate => (
                ProfileBase::ExplicitOnly,
                KeyboardLayout::Desktop,
                Some(Key::UpArrow),
            ),
            ProfilePreset::NvdaStyleLaptopCandidate => (
                ProfileBase::ExplicitOnly,
                KeyboardLayout::Laptop,
                Some(Key::Alpha('L')),
            ),
            ProfilePreset::MacNativeCandidate => (
                ProfileBase::ExplicitOnly,
                KeyboardLayout::Desktop,
                Some(Key::Alpha('L')),
            ),
        };
        if let Some(line) = line {
            for (key, command) in [
                (line, Command::SayLine),
                (Key::Tab, Command::SayCurrentFocus),
                (Key::Alpha('T'), Command::SayWindowTitle),
            ] {
                let gesture = Gesture {
                    key,
                    modifiers: Modifiers {
                        insert: true,
                        caps_lock: layout == KeyboardLayout::Laptop,
                        ..Modifiers::none()
                    },
                };
                // User override at the same context wins; scoped overrides
                // are retained and checked independently.
                if !overrides.iter().any(|item| {
                    item.context == BindingContext::ExplicitReader
                        && item.gesture.normalized() == gesture
                }) {
                    overrides.push(BindingOverride {
                        gesture,
                        context: BindingContext::ExplicitReader,
                        command,
                    });
                }
            }
        }
        Self::with_base(
            revision,
            binding_revision,
            KeyboardSettings::for_layout(layout),
            base,
            overrides,
        )
    }

    /// Help/settings can inspect a normalized binding without executing it.
    /// This is never a native interception permit and does not assess scope
    /// freshness, output availability or execution-route qualification.
    pub fn preview_binding(
        &self,
        event: &KeyEvent,
        mode: ReaderMode,
        scope: Option<Scope>,
    ) -> Option<&'static Command> {
        let raw = event.modifiers;
        if (raw.insert && !self.keyboard.is_okur_key(Key::Insert))
            || (raw.caps_lock && !self.keyboard.is_okur_key(Key::CapsLock))
            || (raw.scroll_lock && !self.keyboard.is_okur_key(Key::ScrollLock))
        {
            return None;
        }
        let event = self.keyboard.resolve(event);
        let context = if event.modifiers.insert {
            BindingContext::ExplicitReader
        } else {
            BindingContext::BrowseDocument
        };
        self.resolve_in(&event, context, mode, scope)
    }

    pub fn inherited(revision: u64, keyboard: KeyboardSettings) -> Result<Self, ProfileError> {
        Self::new(revision, revision, keyboard, Vec::new())
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn binding_revision(&self) -> u64 {
        self.binding_revision
    }

    #[cfg(test)]
    fn resolve(
        &self,
        resolved: &KeyEvent,
        context: BindingContext,
        mode: ReaderMode,
    ) -> Option<&'static Command> {
        self.resolve_in(resolved, context, mode, None)
    }

    pub(crate) fn resolve_in(
        &self,
        resolved: &KeyEvent,
        context: BindingContext,
        mode: ReaderMode,
        scope: Option<Scope>,
    ) -> Option<&'static Command> {
        let m = resolved.modifiers;
        if !matches!(
            context,
            BindingContext::ExplicitReader | BindingContext::BrowseDocument
        ) || !resolved.is_down
            || mode == ReaderMode::Unknown
            || m.win
            || (m.ctrl && m.alt)
        {
            return None;
        }
        if (context != BindingContext::BrowseDocument && !m.insert)
            || (context == BindingContext::BrowseDocument
                && (mode != ReaderMode::BrowseDocument
                    || m.insert
                    || m.caps_lock
                    || m.scroll_lock
                    || m.ctrl
                    || m.alt
                    || !safe_browse_key(Gesture::of(resolved).key)))
        {
            return None;
        }
        let gesture = Gesture::of(resolved);
        let lookup = |scope| {
            self.overrides
                .iter()
                .find(|b| b.context == scope && b.gesture == gesture)
                .map(|b| b.command)
        };
        let scoped = if context == BindingContext::ExplicitReader {
            scope
                .and_then(ApplicationBindingScope::from_scope)
                .and_then(|app| {
                    lookup(BindingContext::ExplicitApplication(app, Some(mode)))
                        .or_else(|| lookup(BindingContext::ExplicitApplication(app, None)))
                })
                .or_else(|| lookup(BindingContext::ExplicitIn(mode)))
        } else {
            None
        };
        let command = scoped
            .or_else(|| lookup(context))
            .or_else(|| match self.base {
                ProfileBase::InheritedCompatibility => static_command_for(&self.keyboard, resolved),
                ProfileBase::ExplicitOnly => None,
            })?;
        // Unmodified gestures need a positive allowlist rather than treating
        // every legacy binding as an unconditional interception permit.
        if context == BindingContext::BrowseDocument && !browse_command(command) {
            return None;
        }
        Some(command)
    }
}

/// An ordinary override may navigate in a proven browse document, not
/// steal application activation, editing, menu, or function keys.
fn safe_browse_key(key: Key) -> bool {
    matches!(
        key,
        Key::Alpha('A'..='Z')
            | Key::Digit(0..=9)
            | Key::UpArrow
            | Key::DownArrow
            | Key::LeftArrow
            | Key::RightArrow
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::Apostrophe
            | Key::Semicolon
            | Key::Comma
            | Key::Period
            | Key::Minus
            | Key::Equals
            | Key::Slash
            | Key::Backslash
            | Key::LeftBracket
            | Key::RightBracket
    )
}

/// The first migration slice admits ordinary navigation only in a proven
/// non-editable browse document. Additional contexts must be qualified rather
/// than silently inheriting legacy interception.
fn browse_command(command: &Command) -> bool {
    use Command::*;
    matches!(
        command,
        MoveToNext(_)
            | MoveToPrior(_)
            | SayNextParagraph
            | SayPriorParagraph
            | SayNextLine
            | SayPriorLine
            | SayNextCharacter
            | SayPriorCharacter
            | LineStart
            | LineEnd
            | PageUp
            | PageDown
            | NextNonLinkText
            | PriorNonLinkText
            | NextSameElement
            | PriorSameElement
            | NextDifferentElement
            | PriorDifferentElement
    )
}

pub(crate) fn repeatable(command: &Command) -> bool {
    use Command::*;
    matches!(
        command,
        MoveToNext(Element::Heading | Element::HeadingLevel(_) | Element::Link)
            | MoveToPrior(Element::Heading | Element::HeadingLevel(_) | Element::Link)
            | SayNextLine
            | SayPriorLine
            | SayNextCharacter
            | SayPriorCharacter
            | SayNextWord
            | SayPriorWord
    )
}

/// Narrow read/navigation slice used only by the isolated host fixture. Live
/// semantic routing must use the typed native broker, not legacy actions.
pub(crate) fn fixture_read_command(command: &Command) -> bool {
    use Command::*;
    matches!(
        command,
        MoveToNext(Element::Heading | Element::HeadingLevel(_) | Element::Link)
            | MoveToPrior(Element::Heading | Element::HeadingLevel(_) | Element::Link)
            | SayLine
            | SayWord
            | SayCharacter
            | SayNextLine
            | SayPriorLine
            | SayNextCharacter
            | SayPriorCharacter
            | SayNextWord
            | SayPriorWord
            | LineStart
            | LineEnd
            | PageUp
            | PageDown
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gesture(key: Key, explicit: bool) -> Gesture {
        Gesture {
            key,
            modifiers: Modifiers {
                insert: explicit,
                ..Modifiers::none()
            },
        }
    }

    fn binding(key: Key, context: BindingContext, command: Command) -> BindingOverride {
        BindingOverride {
            gesture: gesture(key, context != BindingContext::BrowseDocument),
            context,
            command,
        }
    }

    #[test]
    fn explicit_profile_and_context_precedence() -> Result<(), ProfileError> {
        let profile = CommandProfile::with_base(
            1,
            1,
            KeyboardSettings::default(),
            ProfileBase::ExplicitOnly,
            vec![
                binding(
                    Key::Alpha('T'),
                    BindingContext::ExplicitReader,
                    Command::SayLine,
                ),
                binding(
                    Key::Alpha('T'),
                    BindingContext::ExplicitIn(ReaderMode::Menu),
                    Command::SayWord,
                ),
                binding(
                    Key::Alpha('H'),
                    BindingContext::BrowseDocument,
                    Command::MoveToNext(Element::Heading),
                ),
            ],
        )?;
        let g = gesture(Key::Alpha('T'), true);
        let event = KeyEvent::new(g.key, g.modifiers, true);
        assert_eq!(
            profile.resolve(&event, BindingContext::ExplicitReader, ReaderMode::Menu),
            Some(&Command::SayWord)
        );
        assert_eq!(
            profile.resolve(
                &event,
                BindingContext::ExplicitReader,
                ReaderMode::NativeFocus
            ),
            Some(&Command::SayLine)
        );
        assert_eq!(
            profile.resolve(&event, BindingContext::ExplicitReader, ReaderMode::Unknown),
            None
        );
        let h = KeyEvent::new(Key::Alpha('H'), Modifiers::none(), true);
        assert_eq!(
            profile.resolve(
                &h,
                BindingContext::BrowseDocument,
                ReaderMode::BrowseDocument
            ),
            Some(&Command::MoveToNext(Element::Heading))
        );
        assert_eq!(
            profile.resolve(&h, BindingContext::BrowseDocument, ReaderMode::NativeFocus),
            None
        );
        let l = KeyEvent::new(Key::Alpha('L'), Modifiers::none(), true);
        assert_eq!(
            profile.resolve(
                &l,
                BindingContext::BrowseDocument,
                ReaderMode::BrowseDocument
            ),
            None
        );
        Ok(())
    }

    #[test]
    fn candidate_presets_preserve_three_semantic_ids_without_legacy_fallback(
    ) -> Result<(), ProfileError> {
        for (preset, modifier, line) in [
            (
                ProfilePreset::NvdaStyleDesktopCandidate,
                Modifiers {
                    insert: true,
                    ..Modifiers::none()
                },
                Key::UpArrow,
            ),
            (
                ProfilePreset::NvdaStyleLaptopCandidate,
                Modifiers {
                    caps_lock: true,
                    ..Modifiers::none()
                },
                Key::Alpha('L'),
            ),
            (
                ProfilePreset::MacNativeCandidate,
                Modifiers {
                    insert: true,
                    ..Modifiers::none()
                },
                Key::Alpha('L'),
            ),
        ] {
            let profile = CommandProfile::preset(1, 1, preset, Vec::new())?;
            for (key, command) in [
                (line, Command::SayLine),
                (Key::Tab, Command::SayCurrentFocus),
                (Key::Alpha('T'), Command::SayWindowTitle),
            ] {
                let event = KeyEvent::new(key, modifier, true);
                assert_eq!(
                    profile.preview_binding(&event, ReaderMode::NativeFocus, None),
                    Some(&command)
                );
            }
            assert_eq!(
                profile.preview_binding(
                    &KeyEvent::new(Key::F(4), modifier, true),
                    ReaderMode::NativeFocus,
                    None
                ),
                None
            );
            assert_eq!(
                profile.preview_binding(
                    &KeyEvent::new(Key::Alpha('H'), Modifiers::none(), true),
                    ReaderMode::BrowseDocument,
                    None
                ),
                None
            );
        }
        Ok(())
    }

    #[test]
    fn application_overrides_are_incarnation_bound() -> Result<(), ProfileError> {
        let scope = Scope {
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            ..Scope::session(SessionId::FIRST)
        };
        let app = ApplicationBindingScope {
            session: scope.session,
            provider: ProviderInstanceId::FIRST,
            process: ProcessIncarnation::FIRST,
        };
        let profile = CommandProfile::with_base(
            1,
            1,
            KeyboardSettings::default(),
            ProfileBase::ExplicitOnly,
            vec![
                binding(
                    Key::Alpha('T'),
                    BindingContext::ExplicitReader,
                    Command::SayLine,
                ),
                binding(
                    Key::Alpha('T'),
                    BindingContext::ExplicitIn(ReaderMode::Menu),
                    Command::SayWord,
                ),
                binding(
                    Key::Alpha('T'),
                    BindingContext::ExplicitApplication(app, None),
                    Command::SayCharacter,
                ),
                binding(
                    Key::Alpha('T'),
                    BindingContext::ExplicitApplication(app, Some(ReaderMode::Menu)),
                    Command::SayWindowTitle,
                ),
            ],
        )?;
        let event = KeyEvent::new(
            Key::Alpha('T'),
            gesture(Key::Alpha('T'), true).modifiers,
            true,
        );
        assert_eq!(
            profile.resolve_in(
                &event,
                BindingContext::ExplicitReader,
                ReaderMode::Menu,
                Some(scope)
            ),
            Some(&Command::SayWindowTitle)
        );
        assert_eq!(
            profile.resolve_in(
                &event,
                BindingContext::ExplicitReader,
                ReaderMode::NativeFocus,
                Some(scope)
            ),
            Some(&Command::SayCharacter)
        );
        let replaced = Scope {
            process: ProcessIncarnation::FIRST.checked_next(),
            ..scope
        };
        assert_eq!(
            profile.resolve_in(
                &event,
                BindingContext::ExplicitReader,
                ReaderMode::Menu,
                Some(replaced)
            ),
            Some(&Command::SayWord)
        );
        assert_eq!(
            profile.resolve_in(
                &event,
                BindingContext::ExplicitReader,
                ReaderMode::NativeFocus,
                Some(replaced)
            ),
            Some(&Command::SayLine)
        );
        assert_eq!(
            profile.resolve_in(
                &event,
                BindingContext::ExplicitReader,
                ReaderMode::Menu,
                None
            ),
            Some(&Command::SayWord)
        );
        assert_eq!(
            profile.resolve_in(
                &event,
                BindingContext::ExplicitApplication(app, None),
                ReaderMode::Menu,
                Some(replaced)
            ),
            None
        );
        Ok(())
    }

    #[test]
    fn unsafe_and_duplicate_overrides_are_rejected() {
        let make = |overrides| CommandProfile::new(1, 1, KeyboardSettings::default(), overrides);
        for key in [
            Key::Enter,
            Key::Tab,
            Key::Space,
            Key::Backspace,
            Key::Delete,
            Key::Escape,
            Key::F(1),
            Key::Alpha('א'),
        ] {
            assert!(matches!(
                make(vec![binding(
                    key,
                    BindingContext::BrowseDocument,
                    Command::MoveToNext(Element::Heading)
                )]),
                Err(ProfileError::UnsafeGesture)
            ));
        }
        assert!(matches!(
            make(vec![
                binding(
                    Key::Alpha('h'),
                    BindingContext::BrowseDocument,
                    Command::MoveToNext(Element::Heading)
                ),
                binding(
                    Key::Alpha('H'),
                    BindingContext::BrowseDocument,
                    Command::MoveToPrior(Element::Heading)
                ),
            ]),
            Err(ProfileError::Duplicate)
        ));
        assert!(matches!(
            make(vec![binding(
                Key::Alpha('T'),
                BindingContext::ExplicitIn(ReaderMode::Unknown),
                Command::SayLine
            )]),
            Err(ProfileError::UnsafeGesture)
        ));
        assert!(matches!(
            make(vec![binding(
                Key::Alpha('T'),
                BindingContext::ExplicitReader,
                Command::Find("private".into())
            )]),
            Err(ProfileError::UnsupportedCommand)
        ));
    }
}
