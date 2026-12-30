//! Bounded incremental accessibility-tree synchronization, stable document
//! identity tracking, cursor-anchor preservation, causal live-region
//! deduplication, and nested modal dialog focus restoration.
//!
//! Neutral runtime module: zero OS APIs, zero platform `cfg`, zero panics.

use std::collections::HashMap;

use allaloud_core::aom::{AomNode, Role};
use allaloud_core::event::{LiveRegionEvent, Politeness};
use allaloud_core::VirtualCursor;

use crate::lifecycle::AppIdentity;

/// Maximum nodes retained in the cached AOM snapshot for incremental subtree
/// patching. Documents above this threshold still work via safe full-rebuild.
pub const MAX_CACHED_DOC_NODES: usize = 12_000;

/// Maximum nodes admitted in a single incremental subtree patch before
/// triggering a safe full-rebuild fallback.
pub const MAX_PATCH_NODES: usize = 1_500;

/// Maximum tree depth admitted in a single incremental subtree patch.
pub const MAX_PATCH_DEPTH: usize = 32;

/// Maximum nested modal dialog depth tracked per document.
pub const MAX_MODAL_DEPTH: usize = 8;

/// Maximum tracked live regions before evicting the least-recently-seen entry.
const MAX_TRACKED_LIVE_REGIONS: usize = 64;

/// Burst window (ms) for suppressing duplicate OS notifications emitted for
/// the exact same mutation (`user_action_epoch` unchanged, same text).
pub const CAUSAL_BURST_DEDUP_MS: u64 = 80;

/// Stable document identity across dynamic in-place mutations of the same page,
/// changing whenever the app incarnation, window, normalized URL, or root
/// container changes (tab switch, cross-page navigation, window switch).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DocumentIdentity {
    pub app_pid: u32,
    pub launch_epoch_ms: u64,
    pub window_id: String,
    pub normalized_url: Option<String>,
    pub root_stable_id: Option<String>,
}

impl DocumentIdentity {
    /// Normalize a web URL for document identity comparison: preserve scheme,
    /// authority, path, and query while stripping `#fragment` so in-page hash
    /// jumps keep the same document identity while route/page changes differ.
    pub fn normalize_url(raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let base = match trimmed.split_once('#') {
            Some((prefix, _)) => prefix,
            None => trimmed,
        };
        let base = base.trim();
        (!base.is_empty()).then(|| base.to_owned())
    }

    /// Derive a stable document identity from an app attachment, window
    /// identifier, optional explicit URL, and sanitized root AOM node.
    pub fn from_root(
        app: &AppIdentity,
        window_id: impl Into<String>,
        explicit_url: Option<&str>,
        root: &AomNode,
    ) -> Self {
        let url_attr = explicit_url
            .or_else(|| root.attributes.get("url").map(String::as_str))
            .and_then(Self::normalize_url);
        let root_stable_id = root
            .attributes
            .get("dom_id")
            .or_else(|| root.attributes.get("uia_runtime_id"))
            .or_else(|| root.attributes.get("runtime_id"))
            .or_else(|| root.attributes.get("macos_element_hash"))
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                // Only fall back to root name when neither URL nor native ID exists.
                if url_attr.is_none() {
                    root.name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                } else {
                    None
                }
            });
        Self {
            app_pid: app.pid,
            launch_epoch_ms: app.launch_epoch_ms,
            window_id: window_id.into(),
            normalized_url: url_attr,
            root_stable_id,
        }
    }
}

/// Snapshot of the user's current virtual-browse position so same-document
/// incremental updates or full-rebuild fallbacks restore position cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorAnchor {
    pub stable_dom_id: Option<String>,
    pub native_id: Option<String>,
    pub node_id: Option<usize>,
    pub role: Role,
    pub name: Option<String>,
    pub line_index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorRestoreOutcome {
    ExactIdentity,
    StructuralMatch,
    ClampedToNearestLine,
    EmptyDocument,
}

impl CursorAnchor {
    /// Capture the current non-protected virtual-cursor anchor before updating
    /// the active virtual buffer.
    pub fn capture(cursor: &VirtualCursor) -> Option<Self> {
        let line_index = cursor.current_line_index();
        let node = cursor.current_node()?;
        let protected = node.attributes.get("password").is_some_and(|v| v == "true")
            || node
                .attributes
                .get("content_denied")
                .is_some_and(|v| v == "true");
        if protected {
            return None;
        }
        let stable_dom_id = node
            .attributes
            .get("dom_id")
            .or_else(|| node.attributes.get("id"))
            .cloned()
            .filter(|s| !s.trim().is_empty());
        let native_id = node
            .attributes
            .get("macos_element_hash")
            .or_else(|| node.attributes.get("uia_runtime_id"))
            .or_else(|| node.attributes.get("runtime_id"))
            .cloned()
            .filter(|s| !s.trim().is_empty());
        Some(Self {
            stable_dom_id,
            native_id,
            node_id: Some(node.id),
            role: node.role.clone(),
            name: node.name.clone(),
            line_index,
        })
    }

