//! Shared command migration policy. Registry/binding presence is not execution authority.
use super::{Command, Element};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandClass {
    PureShared,
    DocumentAuthority,
    TypedNativeQuery,
    TypedNativeAction,
    OutputPolicy,
    Configuration,
    PlatformSpecific,
    UnsupportedDeferred,
}

/// Current shared execution availability. Detached is deliberately not
/// authorization for a live native document or W2 output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SharedRoute {
    DetachedDocument,
    DetachedStatus,
    DetachedMode,
    ScalarFocus,
    ExplicitActivation,
    LocalBypass,
    Deferred,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MigrationPlan {
    pub class: CommandClass,
    pub route: SharedRoute,
    pub dependency: &'static str,
}

/// W2 consumes the original semantic intent, not a platform's key name.
/// This describes required policy work; it is not a dispatch permission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputPolicyIntent {
    StartContinuousRead,
    StartSkimRead,
    ConfigureSkimRead,
    ChangeRate { faster: bool },
    ChooseVoiceProfile,
    CyclePunctuation,
    CycleTypingEcho,
    CycleScreenEcho,
}

impl Command {
    pub fn output_policy_intent(&self) -> Option<OutputPolicyIntent> {
        use Command::*;
        use OutputPolicyIntent as O;
        Some(match self {
            SayAll => O::StartContinuousRead,
            SkimRead => O::StartSkimRead,
            SkimReadDialog => O::ConfigureSkimRead,
            RateFaster => O::ChangeRate { faster: true },
            RateSlower => O::ChangeRate { faster: false },
            SelectVoiceProfile => O::ChooseVoiceProfile,
            SetPunctuationLevel => O::CyclePunctuation,
            NextTypingEcho => O::CycleTypingEcho,
            NextScreenEcho => O::CycleScreenEcho,
            _ => return None,
        })
    }
}

