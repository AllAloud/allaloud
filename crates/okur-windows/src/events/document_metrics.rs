//! Independent diagnostics of already-acquired legacy document payloads.
//! Not an admission estimator or a DOC-P01 transport. No additional provider
//! reads, document copies, content logging, or change to the runtime budget.

use okur_core::aom::{AomNode, Role, TextFormatting};
use okur_core::AccessibilityEvent;
use okur_runtime::EventSink;
use std::mem::size_of;
use std::time::Instant;

// The existing UIA snapshot walk is depth-limited at 256. Allow the root
// plus that many levels, but never grow diagnostic scratch without bound.
// An unexpectedly deeper legacy tree is explicitly unmeasured.
const MAX_MEASURE_DEPTH: usize = 257;
// Independent reproduction of the accepted baseline's conservative charges.
// The runtime's own admission counter remains authoritative.
const BASELINE_ALLOCATION_OVERHEAD: usize = 32;

#[derive(Debug, Default, PartialEq, Eq)]
struct PayloadMetrics {
    nodes: usize,
    tree_depth: usize,
    string_capacity_bytes: usize,
    child_capacity_bytes: usize,
    conservative_map_bytes: usize,
    allocation_count: usize,
    conservative_heap_bytes: usize,
}

impl PayloadMetrics {
    fn allocation(&mut self, capacity: usize) -> Option<()> {
        if capacity != 0 {
            self.allocation_count = self.allocation_count.checked_add(1)?;
            self.conservative_heap_bytes = self
                .conservative_heap_bytes
                .checked_add(capacity.checked_add(BASELINE_ALLOCATION_OVERHEAD)?)?;
        }
        Some(())
    }

    fn string(&mut self, string: &String) -> Option<()> {
        self.string_capacity_bytes = self.string_capacity_bytes.checked_add(string.capacity())?;
        self.allocation(string.capacity())
    }

    fn optional_string(&mut self, string: &Option<String>) -> Option<()> {
        if let Some(string) = string {
            self.string(string)?;
        }
        Some(())
    }

    fn node(&mut self, node: &AomNode, depth: usize) -> Option<()> {
        let AomNode {
            id: _,
            role,
            name,
            value,
            text,
            formatting,
            level: _,
            value_min: _,
            value_max: _,
            value_now: _,
            children,
            states: _,
            attributes,
        } = node;
        self.nodes = self.nodes.checked_add(1)?;
        self.tree_depth = self.tree_depth.max(depth);
        self.optional_string(name)?;
        self.optional_string(value)?;
        self.optional_string(text)?;
        match role {
            Role::Link { href } => self.optional_string(href)?,
            Role::Landmark { landmark_type } => self.string(landmark_type)?,
            _ => {}
        }
        if let Some(TextFormatting {
            font_family,
            alignment,
            font_size_pt: _,
            bold: _,
            italic: _,
            underline: _,
            strikeout: _,
            superscript: _,
            subscript: _,
            color: _,
            background: _,
        }) = formatting
        {
            self.optional_string(font_family)?;
            self.optional_string(alignment)?;
        }
        let children_bytes = children.capacity().checked_mul(size_of::<AomNode>())?;
        self.child_capacity_bytes = self.child_capacity_bytes.checked_add(children_bytes)?;
        self.allocation(children_bytes)?;
        // Raw HashMap buckets are not exposed by std. This is the baseline
        // accounting convention, not a measured allocator size.
        let map_bytes = attributes
            .capacity()
            .checked_mul(2)?
            .checked_mul(size_of::<(String, String)>() + 16)?;
        self.conservative_map_bytes = self.conservative_map_bytes.checked_add(map_bytes)?;
        self.allocation(map_bytes)?;
        for (key, value) in attributes {
            self.string(key)?;
            self.string(value)?;
        }
        Some(())
    }