    /// Restore `cursor` onto the closest surviving equivalent of this anchor
    /// inside a freshly updated `VirtualBuffer`.
    pub fn restore(&self, cursor: &mut VirtualCursor) -> AnchorRestoreOutcome {
        let total_lines = cursor.buffer.lines.len();
        if total_lines == 0 {
            return AnchorRestoreOutcome::EmptyDocument;
        }

        // 1. Exact stable DOM ID or native element identity match (nearest to prior line).
        if self.stable_dom_id.is_some() || self.native_id.is_some() {
            let mut best_line: Option<(usize, usize)> = None;
            for (idx, line) in cursor.buffer.lines.iter().enumerate() {
                let Some(node) = cursor.buffer.node(line.node_id) else {
                    continue;
                };
                let dom_hit = self.stable_dom_id.as_deref().is_some_and(|want| {
                    node.attributes
                        .get("dom_id")
                        .or_else(|| node.attributes.get("id"))
                        .is_some_and(|got| got == want)
                });
                let native_hit = self.native_id.as_deref().is_some_and(|want| {
                    node.attributes
                        .get("macos_element_hash")
                        .or_else(|| node.attributes.get("uia_runtime_id"))
                        .or_else(|| node.attributes.get("runtime_id"))
                        .is_some_and(|got| got == want)
                });
                if dom_hit || native_hit {
                    let dist = idx.abs_diff(self.line_index);
                    if best_line.is_none_or(|(_, d)| dist < d) {
                        best_line = Some((idx, dist));
                    }
                }
            }
            if let Some((idx, _)) = best_line {
                cursor.move_to_line(idx);
                return AnchorRestoreOutcome::ExactIdentity;
            }
        }

        // 2. Structural match by (Role, Name) nearest to the previous line index.
        if let Some(ref want_name) = self.name {
            let mut best_line: Option<(usize, usize)> = None;
            for (idx, line) in cursor.buffer.lines.iter().enumerate() {
                let Some(node) = cursor.buffer.node(line.node_id) else {
                    continue;
                };
                if node.role == self.role && node.name.as_deref() == Some(want_name.as_str()) {
                    let dist = idx.abs_diff(self.line_index);
                    if best_line.is_none_or(|(_, d)| dist < d) {
                        best_line = Some((idx, dist));
                    }
                }
            }
            if let Some((idx, _)) = best_line {
                cursor.move_to_line(idx);
                return AnchorRestoreOutcome::StructuralMatch;
            }
        }

        // 3. Fallback when the anchored node was removed: clamp cleanly to nearest surviving line.
        let clamped = self.line_index.min(total_lines.saturating_sub(1));
        cursor.move_to_line(clamped);
        AnchorRestoreOutcome::ClampedToNearestLine
    }
}

