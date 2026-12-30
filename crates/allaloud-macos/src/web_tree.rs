//! Portable macOS AX web-tree to `allaloud_core::AomNode` conversion, live-region
//! extraction, modal dialog detection, and browse/forms-mode helpers for Safari
//! and Chromium (`AXWebArea`).
//!
//! Protected nodes (`is_protected == true` or `AXSecureTextField`) are always
//! redacted before reaching `allaloud_core` — no password value, title, or label
//! is retained in the virtual buffer or live-region announcements.
use allaloud_core::aom::{AomNode, NodeStates, Role};
use allaloud_core::event::{LiveRegionEvent, Politeness};

/// Flat, content-redacted node produced by the bounded macOS `AXWebArea` walker.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RawWebNode {
    pub parent_idx: Option<usize>,
    pub element_hash: u64,
    pub role: String,
    pub subrole: Option<String>,
    pub heading_level: u8,
    pub is_protected: bool,
    pub focused: bool,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub pressed: bool,
    pub is_modal: bool,
    /// 0 = Off, 1 = Polite, 2 = Assertive.
    pub live_politeness: u8,
    pub row_index: u32,
    pub col_index: u32,
    pub row_span: u16,
    pub col_span: u16,
    pub row_count: u32,
    pub col_count: u32,
    pub dom_id: Option<String>,
    pub url: Option<String>,
    pub name: Option<String>,
    pub value: Option<String>,
}

/// Map a macOS AX role/subrole pair to `allaloud_core::Role`.
pub fn map_ax_web_role(
    role: &str,
    subrole: Option<&str>,
    heading_level: u8,
    url: Option<String>,
) -> Role {
    match role {
        "AXWebArea" => Role::Document,
        "AXHeading" => Role::Heading {
            level: u32::from(heading_level.clamp(1, 6)),
        },
        "AXLink" => Role::Link { href: url },
        "AXButton" => Role::Button,
        "AXCheckBox" => Role::CheckBox,
        "AXRadioButton" => Role::RadioButton,
        "AXTextField" | "AXTextArea" | "AXSearchField" => Role::Edit,
        "AXComboBox" | "AXPopUpButton" => Role::ComboBox,
        "AXList" => Role::List,
        "AXStaticText" => Role::Text,
        "AXImage" => Role::Image,
        "AXTable" | "AXGrid" => Role::Table,
        "AXRow" => Role::TableRow,
        "AXCell" | "AXColumnHeader" | "AXRowHeader" => Role::TableCell,
        "AXDialog" | "AXSheet" | "AXWebDialog" => Role::Dialog,
        "AXMenu" | "AXMenuBar" => Role::MenuBar,
        "AXMenuItem" => Role::MenuItem,
        "AXOutline" => Role::Tree,
        "AXOutlineRow" => Role::TreeItem,
        "AXTabGroup" => Role::TabList,
        "AXTab" => Role::Tab,
        "AXGroup" => match subrole {
            Some("AXLandmarkMain") => Role::Landmark {
                landmark_type: "main".into(),
            },
            Some("AXLandmarkNavigation") => Role::Landmark {
                landmark_type: "navigation".into(),
            },
            Some("AXLandmarkBanner") => Role::Landmark {
                landmark_type: "banner".into(),
            },
            Some("AXLandmarkContentInfo") => Role::Landmark {
                landmark_type: "contentinfo".into(),
            },
            Some("AXLandmarkSearch") => Role::Landmark {
                landmark_type: "search".into(),
            },
            Some("AXLandmarkRegion") => Role::Landmark {
                landmark_type: "region".into(),
            },
            Some("AXLandmarkComplementary") => Role::Landmark {
                landmark_type: "complementary".into(),
            },
            Some("AXDocumentNote" | "AXDocumentArticle") => Role::Paragraph,
            Some("AXListItem") => Role::ListItem,
            Some("AXApplicationDialog" | "AXWebDialog") => Role::Dialog,
            Some("AXApplicationAlertDialog") => Role::AlertDialog,
            _ => Role::Group,
        },
        _ => match subrole {
            Some("AXListItem") => Role::ListItem,
            Some("AXSecureTextField") => Role::Edit,
            Some("AXApplicationDialog" | "AXWebDialog") => Role::Dialog,
            Some("AXApplicationAlertDialog") => Role::AlertDialog,
            _ => Role::Generic,
        },
    }
}

