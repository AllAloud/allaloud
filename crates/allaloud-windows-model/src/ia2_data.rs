//! Historical IA2 snapshot wire schema, kept independent of the live provider.
//! Moved from the MIT-licensed AllAloud vendor extension in crates/xa11y/xa11y-windows/src/ia2.rs.
//! No native calls, no COM bindings. See crates/xa11y/LICENSE.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Embedded object character in captured hypertext.
pub const EMBEDDED_OBJECT_CHAR: char = '\u{FFFC}';

/// Selected IA2 roles (`AccessibleRole.idl`); MSAA roles are used for everything else.
pub mod roles {
    pub const IA2_ROLE_CAPTION: i32 = 0x402;
    pub const IA2_ROLE_FOOTER: i32 = 0x40E;
    pub const IA2_ROLE_FORM: i32 = 0x410;
    pub const IA2_ROLE_HEADER: i32 = 0x413;
    pub const IA2_ROLE_HEADING: i32 = 0x414;
    pub const IA2_ROLE_LABEL: i32 = 0x419;
    pub const IA2_ROLE_PARAGRAPH: i32 = 0x41E;
    pub const IA2_ROLE_SECTION: i32 = 0x424;
    pub const IA2_ROLE_TOGGLE_BUTTON: i32 = 0x42A;
    pub const IA2_ROLE_COMPLEMENTARY_CONTENT: i32 = 0x42C;
    pub const IA2_ROLE_LANDMARK: i32 = 0x42D;
    pub const IA2_ROLE_CONTENT_DELETION: i32 = 0x42F;
    pub const IA2_ROLE_CONTENT_INSERTION: i32 = 0x430;
    pub const IA2_ROLE_BLOCK_QUOTE: i32 = 0x431;
    pub const IA2_ROLE_MARK: i32 = 0x432;
}

/// Selected MSAA states (`oleacc.h`).
pub mod msaa_states {
    pub const STATE_SYSTEM_UNAVAILABLE: u32 = 0x1;
    pub const STATE_SYSTEM_SELECTED: u32 = 0x2;
    pub const STATE_SYSTEM_FOCUSED: u32 = 0x4;
    pub const STATE_SYSTEM_PRESSED: u32 = 0x8;
    pub const STATE_SYSTEM_CHECKED: u32 = 0x10;
    pub const STATE_SYSTEM_MIXED: u32 = 0x20;
    pub const STATE_SYSTEM_READONLY: u32 = 0x40;
    pub const STATE_SYSTEM_EXPANDED: u32 = 0x200;
    pub const STATE_SYSTEM_COLLAPSED: u32 = 0x400;
    /// A document still loading (Chromium's, until its page has loaded).
    pub const STATE_SYSTEM_BUSY: u32 = 0x800;
    pub const STATE_SYSTEM_INVISIBLE: u32 = 0x8000;
    pub const STATE_SYSTEM_OFFSCREEN: u32 = 0x10000;
    pub const STATE_SYSTEM_FOCUSABLE: u32 = 0x100000;
    /// A visited link.
    pub const STATE_SYSTEM_TRAVERSED: u32 = 0x800000;
    pub const STATE_SYSTEM_LINKED: u32 = 0x400000;
    pub const STATE_SYSTEM_PROTECTED: u32 = 0x20000000;
}