/// Content-free accounting for incremental tree sync, fallbacks, cursor
/// preservation, causal live regions, and modal dialog stack transitions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentSyncMetrics {
    pub incremental_patches_applied: u64,
    pub full_rebuilds: u64,
    pub full_rebuild_fallbacks: u64,
    pub new_documents_loaded: u64,
    pub unchanged_syncs_skipped: u64,
    pub cursor_preserved_exact: u64,
    pub cursor_preserved_structural: u64,
    pub cursor_clamped_on_removal: u64,
    pub causal_live_regions_spoken: u64,
    pub snapshot_live_regions_deduped: u64,
    pub burst_live_regions_deduped: u64,
    pub modal_stack_pushes: u64,
    pub modal_stack_pops: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullSyncAction {
    Unchanged,
    SameDocumentRebuild { doc_revision: u64 },
    NewDocument { doc_revision: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    IdentityMismatch,
    NoCachedTree,
    PatchTooLarge,
    PatchTooDeep,
    TargetMissing,
    TargetAmbiguous,
    ProtectedRejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtreePatchOutcome {
    Patched { doc_revision: u64 },
    FallbackFullRebuild(FallbackReason),
}

/// Count nodes and maximum depth in a candidate AOM tree while stopping early
/// if either bound is exceeded.
fn measure_tree_bounded(
    node: &AomNode,
    depth: usize,
    max_nodes: usize,
    max_depth: usize,
) -> Option<usize> {
    if depth > max_depth || max_nodes == 0 {
        return None;
    }
    let mut total = 1usize;
    for child in &node.children {
        let sub =
            measure_tree_bounded(child, depth + 1, max_nodes.saturating_sub(total), max_depth)?;
        total = total.checked_add(sub)?;
        if total > max_nodes {
            return None;
        }
    }
    Some(total)
}

/// Defense-in-depth redaction for any password or content-denied node before
/// storing into the cached document tree or virtual buffer.
pub fn sanitize_aom_tree(node: &mut AomNode) -> usize {
    let mut redacted = 0usize;
    let is_protected = node.attributes.get("password").is_some_and(|v| v == "true")
        || node
            .attributes
            .get("content_denied")
            .is_some_and(|v| v == "true");
    if is_protected {
        node.name = None;
        node.value = None;
        node.text = None;
        node.attributes.remove("description");
        node.attributes.remove("help");
        node.children.clear();
        return 1;
    }
    for child in &mut node.children {
        redacted = redacted.saturating_add(sanitize_aom_tree(child));
    }
    redacted
}

fn count_attr_matches(node: &AomNode, attr: &str, value: &str) -> usize {
    let mut matches = usize::from(node.attributes.get(attr).is_some_and(|v| v == value));
    for child in &node.children {
        matches = matches.saturating_add(count_attr_matches(child, attr, value));
        if matches > 1 {
            return matches;
        }
    }
    matches
}

fn replace_unique_attr_match(
    node: &mut AomNode,
    attr: &str,
    value: &str,
    replacement: &mut Option<AomNode>,
) -> bool {
    if node.attributes.get(attr).is_some_and(|v| v == value) {
        if let Some(next) = replacement.take() {
            *node = next;
            return true;
        }
        return false;
    }
    for child in &mut node.children {
        if replace_unique_attr_match(child, attr, value, replacement) {
            return true;
        }
    }
    false
}

/// Tracks the active document's identity, bounded cached AOM tree, and
/// revision number for incremental patching and safe full-rebuild fallback.
#[derive(Debug, Default)]
pub struct DocumentSyncTracker {
    identity: Option<DocumentIdentity>,
    cached_tree: Option<AomNode>,
    cached_doc_hash: Option<u64>,
    doc_revision: u64,
    metrics: DocumentSyncMetrics,
}

impl DocumentSyncTracker {
    pub fn identity(&self) -> Option<&DocumentIdentity> {
        self.identity.as_ref()
    }

    pub fn doc_revision(&self) -> u64 {
        self.doc_revision
    }

    pub fn cached_tree(&self) -> Option<&AomNode> {
        self.cached_tree.as_ref()
    }

    pub fn metrics(&self) -> &DocumentSyncMetrics {
        &self.metrics
    }

    pub fn metrics_mut(&mut self) -> &mut DocumentSyncMetrics {
        &mut self.metrics
    }

    /// Clear all cached document identity and tree state (e.g., on app switch,
    /// focus exit to native chrome, permission loss, or protected focus).
    pub fn invalidate(&mut self) {
        self.identity = None;
        self.cached_tree = None;
        self.cached_doc_hash = None;
    }

    /// Record a full document snapshot, classifying whether it is unchanged,
    /// an in-place mutation of the same document (preserve cursor), or a brand
    /// new document/tab/reload (reset cursor and announce title).
    pub fn sync_full_tree(
        &mut self,
        identity: DocumentIdentity,
        doc_hash: u64,
        root: &AomNode,
        force_reload: bool,
    ) -> FullSyncAction {
        let same_doc = !force_reload && self.identity.as_ref() == Some(&identity);
        if same_doc && self.cached_doc_hash == Some(doc_hash) {
            self.metrics.unchanged_syncs_skipped =
                self.metrics.unchanged_syncs_skipped.saturating_add(1);
            return FullSyncAction::Unchanged;
        }

        let mut sanitized = root.clone();
        let _ = sanitize_aom_tree(&mut sanitized);
        let within_cache_bound =
            measure_tree_bounded(&sanitized, 0, MAX_CACHED_DOC_NODES, 64).is_some();

        self.doc_revision = self.doc_revision.saturating_add(1);
        self.identity = Some(identity);
        self.cached_doc_hash = Some(doc_hash);
        self.cached_tree = within_cache_bound.then_some(sanitized);

        if same_doc {
            self.metrics.full_rebuilds = self.metrics.full_rebuilds.saturating_add(1);
            FullSyncAction::SameDocumentRebuild {
                doc_revision: self.doc_revision,
            }
        } else {
            self.metrics.new_documents_loaded = self.metrics.new_documents_loaded.saturating_add(1);
            FullSyncAction::NewDocument {
                doc_revision: self.doc_revision,
            }
        }
    }

    /// Attempt a bounded in-place subtree patch on the cached document tree.
    /// Returns `SubtreePatchOutcome::FallbackFullRebuild` whenever identity,
    /// uniqueness, privacy, or node/depth bounds are not satisfied.
    pub fn apply_subtree_patch(
        &mut self,
        identity: &DocumentIdentity,
        match_attr: &str,
        match_value: &str,
        mut new_subtree: AomNode,
        new_doc_hash: u64,
    ) -> SubtreePatchOutcome {
        if self.identity.as_ref() != Some(identity) {
            self.metrics.full_rebuild_fallbacks =
                self.metrics.full_rebuild_fallbacks.saturating_add(1);
            return SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::IdentityMismatch);
        }
        let Some(ref mut cached) = self.cached_tree else {
            self.metrics.full_rebuild_fallbacks =
                self.metrics.full_rebuild_fallbacks.saturating_add(1);
            return SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::NoCachedTree);
        };
        if new_subtree
            .attributes
            .get("password")
            .is_some_and(|v| v == "true")
            || new_subtree
                .attributes
                .get("content_denied")
                .is_some_and(|v| v == "true")
        {
            self.metrics.full_rebuild_fallbacks =
                self.metrics.full_rebuild_fallbacks.saturating_add(1);
            return SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::ProtectedRejected);
        }
        let _ = sanitize_aom_tree(&mut new_subtree);
        if measure_tree_bounded(&new_subtree, 0, MAX_PATCH_NODES, usize::MAX).is_none() {
            self.metrics.full_rebuild_fallbacks =
                self.metrics.full_rebuild_fallbacks.saturating_add(1);
            return SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::PatchTooLarge);
        }
        if measure_tree_bounded(&new_subtree, 0, MAX_PATCH_NODES, MAX_PATCH_DEPTH).is_none() {
            self.metrics.full_rebuild_fallbacks =
                self.metrics.full_rebuild_fallbacks.saturating_add(1);
            return SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::PatchTooDeep);
        }

        let hits = count_attr_matches(cached, match_attr, match_value);
        if hits == 0 {
            self.metrics.full_rebuild_fallbacks =
                self.metrics.full_rebuild_fallbacks.saturating_add(1);
            return SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::TargetMissing);
        }
        if hits > 1 {
            self.metrics.full_rebuild_fallbacks =
                self.metrics.full_rebuild_fallbacks.saturating_add(1);
            return SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::TargetAmbiguous);
        }

        let mut slot = Some(new_subtree);
        if !replace_unique_attr_match(cached, match_attr, match_value, &mut slot) {
            self.metrics.full_rebuild_fallbacks =
                self.metrics.full_rebuild_fallbacks.saturating_add(1);
            return SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::TargetMissing);
        }

        self.doc_revision = self.doc_revision.saturating_add(1);
        self.cached_doc_hash = Some(new_doc_hash);
        self.metrics.incremental_patches_applied =
            self.metrics.incremental_patches_applied.saturating_add(1);
        SubtreePatchOutcome::Patched {
            doc_revision: self.doc_revision,
        }
    }

    pub fn record_anchor_outcome(&mut self, outcome: AnchorRestoreOutcome) {
        match outcome {
            AnchorRestoreOutcome::ExactIdentity => {
                self.metrics.cursor_preserved_exact =
                    self.metrics.cursor_preserved_exact.saturating_add(1);
            }
            AnchorRestoreOutcome::StructuralMatch => {
                self.metrics.cursor_preserved_structural =
                    self.metrics.cursor_preserved_structural.saturating_add(1);
            }
            AnchorRestoreOutcome::ClampedToNearestLine => {
                self.metrics.cursor_clamped_on_removal =
                    self.metrics.cursor_clamped_on_removal.saturating_add(1);
            }
            AnchorRestoreOutcome::EmptyDocument => {}
        }
    }
}