    fn document(title: &String, root: &AomNode) -> Option<Self> {
        let mut stats = Self::default();
        stats.string(title)?;
        // One iterator per ancestor; memory does not scale with width.
        let mut stack = Vec::with_capacity(MAX_MEASURE_DEPTH);
        stack.push(std::slice::from_ref(root).iter());
        while let Some(level) = stack.last_mut() {
            let Some(node) = level.next() else {
                stack.pop();
                continue;
            };
            let depth = stack.len();
            stats.node(node, depth)?;
            if !node.children.is_empty() {
                if depth >= MAX_MEASURE_DEPTH {
                    return None;
                }
                stack.push(node.children.iter());
            }
        }
        Some(stats)
    }
}

/// Record content-free independent measurements for legacy DOC-P01
/// reproduction. The queue samples bracket admission and are not atomic with
/// reservation. The actual private QueuedEvent envelope and rejection-time
/// charge must be measured by the shared runtime, not guessed here.
pub(super) fn publish(
    sender: &EventSink,
    title: String,
    root: AomNode,
    scope: u64,
    phase: &'static str,
) -> bool {
    let event = AccessibilityEvent::DocumentLoaded { title, root };
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return sender.send_scoped(event, Some(scope));
    }
    let clock = Instant::now();
    let stats = match &event {
        AccessibilityEvent::DocumentLoaded { title, root } => PayloadMetrics::document(title, root),
        _ => None,
    };
    let measurement_us = clock.elapsed().as_micros();
    let before = sender.ingress_bytes();
    if let Some(stats) = &stats {
        tracing::debug!(
            phase,
            scope,
            nodes = stats.nodes,
            tree_depth = stats.tree_depth,
            baseline_counter_depth = stats.tree_depth.saturating_add(1),
            string_capacity_bytes = stats.string_capacity_bytes,
            child_capacity_bytes = stats.child_capacity_bytes,
            conservative_map_bytes = stats.conservative_map_bytes,
            allocation_count = stats.allocation_count,
            conservative_heap_bytes = stats.conservative_heap_bytes,
            legacy_event_inline_bytes = size_of::<AccessibilityEvent>(),
            ?before,
            measurement_us,
            "DOC-P01 native document before admission"
        );
    } else {
        tracing::debug!(
            phase,
            scope,
            ?before,
            measurement_us,
            "DOC-P01 native document measurement unavailable"
        );
    }
    let admission_clock = Instant::now();
    let admission = sender.send_typed(event, Some(scope));
    let after = sender.ingress_bytes();
    tracing::debug!(
        phase,
        scope,
        ?admission,
        ?before,
        ?after,
        admission_us = admission_clock.elapsed().as_micros(),
        "DOC-P01 native document admission result"
    );
    admission.legacy_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_nested_depth_and_retained_capacity_not_text_length() {
        let mut root = AomNode::new(0, Role::Document);
        let mut child = AomNode::new(1, Role::Text);
        child.text = Some(String::with_capacity(200));
        root.children = Vec::with_capacity(4);
        root.children.push(child);
        let title = String::with_capacity(20);
        let stats = PayloadMetrics::document(&title, &root);
        assert!(stats.is_some_and(|s| {
            s.nodes == 2
                && s.tree_depth == 2
                && s.string_capacity_bytes == 220
                && s.child_capacity_bytes == 4 * size_of::<AomNode>()
                && s.allocation_count == 3
                && s.conservative_heap_bytes
                    == 220 + 4 * size_of::<AomNode>() + 3 * BASELINE_ALLOCATION_OVERHEAD
        }));
    }

    #[test]
    fn measurement_continues_past_legacy_event_byte_limit() {
        let mut root = AomNode::new(0, Role::Text);
        root.text = Some(String::with_capacity(5 * 1024 * 1024));
        let stats = PayloadMetrics::document(&String::new(), &root);
        assert!(stats.is_some_and(|s| s.conservative_heap_bytes > 4 * 1024 * 1024));
    }
}
