//! Retained event allocation accounting, not serialized wire length or process RSS.
//! The bounded host charges inline envelopes, vector/string capacities, nested
//! allocations and conservative map/allocator overhead before enqueue. Native
//! providers still own pre-ingress acquisition limits.
use okur_core::aom::{AomNode, TextFormatting};
use okur_core::color::Rgb;
use okur_core::event::*;
use okur_core::recognized_file::FileRecognition;
use okur_core::screen_model::{ScreenRun, Source, WindowText};
use okur_core::viewer_text::ViewerLayout;
use okur_core::window_walk::{ControlKind, WindowControl};
use okur_ui_model::{DialogKey, FromUi, TreeItem, Value};
use std::collections::HashMap;
use std::mem::size_of;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

pub const MAX_EVENT_BYTES: usize = 4 * 1024 * 1024;
const ALLOCATION_OVERHEAD: usize = 32;
const MAX_DEPTH: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MeasureFailure {
    Bytes {
        retained_before: usize,
        requested: usize,
    },
    Depth {
        attempted: usize,
    },
    ArithmeticOverflow,
}

struct Counter {
    bytes: usize,
    depth: usize,
    failure: Option<MeasureFailure>,
    limit: usize,
}
impl Default for Counter {
    fn default() -> Self {
        Self {
            bytes: 0,
            depth: 0,
            failure: None,
            limit: MAX_EVENT_BYTES,
        }
    }
}
impl Counter {
    fn add(&mut self, bytes: usize) -> Option<()> {
        let Some(next) = self.bytes.checked_add(bytes) else {
            self.failure = Some(MeasureFailure::ArithmeticOverflow);
            return None;
        };
        if next > self.limit {
            self.failure = Some(MeasureFailure::Bytes {
                retained_before: self.bytes,
                requested: bytes,
            });
            return None;
        }
        self.bytes = next;
        Some(())
    }
    fn allocation(&mut self, bytes: usize) -> Option<()> {
        if bytes != 0 {
            self.add(bytes.checked_add(ALLOCATION_OVERHEAD)?)?;
        }
        Some(())
    }
    fn nested(&mut self, visit: impl FnOnce(&mut Self) -> Option<()>) -> Option<()> {
        self.depth = self.depth.checked_add(1)?;
        if self.depth > MAX_DEPTH {
            self.failure = Some(MeasureFailure::Depth {
                attempted: self.depth,
            });
            return None;
        }
        let result = visit(self);
        self.depth -= 1;
        result
    }
}

// Every struct lists all fields (no wildcard), so a changed payload shape
// requires an explicit accounting review at compile time.
trait Retained {
    const NESTED: bool = true;
    fn retained(&self, counter: &mut Counter) -> Option<()>;
}
macro_rules! fixed {
    ($($ty:ty),+ $(,)?) => {$(
        impl Retained for $ty {
            const NESTED: bool = false;
            fn retained(&self, _: &mut Counter) -> Option<()> {
                // This only works for Copy values; no owning allocation.
                let _copy = *self;
                Some(())
            }
        }
    )+};
}
fixed!(
    (),
    bool,
    usize,
    u32,
    u64,
    u16,
    u8,
    i32,
    f32,
    f64,
    Rgb,
    Politeness,
    SheetListKind,
    FormFieldKind,
    WordKeyState,
    NoteKind,
    RevisionKind,
    ChangeKind,
    WindowState,
    Source,
    ViewerLayout,
    ControlKind,
    DialogKey,
    [i32; 4]
);