/// Causality metadata for an incoming ARIA live-region observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveRegionCausality {
    /// Observed while polling/diffing a web document snapshot. Unchanged text
    /// for the same `region_id` MUST NOT repeat.
    SnapshotPoll { doc_revision: u64 },
    /// Observed from a genuine causal event (native `AXLiveRegionChanged`,
    /// `EVENT_OBJECT_LIVEREGIONCHANGED`, or explicit user activation). Equal
    /// text from a genuinely distinct event MUST NOT be lost.
    CausalEvent {
        event_seq: u64,
        user_action_epoch: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LiveRegionRecord {
    last_snapshot_text: String,
    last_spoken_text: String,
    last_spoken_ms: u64,
    last_action_epoch: u64,
    last_event_seq: u64,
    last_seen_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveRegionDecision {
    Emit {
        spoken_text: String,
        interrupt: bool,
    },
    DeduplicatedSnapshot,
    DeduplicatedBurst,
    IgnoredEmptyOrOff,
}

/// Bounded causal live-region deduplicator separating unchanged snapshot polls
/// from genuinely distinct causal events with identical text.
#[derive(Debug, Default)]
pub struct CausalLiveRegionTracker {
    regions: HashMap<String, LiveRegionRecord>,
}

impl CausalLiveRegionTracker {
    pub fn clear(&mut self) {
        self.regions.clear();
    }

    /// Notify the tracker that a snapshot no longer contains text for a region
    /// (cleared to empty), allowing subsequent restoration of the same text to
    /// announce cleanly.
    pub fn mark_region_cleared(&mut self, region_id: &str) {
        if let Some(rec) = self.regions.get_mut(region_id) {
            rec.last_snapshot_text.clear();
        }
    }

    /// Reconcile a full snapshot's set of live-region IDs so any previously
    /// seen region that disappeared or became empty resets its snapshot state.
    pub fn prune_cleared_snapshot_regions(&mut self, active_nonempty_keys: &[String]) {
        for (key, rec) in &mut self.regions {
            if !active_nonempty_keys.iter().any(|k| k == key) {
                rec.last_snapshot_text.clear();
            }
        }
    }

    pub fn evaluate(
        &mut self,
        live: &LiveRegionEvent,
        causality: LiveRegionCausality,
        timestamp_ms: u64,
    ) -> LiveRegionDecision {
        if live.politeness == Politeness::Off {
            return LiveRegionDecision::IgnoredEmptyOrOff;
        }
        let key = live
            .region_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{:?}:default", live.politeness));
        let trimmed = live.text.trim();
        if trimmed.is_empty() {
            self.mark_region_cleared(&key);
            return LiveRegionDecision::IgnoredEmptyOrOff;
        }

        if let Some(rec) = self.regions.get_mut(&key) {
            rec.last_seen_ms = timestamp_ms;
            match causality {
                LiveRegionCausality::SnapshotPoll { .. } => {
                    if rec.last_snapshot_text == trimmed {
                        return LiveRegionDecision::DeduplicatedSnapshot;
                    }
                    rec.last_snapshot_text = trimmed.to_owned();
                    rec.last_spoken_text = trimmed.to_owned();
                    rec.last_spoken_ms = timestamp_ms;
                }
                LiveRegionCausality::CausalEvent {
                    event_seq,
                    user_action_epoch,
                } => {
                    let same_text = rec.last_spoken_text == trimmed;
                    let same_action = rec.last_action_epoch == user_action_epoch;
                    let within_burst =
                        timestamp_ms.saturating_sub(rec.last_spoken_ms) < CAUSAL_BURST_DEDUP_MS;
                    let same_event = event_seq != 0 && rec.last_event_seq == event_seq;
                    // Suppress only duplicate delivery of the same causal mutation
                    // (same text, same user action epoch, within OS double-fire burst,
                    // or exact duplicate event sequence). Equal text triggered by a
                    // new user action or outside the burst window is ALWAYS spoken.
                    if same_text && (same_event || (same_action && within_burst)) {
                        return LiveRegionDecision::DeduplicatedBurst;
                    }
                    rec.last_snapshot_text = trimmed.to_owned();
                    rec.last_spoken_text = trimmed.to_owned();
                    rec.last_spoken_ms = timestamp_ms;
                    rec.last_action_epoch = user_action_epoch;
                    rec.last_event_seq = event_seq;
                }
            }
        } else {
            if self.regions.len() >= MAX_TRACKED_LIVE_REGIONS {
                if let Some(oldest_key) = self
                    .regions
                    .iter()
                    .min_by_key(|(_, r)| r.last_seen_ms)
                    .map(|(k, _)| k.clone())
                {
                    self.regions.remove(&oldest_key);
                }
            }
            let (action_epoch, event_seq) = match causality {
                LiveRegionCausality::SnapshotPoll { .. } => (0, 0),
                LiveRegionCausality::CausalEvent {
                    event_seq,
                    user_action_epoch,
                } => (user_action_epoch, event_seq),
            };
            self.regions.insert(
                key,
                LiveRegionRecord {
                    last_snapshot_text: trimmed.to_owned(),
                    last_spoken_text: trimmed.to_owned(),
                    last_spoken_ms: timestamp_ms,
                    last_action_epoch: action_epoch,
                    last_event_seq: event_seq,
                    last_seen_ms: timestamp_ms,
                },
            );
        }

        let spoken_text = match live.container_name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => format!("{name}, {trimmed}"),
            _ => trimmed.to_owned(),
        };
        let interrupt = live.politeness == Politeness::Assertive;
        LiveRegionDecision::Emit {
            spoken_text,
            interrupt,
        }
    }
}

/// Descriptor for an open non-protected modal dialog in document stack order
/// (outermost dialog first, innermost active dialog last).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalDialogDescriptor {
    pub id: String,
    pub title: String,
}

