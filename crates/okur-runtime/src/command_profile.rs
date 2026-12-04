//! Semantic identity is the inherited Command, not a native key code.
//! Profile construction/validation is off the keyboard callback.

use okur_core::command::{registered_static_command, static_command_for, Command, Element};
use okur_core::input::{Key, KeyEvent, Modifiers};
use okur_core::settings::KeyboardSettings;

const MAX_OVERRIDES: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingContext {
    ExplicitReader,
    BrowseDocument,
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
    overrides: Vec<Binding>,
}

impl CommandProfile {
    pub fn new(
        revision: u64,
        binding_revision: u64,
        keyboard: KeyboardSettings,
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
                || (item.context == BindingContext::ExplicitReader && !m.insert)
                || (item.context == BindingContext::BrowseDocument
                    && (m.insert || m.caps_lock || m.scroll_lock || m.ctrl || m.alt))
            {
                return Err(ProfileError::UnsafeGesture);
            }
            let command =
                registered_static_command(&item.command).ok_or(ProfileError::UnsupportedCommand)?;
            if item.context == BindingContext::BrowseDocument && !browse_command(command) {
                return Err(ProfileError::UnsafeGesture);
            }
            if validated.iter().any(|binding| binding.gesture == gesture) {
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
            overrides: validated,
        })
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

    pub(crate) fn resolve(
        &self,
        resolved: &KeyEvent,
        context: BindingContext,
    ) -> Option<&'static Command> {
        let m = resolved.modifiers;
        if m.win || (m.ctrl && m.alt) {
            return None;
        }
        if (context == BindingContext::ExplicitReader && !m.insert)
            || (context == BindingContext::BrowseDocument
                && (m.insert || m.caps_lock || m.scroll_lock || m.ctrl || m.alt))
        {
            return None;
        }
        let gesture = Gesture::of(resolved);
        let command = self
            .overrides
            .iter()
            .find(|b| b.context == context && b.gesture == gesture)
            .map(|b| b.command)
            .or_else(|| static_command_for(&self.keyboard, resolved))?;
        // Unmodified gestures need a positive allowlist rather than treating
        // every legacy binding as an unconditional interception permit.
        if context == BindingContext::BrowseDocument && !browse_command(command) {
            return None;
        }
        Some(command)
    }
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