impl Retained for String {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        counter.allocation(self.capacity())
    }
}
impl<T: Retained> Retained for Option<T> {
    const NESTED: bool = T::NESTED;
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        if let Some(value) = self {
            value.retained(counter)?;
        }
        Some(())
    }
}
impl<T: Retained> Retained for Vec<T> {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        counter.allocation(self.capacity().checked_mul(size_of::<T>())?)?;
        if T::NESTED {
            for value in self {
                value.retained(counter)?;
            }
        }
        Some(())
    }
}
impl<T: Retained> Retained for Box<T> {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        counter.allocation(size_of::<T>())?;
        self.as_ref().retained(counter)
    }
}
impl<A: Retained, B: Retained> Retained for (A, B) {
    const NESTED: bool = A::NESTED || B::NESTED;
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        self.0.retained(counter)?;
        self.1.retained(counter)
    }
}
impl Retained for HashMap<String, String> {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        // std does not expose raw buckets. Charge twice reported insertion
        // capacity plus control/alignment slack; native owners must bound
        // capture allocations, including maps with deletion tombstones.
        let buckets = self.capacity().checked_mul(2)?;
        counter.allocation(buckets.checked_mul(size_of::<(String, String)>() + 16)?)?;
        for (key, value) in self {
            key.retained(counter)?;
            value.retained(counter)?;
        }
        Some(())
    }
}
macro_rules! fields {
    ($ty:path { $($field:ident),* $(,)? }) => {
        impl Retained for $ty {
            fn retained(&self, counter: &mut Counter) -> Option<()> {
                let $ty { $($field),* } = self;
                counter.nested(|counter| {
                    $($field.retained(counter)?;)*
                    Some(())
                })
            }
        }
    };
}
fields!(UnitTexts {
    character,
    word,
    line,
    paragraph,
    column
});
fields!(MousePoint {
    x,
    y,
    control,
    texts
});
fields!(TextContext {
    text,
    caret,
    selection,
    font,
    word,
    misspelled,
    structure,
    line
});
fields!(ElementDetails {
    tag,
    parameters,
    role
});
fields!(LineStructure {
    line,
    heading,
    list_item,
    cell,
    form_fields,
    links,
    comments,
    footnotes,
    endnotes,
    revisions,
    tracking,
    place
});
fields!(SheetEntry { label, target });
fields!(SheetPlace {
    address,
    sheet,
    selection,
    selection_first,
    selection_last,
    row,
    column,
    row_at,
    column_at,
    title_row,
    title_column,
    column_sum,
    row_sum,
    format,
    cells,
    details
});
fields!(SheetDetails {
    visible_range,
    visible_cells,
    visible_with_data,
    gridlines,
    hyperlink,
    input_message,
    formula,
    formula_bar,
    region,
    borders,
    gridline_color
});
fields!(SheetBorder {
    edge,
    line_style,
    weight,
    color
});
fields!(SheetCell { column, row, text });
fields!(SheetFormat {
    font,
    style,
    size,
    color,
    fill,
    horizontal,
    vertical,
    number_format,
    cell_style,
    width,
    height,
    pattern
});
fields!(PagePlace {
    page,
    section,
    line,
    column
});
fields!(DocumentRevision {
    start,
    end,
    kind,
    text,
    author,
    date
});
fields!(DocumentFootnote {
    at,
    number,
    mark,
    text,
    at_caret,
    selected
});
fields!(DocumentComment {
    start,
    end,
    text,
    author
});
fields!(DocumentFormField {
    kind,
    name,
    start,
    end,
    value,
    checked,
    choice
});
fields!(LineSpacing { rule, centipoints });
fields!(DocumentField { code, result });
fields!(DocumentNote {
    text,
    author,
    date,
    number,
    mark,
    name,
    revision
});
fields!(DocumentLink {
    text,
    url,
    paragraph
});
fields!(DocumentHeading {
    text,
    level,
    paragraph
});
fields!(DocumentParagraph {
    start,
    heading,
    list_item,
    cell
});
fields!(TableCell {
    table,
    row,
    column,
    rows,
    columns,
    column_header,
    row_header
});
fields!(FontInfo {
    family,
    size_tenths,
    bold,
    italic,
    underline,
    alignment,
    color,
    background,
    style
});
fields!(WindowItem {
    role,
    name,
    value,
    expanded,
    checked,
    read_only,
    group,
    place,
    in_combo_box
});
fields!(FocusEvent {
    node_id,
    role,
    name,
    value,
    states,
    item_index,
    item_count,
    container_role,
    container_name,
    container_is_list_view,
    container_is_list_box,
    list_view,
    list_edits_labels,
    list_label_edit,
    in_menu_bar,
    under_menu_bar,
    in_menu,
    menu_name,
    groups,
    columns,
    column_headers,
    header_bar,
    in_ribbon,
    ribbon_menu,
    opens_menu,
    drop_down_grid,
    ribbon_name,
    in_document,
    dom_id,
    unique_id,
    web_application,
    tree_level,
    child_count,
    item_status,
    item_parent,
    modeless,
    own_hints,
    text,
    dialog_text,
    dialog_page,
    wizard_page,
    outer_dialogs,
    outer_windows,
    group_box,
    dialog_box_read,
    default_button,
    dialog_buttons,
    dialog_lines,
    window_items,
    file_dialog_address,
    in_dialog_box,
    switch,
    cancel_button,
    on_menu_window,
    pages_by_control_tab,
    classic_tree,
    window_title,
    app_window_texts,
    folder_name,
    help_text,
    container_description,
    container_modal,
    description,
    item_type,
    item_size,
    item_details,
    accelerator_key,
    access_key,
    read_only,
    multi_line,
    plain_edit,
    rich_edit,
    read_by_elements,
    in_file_view,
    spin_box,
    password,
    menu_bar,
    status_bar,
    app,
    app_product,
    app_version,
    bounds,
    platform
});
fields!(GroupEntry {
    name,
    list,
    dialog,
    tab_list,
    tool_bar,
    detail,
    pane,
    disabled
});
fields!(PlatformIds {
    window_class,
    top_window_class,
    element_class,
    container_class,
    automation_id,
    window_id
});
fields!(LiveRegionEvent {
    text,
    politeness,
    container_name,
    region_id,
    atomic
});
fields!(TopWindow {
    id,
    title,
    state,
    on_top
});
fields!(TrayIcon { name, x, y });
fields!(TextFormatting {
    font_family,
    font_size_pt,
    bold,
    italic,
    underline,
    strikeout,
    superscript,
    subscript,
    alignment,
    color,
    background
});
fields!(NodeStates {
    checked,
    mixed,
    selected,
    expanded,
    focused,
    disabled,
    hidden,
    modal,
    focusable,
    pressed
});
fields!(AomNode {
    id,
    role,
    name,
    value,
    text,
    formatting,
    level,
    value_min,
    value_max,
    value_now,
    children,
    states,
    attributes
});
fields!(ScreenRun {
    text,
    left,
    top,
    right,
    bottom,
    source,
    role,
    checked,
    focused
});
fields!(WindowText { layout, runs });
fields!(WindowControl {
    kind,
    name,
    value,
    checked,
    expanded,
    leaf,
    selected,
    grid
});
fields!(TreeItem {
    text,
    level,
    open,
    checked
});