impl ModalDialogDescriptor {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalDialogFrame {
    pub id: String,
    pub title: String,
    pub return_anchor: Option<CursorAnchor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModalTransition {
    Entered {
        title: String,
        depth: usize,
    },
    ExitedToParent {
        closed_title: String,
        parent_title: String,
        restore_anchor: Option<CursorAnchor>,
    },
    ExitedToPage {
        closed_title: String,
        restore_anchor: Option<CursorAnchor>,
    },
}

impl ModalTransition {
    pub fn announcement(&self) -> String {
        match self {
            Self::Entered { title, depth } => {
                let t = title.trim();
                if t.is_empty() {
                    if *depth > 1 {
                        "Nested dialog opened".to_owned()
                    } else {
                        "Dialog opened".to_owned()
                    }
                } else if *depth > 1 {
                    format!("{t}, nested dialog")
                } else {
                    format!("{t}, dialog")
                }
            }
            Self::ExitedToParent { parent_title, .. } => {
                let p = parent_title.trim();
                if p.is_empty() {
                    "Dialog closed".to_owned()
                } else {
                    format!("Dialog closed, returned to {p}")
                }
            }
            Self::ExitedToPage { .. } => "Dialog closed".to_owned(),
        }
    }
}

/// Bounded nested modal dialog stack preserving return anchors across nested
/// dialogs (`Page -> Dialog A -> Dialog B -> close B -> Dialog A -> close A -> Page`).
#[derive(Debug, Default)]
pub struct ModalDialogStack {
    frames: Vec<ModalDialogFrame>,
}

impl ModalDialogStack {
    pub fn clear(&mut self) {
        self.frames.clear();
    }

    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    pub fn top(&self) -> Option<&ModalDialogFrame> {
        self.frames.last()
    }