impl Command {
    pub fn migration_plan(&self) -> MigrationPlan {
        use Command::*;
        use CommandClass as C;
        use SharedRoute as R;
        let (class, route, dependency) = match self {
            MoveToNext(Element::HeadingLevel(0 | 7..)) | MoveToPrior(Element::HeadingLevel(0 | 7..))
            | FirstHeadingAtLevel(0 | 7..) | LastHeadingAtLevel(0 | 7..)
            | SayListColumn(0 | 11..) | SpeakPlaceMarker(0 | 5..) | MoveToPlaceMarkerNumber(0 | 5..) =>
                (C::UnsupportedDeferred, R::Deferred, "out-of-domain semantic parameter"),
            SayLine
            | SayWord
            | SayCharacter
            | SayCharacterPhonetic
            | SayCharacterValue
            | SpellWord
            | SpellLine
            | SayNextLine
            | SayPriorLine
            | SayNextWord
            | SayPriorWord
            | SayNextCharacter
            | SayPriorCharacter
            | SayNextParagraph
            | SayPriorParagraph
            | SayParagraph
            | SaySentence
            | SayNextSentence
            | SayPriorSentence
            | LineStart
            | LineEnd
            | PageUp
            | PageDown
            | TopOfFile
            | BottomOfFile
            | MoveToMainRegion
            | NextNonLinkText
            | PriorNonLinkText
            | NextSameElement
            | PriorSameElement
            | NextDifferentElement
            | PriorDifferentElement
            | TableCellRight
            | TableCellLeft
            | TableCellDown
            | TableCellUp
            | TableFirstCell
            | TableLastCell
            | MoveToStartOfRow
            | MoveToEndOfRow
            | MoveToTopOfColumn
            | MoveToBottomOfColumn
            | SayCurrentCell
            | SayColumnHeader
            | SayRowHeader
            | FirstHeading
            | LastHeading
            | FirstHeadingAtLevel(..)
            | LastHeadingAtLevel(..)
            | FirstFormField
            | LastFormField
            | SayCurrentRow
            | SayCurrentColumn
            | ReadNextRow
            | ReadPriorRow
            | ReadNextColumn
            | ReadPriorColumn
            | StepToStartOfElement
            | StepToEndOfElement
            | FlowTo
            | FlowFrom
            | SelectNextCharacter
            | SelectPriorCharacter
            | SelectNextLine
            | SelectPriorLine
            | SelectNextWord
            | SelectPriorWord
            | SelectToLineEnd
            | SelectToLineStart
            | SelectToBottom
            | SelectToTop
            | SelectNextPage
            | SelectPriorPage
            | SelectAll
            | SelectHtmlElement
            | SaySelectedText
            | SpellSelectedText
            | FindNext
            | FindPrior
            | SayLinkAddress => (C::DocumentAuthority, R::DetachedDocument, "live document identity/revision, W2 origin-fenced output; native text uses W2-TEXT"),
            RouteVirtualToPc => (C::DocumentAuthority, R::Deferred, "W2-DOCUMENT: original scoped focus-to-document object mapping"),
            EnterMathViewer => (C::UnsupportedDeferred, R::Deferred, "qualified math viewer and accessible dialog lifecycle"),
            NextParagraphOrArticles
            | Find(..)
            | JumpToHeading(..)
            | JumpToLink(..)
            | JumpToFormField(..)
            | SelectAHeading
            | SelectALink
            | SelectAFormField
            | VirtualHtmlFeatures
            | SelectElement(..)
            | SelectARegion
            | VirtualFind
            | OkurFind
            | SelectAFrame
            | JumpToLine
            | DefineTempPlaceMarker
            | SelectAPlaceMarker
            | SpeakPlaceMarker(..)
            | MoveToPlaceMarkerNumber(..)
            | WordList
            | NextWordFromList
            | PriorWordFromList
            | JumpReturnFromLine
            | ElementInformation
            | AdvancedElementInformation => (C::DocumentAuthority, R::Deferred, "W2-DOCUMENT: scoped document objects, dialog/selection targets or bounded dynamic payload"),
            SayToCursor
            | SayFromCursor
            | SpellToCursor
            | SpellFromCursor
            | SayFont
            | SayFontInViewer
            | SayColor => (C::DocumentAuthority, R::Deferred, "W2-TEXT: native range/revision and formatting facts, W2 output"),
            NavigationModeToggle
            | QuickKeysSuspendResume
            | VirtualCursorToggle => (C::PureShared, R::DetachedMode, "explicit reader control; live W2 feedback and native mode lifecycle"),
            KeyboardHelp | LayerStart => (C::PureShared, R::Deferred, "shared input help/layer lifecycle, W2 feedback, no app action"),
            SaySystemTime | SaySystemTimeWithSeconds | SaySystemDate | SayWeekNumber => (C::PureShared, R::DetachedStatus, "verified clock and W2 feedback for live route"),
            SayActiveCursor => (C::PureShared, R::Deferred, "W2 feedback and scoped cursor geometry"),
            SayWindow
            | SayCurrentFocusInDetail
            | SayWindowTitle
            | SayTopLineOfWindow
            | SayBottomLineOfWindow
            | SayDefaultButton
            | SayAppVersion
            | SayHotKey
            | SayListColumn(..)
            | VirtualizeWindow
            | VirtualizeControl => (C::TypedNativeQuery, R::Deferred, "C0 typed acquisition for complete facts, native owner, W2 output"),
            NextTabStop
            | PriorTabStop
            | Enter
            | Escape
            | RoutePcToVirtual
            | RouteOkurToPc
            | RoutePcToOkur
            | RefreshScreen => (C::TypedNativeAction, R::Deferred, "typed action plan, original target/revision, independent postcondition; no legacy port"),
            SayClipboard
            | ViewClipboardText
            | CopySelection
            | AppendSelectedTextToClipboard
            | OkurCursor
            | PcCursor
            | RestrictOkurCursor
            | LeftMouseClick
            | RightMouseClick
            | LeftMouseButtonLock
            | ModifiedLeftMouseClick(..)
            | MoveMouse(..)
            | DragAndDrop
            | RightMouseButtonLock
            | WindowList
            | SystemTrayList
            | WindowsKeysHelp => (C::PlatformSpecific, R::Deferred, "native capability and consent; typed scope/effect or trusted platform service"),
            SayAll
            | SkimRead
            | SkimReadDialog
            | RateFaster
            | RateSlower
            | SelectVoiceProfile
            | SetPunctuationLevel
            | NextTypingEcho
            | NextScreenEcho => (C::OutputPolicy, R::Deferred, "W2-OUTPUT: selected modality, bounded epochs, interruption/progress and policy"),
            SayConfiguration
            | RunManager
            | DictionaryManager
            | AssignCustomLabel
            | ScreenSensitiveHelp
            | HotKeyHelp
            | QuickSettings
            | SettingsCenter
            | OkurWindow
            | ToggleSmartNavigation => (C::Configuration, R::Deferred, "accessible configuration/help lifecycle, scoped profile revisions, W2 output"),
            ShutDown => (C::PureShared, R::Deferred, "host lifecycle confirmation; independent emergency remains separate"),
            SayCurrentFocus => (C::TypedNativeQuery, R::ScalarFocus, "partial role/name only; W2 and native owner qualification; complete state/value/text deferred"),
            Activate => (C::TypedNativeAction, R::ExplicitActivation, "explicit binding, ordinary focused object, native owner, independently observed effect"),
            PassKeyThrough => (C::PureShared, R::LocalBypass, "local full physical gesture; native delivery qualification"),
            MoveToNext(Element::PlaceMarker | Element::MailLink) | MoveToPrior(Element::PlaceMarker | Element::MailLink) =>
                (C::DocumentAuthority, R::Deferred, "W2-DOCUMENT: placemarker or special mail-link policy"),
            MoveToNext(_) | MoveToPrior(_) =>
                (C::DocumentAuthority, R::DetachedDocument, "live document identity/revision, W2 origin-fenced output"),
        };
        MigrationPlan {
            class,
            route,
            dependency,
        }
    }
}