/// One accessible object as exposed through MSAA + IA2.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ia2Node {
    /// MSAA role (`ROLE_SYSTEM_*`), when reported as a number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msaa_role: Option<i32>,
    /// MSAA role, when reported as a string (custom roles).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msaa_role_name: Option<String>,
    /// IA2 role (`IA2_ROLE_*` or an MSAA role number).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ia2_role: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// MSAA's default action (`accDefaultAction`): Chromium's "click" for an element with a
    /// click handler, "click ancestor" inside one, which JAWS may call "clickable".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_action: Option<String>,
    /// A range control's limits (`IAccessibleValue`): a slider's or spin button's minimum and
    /// maximum, which JAWS may say after its value ("min 0 max 300").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_max: Option<f64>,
    /// MSAA state bits (`STATE_SYSTEM_*`).
    pub msaa_states: u32,
    /// IA2 state bits (`IA2_STATE_*`).
    pub ia2_states: i32,
    /// `IAccessible2::uniqueID`: identifies the live object within its window, where
    /// `accChild` on the document resolves it again (focus, default action).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique_id: Option<i32>,
    /// Parsed IA2 object attributes (`tag`, `display`, `xml-roles`, `level`, …).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, String>,
    /// IA2 group position: `[level, similar_items_in_group, position_in_group]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_position: Option<[i32; 3]>,
    /// Hypertext: the object's text, with [`EMBEDDED_OBJECT_CHAR`] for each embedded child.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Rendered line ranges within `text`, as `[start, end)` offsets in UTF-16 code units
    /// (`IAccessibleText::textAtOffset` with `IA2_TEXT_BOUNDARY_LINE`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<[i32; 2]>,
    /// Text formatting runs within `text` (`IAccessibleText::attributes`), keeping the font
    /// attributes JAWS reports with Say Font: family, size, weight, style, underline and
    /// line-through.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_runs: Vec<Ia2TextRun>,
    /// IA2 relations (`IAccessible2::relations`): each relation's type (`flowsTo`,
    /// `labelledBy`, ...) and its targets' uniqueIDs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub relations: BTreeMap<String, Vec<i32>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Ia2Node>,
}

impl Ia2Node {
    /// Total number of nodes in this subtree, including `self`.
    pub fn node_count(&self) -> usize {
        1 + self.children.iter().map(Ia2Node::node_count).sum::<usize>()
    }
}

/// A run of text with one formatting, as `[start, end)` UTF-16 offsets into the hypertext.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ia2TextRun {
    pub start: i32,
    pub end: i32,
    pub attributes: BTreeMap<String, String>,
}

/// Do not acquire native content when the protection state is absent or protected.
/// This checks admission only, not the trustworthiness of a third-party provider.
pub fn allows_content(state: Option<u32>) -> bool {
    state.is_some_and(|bits| bits & msaa_states::STATE_SYSTEM_PROTECTED == 0)
}

/// Application-owned capture limits. Counts are consumed before allocating or
/// requesting content; a limit violation must abort publication, never silently
/// truncate an authoritative subtree.
#[derive(Debug, Clone, Copy)]
pub struct CaptureBudget {
    nodes_left: usize,
    units_left: usize,
}
impl CaptureBudget {
    pub const fn new(nodes: usize, units: usize) -> Self {
        Self {
            nodes_left: nodes,
            units_left: units,
        }
    }
    pub const fn nodes_left(&self) -> usize {
        self.nodes_left
    }
    pub fn take_node(&mut self) -> bool {
        match self.nodes_left.checked_sub(1) {
            Some(left) => {
                self.nodes_left = left;
                true
            }
            None => false,
        }
    }
    pub fn take_units(&mut self, count: usize) -> bool {
        match self.units_left.checked_sub(count) {
            Some(left) => {
                self.units_left = left;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    #[test]
    fn budget_exhaustion_never_underflows_or_claims_success() {
        let mut budget = CaptureBudget::new(1, 3);
        assert!(budget.take_node());
        assert_eq!(budget.nodes_left(), 0);
        assert!(!budget.take_node());
        assert!(!budget.take_units(4));
        assert!(budget.take_units(3));
        assert!(!budget.take_units(1));
    }
    #[test]
    fn protection_is_fail_closed() {
        assert!(!allows_content(None));
        assert!(!allows_content(Some(msaa_states::STATE_SYSTEM_PROTECTED)));
        assert!(!allows_content(Some(
            msaa_states::STATE_SYSTEM_PROTECTED | msaa_states::STATE_SYSTEM_FOCUSED
        )));
        assert!(allows_content(Some(msaa_states::STATE_SYSTEM_FOCUSED)));
    }
}