    pub fn push(
        &mut self,
        desc: ModalDialogDescriptor,
        return_anchor: Option<CursorAnchor>,
    ) -> Option<ModalTransition> {
        if self.frames.iter().any(|f| f.id == desc.id) {
            return None;
        }
        if self.frames.len() >= MAX_MODAL_DEPTH {
            return None;
        }
        let title = desc.title.trim().to_owned();
        self.frames.push(ModalDialogFrame {
            id: desc.id,
            title: title.clone(),
            return_anchor,
        });
        Some(ModalTransition::Entered {
            title,
            depth: self.frames.len(),
        })
    }

    pub fn pop(&mut self) -> Option<ModalTransition> {
        let popped = self.frames.pop()?;
        if let Some(parent) = self.frames.last() {
            Some(ModalTransition::ExitedToParent {
                closed_title: popped.title,
                parent_title: parent.title.clone(),
                restore_anchor: popped.return_anchor,
            })
        } else {
            Some(ModalTransition::ExitedToPage {
                closed_title: popped.title,
                restore_anchor: popped.return_anchor,
            })
        }
    }

    /// Reconcile the current stack against the ordered list of currently open
    /// dialogs (outermost → innermost), returning the exact pop/push
    /// transitions needed to keep nested modal state coherent.
    pub fn reconcile(
        &mut self,
        open_dialogs: &[ModalDialogDescriptor],
        current_anchor: Option<CursorAnchor>,
    ) -> Vec<ModalTransition> {
        let mut transitions = Vec::new();
        let common = self
            .frames
            .iter()
            .zip(open_dialogs.iter())
            .take_while(|(a, b)| a.id == b.id)
            .count();

        while self.frames.len() > common {
            if let Some(tr) = self.pop() {
                transitions.push(tr);
            } else {
                break;
            }
        }
        for (offset, desc) in open_dialogs.iter().skip(common).enumerate() {
            let anchor = if offset == 0 {
                current_anchor.clone()
            } else {
                None
            };
            if let Some(tr) = self.push(desc.clone(), anchor) {
                transitions.push(tr);
            }
        }
        transitions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use allaloud_core::VirtualBuffer;

    fn sample_app() -> AppIdentity {
        AppIdentity {
            pid: 4242,
            launch_epoch_ms: 999_001,
            app_id: "browser-test".into(),
        }
    }

    fn make_node(id: usize, role: Role, name: &str, dom_id: Option<&str>) -> AomNode {
        let mut n = AomNode::new(id, role);
        n.name = Some(name.to_owned());
        if let Some(d) = dom_id {
            n.attributes.insert("dom_id".into(), d.to_owned());
        }
        n
    }

    fn sample_page(counter_text: &str) -> AomNode {
        let mut root = make_node(1, Role::Document, "Beta Page", Some("doc-root"));
        root.attributes
            .insert("url".into(), "https://example.test/app#section-1".into());
        root.children.push(make_node(
            2,
            Role::Heading { level: 1 },
            "Overview",
            Some("h1-overview"),
        ));
        let mut region = make_node(3, Role::Generic, "Counter Card", Some("counter-region"));
        region
            .children
            .push(make_node(4, Role::Text, counter_text, Some("counter-text")));
        root.children.push(region);
        root.children.push(make_node(
            5,
            Role::Button,
            "Save Settings",
            Some("btn-save"),
        ));
        root
    }

    #[test]
    fn incremental_patch_preserves_cursor_position_and_falls_back_cleanly() {
        let app = sample_app();
        let page1 = sample_page("Count: 0");
        let id1 = DocumentIdentity::from_root(&app, "win-1", None, &page1);
        let mut page1_hash_jump = page1.clone();
        page1_hash_jump
            .attributes
            .insert("url".into(), "https://example.test/app#section-2".into());
        let id_hash_jump = DocumentIdentity::from_root(&app, "win-1", None, &page1_hash_jump);
        assert_eq!(id1, id_hash_jump, "in-page hash change keeps same identity");

        let mut tracker = DocumentSyncTracker::default();
        assert_eq!(
            tracker.sync_full_tree(id1.clone(), 101, &page1, false),
            FullSyncAction::NewDocument { doc_revision: 1 }
        );
        let mut cursor = VirtualCursor::new(VirtualBuffer::from_aom(&page1));
        // Move cursor onto the "Save Settings" button (past top of page).
        let save_line = cursor
            .buffer
            .lines
            .iter()
            .position(|l| l.text.contains("Save Settings"))
            .unwrap_or(0);
        assert!(save_line > 0);
        cursor.move_to_line(save_line);
        let anchor = CursorAnchor::capture(&cursor);
        assert!(anchor.is_some());

        // Patch only counter-region in place.
        let mut patched_region =
            make_node(3, Role::Generic, "Counter Card", Some("counter-region"));
        patched_region
            .children
            .push(make_node(4, Role::Text, "Count: 1", Some("counter-text")));
        let outcome =
            tracker.apply_subtree_patch(&id1, "dom_id", "counter-region", patched_region, 102);
        assert_eq!(outcome, SubtreePatchOutcome::Patched { doc_revision: 2 });

        let updated = tracker
            .cached_tree()
            .cloned()
            .unwrap_or_else(|| sample_page("err"));
        let mut cursor2 = VirtualCursor::new(VirtualBuffer::from_aom(&updated));
        let restored = anchor
            .as_ref()
            .map(|a| a.restore(&mut cursor2))
            .unwrap_or(AnchorRestoreOutcome::EmptyDocument);
        assert_eq!(restored, AnchorRestoreOutcome::ExactIdentity);
        assert!(cursor2.current_line().contains("Save Settings"));

        // Missing target forces safe full-rebuild fallback.
        let missing = tracker.apply_subtree_patch(
            &id1,
            "dom_id",
            "does-not-exist",
            make_node(99, Role::Button, "Ghost", Some("ghost")),
            103,
        );
        assert_eq!(
            missing,
            SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::TargetMissing)
        );

        // Protected patch is strictly refused.
        let mut secret = make_node(88, Role::Edit, "SECRET", Some("counter-region"));
        secret.attributes.insert("password".into(), "true".into());
        let prot = tracker.apply_subtree_patch(&id1, "dom_id", "counter-region", secret, 104);
        assert_eq!(
            prot,
            SubtreePatchOutcome::FallbackFullRebuild(FallbackReason::ProtectedRejected)
        );
    }