// The inventory contains one row for each unit variant, every meaningful
// finite parameter value, and a redacted representative of each dynamic
// text-bearing family. Arbitrary numeric/string values are not gestures.
pub(super) static STATIC_COMMANDS: &[Command] = {
    use Command::*;
    &[
        SayAll,
        SkimRead,
        SkimReadDialog,
        SayLine,
        SayWord,
        SayCharacter,
        SayCharacterPhonetic,
        SayCharacterValue,
        SpellWord,
        SpellLine,
        SayNextLine,
        SayPriorLine,
        SayNextWord,
        SayPriorWord,
        SayNextCharacter,
        SayPriorCharacter,
        SayNextParagraph,
        SayPriorParagraph,
        SayParagraph,
        SaySentence,
        SayNextSentence,
        SayPriorSentence,
        NextParagraphOrArticles,
        LineStart,
        LineEnd,
        PageUp,
        PageDown,
        TopOfFile,
        BottomOfFile,
        MoveToMainRegion,
        NextNonLinkText,
        PriorNonLinkText,
        NextSameElement,
        PriorSameElement,
        NextDifferentElement,
        PriorDifferentElement,
        TableCellRight,
        TableCellLeft,
        TableCellDown,
        TableCellUp,
        TableFirstCell,
        TableLastCell,
        MoveToStartOfRow,
        MoveToEndOfRow,
        MoveToTopOfColumn,
        MoveToBottomOfColumn,
        SayCurrentCell,
        SayColumnHeader,
        SayRowHeader,
        FirstHeading,
        LastHeading,
        FirstFormField,
        LastFormField,
        SayCurrentRow,
        SayCurrentColumn,
        ReadNextRow,
        ReadPriorRow,
        ReadNextColumn,
        ReadPriorColumn,
        StepToStartOfElement,
        StepToEndOfElement,
        FlowTo,
        FlowFrom,
        NextTabStop,
        PriorTabStop,
        Activate,
        Enter,
        Escape,
        EnterMathViewer,
        SelectNextCharacter,
        SelectPriorCharacter,
        SelectNextLine,
        SelectPriorLine,
        SelectNextWord,
        SelectPriorWord,
        SelectToLineEnd,
        SelectToLineStart,
        SelectToBottom,
        SelectToTop,
        SelectNextPage,
        SelectPriorPage,
        SelectAll,
        SelectHtmlElement,
        CopySelection,
        SaySelectedText,
        LayerStart,
        NavigationModeToggle,
        QuickKeysSuspendResume,
        VirtualCursorToggle,
        RefreshScreen,
        RateFaster,
        RateSlower,
        SayTopLineOfWindow,
        SayToCursor,
        SayFromCursor,
        SpellSelectedText,
        SpellToCursor,
        SpellFromCursor,
        SayBottomLineOfWindow,
        SayDefaultButton,
        SayClipboard,
        ViewClipboardText,
        AppendSelectedTextToClipboard,
        SayConfiguration,
        SayAppVersion,
        OkurCursor,
        PcCursor,
        RouteOkurToPc,
        SayActiveCursor,
        RestrictOkurCursor,
        SayHotKey,
        SayLinkAddress,
        RouteVirtualToPc,
        RoutePcToVirtual,
        SelectAFrame,
        LeftMouseClick,
        RightMouseClick,
        LeftMouseButtonLock,
        DragAndDrop,
        RightMouseButtonLock,
        RoutePcToOkur,
        WindowList,
        RunManager,
        ElementInformation,
        AdvancedElementInformation,
        SystemTrayList,
        JumpToLine,
        DefineTempPlaceMarker,
        SelectAPlaceMarker,
        DictionaryManager,
        AssignCustomLabel,
        WordList,
        NextWordFromList,
        PriorWordFromList,
        JumpReturnFromLine,
        ScreenSensitiveHelp,
        HotKeyHelp,
        WindowsKeysHelp,
        VirtualFind,
        OkurFind,
        FindNext,
        FindPrior,
        SelectAHeading,
        SelectALink,
        SelectAFormField,
        VirtualHtmlFeatures,
        SelectARegion,
        PassKeyThrough,
        SayWindow,
        SayCurrentFocus,
        SayCurrentFocusInDetail,
        SayWindowTitle,
        SaySystemTime,
        SaySystemTimeWithSeconds,
        SaySystemDate,
        SayWeekNumber,
        VirtualizeWindow,
        VirtualizeControl,
        SayFont,
        SayFontInViewer,
        SayColor,
        KeyboardHelp,
        QuickSettings,
        SettingsCenter,
        OkurWindow,
        SelectVoiceProfile,
        SetPunctuationLevel,
        NextTypingEcho,
        NextScreenEcho,
        ToggleSmartNavigation,
        ShutDown,
        MoveToNext(Element::Heading),
        MoveToPrior(Element::Heading),
        MoveToNext(Element::Link),
        MoveToPrior(Element::Link),
        MoveToNext(Element::VisitedLink),
        MoveToPrior(Element::VisitedLink),
        MoveToNext(Element::UnvisitedLink),
        MoveToPrior(Element::UnvisitedLink),
        MoveToNext(Element::Table),
        MoveToPrior(Element::Table),
        MoveToNext(Element::Article),
        MoveToPrior(Element::Article),
        MoveToNext(Element::OnMouseOver),
        MoveToPrior(Element::OnMouseOver),
        MoveToNext(Element::OnClick),
        MoveToPrior(Element::OnClick),
        MoveToNext(Element::Tab),
        MoveToPrior(Element::Tab),
        MoveToNext(Element::PlaceMarker),
        MoveToPrior(Element::PlaceMarker),
        MoveToNext(Element::Graphic),
        MoveToPrior(Element::Graphic),
        MoveToNext(Element::RadioButton),
        MoveToPrior(Element::RadioButton),
        MoveToNext(Element::Math),
        MoveToPrior(Element::Math),
        MoveToNext(Element::FormField),
        MoveToPrior(Element::FormField),
        MoveToNext(Element::Button),
        MoveToPrior(Element::Button),
        MoveToNext(Element::Edit),
        MoveToPrior(Element::Edit),
        MoveToNext(Element::CheckBox),
        MoveToPrior(Element::CheckBox),
        MoveToNext(Element::ComboBox),
        MoveToPrior(Element::ComboBox),
        MoveToNext(Element::List),
        MoveToPrior(Element::List),
        MoveToNext(Element::ListItem),
        MoveToPrior(Element::ListItem),
        MoveToNext(Element::Landmark),
        MoveToPrior(Element::Landmark),
        MoveToNext(Element::Frame),
        MoveToPrior(Element::Frame),
        MoveToNext(Element::Division),
        MoveToPrior(Element::Division),
        MoveToNext(Element::Separator),
        MoveToPrior(Element::Separator),
        MoveToNext(Element::MailLink),
        MoveToPrior(Element::MailLink),
        MoveToNext(Element::HeadingLevel(1)),
        MoveToPrior(Element::HeadingLevel(1)),
        MoveToNext(Element::HeadingLevel(2)),
        MoveToPrior(Element::HeadingLevel(2)),
        MoveToNext(Element::HeadingLevel(3)),
        MoveToPrior(Element::HeadingLevel(3)),
        MoveToNext(Element::HeadingLevel(4)),
        MoveToPrior(Element::HeadingLevel(4)),
        MoveToNext(Element::HeadingLevel(5)),
        MoveToPrior(Element::HeadingLevel(5)),
        MoveToNext(Element::HeadingLevel(6)),
        MoveToPrior(Element::HeadingLevel(6)),
        FirstHeadingAtLevel(1),
        LastHeadingAtLevel(1),
        FirstHeadingAtLevel(2),
        LastHeadingAtLevel(2),
        FirstHeadingAtLevel(3),
        LastHeadingAtLevel(3),
        FirstHeadingAtLevel(4),
        LastHeadingAtLevel(4),
        FirstHeadingAtLevel(5),
        LastHeadingAtLevel(5),
        FirstHeadingAtLevel(6),
        LastHeadingAtLevel(6),
        SayListColumn(1),
        SayListColumn(2),
        SayListColumn(3),
        SayListColumn(4),
        SayListColumn(5),
        SayListColumn(6),
        SayListColumn(7),
        SayListColumn(8),
        SayListColumn(9),
        SayListColumn(10),
        SpeakPlaceMarker(1),
        MoveToPlaceMarkerNumber(1),
        SpeakPlaceMarker(2),
        MoveToPlaceMarkerNumber(2),
        SpeakPlaceMarker(3),
        MoveToPlaceMarkerNumber(3),
        SpeakPlaceMarker(4),
        MoveToPlaceMarkerNumber(4),
        ModifiedLeftMouseClick(super::ClickModifier::Control),
        ModifiedLeftMouseClick(super::ClickModifier::Shift),
        ModifiedLeftMouseClick(super::ClickModifier::Alt),
        MoveMouse(super::MouseStep::Up),
        MoveMouse(super::MouseStep::Down),
        MoveMouse(super::MouseStep::Left),
        MoveMouse(super::MouseStep::Right),
        SelectElement(crate::element_lists::ElementList::RadioButtons),
        SelectElement(crate::element_lists::ElementList::Buttons),
        SelectElement(crate::element_lists::ElementList::Controls),
        SelectElement(crate::element_lists::ElementList::Edits),
        SelectElement(crate::element_lists::ElementList::CheckBoxes),
        SelectElement(crate::element_lists::ElementList::Graphics),
        SelectElement(crate::element_lists::ElementList::Lists),
        SelectElement(crate::element_lists::ElementList::Articles),
        SelectElement(crate::element_lists::ElementList::Paragraphs),
        SelectElement(crate::element_lists::ElementList::BlockQuotes),
        SelectElement(crate::element_lists::ElementList::Tables),
        SelectElement(crate::element_lists::ElementList::Divisions),
        SelectElement(crate::element_lists::ElementList::Tabs),
    ]
};