/// Convert flat `RawWebNode` records from a verified `AXWebArea` into an
/// `allaloud_core::AomNode` tree suitable for `VirtualBuffer::from_aom`.
pub fn build_web_aom(nodes: &[RawWebNode], window_title: Option<&str>) -> AomNode {
    if nodes.is_empty() {
        let mut root = AomNode::new(0, Role::Document);
        if let Some(title) = window_title {
            if !title.is_empty() {
                root.name = Some(title.to_owned());
            }
        }
        return root;
    }

    let mut built: Vec<Option<AomNode>> = nodes
        .iter()
        .enumerate()
        .map(|(idx, raw)| {
            let url = if raw.is_protected {
                None
            } else {
                raw.url.clone().filter(|u| !u.trim().is_empty())
            };
            let role = map_ax_web_role(&raw.role, raw.subrole.as_deref(), raw.heading_level, url);
            let mut node = AomNode::new(idx, role);
            node.states = NodeStates {
                focused: raw.focused,
                disabled: !raw.enabled,
                checked: raw.checked,
                selected: raw.selected,
                expanded: raw.expanded,
                pressed: raw.pressed,
                modal: raw.is_modal,
                ..NodeStates::default()
            };
            if raw.is_protected || raw.subrole.as_deref() == Some("AXSecureTextField") {
                node.attributes.insert("password".into(), "true".into());
                // Strictly redact any sensitive content from protected fields.
                node.name = None;
                node.value = None;
                node.text = None;
            } else {
                node.name = raw.name.clone().filter(|s| !s.trim().is_empty());
                node.value = raw.value.clone().filter(|s| !s.is_empty());
                if raw.role == "AXStaticText" {
                    node.text = node.name.clone();
                }
                if let Some(ref dom_id) = raw.dom_id {
                    if !dom_id.trim().is_empty() {
                        node.attributes.insert("id".into(), dom_id.clone());
                        node.attributes.insert("dom_id".into(), dom_id.clone());
                    }
                }
                if raw.role == "AXWebArea" {
                    if let Some(ref u) = raw.url {
                        if !u.trim().is_empty() {
                            node.attributes.insert("url".into(), u.clone());
                        }
                    }
                }
                if raw.live_politeness == 1 {
                    node.attributes.insert("aria-live".into(), "polite".into());
                } else if raw.live_politeness == 2 {
                    node.attributes
                        .insert("aria-live".into(), "assertive".into());
                }
                if raw.role == "AXGrid" {
                    node.attributes.insert("aria_role".into(), "grid".into());
                } else if raw.role == "AXColumnHeader" {
                    node.attributes.insert("tag".into(), "th".into());
                    node.attributes.insert("scope".into(), "col".into());
                    node.attributes
                        .insert("aria_role".into(), "columnheader".into());
                } else if raw.role == "AXRowHeader" {
                    node.attributes.insert("tag".into(), "th".into());
                    node.attributes.insert("scope".into(), "row".into());
                    node.attributes
                        .insert("aria_role".into(), "rowheader".into());
                }
                if raw.row_count > 0 {
                    node.attributes
                        .insert("aria_rowcount".into(), raw.row_count.to_string());
                }
                if raw.col_count > 0 {
                    node.attributes
                        .insert("aria_colcount".into(), raw.col_count.to_string());
                }
                if raw.row_index > 0 {
                    node.attributes
                        .insert("aria_rowindex".into(), raw.row_index.to_string());
                }
                if raw.col_index > 0 {
                    node.attributes
                        .insert("aria_colindex".into(), raw.col_index.to_string());
                    if matches!(
                        raw.role.as_str(),
                        "AXCell" | "AXColumnHeader" | "AXRowHeader"
                    ) {
                        node.attributes
                            .insert("grid_col".into(), raw.col_index.to_string());
                    }
                }
                if raw.row_span > 1 {
                    node.attributes
                        .insert("row_span".into(), raw.row_span.to_string());
                }
                if raw.col_span > 1 {
                    node.attributes
                        .insert("col_span".into(), raw.col_span.to_string());
                }
            }
            if raw.element_hash != 0 {
                node.attributes
                    .insert("macos_element_hash".into(), raw.element_hash.to_string());
            }
            Some(node)
        })
        .collect();

    // Attach children in reverse index order so child subtrees are complete
    // before attaching to their parent (guarantees valid tree without cloning).
    for idx in (1..nodes.len()).rev() {
        let parent_idx = nodes
            .get(idx)
            .and_then(|n| n.parent_idx)
            .filter(|&p| p < idx)
            .unwrap_or(0);
        if let Some(child) = built.get_mut(idx).and_then(Option::take) {
            if let Some(Some(parent)) = built.get_mut(parent_idx) {
                parent.children.push(child);
            }
        }
    }

    // Reverse children vectors back to document order.
    fn reverse_children(node: &mut AomNode) {
        node.children.reverse();
        for c in &mut node.children {
            reverse_children(c);
        }
    }

    let mut root = built
        .first_mut()
        .and_then(Option::take)
        .unwrap_or_else(|| AomNode::new(0, Role::Document));
    reverse_children(&mut root);
    if root.name.is_none() {
        if let Some(title) = window_title {
            if !title.is_empty() {
                root.name = Some(title.to_owned());
            }
        }
    }
    root
}