    #[test]
    fn causal_live_regions_preserve_distinct_equal_text_and_dedup_polls() {
        let mut tracker = CausalLiveRegionTracker::default();
        let mut polite = LiveRegionEvent::new("Saved", Politeness::Polite);
        polite.region_id = Some("status-bar".into());

        // First causal activation speaks.
        assert_eq!(
            tracker.evaluate(
                &polite,
                LiveRegionCausality::CausalEvent {
                    event_seq: 1,
                    user_action_epoch: 10
                },
                1000
            ),
            LiveRegionDecision::Emit {
                spoken_text: "Saved".into(),
                interrupt: false
            }
        );
        // Same-tick OS duplicate re-fire within 80ms burst with same action epoch dedupes.
        assert_eq!(
            tracker.evaluate(
                &polite,
                LiveRegionCausality::CausalEvent {
                    event_seq: 2,
                    user_action_epoch: 10
                },
                1020
            ),
            LiveRegionDecision::DeduplicatedBurst
        );
        // Unchanged snapshot poll dedupes.
        assert_eq!(
            tracker.evaluate(
                &polite,
                LiveRegionCausality::SnapshotPoll { doc_revision: 1 },
                1500
            ),
            LiveRegionDecision::DeduplicatedSnapshot
        );
        // Second genuinely distinct user click producing identical "Saved" MUST speak!
        assert_eq!(
            tracker.evaluate(
                &polite,
                LiveRegionCausality::CausalEvent {
                    event_seq: 3,
                    user_action_epoch: 11
                },
                1520
            ),
            LiveRegionDecision::Emit {
                spoken_text: "Saved".into(),
                interrupt: false
            }
        );
        // Assertive alert interrupts.
        let mut alert = LiveRegionEvent::new("Connection lost", Politeness::Assertive);
        alert.region_id = Some("alert-banner".into());
        assert_eq!(
            tracker.evaluate(
                &alert,
                LiveRegionCausality::CausalEvent {
                    event_seq: 4,
                    user_action_epoch: 11
                },
                1530
            ),
            LiveRegionDecision::Emit {
                spoken_text: "Connection lost".into(),
                interrupt: true
            }
        );
    }