impl Retained for Role {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        match self {
            Role::Link { href } => href.retained(counter),
            Role::Landmark { landmark_type } => landmark_type.retained(counter),
            Role::Heading { level: _ }
            | Role::Document
            | Role::Paragraph
            | Role::Text
            | Role::Button
            | Role::CheckBox
            | Role::Edit
            | Role::Table
            | Role::TableRow
            | Role::TableCell
            | Role::TabList
            | Role::Tab
            | Role::TabPanel
            | Role::List
            | Role::ListItem
            | Role::Dialog
            | Role::AlertDialog
            | Role::ComboBox
            | Role::Tree
            | Role::TreeItem
            | Role::Slider
            | Role::ProgressBar
            | Role::IFrame
            | Role::Math
            | Role::Window
            | Role::Group
            | Role::RadioButton
            | Role::Image
            | Role::BlockQuote
            | Role::MenuBar
            | Role::MenuItem
            | Role::MenuButton
            | Role::SplitButton
            | Role::Separator
            | Role::ToolBar
            | Role::Generic => Some(()),
        }
    }
}
impl Retained for MenuEvent {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        match self {
            Self::PopupStart {
                kind: PopupKind::CommandBar(name),
            } => name.retained(counter),
            Self::PopupStart {
                kind: PopupKind::Plain | PopupKind::Office,
            }
            | Self::Start { launcher: _ }
            | Self::End
            | Self::PopupEnd => Some(()),
        }
    }
}
impl Retained for FileRecognition {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        match self {
            Self::Read { name, pages } => {
                name.retained(counter)?;
                pages.retained(counter)
            }
            Self::Unsupported { name } | Self::Failed { name } => name.retained(counter),
            Self::NoFile | Self::MultipleFiles | Self::Cancelled => Some(()),
        }
    }
}
impl Retained for Value {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        match self {
            Self::ItemRenamed(_, text) | Self::Text(text) => text.retained(counter),
            Self::TreeItem(_, item) => item.retained(counter),
            Self::Checked(_)
            | Self::Selected(_)
            | Self::ItemChecked(_, _)
            | Self::ItemOpened(_, _)
            | Self::Number(_) => Some(()),
        }
    }
}
impl Retained for FromUi {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        match self {
            Self::DialogChanged {
                id: _,
                control,
                value,
            } => {
                control.retained(counter)?;
                value.retained(counter)
            }
            Self::DialogPressed { id: _, control }
            | Self::DialogMenuChosen {
                id: _,
                control,
                index: _,
            }
            | Self::DialogKey {
                id: _,
                control,
                key: _,
            } => control.retained(counter),
            Self::MainMenuCommand { id } => id.retained(counter),
            Self::ViewerDismissed | Self::DialogClosed { id: _ } | Self::DialogShown { id: _ } => {
                Some(())
            }
        }
    }
}
impl Retained for AccessibilityEvent {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        match self {
            Self::Focus(f)
            | Self::Selected(f)
            | Self::WindowShown(f)
            | Self::Change {
                kind: _,
                control: f,
            }
            | Self::ProgressChanged { bar: f, at_ms: _ } => f.retained(counter),
            Self::Menu(menu) => menu.retained(counter),
            Self::TextContext(text) | Self::FieldText(text) => text.retained(counter),
            Self::TextReadResult {
                request: _,
                context,
            } => context.retained(counter),
            Self::LiveRegion(event) => event.retained(counter),
            Self::ViewerText(lines) | Self::AppWindowTexts(lines) | Self::StatusBar(lines) => {
                lines.retained(counter)
            }
            Self::ScreenText(text) => text.retained(counter),
            Self::WindowControls(controls) => controls.retained(counter),
            Self::Recognized(runs) => runs.retained(counter),
            Self::FileRecognized(file) => file.retained(counter),
            Self::TopWindows(windows) => windows.retained(counter),
            Self::TrayIcons(icons) => icons.retained(counter),
            Self::PageElements(nodes) | Self::PagePartsLoaded(nodes) => nodes.retained(counter),
            Self::ElementInformation(elements) => elements.retained(counter),
            Self::DocumentHeadings(headings) => headings.retained(counter),
            Self::DocumentLinks(links) => links.retained(counter),
            Self::LineSpacing(spacing) => spacing.retained(counter),
            Self::WordKeyState(state) => state.retained(counter),
            Self::DocumentFields(fields) => fields.retained(counter),
            Self::DocumentNotes(_, notes) => notes.retained(counter),
            Self::DocumentParagraphs(paragraphs) => paragraphs.retained(counter),
            Self::DocumentView(view) => view.retained(counter),
            Self::SheetPlace(place) => place.retained(counter),
            Self::SheetList {
                kind: _,
                column,
                entries,
            } => {
                column.retained(counter)?;
                entries.retained(counter)
            }
            Self::Ui(event) => event.retained(counter),
            Self::MousePoint(point) => point.retained(counter),
            Self::Toast { text, sender } => {
                text.retained(counter)?;
                sender.retained(counter)
            }
            Self::AppNotification {
                text,
                politeness: _,
                app,
            } => {
                text.retained(counter)?;
                app.retained(counter)
            }
            Self::BalloonTip(text) | Self::ConsoleText(text) | Self::WindowRenamed(text) => {
                text.retained(counter)
            }
            Self::DocumentLoaded { title, root } => {
                title.retained(counter)?;
                root.retained(counter)
            }
            Self::TrackedPlace { node: _, rect: _ }
            | Self::MouseMoved { x: _, y: _ }
            | Self::PageChanged
            | Self::FileRecognitionStarted => Some(()),
        }
    }
}

