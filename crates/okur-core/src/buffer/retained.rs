//! Capacity-based diagnostic accounting for the existing VirtualBuffer.
//! AOM ownership is measured separately by the runtime's AOM counter.
//! This is a retained estimate, not RSS, allocator telemetry or a pre-build
//! bound. Lazy indices must not be grown without a subsequent reservation.
use super::*;
use std::mem::size_of;

const OVERHEAD: usize = 32;

#[derive(Default)]
struct Charge(usize);
impl Charge {
    fn add(&mut self, amount: usize) -> Option<()> {
        self.0 = self.0.checked_add(amount)?;
        Some(())
    }
    fn allocation(&mut self, amount: usize) -> Option<()> {
        if amount != 0 {
            self.add(amount.checked_add(OVERHEAD)?)?;
        }
        Some(())
    }
    fn vector<T>(&mut self, values: &Vec<T>) -> Option<()> {
        self.allocation(values.capacity().checked_mul(size_of::<T>())?)
    }
    fn string(&mut self, value: &String) -> Option<()> {
        self.allocation(value.capacity())
    }
    fn optional_string(&mut self, value: &Option<String>) -> Option<()> {
        if let Some(value) = value {
            self.string(value)?;
        }
        Some(())
    }
    fn map<K, V>(&mut self, values: &HashMap<K, V>) -> Option<()> {
        // Same conservative bucket convention as runtime event accounting.
        self.allocation(
            values
                .capacity()
                .checked_mul(2)?
                .checked_mul(size_of::<(K, V)>().checked_add(16)?)?,
        )
    }
    fn set<K>(&mut self, values: &HashSet<K>) -> Option<()> {
        self.allocation(
            values
                .capacity()
                .checked_mul(2)?
                .checked_mul(size_of::<K>().checked_add(16)?)?,
        )
    }
    fn role(&mut self, role: &Role) -> Option<()> {
        match role {
            Role::Link { href } => self.optional_string(href),
            Role::Landmark { landmark_type } => self.string(landmark_type),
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
    fn string_map(&mut self, values: &HashMap<String, usize>) -> Option<()> {
        self.map(values)?;
        for name in values.keys() {
            self.string(name)?;
        }
        Some(())
    }
    fn table(&mut self, value: &TableGrid) -> Option<()> {
        let TableGrid {
            table_id: _,
            rows: _,
            cols: _,
            caption,
            start_offset: _,
            end_offset: _,
            end_line: _,
            cells,
            aria_grid: _,
        } = value;
        self.optional_string(caption)?;
        self.vector(cells)?;
        for row in cells {
            self.vector(row)?;
            for cell in row {
                let TableCellInfo {
                    node_id: _,
                    offset: _,
                    row: _,
                    col: _,
                    row_span: _,
                    col_span: _,
                    is_header: _,
                    is_col_header: _,
                    is_row_header: _,
                    col_header,
                    row_header,
                    text,
                    speech,
                } = cell;
                self.optional_string(col_header)?;
                self.optional_string(row_header)?;
                self.string(text)?;
                self.string(speech)?;
            }
        }
        Some(())
    }
}

impl VirtualBuffer {
    /// Materialize the existing lazy indexes before an immutable segment can
    /// be measured and shared. Must run off-engine with real build credit.
    /// The legacy linearizer/index builders are not yet allocation-bounded.
    pub fn prepare_segment_indices(&self) {
        let _ = self.page_index();
        let _ = self.node_with_role_and_name(&Role::Generic, "");
    }

    pub fn segment_indices_ready(&self) -> bool {
        self.page_index.get().is_some() && self.name_index.get().is_some()
    }

    /// Retained inline buffer and derived allocations, excluding the shared
    /// AOM Arc allocation/tree. Checked capacity accounting, no traversal
    /// scratch and no initialization of lazy indices. A caller must charge
    /// the AOM owner separately, and account for allocator slack independently.
    pub fn retained_buffer_bytes(&self) -> Option<usize> {
        let Self {
            root_id: _,
            text,
            flow_marks,
            spans,
            lines,
            words,
            paragraphs,
            headings,
            links,
            lists,
            list_items,
            landmarks,
            block_quotes,
            form_controls,
            buttons,
            edits,
            checkboxes,
            radio_buttons,
            graphics,
            separators,
            bounded,
            articles,
            main_region: _,
            on_mouse_over,
            on_click,
            flows,
            comboboxes,
            trees,
            tree_items,
            sliders,
            progress_bars,
            tree_parents,
            tab_stops,
            focus_stops,
            tabs,
            tables,
            table_offsets,
            dialogs,
            frames,
            frame_offsets,
            math_blocks,
            target_anchors,
            page: _,
            slots,
            slot_of,
            repeated_ids,
            readable,
            objects,
            dom_ids,
            page_index,
            name_index,
        } = self;
        let mut c = Charge(size_of::<Self>());
        c.string(text)?;
        macro_rules! vectors {
            ($($field:ident),* $(,)?) => { $(c.vector($field)?;)* };
        }
        vectors!(
            flow_marks,
            spans,
            lines,
            words,
            paragraphs,
            headings,
            links,
            lists,
            list_items,
            landmarks,
            block_quotes,
            form_controls,
            buttons,
            edits,
            checkboxes,
            radio_buttons,
            graphics,
            separators,
            bounded,
            articles,
            on_mouse_over,
            on_click,
            flows,
            comboboxes,
            trees,
            tree_items,
            sliders,
            progress_bars,
            tab_stops,
            focus_stops,
            tabs,
            tables,
            table_offsets,
            dialogs,
            frames,
            frame_offsets,
            math_blocks,
            slots
        );
        for (_, mark) in flow_marks {
            c.string(mark)?;
        }
        for span in spans {
            let BufferSpan {
                start_offset: _,
                end_offset: _,
                node_id: _,
                role,
            } = span;
            c.role(role)?;
        }
        for line in lines {
            let BufferLine {
                line_index: _,
                start_offset: _,
                end_offset: _,
                node_id: _,
                role,
                text,
                speech,
            } = line;
            c.role(role)?;
            c.string(text)?;
            c.string(speech)?;
        }
        for word in words {
            let BufferWord {
                word_index: _,
                start_offset: _,
                end_offset: _,
                text,
            } = word;
            c.string(text)?;
        }
        for paragraph in paragraphs {
            let BufferParagraph {
                paragraph_index: _,
                start_offset: _,
                end_offset: _,
                node_id: _,
                role,
                text,
                speech,
            } = paragraph;
            c.role(role)?;
            c.string(text)?;
            c.string(speech)?;
        }
        for tab in tabs {
            let TabInfo {
                node_id: _,
                offset: _,
                index: _,
                total: _,
                group_name,
            } = tab;
            c.optional_string(group_name)?;
        }
        for table in tables {
            c.table(table)?;
        }
        for dialog in dialogs {
            let DialogInfo {
                node_id: _,
                name,
                is_modal: _,
                start_offset: _,
                end_offset: _,
            } = dialog;
            c.string(name)?;
        }
        for frame in frames {
            let FrameInfo {
                node_id: _,
                name,
                start_offset: _,
                end_offset: _,
            } = frame;
            c.string(name)?;
        }
        c.map(tree_parents)?;
        c.map(slot_of)?;
        c.set(repeated_ids)?;
        c.set(readable)?;
        c.string_map(target_anchors)?;
        c.string_map(objects)?;
        c.string_map(dom_ids)?;
        if let Some(index) = page_index.get() {
            let PageIndex {
                own,
                subtree,
                repeated,
                by_start,
            } = index;
            c.map(own)?;
            c.map(subtree)?;
            c.set(repeated)?;
            c.vector(by_start)?;
        }
        if let Some(index) = name_index.get() {
            c.map(index)?;
            for (role, name) in index.keys() {
                c.role(role)?;
                c.string(name)?;
            }
        }
        Some(c.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_capacity_includes_existing_buffer_and_lazy_indices() -> Result<(), &'static str> {
        let root = AomNode::new(0, Role::Document).with_children(vec![
            AomNode::new(1, Role::Heading { level: 1 }).with_text("heading"),
            AomNode::new(2, Role::Paragraph).with_text("some useful document content"),
        ]);
        let mut buffer = VirtualBuffer::from_aom_owned(root);
        let before = buffer.retained_buffer_bytes().ok_or("measurement")?;
        assert!(before > size_of::<VirtualBuffer>());
        buffer.text.reserve(65_536);
        let after = buffer.retained_buffer_bytes().ok_or("measurement")?;
        assert!(after > before + 60_000);
        // Force actual lazy index creation through the existing API.
        let _ = buffer.node_with_role_and_name(&Role::Heading { level: 1 }, "heading");
        let with_index = buffer.retained_buffer_bytes().ok_or("measurement")?;
        assert!(with_index > after);
        Ok(())
    }
}