pub fn migration_commands() -> Vec<Command> {
    use Command::*;
    let mut commands = STATIC_COMMANDS.to_vec();
    commands.extend([
        Find(String::new()),
        JumpToHeading(String::new()),
        JumpToLink(String::new()),
        JumpToFormField(String::new()),
    ]);
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inventory_contains_every_inherited_command_family() -> Result<(), String> {
        use std::collections::BTreeSet;
        let source = include_str!("../command.rs");
        let (_, body) = source
            .split_once("pub enum Command {")
            .ok_or("command enum missing")?;
        let (body, _) = body.split_once("\n}").ok_or("command enum end missing")?;
        let declared: BTreeSet<_> = body
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if !line.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    return None;
                }
                line.split(['(', ',']).next().map(str::to_owned)
            })
            .collect();
        let actual: BTreeSet<_> = migration_commands()
            .iter()
            .map(|command| {
                format!("{command:?}")
                    .split('(')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        assert_eq!(declared, actual);
        for command in migration_commands() {
            assert_eq!(
                command.output_policy_intent().is_some(),
                command.migration_plan().class == CommandClass::OutputPolicy
            );
        }
        Ok(())
    }

    #[test]
    fn inventory_contains_every_static_binding() {
        let inventory = migration_commands();
        for binding in super::super::BINDINGS
            .iter()
            .chain(super::super::LAPTOP_BINDINGS)
        {
            assert!(
                inventory.contains(&binding.command),
                "missing {:?}",
                binding.command
            );
        }
        for (i, command) in inventory.iter().enumerate() {
            assert!(!inventory.iter().take(i).any(|other| other == command));
            assert!(!command.migration_plan().dependency.is_empty());
        }
    }
}