impl Retained for crate::native_requests::CommandQueryFacts {
    fn retained(&self, counter: &mut Counter) -> Option<()> {
        use crate::native_requests::CommandQueryFacts;
        use okur_core::semantic_contract::{Fact, ProviderFact};
        // The typed result is stored in a single broker-owned box.
        counter.add(ALLOCATION_OVERHEAD)?;
        match self {
            CommandQueryFacts::Role(ProviderFact {
                source: _,
                provider_kind: _,
                capability: _,
                fact: Fact::Known(role),
            }) => role.retained(counter),
            CommandQueryFacts::Name(ProviderFact {
                source: _,
                provider_kind: _,
                capability: _,
                fact: Fact::Known(name),
            }) => name.retained(counter),
            _ => Some(()),
        }
    }
}

// Sealed: a provider cannot supply a custom measurement which understates
// retained heap storage. Extend this allowlist alongside shared payload types.
mod measured {
    pub trait Sealed {}
    impl<T: super::Retained> Sealed for T {}
}
/// Result types whose retained owned storage can be checked by the broker.
/// The measurement covers the facts value, not provider-private allocations.
pub trait MeasuredQueryFacts: measured::Sealed {
    #[doc(hidden)]
    fn retained_bytes(&self) -> Option<usize>;
}
impl<T: Retained> MeasuredQueryFacts for T {
    fn retained_bytes(&self) -> Option<usize> {
        let mut counter = Counter::default();
        counter.add(size_of::<T>())?;
        self.retained(&mut counter)?;
        Some(counter.bytes)
    }
}