/// Extract non-protected ARIA live regions (`polite` and `assertive`) from a
/// walked `RawWebNode` slice, aggregating descendant text safely.
pub fn extract_web_live_regions(nodes: &[RawWebNode]) -> Vec<LiveRegionEvent> {
    let mut out = Vec::new();
    for (idx, raw) in nodes.iter().enumerate() {
        if raw.is_protected || raw.live_politeness == 0 {
            continue;
        }
        let politeness = if raw.live_politeness >= 2 {
            Politeness::Assertive
        } else {
            Politeness::Polite
        };
        let mut parts: Vec<&str> = Vec::new();
        if let Some(ref v) = raw.value {
            let t = v.trim();
            if !t.is_empty() {
                parts.push(t);
            }
        }
        if let Some(ref n) = raw.name {
            let t = n.trim();
            if !t.is_empty() && !parts.contains(&t) {
                parts.push(t);
            }
        }
        // Collect immediate or nested non-protected static text descendants.
        for (cidx, cand) in nodes.iter().enumerate().skip(idx + 1) {
            if cand.is_protected {
                continue;
            }
            if is_descendant_of(nodes, cidx, idx) {
                if let Some(ref n) = cand.name {
                    let t = n.trim();
                    if !t.is_empty() && !parts.contains(&t) {
                        parts.push(t);
                    }
                }
            }
        }
        let text = parts.join(" ");
        if text.trim().is_empty() {
            continue;
        }
        let region_id = raw
            .dom_id
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("ax-live-{:x}", raw.element_hash));
        let mut ev = LiveRegionEvent::new(text, politeness);
        ev.region_id = Some(region_id);
        out.push(ev);
    }
    out
}

fn is_descendant_of(nodes: &[RawWebNode], mut idx: usize, ancestor: usize) -> bool {
    for _ in 0..16 {
        let Some(p) = nodes.get(idx).and_then(|n| n.parent_idx) else {
            return false;
        };
        if p == ancestor {
            return true;
        }
        if p >= idx {
            return false;
        }
        idx = p;
    }
    false
}

/// Return all open non-protected web modal dialogs in document/nesting order
/// `(dialog_id, title)` (outermost first, innermost active dialog last).
pub fn find_active_web_dialogs(nodes: &[RawWebNode]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (idx, raw) in nodes.iter().enumerate() {
        if raw.is_protected {
            continue;
        }
        let is_dlg = raw.is_modal
            || matches!(raw.role.as_str(), "AXDialog" | "AXWebDialog" | "AXSheet")
            || matches!(
                raw.subrole.as_deref(),
                Some("AXApplicationDialog" | "AXWebDialog" | "AXApplicationAlertDialog")
            );
        if !is_dlg {
            continue;
        }
        let title = raw
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                for (cidx, cand) in nodes.iter().enumerate().skip(idx + 1) {
                    if !cand.is_protected
                        && cand.role == "AXHeading"
                        && is_descendant_of(nodes, cidx, idx)
                    {
                        if let Some(ref heading) = cand.name {
                            if !heading.trim().is_empty() {
                                return Some(heading.trim().to_owned());
                            }
                        }
                    }
                }
                None
            })
            .unwrap_or_else(|| "Dialog".to_owned());
        let id = raw
            .dom_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("ax-dlg-{:x}-{idx}", raw.element_hash));
        out.push((id, title));
    }
    out
}