    #[test]
    fn nested_modal_stack_unwinds_and_restores_anchors_step_by_step() {
        let mut stack = ModalDialogStack::default();
        let page_anchor = CursorAnchor {
            stable_dom_id: Some("btn-open-dialog".into()),
            native_id: None,
            node_id: Some(10),
            role: Role::Button,
            name: Some("Open Settings Dialog".into()),
            line_index: 7,
        };
        let dlg1_anchor = CursorAnchor {
            stable_dom_id: Some("btn-open-nested".into()),
            native_id: None,
            node_id: Some(20),
            role: Role::Button,
            name: Some("Delete Profile".into()),
            line_index: 2,
        };

        let d1 = ModalDialogDescriptor::new("dlg-1", "Settings");
        let d2 = ModalDialogDescriptor::new("dlg-2", "Confirm Delete");

        let t1 = stack.reconcile(std::slice::from_ref(&d1), Some(page_anchor.clone()));
        assert_eq!(t1.len(), 1);
        assert_eq!(
            t1.first().map(ModalTransition::announcement).as_deref(),
            Some("Settings, dialog")
        );

        let t2 = stack.reconcile(&[d1.clone(), d2.clone()], Some(dlg1_anchor.clone()));
        assert_eq!(t2.len(), 1);
        assert_eq!(
            t2.first().map(ModalTransition::announcement).as_deref(),
            Some("Confirm Delete, nested dialog")
        );
        assert_eq!(stack.depth(), 2);

        // Close inner dialog -> returns to Settings with dlg1_anchor.
        let t3 = stack.reconcile(std::slice::from_ref(&d1), None);
        assert_eq!(
            t3,
            vec![ModalTransition::ExitedToParent {
                closed_title: "Confirm Delete".into(),
                parent_title: "Settings".into(),
                restore_anchor: Some(dlg1_anchor),
            }]
        );
        assert_eq!(
            t3.first().map(ModalTransition::announcement).as_deref(),
            Some("Dialog closed, returned to Settings")
        );

        // Close outer dialog -> returns to page with page_anchor.
        let t4 = stack.reconcile(&[], None);
        assert_eq!(
            t4,
            vec![ModalTransition::ExitedToPage {
                closed_title: "Settings".into(),
                restore_anchor: Some(page_anchor),
            }]
        );
        assert_eq!(stack.depth(), 0);
    }
}