pub(crate) fn event_bytes(event: &AccessibilityEvent, inline_bytes: usize) -> Option<usize> {
    let mut counter = Counter::default();
    let result = counter
        .add(inline_bytes)
        .and_then(|()| event.retained(&mut counter));
    if result.is_none() {
        let document_kind = match event {
            AccessibilityEvent::DocumentLoaded { .. } => Some("DocumentLoaded"),
            AccessibilityEvent::PagePartsLoaded(_) => Some("PagePartsLoaded"),
            AccessibilityEvent::PageElements(_) => Some("PageElements"),
            _ => None,
        };
        if let Some(kind) = document_kind {
            let failure = counter
                .failure
                .unwrap_or(MeasureFailure::ArithmeticOverflow);
            tracing::warn!(
                kind,
                phase = "measure_event",
                ?failure,
                "document event measurement rejected"
            );
        }
    }
    result.map(|()| counter.bytes)
}

/// Measure an exclusively owned existing AOM tree within a previously
/// reserved cache limit. This does not authorize a legacy event or a build;
/// the original ingress Counter::default remains capped at MAX_EVENT_BYTES.
pub(crate) fn retained_aom_bytes(root: &AomNode, reserved: usize) -> Option<usize> {
    let mut counter = Counter {
        limit: reserved.min(okur_core::semantic_contract::DOCUMENT_CACHE_BYTES),
        ..Counter::default()
    };
    // The AOM root is in an Arc, including conservative allocation overhead.
    counter.allocation(size_of::<AomNode>().checked_add(2 * size_of::<usize>())?)?;
    root.retained(&mut counter)?;
    Some(counter.bytes)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct QueueRejection {
    pub(crate) occupied: usize,
    pub(crate) requested: usize,
}

#[derive(Default)]
pub(crate) struct QueueBudget {
    current: AtomicUsize,
    high_water: AtomicUsize,
    pub(crate) document_cache: crate::events::document_publication::CacheBudget,
    pub(crate) document_wake: tokio::sync::Notify,
}
impl QueueBudget {
    #[cfg(test)]
    pub(crate) fn reserve(self: &Arc<Self>, bytes: usize) -> Option<Reservation> {
        self.reserve_detailed(bytes).ok()
    }
    pub(crate) fn reserve_detailed(
        self: &Arc<Self>,
        bytes: usize,
    ) -> Result<Reservation, QueueRejection> {
        self.reserve_below(bytes, MAX_EVENT_BYTES)
    }
    pub(crate) fn reserve_below(
        self: &Arc<Self>,
        bytes: usize,
        limit: usize,
    ) -> Result<Reservation, QueueRejection> {
        let old = self
            .current
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(bytes)
                    .filter(|next| *next <= limit.min(MAX_EVENT_BYTES))
            })
            .map_err(|occupied| QueueRejection {
                occupied,
                requested: bytes,
            })?;
        self.high_water.fetch_max(old + bytes, Ordering::Relaxed);
        Ok(Reservation {
            budget: self.clone(),
            bytes,
        })
    }
    pub(crate) fn usage(&self) -> (usize, usize) {
        (
            self.current.load(Ordering::Acquire),
            self.high_water.load(Ordering::Relaxed),
        )
    }
}
pub(crate) struct Reservation {
    budget: Arc<QueueBudget>,
    bytes: usize,
}
impl Drop for Reservation {
    fn drop(&mut self) {
        // Only reserve constructs a reservation; it is never Clone.
        self.budget.current.fetch_sub(self.bytes, Ordering::AcqRel);
        if self.budget.document_cache.has_transfers() {
            self.budget.document_wake.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retained_capacity_not_only_length_is_charged() {
        let mut text = String::with_capacity(100_000);
        text.push('x');
        let event = AccessibilityEvent::ConsoleText(text);
        assert!(event_bytes(&event, 1).is_some_and(|bytes| bytes >= 100_001));
        assert_eq!(event_bytes(&event, usize::MAX), None);
        assert_eq!(event_bytes(&event, MAX_EVENT_BYTES), None);
    }
    #[test]
    fn exact_measurement_rejection_reasons() {
        let mut counter = Counter::default();
        assert_eq!(counter.add(MAX_EVENT_BYTES - 1), Some(()));
        assert_eq!(counter.add(2), None);
        assert_eq!(
            counter.failure,
            Some(MeasureFailure::Bytes {
                retained_before: MAX_EVENT_BYTES - 1,
                requested: 2,
            })
        );
        let mut counter = Counter {
            depth: MAX_DEPTH,
            ..Counter::default()
        };
        assert_eq!(counter.nested(|_| Some(())), None);
        assert_eq!(
            counter.failure,
            Some(MeasureFailure::Depth {
                attempted: MAX_DEPTH + 1
            })
        );
        let mut counter = Counter {
            bytes: 1,
            ..Counter::default()
        };
        assert_eq!(counter.add(usize::MAX), None);
        assert_eq!(counter.failure, Some(MeasureFailure::ArithmeticOverflow));
    }
    #[test]
    fn reservation_exact_cap_and_drop() {
        let budget = Arc::new(QueueBudget::default());
        let lease = budget.reserve(MAX_EVENT_BYTES);
        assert!(lease.is_some());
        assert_eq!(
            budget.reserve_detailed(1).err(),
            Some(QueueRejection {
                occupied: MAX_EVENT_BYTES,
                requested: 1
            })
        );
        assert!(budget.reserve(usize::MAX).is_none());
        drop(lease);
        assert_eq!(budget.usage(), (0, MAX_EVENT_BYTES));
        assert!(budget.reserve(1).is_some());
    }
    #[test]
    fn nested_payload_and_spare_vector_capacity_are_charged() {
        let mut root = AomNode::new(1, Role::Document);
        root.children = Vec::with_capacity(50);
        root.children
            .push(AomNode::new(2, Role::Text).with_text("sample"));
        let event = AccessibilityEvent::DocumentLoaded {
            title: "fixture".into(),
            root,
        };
        assert!(event_bytes(&event, 1).is_some_and(|bytes| bytes >= 50 * size_of::<AomNode>()));
        let mut root = AomNode::new(1, Role::Document);
        root.children
            .push(AomNode::new(2, Role::Text).with_text(String::with_capacity(MAX_EVENT_BYTES)));
        assert!(event_bytes(
            &AccessibilityEvent::DocumentLoaded {
                title: String::new(),
                root
            },
            1
        )
        .is_none());
    }
}