/// Find the title (if any) of the innermost open non-protected web modal dialog in `nodes`.
pub fn find_active_web_dialog(nodes: &[RawWebNode]) -> Option<String> {
    find_active_web_dialogs(nodes).pop().map(|(_, title)| title)
}

/// Summary of a structured web-navigation verification pass over an `AomNode`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WebNavSummary {
    pub node_count: usize,
    pub heading_announcements: usize,
    pub link_announcements: usize,
    pub form_announcements: usize,
    pub line_announcements: usize,
    pub say_all_announcements: usize,
    pub entered_forms_mode: bool,
    pub exited_forms_mode: bool,
    pub protected_redacted: bool,
}

/// Count total nodes in an AOM tree.
pub fn count_aom_nodes(root: &AomNode) -> usize {
    1 + root.children.iter().map(count_aom_nodes).sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use allaloud_core::event::{AccessibilityEvent, FocusEvent};
    use allaloud_core::input::{Key, KeyEvent, Modifiers};
    use allaloud_core::speech::SpeechOutput;
    use allaloud_core::{ScreenReaderEngine, VirtualBuffer, VirtualCursor};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<String>>>);

    impl SpeechOutput for Capture {
        fn speak(&mut self, text: &str, _interrupt: bool) {
            if let Ok(mut v) = self.0.lock() {
                v.push(text.to_owned());
            }
        }
        fn stop(&mut self) {}
    }

    impl Capture {
        fn take(&self) -> String {
            self.0
                .lock()
                .map(|mut v| std::mem::take(&mut *v).join(" | "))
                .unwrap_or_default()
        }
    }

    fn synthetic_safari_nodes() -> Vec<RawWebNode> {
        vec![
            RawWebNode {
                parent_idx: None,
                element_hash: 1,
                role: "AXWebArea".into(),
                enabled: true,
                name: Some("AllAloud Synthetic Web Fixture".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 2,
                role: "AXHeading".into(),
                heading_level: 1,
                enabled: true,
                name: Some("AllAloud Heading One".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 3,
                role: "AXStaticText".into(),
                enabled: true,
                name: Some("Alpha beta paragraph.".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 4,
                role: "AXLink".into(),
                enabled: true,
                url: Some("#section-two".into()),
                name: Some("Jump to Section Two".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 5,
                role: "AXTextField".into(),
                enabled: true,
                name: Some("Synthetic Note".into()),
                value: Some("Browser edit text".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 6,
                role: "AXTextField".into(),
                subrole: Some("AXSecureTextField".into()),
                is_protected: true,
                enabled: true,
                name: Some("Secret Password Label".into()),
                value: Some("super-secret-value".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 7,
                role: "AXButton".into(),
                enabled: true,
                name: Some("Submit Synthetic Form".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 8,
                role: "AXHeading".into(),
                heading_level: 2,
                enabled: true,
                name: Some("Section Two".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 9,
                role: "AXGroup".into(),
                subrole: Some("AXApplicationStatus".into()),
                enabled: true,
                live_politeness: 1,
                dom_id: Some("polite-status".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(8),
                element_hash: 10,
                role: "AXStaticText".into(),
                enabled: true,
                name: Some("Polite update #1".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 11,
                role: "AXGroup".into(),
                subrole: Some("AXApplicationDialog".into()),
                is_modal: true,
                enabled: true,
                name: Some("Synthetic Confirmation Dialog".into()),
                ..RawWebNode::default()
            },
        ]
    }

    #[test]
    fn safari_web_tree_supports_browse_navigation_mode_transitions_live_regions_and_redacts_passwords(
    ) {
        let nodes = synthetic_safari_nodes();
        let aom = build_web_aom(&nodes, Some("Fallback Title"));
        assert_eq!(count_aom_nodes(&aom), 11);

        let live = extract_web_live_regions(&nodes);
        assert_eq!(live.len(), 1);
        assert_eq!(
            live.first().map(|e| (e.politeness, e.text.as_str())),
            Some((Politeness::Polite, "Polite update #1"))
        );
        assert_eq!(
            find_active_web_dialog(&nodes).as_deref(),
            Some("Synthetic Confirmation Dialog")
        );

        let speech = Capture::default();
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&aom)),
            Box::new(speech.clone()),
        );
        engine.app_mode = allaloud_core::engine::AppMode::VirtualBuffer;
        speech.take();

        // 1. Heading navigation (H) reaches headings in document order.
        let mut h = KeyEvent::new(Key::Alpha('H'), Modifiers::none(), true);
        h.time_ms = 1000;
        engine.handle_key_event(&h);
        let h_spoken = speech.take();
        assert!(
            h_spoken.contains("Section Two") || h_spoken.contains("AllAloud Heading One"),
            "expected heading announcement, got: {h_spoken}"
        );

        // 2. Link navigation (U) reaches link.
        let mut u = KeyEvent::new(Key::Alpha('U'), Modifiers::none(), true);
        u.time_ms = 2000;
        engine.handle_key_event(&u);
        let link_spoken = speech.take();
        assert!(
            link_spoken.contains("Jump to Section Two") || link_spoken.contains("link"),
            "expected link announcement, got: {link_spoken}"
        );

        // 3. Form navigation (F) reaches Synthetic Note edit field and NEVER leaks secret value.
        let mut f = KeyEvent::new(Key::Alpha('F'), Modifiers::none(), true);
        f.time_ms = 3000;
        engine.handle_key_event(&f);
        let form_spoken = speech.take();
        assert!(
            form_spoken.contains("Synthetic Note") || form_spoken.contains("Edit"),
            "expected form control announcement, got: {form_spoken}"
        );
        assert!(!form_spoken.contains("super-secret-value"));
        assert!(!form_spoken.contains("Secret Password Label"));

        // 4. Enter transitions to forms mode on the edit field; Escape returns to browse mode.
        let mut enter = KeyEvent::new(Key::Enter, Modifiers::none(), true);
        enter.time_ms = 4000;
        engine.handle_key_event(&enter);
        assert!(engine.forms_mode, "expected forms_mode after Enter on Edit");
        speech.take();

        let mut esc = KeyEvent::new(Key::Escape, Modifiers::none(), true);
        esc.time_ms = 5000;
        engine.handle_key_event(&esc);
        assert!(
            !engine.forms_mode,
            "expected browse mode after Escape from forms mode"
        );

        // 5. Verify password node in AOM tree has zero sensitive strings.
        let pw_node = aom.children.iter().find(|n| n.id == 5);
        assert!(pw_node.is_some());
        if let Some(pw) = pw_node {
            assert_eq!(pw.name, None);
            assert_eq!(pw.value, None);
            assert_eq!(
                pw.attributes.get("password").map(String::as_str),
                Some("true")
            );
        }

        // 6. Focus loss invalidates stale buffer cleanly.
        let mut cleared = FocusEvent::new(Role::Generic);
        cleared.content_denied = true;
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(cleared));
        let cleared_spoken = speech.take();
        assert!(!cleared_spoken.contains("super-secret-value"));
    }

    #[test]
    fn ax_table_metadata_propagates_headers_spans_and_virtualized_counts() {
        let nodes = vec![
            RawWebNode {
                parent_idx: None,
                element_hash: 1,
                role: "AXWebArea".into(),
                enabled: true,
                name: Some("Table Test".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(0),
                element_hash: 2,
                role: "AXTable".into(),
                enabled: true,
                row_count: 100,
                col_count: 3,
                name: Some("Scores".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(1),
                element_hash: 3,
                role: "AXRow".into(),
                enabled: true,
                row_index: 1,
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(2),
                element_hash: 4,
                role: "AXColumnHeader".into(),
                enabled: true,
                row_index: 1,
                col_index: 1,
                row_span: 1,
                col_span: 1,
                name: Some("Player".into()),
                ..RawWebNode::default()
            },
            RawWebNode {
                parent_idx: Some(2),
                element_hash: 5,
                role: "AXColumnHeader".into(),
                enabled: true,
                row_index: 1,
                col_index: 2,
                row_span: 1,
                col_span: 2,
                name: Some("Totals".into()),
                ..RawWebNode::default()
            },
        ];
        let aom = build_web_aom(&nodes, None);
        let buf = VirtualBuffer::from_aom(&aom);
        let mut cur = VirtualCursor::new(buf);
        let entry = cur.move_next_table().unwrap_or_default();
        assert!(entry.contains("3 columns and 100 rows"), "{entry}");
        let next = cur.move_table_cell_right().unwrap_or_default();
        assert!(
            next.contains("Totals") && next.contains("Spans 2 columns"),
            "{next}"
        );
    }
}
