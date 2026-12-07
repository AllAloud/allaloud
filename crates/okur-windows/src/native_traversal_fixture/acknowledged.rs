//! Windows isolated integration for D0-approved W3 259aaee0 accepted-page
//! receipt and native_destination seam. No production authority.
//! Real owned Chromium native projection, not a production permission,
//! arbitrary text/role mapping, full rich AOM, or opaque memory proof.
//! Add as child module of native_traversal_fixture in isolated review ref.
use super::*;
use crate::document_ia2_fixture::{FixtureBrowser, STRUCTURAL_FIELDS};
use crate::document_text_probe::{decode_fixture_utf8, MAX_PROBE_UTF16};
use crate::retained_refetch::{AcquiredRefetch, RefetchStep, WindowsRetainedRefetch};
use okur_core::semantic_contract::{DocumentTextField, FragmentCoordinate, OffsetUnit};
use okur_runtime::events::document_publication::{
    ClosedBlockInstallation, ClosedCoverageStatus, ClosedPageProgress,
    ClosedProviderEndObservation, ClosedRefetchCredit, ClosedRefetchObservation,
    ClosedRefetchRequest, DocumentAcquisitionRequest, DocumentAomHeader, DocumentWindowLookup,
    NativeTraversalCommit,
};
use std::time::Instant;

#[cfg(feature = "native-preview-qualification")]
mod host_preview;
#[cfg(feature = "native-preview-qualification")]
pub use host_preview::qualify_native_reading;

const RICH_PARAGRAPHS: [&str; 3] = [
    "Alpha e\u{301} document",
    "Beta native 😀 text",
    "Gamma final paragraph",
];
const LARGE_PARAGRAPHS: usize = 5000;
const LARGE_FIELD_BYTES: usize = 960;
const ORACLE_NODES: usize = 2 * LARGE_PARAGRAPHS + 1;

// An independent deterministic DOM/source oracle, computed one field at a
// time. Each field is below the approved closed-block field limit, while
// the entire document exceeds the unchanged 4 MiB ingress budget.
fn expected_rich(
    index: usize,
    count: usize,
    storage: &mut [u8; LARGE_FIELD_BYTES],
) -> Result<&str, String> {
    if index >= count {
        return Err("extra rich paragraph".into());
    }
    if count == RICH_PARAGRAPHS.len() {
        return RICH_PARAGRAPHS
            .get(index)
            .copied()
            .ok_or("missing rich paragraph".into());
    }
    if count != LARGE_PARAGRAPHS {
        return Err("unsupported synthetic rich extent".into());
    }
    // Fixed-size ASCII fields permit an exact native UTF-16/UTF-8 oracle.
    // Unique numeric prefix distinguishes same-length neighboring fields.
    for (i, byte) in storage.iter_mut().enumerate() {
        *byte = if i % 12 == 11 {
            b' '
        } else {
            b'a' + (i % 11) as u8
        };
    }
    let mut ordinal = index;
    for digit in storage.iter_mut().take(4).rev() {
        *digit = b'0' + (ordinal % 10) as u8;
        ordinal /= 10;
    }
    if ordinal != 0 {
        return Err("synthetic paragraph ordinal overflow".into());
    }
    *storage.last_mut().ok_or("field storage absent")? = b'z';
    std::str::from_utf8(storage).map_err(failure)
}
type Ancestor = (i32, u64, ObjectRef);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Progress {
    nodes: u64,
    fields: usize,
    bytes: u64,
    pages: usize,
    frames: usize,
    end: bool,
    first_native_ids: [Option<i32>; 3],
}

#[derive(Clone, Copy)]
enum FrameUpdate {
    Enter { depth: usize, ancestor: Ancestor },
    Leave { depth: usize },
}

#[derive(Clone, Copy)]
struct Pending {
    header: DocumentPageHeader,
    record: FixtureIa2Record,
    update: FrameUpdate,
    field_bytes: usize,
    field: bool,
}

struct Projection {
    header: DocumentPageHeader,
    structural: DocumentPageRecord,
    fragment: Option<DocumentPageRecord>,
    aom_header: Option<DocumentAomHeader>,
    bytes: usize,
}

struct ChargedWalk<'a> {
    walker: Option<OwnedWalker<'a>>,
    // Both the active native identity mapping and independent bounded
    // synthetic alias oracle remain charged until this owner drains.
    ancestors: [Option<Ancestor>; DEPTH],
    seen: [i32; ORACLE_NODES],
    token: ObjectToken,
    pending: Option<Pending>,
    progress: &'a Cell<Progress>,
    drained: &'a Cell<bool>,
    drop_charge: &'a Cell<Option<usize>>,
    sink: &'a EventSink,
    charge_floor: usize,
}

impl Drop for ChargedWalk<'_> {
    fn drop(&mut self) {
        assert!(self
            .sink
            .document_cache_usage()
            .is_some_and(|x| x.0 >= self.charge_floor));
        // No external COM ownership escapes: drop walker and inline
        // pending descendants/ancestors before W3 releases the ledger.
        if let Some(expected) = self.drop_charge.get() {
            assert_eq!(
                self.sink.document_cache_usage().map(|x| x.0),
                Some(expected)
            );
        }
        drop(self.walker.take());
        assert!(self
            .sink
            .document_cache_usage()
            .is_some_and(|x| x.0 >= self.charge_floor));
        if let Some(expected) = self.drop_charge.get() {
            assert_eq!(
                self.sink.document_cache_usage().map(|x| x.0),
                Some(expected)
            );
        }
        self.drained.set(true);
    }
}

impl ChargedWalk<'_> {
    fn acquire(
        &mut self,
        request: DocumentAcquisitionRequest,
        continuation: ContinuationId,
        destination: &mut [u8],
        current: &dyn Fn() -> bool,
        cancel: &okur_core::semantic_contract::CancellationToken,
        rich_title: Option<(&str, usize)>,
    ) -> Result<Projection, String> {
        if self.pending.is_some() || !current() {
            return Err("pending or retired original native traversal".into());
        }
        let progress = self.progress.get();
        let walker = self.walker.as_mut().ok_or("native traversal drained")?;
        let record = walker
            .prepare_with_current(current)
            .map_err(|error| format!("native prepare: {error:?}"))?
            .ok_or("unexpected native end")?;
        assert_eq!(walker.accepted_nodes(), progress.nodes);
        let absent = DocumentFieldPresence::Absent;
        let mut fragment = None;
        let mut aom_header = None;
        let mut bytes = 0usize;
        let mut field = false;
        let (structural, update) = match record {
            FixtureIa2Record::Enter(entry) => {
                assert_eq!(entry.occurrence, progress.nodes);
                let depth = entry.depth.checked_sub(1).ok_or("invalid depth")?;
                let parent = if depth == 0 {
                    assert_eq!(entry.parent_occurrence, None);
                    assert_eq!(entry.parent_native_id, None);
                    None
                } else {
                    let (id, occurrence, object) = self
                        .ancestors
                        .get(depth - 1)
                        .and_then(|value| *value)
                        .ok_or("missing original parent")?;
                    assert_eq!(entry.parent_native_id, Some(id));
                    assert_eq!(entry.parent_occurrence, Some(occurrence));
                    Some(object)
                };
                let index = usize::try_from(progress.nodes).map_err(failure)?;
                assert!(!self
                    .seen
                    .get(..index)
                    .ok_or("fixture oracle exhausted")?
                    .contains(&entry.native_id));
                assert!(self.seen.get(index).is_some());
                let token = if progress.nodes == 0 {
                    self.token
                } else {
                    self.token.checked_next().ok_or("token exhausted")?
                };
                let object = ObjectRef {
                    token,
                    ..request.key.root.object
                };
                let mut field_kind = DocumentTextField::Text;
                if let Some((title, count)) = rich_title {
                    let mut oracle = [0u8; LARGE_FIELD_BYTES];
                    use okur_core::{AomNode, Role};
                    use xa11y_windows::ia2::roles::IA2_ROLE_PARAGRAPH;
                    let node = walker.pending_node().ok_or("original rich node missing")?;
                    let native_role = node
                        .semantic_role(current)
                        .map_err(|error| format!("native semantic-role: {error:?}"))?;
                    let (role, expected) = match (entry.role, native_role, entry.depth) {
                        (0x0f, 0x0f, 1) if entry.child_count == count as i32 => {
                            field_kind = DocumentTextField::Name;
                            (Role::Document, Some(title))
                        }
                        (_, IA2_ROLE_PARAGRAPH, 2) if entry.child_count <= 1 => {
                            let expected = if entry.child_count == 0 {
                                Some(expected_rich(progress.fields.checked_sub(1).ok_or("paragraph before document title")?, count, &mut oracle)?)
                            } else { None };
                            (Role::Paragraph, expected)
                        }
                        (0x29, _, 3) if entry.child_count == 0 => {
                            (Role::Text, Some(expected_rich(progress.fields.checked_sub(1).ok_or("text before document title")?, count, &mut oracle)?))
                        }
                        _ => return Err(format!("unsupported owned rich role: msaa={} ia2={native_role} depth={} children={}", entry.role, entry.depth, entry.child_count)),
                    };
                    aom_header = Some(DocumentAomHeader {
                        object,
                        occurrence: entry.occurrence,
                        node: AomNode::new(
                            usize::try_from(entry.occurrence).map_err(failure)?,
                            role,
                        ),
                    });
                    if let Some(expected) = expected {
                        let units = expected.encode_utf16().count();
                        let reply = if field_kind == DocumentTextField::Name {
                            node.fixture_exact_name(units, current)
                                .map_err(|error| format!("native exact-name: {error:?}"))?
                        } else {
                            let extent = node
                                .text_extent(current)
                                .map_err(|error| format!("native text-extent: {error:?}"))?;
                            if usize::try_from(extent).map_err(failure)? != units {
                                return Err("original rich field extent mismatch".into());
                            }
                            node.read_utf16_range(0, extent, current)
                                .map_err(|error| format!("native read-range: {error:?}"))?
                        };
                        assert!(reply.iter().copied().eq(expected.encode_utf16()));
                        let stats =
                            decode_fixture_utf8(&reply, destination, cancel).map_err(failure)?;
                        bytes = stats.utf8_bytes;
                        assert_eq!(destination.get(..bytes), Some(expected.as_bytes()));
                        drop(reply);
                        field = true;
                        fragment = Some(DocumentPageRecord::Fragment {
                            object,
                            occurrence: entry.occurrence,
                            field: field_kind,
                            utf8_start: 0,
                            coordinate: FragmentCoordinate::Numeric {
                                unit: OffsetUnit::Utf16,
                                start: 0,
                                end: stats.utf16_units as u64,
                            },
                            page_start: 0,
                            page_end: bytes,
                            last: true,
                            native_continuity_attested: false,
                        });
                    }
                } else {
                    field = entry.role == 0x2a;
                    if field {
                        let node = walker.pending_node().ok_or("original field missing")?;
                        // Exact independent ASCII field oracle; native calls
                        // still require the current original page credit.
                        // Independently derive the exact fixture bytes without
                        // allocating an extra String on each acquired page.
                        let mut expected = *b"field-0000";
                        let mut ordinal = progress.fields;
                        for digit in expected.iter_mut().skip(6).rev() {
                            *digit = b'0' + u8::try_from(ordinal % 10).map_err(failure)?;
                            ordinal /= 10;
                        }
                        if ordinal != 0 {
                            return Err("fixture ordinal overflow".into());
                        }
                        let expected = std::str::from_utf8(&expected).map_err(failure)?;
                        let extent = node
                            .text_extent(current)
                            .map_err(|error| format!("native text-extent: {error:?}"))?;
                        assert_eq!(
                            usize::try_from(extent).map_err(failure)?,
                            expected.encode_utf16().count()
                        );
                        let reply = node
                            .read_utf16_range(0, extent, current)
                            .map_err(|error| format!("native read-range: {error:?}"))?;
                        assert!(reply.iter().copied().eq(expected.encode_utf16()));
                        let stats =
                            decode_fixture_utf8(&reply, destination, cancel).map_err(failure)?;
                        bytes = stats.utf8_bytes;
                        assert_eq!(destination.get(..bytes), Some(expected.as_bytes()));
                        // Release provider BSTR before any admission or retry.
                        drop(reply);
                        fragment = Some(DocumentPageRecord::Fragment {
                            object,
                            occurrence: entry.occurrence,
                            field: DocumentTextField::Text,
                            utf8_start: 0,
                            coordinate: FragmentCoordinate::Numeric {
                                unit: OffsetUnit::Utf16,
                                start: 0,
                                end: stats.utf16_units as u64,
                            },
                            page_start: 0,
                            page_end: bytes,
                            last: true,
                            native_continuity_attested: false,
                        });
                    }
                }
                (
                    DocumentPageRecord::Enter(DocumentNodeEnter {
                        position: DocumentNodePosition {
                            object,
                            parent,
                            ordinal: u64::try_from(entry.ordinal).map_err(failure)?,
                        },
                        occurrence: entry.occurrence,
                        parent_occurrence: entry.parent_occurrence,
                        known_children: Some(u64::try_from(entry.child_count).map_err(failure)?),
                        fields: DocumentFieldDeclarations {
                            name: if field && field_kind == DocumentTextField::Name {
                                DocumentFieldPresence::Present
                            } else {
                                absent
                            },
                            value: absent,
                            text: if field && field_kind == DocumentTextField::Text {
                                DocumentFieldPresence::Present
                            } else {
                                absent
                            },
                        },
                    }),
                    FrameUpdate::Enter {
                        depth,
                        ancestor: (entry.native_id, entry.occurrence, object),
                    },
                )
            }
            FixtureIa2Record::Leave {
                native_id,
                occurrence,
                depth,
            } => {
                let depth = depth.checked_sub(1).ok_or("invalid leave depth")?;
                let (id, ordinal, object) = self
                    .ancestors
                    .get(depth)
                    .and_then(|x| *x)
                    .ok_or("original ancestor missing")?;
                assert_eq!((id, ordinal), (native_id, occurrence));
                (
                    DocumentPageRecord::Leave { object, occurrence },
                    FrameUpdate::Leave { depth },
                )
            }
        };
        if !current() {
            return Err("original page retired after native acquisition".into());
        }
        let final_page = matches!(record, FixtureIa2Record::Leave { depth: 1, .. });
        let header = DocumentPageHeader {
            key: request.key,
            sequence: request.sequence,
            requested: request.continuation,
            next: (!final_page).then_some(DocumentContinuation {
                key: request.key,
                id: continuation,
                native_range: None,
            }),
        };
        self.pending = Some(Pending {
            header,
            record,
            update,
            field_bytes: bytes,
            field,
        });
        Ok(Projection {
            header,
            structural,
            fragment,
            aom_header,
            bytes,
        })
    }
}

impl NativeTraversalCommit for ChargedWalk<'_> {
    fn commit_accepted(
        &mut self,
        header: &DocumentPageHeader,
    ) -> Result<(), DocumentAdmissionError> {
        let pending = self.pending.ok_or(DocumentAdmissionError::Stale)?;
        if pending.header != *header {
            return Err(DocumentAdmissionError::Stale);
        }
        let mut progress = self.progress.get();
        let walker = self.walker.as_mut().ok_or(DocumentAdmissionError::Stale)?;
        // The walker's original current callback is local lifecycle/lease
        // validation ONLY. No native query/reacquisition here. Release
        // on Leave is synchronous and stays charged.
        walker.accept(pending.record).map_err(|error| {
            eprintln!(
                "DOC-P01 native commit refusal pages={} error={error:?}",
                progress.pages
            );
            DocumentAdmissionError::Stale
        })?;
        match pending.update {
            FrameUpdate::Enter { depth, ancestor } => {
                let slot = self
                    .ancestors
                    .get_mut(depth)
                    .ok_or(DocumentAdmissionError::InvalidChunk)?;
                if slot.is_some() {
                    return Err(DocumentAdmissionError::InvalidChunk);
                }
                *slot = Some(ancestor);
                let index = usize::try_from(progress.nodes)
                    .map_err(|_| DocumentAdmissionError::InvalidChunk)?;
                *self
                    .seen
                    .get_mut(index)
                    .ok_or(DocumentAdmissionError::InvalidChunk)? = ancestor.0;
                self.token = ancestor.2.token;
                if let Some(slot) = progress.first_native_ids.get_mut(index) {
                    *slot = Some(ancestor.0);
                }
                progress.nodes = progress
                    .nodes
                    .checked_add(1)
                    .ok_or(DocumentAdmissionError::InvalidChunk)?;
            }
            FrameUpdate::Leave { depth } => {
                if self
                    .ancestors
                    .get_mut(depth)
                    .and_then(Option::take)
                    .is_none()
                {
                    return Err(DocumentAdmissionError::InvalidChunk);
                }
            }
        }
        progress.fields = progress
            .fields
            .checked_add(usize::from(pending.field))
            .ok_or(DocumentAdmissionError::InvalidChunk)?;
        progress.bytes = progress
            .bytes
            .checked_add(pending.field_bytes as u64)
            .ok_or(DocumentAdmissionError::InvalidChunk)?;
        progress.pages = progress
            .pages
            .checked_add(1)
            .ok_or(DocumentAdmissionError::InvalidChunk)?;
        progress.frames = walker.retained_frames();
        progress.end = walker.declared_end();
        if progress.nodes != walker.accepted_nodes()
            || progress.end != header.next.is_none()
            || (progress.end
                && (progress.frames != 0 || self.ancestors.iter().any(Option::is_some)))
        {
            return Err(DocumentAdmissionError::InvalidChunk);
        }
        self.pending = None;
        self.progress.set(progress);
        Ok(())
    }
}

/// Fresh, strictly bounded first-window read from the same owned native
/// fixture. No old continuation is replayed; the stored forward identities
/// and shared descriptor are independent comparison evidence. The root,
/// child and optional text leaf are released before sealing the refetch.
/// The synthetic fixture revision witness is NOT general native authority.
fn reacquire_first_window(
    case: &OwnedStructureOrigin<'_>,
    credit: &ClosedRefetchCredit,
    original: Progress,
    rich_count: usize,
    current: &dyn Fn() -> bool,
) -> Result<okur_core::AomNode, String> {
    use okur_core::{AomNode, Role};
    use xa11y_windows::ia2::roles::IA2_ROLE_PARAGRAPH;
    let live = || current() && (case.current)() && credit.validate().is_ok();
    let root = case.open_original(&live).map_err(failure)?;
    let descriptor = credit.request().descriptor();
    if descriptor.anchor.range.logical_start != 0
        || Some(root.native_id()) != original.first_native_ids.first().copied().flatten()
        || root.role(live).map_err(failure)? != 0x0f
        || root.semantic_role(live).map_err(failure)? != 0x0f
        || root.child_count(live).map_err(failure)? != i32::try_from(rich_count).map_err(failure)?
    {
        return Err("original first-window root mismatch".into());
    }
    let title = root
        .fixture_exact_name(case.expected_title.encode_utf16().count(), live)
        .map_err(failure)?;
    let mut title_bytes = [0u8; 384];
    let title_stats =
        decode_fixture_utf8(&title, &mut title_bytes, case.cancel).map_err(failure)?;
    let native_title = std::str::from_utf8(
        title_bytes
            .get(..title_stats.utf8_bytes)
            .ok_or("title extent")?,
    )
    .map_err(failure)?;
    assert_eq!(native_title, case.expected_title);
    drop(title);

    let paragraph = root.child_at(0, live).map_err(failure)?;
    if Some(paragraph.native_id()) != original.first_native_ids.get(1).copied().flatten()
        || paragraph.semantic_role(live).map_err(failure)? != IA2_ROLE_PARAGRAPH
    {
        return Err("original paragraph identity mismatch".into());
    }
    let children = paragraph.child_count(live).map_err(failure)?;
    let mut expected = [0u8; LARGE_FIELD_BYTES];
    let expected = expected_rich(0, rich_count, &mut expected)?;
    let extent = i32::try_from(expected.encode_utf16().count()).map_err(failure)?;
    let decode = |node: &FixtureIa2Node| -> Result<String, String> {
        if node.text_extent(live).map_err(failure)? != extent {
            return Err("original first-window text extent mismatch".into());
        }
        let reply = node.read_utf16_range(0, extent, live).map_err(failure)?;
        let mut bytes = [0u8; LARGE_FIELD_BYTES];
        let stats = decode_fixture_utf8(&reply, &mut bytes, case.cancel).map_err(failure)?;
        drop(reply);
        let text = std::str::from_utf8(bytes.get(..stats.utf8_bytes).ok_or("refetch extent")?)
            .map_err(failure)?;
        // Use the actual native bytes, never substitute the oracle.
        if text != expected {
            return Err("original first-window native text changed".into());
        }
        Ok(text.to_owned())
    };
    let block = match children {
        0 if descriptor.anchor.range.logical_end == 2 => {
            AomNode::new(1, Role::Paragraph).with_text(decode(&paragraph)?)
        }
        1 if descriptor.anchor.range.logical_end == 3 => {
            let leaf = paragraph.child_at(0, live).map_err(failure)?;
            if Some(leaf.native_id()) != original.first_native_ids.get(2).copied().flatten()
                || leaf.role(live).map_err(failure)? != 0x29
                || leaf.child_count(live).map_err(failure)? != 0
            {
                return Err("original first-window leaf mismatch".into());
            }
            let text = decode(&leaf)?;
            drop(leaf);
            AomNode::new(1, Role::Paragraph)
                .with_children(vec![AomNode::new(2, Role::Text).with_text(text)])
        }
        _ => return Err("original first-window shape mismatch".into()),
    };
    if !live() || paragraph.child_count(live).map_err(failure)? != children {
        return Err("original first-window retired".into());
    }
    drop(paragraph);
    drop(root);
    if !live() {
        return Err("refetch retired after native release".into());
    }
    Ok(AomNode::new(0, Role::Document)
        .with_name(native_title)
        .with_children(vec![block]))
}

#[cfg_attr(not(feature = "native-preview-qualification"), allow(dead_code))]
struct HostPublication {
    transaction: DocumentTransaction,
    handoff: crate::bounded_document_consumer::WindowsDocumentHandoff,
    context: LiveContext,
    key: DocumentTransferKey,
    generation: u64,
    epoch: u64,
    progress: Progress,
    baseline_cache: usize,
    baseline_ingress: usize,
}

type PublishHost<'a> =
    dyn for<'b> FnMut(&OwnedStructureOrigin<'b>, HostPublication) -> Result<(), String> + 'a;

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
enum RefusalCase {
    ExpiredLease,
    WriterBusy,
    CancelledCredit,
    CancelledOrigin,
}

fn acknowledged_walk(
    sink: &EventSink,
    case: OwnedStructureOrigin<'_>,
    cancel_staged: bool,
    rich_count: usize,
    host: Option<&mut PublishHost<'_>>,
) -> Result<(), String> {
    acknowledged_walk_inner(
        sink,
        case,
        cancel_staged,
        rich_count,
        host,
        #[cfg(test)]
        None,
    )
}

fn acknowledged_walk_inner(
    sink: &EventSink,
    case: OwnedStructureOrigin<'_>,
    cancel_staged: bool,
    rich_count: usize,
    host: Option<&mut PublishHost<'_>>,
    #[cfg(test)] refusal: Option<RefusalCase>,
) -> Result<(), String> {
    let rich = rich_count != 0;
    let large = rich_count == LARGE_PARAGRAPHS;
    let (mut context, key) = fixture_context();
    if host.is_some() {
        // Only this owned immutable, noneditable private page. No
        // general browser permission or composition assertion.
        context.editable = Fact::Known(false);
    }
    let generation = sink.publish_live_contexts(0, &[context]).map_err(failure)?;
    sink.register_live_source(generation, key.source)
        .map_err(failure)?;
    let epoch = sink.document_epoch().current();
    let cache = || {
        sink.document_cache_usage()
            .map(|x| x.0)
            .ok_or("cache unavailable")
    };
    let ingress = || {
        sink.ingress_bytes()
            .map(|x| x.0)
            .ok_or("ingress unavailable")
    };
    let baseline_cache = cache()?;
    let baseline_ingress = ingress()?;
    // Controlled fixture owner only: this is a negative receipt paired
    // with the separately verified private Chromium origin. It is not a
    // native callback registration or general provider permission proof.
    assert!((case.current)());
    let observation = crate::native_context::NativeObservationLifetime::new(
        Arc::new(AtomicBool::new(false)),
        sink.clone(),
    );
    assert!(observation.mark_ready());
    let original_ticket = observation.ticket().map_err(failure)?;
    let mut transaction = begin(sink, generation, epoch, key)?;
    let cancel = transaction.cancellation();
    let mut rich_pipeline = if rich {
        let mut directory = transaction.reserve_directory(4).map_err(failure)?;
        let assembly = directory
            .reserve_closed_assembly(&transaction)
            .map_err(failure)?;
        Some((directory, assembly))
    } else {
        None
    };
    let progress = Cell::new(Progress::default());
    let first_negative = Cell::new(false);
    let last_positive_expiry = Cell::new(None::<Instant>);
    let last_renewed = Cell::new(None::<Instant>);
    let report = |phase: &str, error: &dyn std::fmt::Debug| {
        let now = Instant::now();
        let last_expired = last_positive_expiry.get().map(|expiry| now >= expiry);
        let elapsed_us = last_renewed
            .get()
            .map(|renewed| now.duration_since(renewed).as_micros());
        let lease = sink.live_lease(ProviderInstanceId::FIRST);
        eprintln!(
            "DOC-P01 refusal phase={phase} error={error:?} pages={} nodes={} fields={} sink_closed={} epoch_matches={} post_failure_lease_present={} post_failure_lease_matches={:?} last_observed_lease_expired={last_expired:?} since_renew_us={elapsed_us:?}",
            progress.get().pages, progress.get().nodes, progress.get().fields,
            sink.is_closed(), sink.document_epoch().current() == epoch,
            lease.is_some(),
            lease.map(|lease| lease.generation == generation && lease.context == context),
        );
    };
    let original_local = || {
        // Preserve the original short-circuit order. Record only the
        // first negative result, and never use the diagnostic to grant
        // authority, renew an expired lease, or retry a native call.
        let reason = if case.cancel.is_cancelled() {
            "fixture-cancel"
        } else if original_ticket.validate().is_err() {
            "original-ticket"
        } else if sink.document_epoch().current() != epoch {
            "document-epoch"
        } else {
            match sink.live_lease(ProviderInstanceId::FIRST) {
                Some(lease) if lease.generation == generation && lease.context == context => {
                    last_positive_expiry.set(Some(lease.expires_at));
                    return true;
                }
                Some(_) => "lease-mismatch",
                None => "lease-absent",
            }
        };
        if !first_negative.replace(true) {
            report("original-local", &reason);
        }
        false
    };
    let renew = || -> Result<(), String> {
        if !(case.current)() || !original_local() {
            return Err("original fixture lost".into());
        }
        if sink
            .publish_live_contexts(generation, &[context])
            .map_err(|error| {
                report("renew-context", &error);
                failure(error)
            })?
            != generation
        {
            return Err("fixture generation changed".into());
        }
        last_renewed.set(Some(Instant::now()));
        Ok(())
    };
    let drained = Cell::new(false);
    let drop_charge = Cell::new(None);
    let before_owner = cache()?;
    let native_bytes = std::mem::size_of::<ChargedWalk<'_>>()
        .checked_add(std::mem::size_of_val(&progress))
        .and_then(|n| n.checked_add(std::mem::size_of_val(&drained)))
        .and_then(|n| n.checked_add(std::mem::size_of_val(&drop_charge)))
        .ok_or("native ownership charge overflow")?;
    let allowance = DocumentTraversalAllowance::new(native_bytes, DEPTH).map_err(|error| {
        report("traversal-allowance", &error);
        failure(error)
    })?;
    let permit = transaction
        .reserve_native_traversal(allowance)
        .map_err(|error| {
            report("reserve-traversal", &error);
            failure(error)
        })?;
    let owner_charge = cache()?;
    assert!(owner_charge >= before_owner + native_bytes);
    let mut coverage = transaction
        .reserve_coverage_storage(DEPTH)
        .map_err(|error| {
            report("reserve-coverage", &error);
            failure(error)
        })?;
    let mut consumer = coverage.start_linked(&mut transaction).map_err(|error| {
        report("start-linked", &error);
        failure(error)
    })?;
    let steady = cache()?;
    let page_allowance = DocumentPageAllowance::new(1, 32 * 1024).map_err(|error| {
        report("page-allowance", &error);
        failure(error)
    })?;
    let page_scratch = (MAX_PROBE_UTF16 * 2)
        .checked_add(std::mem::size_of::<FixtureIa2Frame>())
        .and_then(|n| n.checked_add(std::mem::size_of::<FixtureIa2Node>()))
        .and_then(|n| n.checked_add(std::mem::size_of::<Projection>() + 512 + LARGE_FIELD_BYTES))
        .ok_or("page scratch overflow")?;
    renew()?;
    let credit = consumer
        .reserve_page(page_allowance, page_scratch)
        .map_err(|error| {
            report("reserve-page", &error);
            failure(error)
        })?;
    let opening = || {
        if !original_local() || !(case.current)() {
            return false;
        }
        match credit.validate() {
            Ok(()) => true,
            Err(reason) => {
                if !first_negative.replace(true) {
                    report("opening-credit", &reason);
                }
                false
            }
        }
    };
    let mut owner = permit
        .bind(&credit, |reserved| {
            assert_eq!(reserved, allowance);
            let root = case.open_original(&opening).map_err(|error| {
                report("open-original", &error);
                DocumentAdmissionError::Stale
            })?;
            let walk =
                OwnedWalker::start_owned(root, &original_local, &opening).map_err(|error| {
                    report("start-original-walker", &error);
                    DocumentAdmissionError::Stale
                })?;
            Ok(ChargedWalk {
                walker: Some(walk),
                ancestors: [None; DEPTH],
                seen: [0; ORACLE_NODES],
                token: key.root.object.token,
                pending: None,
                progress: &progress,
                drained: &drained,
                drop_charge: &drop_charge,
                sink,
                charge_floor: owner_charge,
            })
        })
        .map_err(|error| {
            report("bind-native-owner", &error);
            failure(error)
        })?;
    #[cfg(test)]
    if let Some(refusal) = refusal {
        // Deliberate negative test on a real private Edge root and
        // original bound traversal/credit, before any forward page.
        // Neither the diagnostic nor this test can authorize recovery.
        assert!(host.is_none() && !cancel_staged && rich_count == RICH_PARAGRAPHS.len());
        assert_eq!(progress.get(), Progress::default());
        assert!(!first_negative.get());
        let charged = cache()?;
        match refusal {
            RefusalCase::ExpiredLease => {
                let lease = sink
                    .live_lease(ProviderInstanceId::FIRST)
                    .ok_or("initial lease lost before controlled expiry")?;
                assert_eq!(lease.generation, generation);
                assert_eq!(lease.context, context);
                let now = Instant::now();
                assert!(lease.expires_at > now);
                let remaining = lease.expires_at.duration_since(now);
                assert!(remaining <= okur_runtime::events::HEALTH_LEASE);
                // Wait only until the *observed original* deadline, not
                // a fabricated clock, altered lease or new native request.
                std::thread::sleep(remaining + std::time::Duration::from_millis(1));
                assert!(Instant::now() >= lease.expires_at);
                assert!(sink.live_lease(ProviderInstanceId::FIRST).is_none());
                assert_eq!(credit.validate(), Err(DocumentAdmissionError::Stale));
                assert!(!opening());
                assert!(first_negative.get());
                assert!(last_positive_expiry
                    .get()
                    .is_some_and(|expiry| Instant::now() >= expiry));
                assert!(renew().is_err());
                assert!(sink.live_lease(ProviderInstanceId::FIRST).is_none());
            }
            RefusalCase::WriterBusy => {
                consumer
                    .transaction()
                    .qualify_refetch_writer(|| {
                        // The first predicate must refuse while the real
                        // original writer is held. No native provider call.
                        assert!(!original_local());
                        assert!(first_negative.get());
                        assert_eq!(credit.validate(), Err(DocumentAdmissionError::WouldBlock));
                        assert!(last_positive_expiry
                            .get()
                            .is_some_and(|expiry| Instant::now() < expiry));
                    })
                    .map_err(failure)?;
                assert!(original_local());
                assert!(credit.validate().is_ok());
                assert!(consumer.transaction().terminal().is_none());
                // The controlled negative case ends here, not a replay.
            }
            RefusalCase::CancelledCredit => {
                assert!(cancel.cancel());
                assert_eq!(credit.validate(), Err(DocumentAdmissionError::Stale));
                assert!(original_local());
                assert!((case.current)());
                assert!(!opening());
                assert!(first_negative.get());
                assert_eq!(
                    consumer.transaction().terminal(),
                    Some(DocumentTerminal::Cancelled)
                );
            }
            RefusalCase::CancelledOrigin => {
                assert_eq!(
                    case.cancel.cancel(),
                    okur_core::semantic_contract::CancelDisposition::BeforeDispatch
                );
                assert!(!(case.current)());
                assert!(!opening());
                assert!(first_negative.get());
            }
        }
        assert_eq!(progress.get(), Progress::default());
        assert_eq!(cache()?, charged);
        drop_charge.set(Some(charged));
        drop(owner);
        assert!(drained.get());
        drop(credit);
        drop(consumer);
        drop(rich_pipeline);
        drop(coverage);
        drop(cancel);
        drop(transaction);
        assert_eq!(cache()?, baseline_cache);
        assert_eq!(ingress()?, baseline_ingress);
        println!("DOC-P01 controlled refusal {refusal:?}: original_bound=true accepted_pages=0 native_owner_drained=true ledger_baseline=true no_replay=true");
        sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
        assert!(sink.is_closed());
        return Ok(());
    }
    let mut credit = credit;
    let mut continuation = ContinuationId::FIRST;
    let start = Instant::now();
    let mut peak = cache()?;
    let mut final_structural = None;
    let mut rich_position = okur_core::linearize::ClosedBlockPosition::default();
    let mut next_resident = 0u64;
    let mut observed_text = String::new(); // Only the small independent oracle.
    let mut first_evicted = None;
    let mut installed_windows = 0usize;
    let mut max_cache = peak;
    loop {
        let before = progress.get();
        // Allocate the actual reserved destination first. No second
        // native worker or detached buffer; direct borrowed page credit.
        let mut acquired = credit
            .allocate_bytes(MAX_PROBE_UTF16 * 3)
            .map_err(|error| {
                report("allocate-bytes", &error);
                failure(error)
            })?;
        let projection = {
            let (original_credit, destination) =
                acquired.native_destination().map_err(|error| {
                    report("native-destination", &error);
                    failure(error)
                })?;
            let current = || {
                if !original_local() || !(case.current)() {
                    return false;
                }
                match original_credit.validate() {
                    Ok(()) => true,
                    Err(reason) => {
                        if !first_negative.replace(true) {
                            report("page-credit", &reason);
                        }
                        false
                    }
                }
            };
            let request = original_credit.request();
            let native = owner.native_mut(original_credit).map_err(|error| {
                report("native-owner-credit", &error);
                failure(error)
            })?;
            native
                .acquire(
                    request,
                    continuation,
                    destination,
                    &current,
                    case.cancel,
                    rich.then_some((case.expected_title, rich_count)),
                )
                .map_err(|error| {
                    report("native-acquire", &error);
                    error
                })?
        };
        acquired.set_reply_len(projection.bytes).map_err(|error| {
            report("reply-length", &error);
            failure(error)
        })?;
        let mut page = acquired
            .allocate_records(if projection.fragment.is_some() { 2 } else { 1 })
            .map_err(|error| {
                report("allocate-records", &error);
                failure(error)
            })?;
        page.push(projection.structural).map_err(|error| {
            report("push-structural", &error);
            failure(error)
        })?;
        if let Some(aom_header) = projection.aom_header {
            page.reserve_aom_headers(1).map_err(|error| {
                report("reserve-headers", &error);
                failure(error)
            })?;
            page.push_aom_header(aom_header).map_err(|error| {
                report("push-header", &error);
                failure(error)
            })?;
        }
        if let Some(fragment) = projection.fragment {
            page.push(fragment).map_err(|error| {
                report("push-fragment", &error);
                failure(error)
            })?;
        }
        let mut staged = false;
        let mut unstaged = Some(page);
        for _ in 0..8 {
            let original = unstaged.take().ok_or("original staged page missing")?;
            match consumer.stage(projection.header, original) {
                StructuredStage::Ready => {
                    staged = true;
                    break;
                }
                StructuredStage::Retry(original) => {
                    unstaged = Some(original);
                    std::thread::yield_now();
                }
                StructuredStage::Rejected(reason) => {
                    report("stage-page", &reason);
                    return Err(failure(reason));
                }
            }
        }
        if !staged {
            return Err("native linked stage remained busy".into());
        }
        peak = peak.max(cache()?);
        assert_eq!(progress.get(), before);
        assert_eq!(
            consumer.accepted_coverage().err(),
            Some(DocumentAdmissionError::InvalidChunk)
        );
        if cancel_staged && projection.fragment.is_some() {
            let held = cache()?;
            assert!(cancel.cancel());
            assert_eq!(cache()?, held);
            assert_eq!(owner.terminal(), Some(DocumentTerminal::Cancelled));
            let _ = case.cancel.cancel();
            assert!(matches!(
                consumer.accept_pending(),
                StructuredAdmission::Rejected(DocumentAdmissionError::Stale)
            ));
            assert_eq!(progress.get(), before);
            assert!(!progress.get().end);
            assert!(!drained.get());
            break;
        }
        let mut accepted = None;
        for _ in 0..8 {
            match consumer.accept_pending() {
                StructuredAdmission::Accepted(page) => {
                    accepted = Some(page);
                    break;
                }
                StructuredAdmission::Retry => {
                    assert_eq!(progress.get(), before);
                    std::thread::yield_now();
                }
                StructuredAdmission::Rejected(reason) => {
                    report("accept-page", &reason);
                    return Err(failure(reason));
                }
            }
        }
        let retained = accepted.ok_or("native linked acceptance remained busy")?;
        assert_eq!(retained.header(), projection.header);
        assert_eq!(retained.bytes().len(), projection.bytes);
        let receipt = retained
            .traversal_receipt()
            .ok_or("actual admitted receipt missing")?;
        // Native evidence must remain original; do not create a newer
        // root/ticket merely because the page was accepted.
        if !(case.current)() {
            return Err("fixture changed before acknowledgement".into());
        }
        let mut acknowledged = false;
        for _ in 0..8 {
            match owner.acknowledge_accepted(receipt) {
                Ok(()) => {
                    acknowledged = true;
                    break;
                }
                Err(DocumentAdmissionError::WouldBlock) => std::thread::yield_now(),
                Err(reason) => {
                    report("acknowledge-page", &reason);
                    return Err(failure(reason));
                }
            }
        }
        if !acknowledged {
            return Err("native acknowledgement remained busy".into());
        }
        assert_eq!(
            owner.acknowledge_accepted(receipt),
            Err(DocumentAdmissionError::Stale)
        );
        if let Some((directory, assembly)) = rich_pipeline.as_mut() {
            loop {
                match assembly
                    .ingest_page(consumer.transaction(), &retained)
                    .map_err(|error| {
                        report("rich-ingest", &error);
                        failure(error)
                    })? {
                    ClosedPageProgress::NeedPage | ClosedPageProgress::End => break,
                    ClosedPageProgress::UnitReady => {
                        assembly
                            .prepare_staged(consumer.transaction(), directory)
                            .map_err(|error| {
                                report("rich-prepare", &error);
                                failure(error)
                            })?;
                        match assembly.install(consumer.transaction(), directory) {
                            ClosedBlockInstallation::Installed { retired } => drop(retired),
                            _ => return Err("rich semantic installation did not complete".into()),
                        }
                        let pin = match directory
                            .lookup(consumer.transaction(), next_resident)
                            .map_err(|error| {
                                report("directory-lookup", &error);
                                failure(error)
                            })? {
                            DocumentWindowLookup::Resident(pin) => pin,
                            _ => return Err("installed native semantic window absent".into()),
                        };
                        assert_eq!(pin.range().logical_start, next_resident);
                        next_resident = pin.range().logical_end;
                        let position = rich_position.append(pin.buffer()).map_err(|error| {
                            report("append-segment-position", &error);
                            failure(error)
                        })?;
                        assert_eq!(pin.closed_position(), Some(position));
                        if large {
                            // Exact ordered words independently derived from the
                            // synthetic source. Whitespace/line placement remains
                            // the shared linearizer's responsibility, checked via
                            // the original segment positions and final receipt.
                            let mut oracle = [0u8; LARGE_FIELD_BYTES];
                            let expected =
                                expected_rich(installed_windows, rich_count, &mut oracle)?;
                            let title = if installed_windows == 0 {
                                case.expected_title
                            } else {
                                ""
                            };
                            assert!(pin
                                .buffer()
                                .text
                                .split_whitespace()
                                .eq(title.split_whitespace().chain(expected.split_whitespace())));
                            let range = pin.range();
                            max_cache = max_cache.max(cache()?);
                            let retired = directory
                                .evict(range)
                                .ok_or("resident window eviction failed")?;
                            assert!(
                                matches!(directory.lookup(consumer.transaction(), range.logical_start).map_err(|error| { report("directory-lookup", &error); failure(error) })?,
                                DocumentWindowLookup::Refetch(anchor) if anchor.range == range)
                            );
                            // The original pin and returned retired Arc are
                            // still live. Eviction must not drop their charge.
                            let held = cache()?;
                            drop(retired);
                            assert_eq!(cache()?, held);
                            drop(pin);
                            assert!(cache()? < held);
                            if first_evicted.is_none() {
                                first_evicted = Some(range);
                            } else {
                                assert!(directory.forget(range));
                                assert!(matches!(
                                    directory
                                        .lookup(consumer.transaction(), range.logical_start)
                                        .map_err(|error| {
                                            report("directory-lookup", &error);
                                            failure(error)
                                        })?,
                                    DocumentWindowLookup::Unknown
                                ));
                            }
                        } else {
                            if !observed_text.is_empty() && !pin.buffer().text.is_empty() {
                                observed_text.push('\n');
                            }
                            observed_text.push_str(&pin.buffer().text);
                        }
                        installed_windows += 1;
                        if !assembly.needs_same_page() {
                            break;
                        }
                    }
                }
            }
        }
        drop(retained);
        assert_eq!(ingress()?, baseline_ingress);
        if rich {
            assert!(cache()? >= owner_charge);
        } else {
            assert_eq!(cache()?, steady);
        }
        assert!(!drained.get());
        if projection.header.next.is_none() {
            let final_state = progress.get();
            assert!(final_state.end);
            assert_eq!(final_state.frames, 0);
            let expected_fields = if rich {
                rich_count + 1
            } else {
                STRUCTURAL_FIELDS
            };
            let expected_bytes = if large {
                case.expected_title.len() + rich_count * LARGE_FIELD_BYTES
            } else if rich {
                case.expected_title.len()
                    + RICH_PARAGRAPHS.iter().map(|text| text.len()).sum::<usize>()
            } else {
                STRUCTURAL_FIELDS * "field-0000".len()
            };
            assert_eq!(final_state.fields, expected_fields);
            assert_eq!(final_state.bytes, expected_bytes as u64);
            let accepted_coverage = consumer.accepted_coverage().map_err(|error| {
                report("accepted-coverage", &error);
                failure(error)
            })?;
            assert_eq!(
                accepted_coverage.final_sequence(),
                projection.header.sequence
            );
            final_structural = Some(accepted_coverage);
            let proof = accepted_coverage.proof();
            assert_eq!(proof.key(), key);
            assert_eq!(proof.nodes(), final_state.nodes);
            assert_eq!(proof.utf8_bytes(), final_state.bytes);
            println!("DOC-P01 acknowledged native projection nodes={} fields={} bytes={} pages={} native_reserved={} peak_cache={} elapsed_us={}",
                final_state.nodes, final_state.fields, final_state.bytes, final_state.pages, native_bytes, peak, start.elapsed().as_micros());
            break;
        }
        continuation = continuation
            .checked_next()
            .ok_or("continuation exhausted")?;
        renew()?;
        credit = consumer
            .reserve_page(page_allowance, page_scratch)
            .map_err(|error| {
                report("reserve-page", &error);
                failure(error)
            })?;
    }
    drop(consumer);
    // The original native end is checked independently of the shared
    // structural and semantic receipts, while the owner still exists.
    if let Some((mut directory, assembly)) = rich_pipeline.take() {
        use okur_core::{AomNode, Role, VirtualBuffer};
        let structural = final_structural.ok_or("rich structural proof absent")?;
        let end = progress.get();
        assert!(end.end && end.frames == 0 && (case.current)());
        assert_eq!(next_resident, end.nodes);
        let native_end = ClosedProviderEndObservation {
            source: key.source,
            before: context.resolved,
            after: context.resolved,
            permission: context.permission,
            sensitivity: context.sensitivity,
            final_sequence: structural.final_sequence(),
            observed_nodes: end.nodes,
            observed_utf8_bytes: end.bytes,
            root_exhausted: true,
        };
        assert!(matches!(
            assembly.confirm_provider_end(&transaction, structural, native_end),
            Err(DocumentAdmissionError::WouldBlock)
        ));
        let before_drain = cache()?;
        drop_charge.set(Some(before_drain));
        drop(owner);
        assert!(drained.get() && (case.current)());
        assert_eq!(
            cache()?,
            before_drain
                .checked_sub(
                    owner_charge
                        .checked_sub(before_owner)
                        .ok_or("owner charge")?
                )
                .ok_or("owner drain")?
        );
        let receipt = assembly
            .confirm_provider_end(&transaction, structural, native_end)
            .map_err(failure)?;
        if let Some(publish) = host {
            if large || !rich || cancel_staged || installed_windows != rich_count {
                return Err("unsupported host fixture extent".into());
            }
            let first = directory
                .closed_descriptor(&transaction, 0)
                .map_err(failure)?
                .ok_or("original host first descriptor missing")?;
            // Force the existing host to issue a real demand on its
            // initial attachment, not use a prebuilt alternate cursor.
            drop(
                directory
                    .evict(first.anchor.range)
                    .ok_or("host first eviction absent")?,
            );
            assert!(
                matches!(directory.closed_coverage_status(&transaction, &receipt),
                Ok(ClosedCoverageStatus::Demand(d)) if d == first)
            );
            drop((assembly, coverage, cancel));
            let cancellation = transaction.cancellation();
            let handoff = crate::bounded_document_consumer::WindowsDocumentHandoff::new(
                directory,
                receipt,
                original_ticket,
                cancellation,
            );
            // Transfer the original native/publication identity exactly
            // once. The original browser owner remains on this MTA.
            return publish(
                &case,
                HostPublication {
                    transaction,
                    handoff,
                    context,
                    key,
                    generation,
                    epoch,
                    progress: end,
                    baseline_cache,
                    baseline_ingress,
                },
            );
        }
        if large {
            assert_eq!(installed_windows, rich_count);
            assert!(receipt.coverage().source_utf8_bytes() > 4 * 1024 * 1024);
            let first = first_evicted.ok_or("first evicted window absent")?;
            assert!(
                matches!(directory.closed_coverage_status(&transaction, &receipt),
                Ok(ClosedCoverageStatus::Demand(descriptor)) if descriptor.anchor.range == first)
            );
            let descriptor = directory
                .closed_descriptor(&transaction, first.logical_start)
                .map_err(failure)?
                .ok_or("original evicted descriptor missing")?;
            renew()?;
            let request = directory
                .request_closed_refetch(&transaction, descriptor)
                .map_err(failure)?;
            let mut adapter = WindowsRetainedRefetch::new(
                &transaction,
                &mut directory,
                &original_ticket,
                request,
            )
            .map_err(failure)?;
            let allowance = DocumentPageAllowance::new(3, 32 * 1024).map_err(failure)?;
            let acquisitions = Cell::new(0usize);
            let blocked = Cell::new(true);
            let verify = |observed: ClosedRefetchRequest| {
                assert_eq!(observed, request);
                if !(case.current)() || !original_local() {
                    return Err(DocumentAdmissionError::Stale);
                }
                if blocked.get() {
                    return Err(DocumentAdmissionError::WouldBlock);
                }
                Ok(())
            };
            let acquire = |credit: &mut ClosedRefetchCredit| {
                assert_eq!(credit.request(), request);
                assert_eq!(acquisitions.get(), 0, "native refetch replayed");
                acquisitions.set(1);
                credit.validate()?;
                let charged = cache().map_err(|_| DocumentAdmissionError::InvalidChunk)?;
                // Actually reopen and read the exact original provider.
                // All native handles drain within the original credit.
                let root = reacquire_first_window(&case, credit, end, rich_count, &original_local)
                    .map_err(|error| {
                        eprintln!("owned Chromium refetch: {error}");
                        DocumentAdmissionError::Stale
                    })?;
                credit.validate()?;
                assert_eq!(
                    cache().map_err(|_| DocumentAdmissionError::InvalidChunk)?,
                    charged
                );
                Ok(AcquiredRefetch {
                    observation: ClosedRefetchObservation {
                        source: key.source,
                        before: context.resolved,
                        after: context.resolved,
                        range: first,
                        sensitivity: context.sensitivity,
                    },
                    // Independently owned synthetic ordinary HTML, not a
                    // general permission inference from native metadata.
                    permission: context.permission,
                    root,
                    table: None,
                })
            };
            let step = |adapter: &mut WindowsRetainedRefetch<'_>| {
                adapter.step(allowance, 16 * 1024, verify, acquire)
            };
            // This is real shared-writer contention, separate from
            // the independently injected native verifier Busy below.
            // Only atomic negative-receipt checking occurs while held.
            // Never call the provider, refresh its lease or acquire data
            // under the live writer.
            let writer_busy = |adapter: &mut WindowsRetainedRefetch<'_>| -> Result<(), String> {
                let charged = cache()?;
                let count = acquisitions.get();
                transaction
                    .qualify_refetch_writer(|| {
                        let verify_receipt = |observed| {
                            assert_eq!(observed, request);
                            original_ticket
                                .validate()
                                .map_err(|_| DocumentAdmissionError::Stale)
                        };
                        let no_native =
                            |_: &mut ClosedRefetchCredit| Err(DocumentAdmissionError::InvalidChunk);
                        assert_eq!(
                            adapter.step(allowance, 16 * 1024, verify_receipt, no_native),
                            Ok(RefetchStep::Busy)
                        );
                    })
                    .map_err(failure)?;
                assert_eq!(cache()?, charged);
                assert_eq!(acquisitions.get(), count);
                assert!(transaction.terminal().is_none());
                Ok(())
            };
            let before_acquisition = cache()?;
            writer_busy(&mut adapter)?;
            assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Busy);
            assert_eq!(acquisitions.get(), 0);
            assert_eq!(cache()?, before_acquisition);
            blocked.set(false);
            assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Progress);
            assert_eq!(acquisitions.get(), 1);
            assert!(cache()? > before_acquisition);
            // Raw preparation and rendered sealing each encounter
            // the actual original live writer, then verifier Busy.
            for _ in 0..2 {
                writer_busy(&mut adapter)?;
                blocked.set(true);
                let retained = cache()?;
                assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Busy);
                assert_eq!(cache()?, retained);
                blocked.set(false);
                assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Progress);
            }
            // The exact sealed segment must survive an actual
            // directory-installation writer conflict, not be rebuilt.
            writer_busy(&mut adapter)?;
            blocked.set(true);
            let pending_charge = cache()?;
            assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Busy);
            assert_eq!(cache()?, pending_charge);
            blocked.set(false);
            let checks = Cell::new(0usize);
            let late = |observed| {
                verify(observed)?;
                checks.set(checks.get() + 1);
                if checks.get() == 2 {
                    return Err(DocumentAdmissionError::WouldBlock);
                }
                Ok(())
            };
            assert_eq!(
                adapter
                    .step(allowance, 16 * 1024, late, acquire)
                    .map_err(failure)?,
                RefetchStep::Busy
            );
            assert_eq!(checks.get(), 2);
            // Even after installation consumed the demand, the exact
            // resident result must not be exposed while W3 is contended.
            writer_busy(&mut adapter)?;
            assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Installed);
            assert_eq!(acquisitions.get(), 1);
            assert_eq!(
                step(&mut adapter).err(),
                Some(DocumentAdmissionError::Stale)
            );
            drop(adapter);
            assert!(original_ticket.validate().is_ok());
            let restored = match directory
                .lookup(&transaction, first.logical_start)
                .map_err(failure)?
            {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err("fresh original refetch not resident".into()),
            };
            assert_eq!(restored.range(), first);
            assert_eq!(restored.closed_position(), Some(descriptor.start));
            let mut oracle = [0u8; LARGE_FIELD_BYTES];
            let expected = expected_rich(0, LARGE_PARAGRAPHS, &mut oracle)?;
            assert!(restored.buffer().text.split_whitespace().eq(case
                .expected_title
                .split_whitespace()
                .chain(expected.split_whitespace())));
            // The remaining forgotten intervals are still Unknown. A
            // successful first refetch must not imply full residency.
            assert!(
                matches!(directory.closed_coverage_status(&transaction, &receipt),
                Ok(ClosedCoverageStatus::Unknown { occurrence }) if occurrence == first.logical_end)
            );
            drop(restored);
            drop(directory.evict(first).ok_or("refetched window missing")?);
            assert!(directory.forget(first));
            assert!(matches!(
                directory.closed_coverage_status(&transaction, &receipt),
                Ok(ClosedCoverageStatus::Unknown { occurrence: 0 })
            ));
            println!("DOC-P01 5000 native paragraphs: nodes={} source_bytes={} windows={} pages={} peak_observed_cache={} elapsed_us={}",
                end.nodes, end.bytes, installed_windows, end.pages, max_cache.max(peak), start.elapsed().as_micros());
            // Even successful first-window refetch cannot certify forgotten
            // ranges or general revision-pinned production recovery.
        } else {
            assert!(matches!(
                directory.closed_coverage_status(&transaction, &receipt),
                Ok(ClosedCoverageStatus::AllResident)
            ));
            // Independent bounded DOM oracle, not reconstructed from provider
            // fragments; same existing linearizer, no alternate cursor model.
            let expected = AomNode::new(0, Role::Document)
                .with_name(case.expected_title)
                .with_children(
                    RICH_PARAGRAPHS
                        .iter()
                        .enumerate()
                        .map(|(i, text)| AomNode::new(i + 1, Role::Paragraph).with_text(*text))
                        .collect(),
                );
            let expected_buffer = VirtualBuffer::from_aom(&expected);
            assert_eq!(observed_text, expected_buffer.text);
        }
        assert_eq!(receipt.coverage().position(), rich_position);
        drop(receipt);
        drop(assembly);
        drop(directory);
        assert!(!transaction.terminate(DocumentTerminal::Complete));
        drop(coverage);
        drop(cancel);
        drop(transaction);
        assert_eq!(cache()?, baseline_cache);
        assert_eq!(ingress()?, baseline_ingress);
        sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
        assert!(sink.is_closed());
        return Ok(());
    }
    assert!(!transaction.terminate(DocumentTerminal::Complete));
    drop(coverage);
    drop(cancel);
    drop(transaction);
    assert!(cache()? >= owner_charge);
    assert!(!drained.get());
    drop_charge.set(Some(cache()?));
    drop(owner);
    assert!(drained.get());
    // This final owner may also release the last transfer state: the
    // existing exact baseline assertion covers that combined drain.
    assert_eq!(cache()?, baseline_cache);
    assert_eq!(ingress()?, baseline_ingress);
    sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
    assert!(sink.is_closed());
    Ok(())
}

struct AcknowledgedSource {
    complete: Arc<AtomicBool>,
    cancel_staged: bool,
    rich_count: usize,
    browser: FixtureBrowser,
    #[cfg(test)]
    refusal: Option<RefusalCase>,
}
impl EventSource for AcknowledgedSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        #[cfg(test)]
        if let Some(refusal) = self.refusal {
            let body = "<p>Alpha e&#x301; document</p><p>Beta native &#x1f600; text</p><p>Gamma final paragraph</p>";
            crate::document_ia2_fixture::with_selected_document_origin(
                self.browser,
                RICH_PARAGRAPHS.len(),
                body,
                |case| {
                    acknowledged_walk_inner(
                        &sink,
                        case,
                        false,
                        RICH_PARAGRAPHS.len(),
                        None,
                        Some(refusal),
                    )
                },
            )
            .map_err(RuntimeError::EventSource)?;
            self.complete.store(true, Ordering::Release);
            return Ok(());
        }
        if self.rich_count == LARGE_PARAGRAPHS {
            use std::io::Write;
            crate::document_ia2_fixture::with_selected_document_writer(self.browser, Some(LARGE_PARAGRAPHS), |file| {
                let mut oracle = [0u8; LARGE_FIELD_BYTES];
                for index in 0..LARGE_PARAGRAPHS {
                    let text = expected_rich(index, LARGE_PARAGRAPHS, &mut oracle)
                        .map_err(std::io::Error::other)?;
                    write!(file, "<p>{text}</p>")?;
                }
                Ok(())
            }, |case| acknowledged_walk(&sink, case, false, LARGE_PARAGRAPHS, None))
        } else if self.rich_count != 0 {
            let body = "<p>Alpha e&#x301; document</p><p>Beta native &#x1f600; text</p><p>Gamma final paragraph</p>";
            crate::document_ia2_fixture::with_selected_document_origin(self.browser, RICH_PARAGRAPHS.len(), body, |case| acknowledged_walk(&sink, case, false, RICH_PARAGRAPHS.len(), None))
        } else {
            with_owned_structure_origin(|case| acknowledged_walk(&sink, case, self.cancel_staged, 0, None))
        }.map_err(RuntimeError::EventSource)?;
        self.complete.store(true, Ordering::Release);
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn is_active(&self) -> bool {
        false
    }
}
async fn run_acknowledged(
    cancel_staged: bool,
    rich_count: usize,
    browser: FixtureBrowser,
) -> Result<(), String> {
    run_acknowledged_inner(
        cancel_staged,
        rich_count,
        browser,
        #[cfg(test)]
        None,
    )
    .await
}

async fn run_acknowledged_inner(
    cancel_staged: bool,
    rich_count: usize,
    browser: FixtureBrowser,
    #[cfg(test)] refusal: Option<RefusalCase>,
) -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let complete = Arc::new(AtomicBool::new(false));
    let hook_started = Arc::new(AtomicBool::new(false));
    let platform = Platform {
        keyboard_hook: Box::new(NeverStartHook(hook_started.clone())),
        event_source: Box::new(AcknowledgedSource {
            complete: complete.clone(),
            cancel_staged,
            rich_count,
            browser,
            #[cfg(test)]
            refusal,
        }),
        synthesizers: Arc::new(SilentSynthesizers),
        ui_spawner: Box::new(NoUi),
        actions: None,
        clock: None,
        sounds: None,
        start_options: None,
    };
    let config = Config {
        layers: SettingsLayers::with_global(&settings),
        settings,
        settings_folder: None,
        first_start: false,
        speech_log: None,
        buffer: VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)),
        is_fixture: false,
        console: false,
    };
    let result = okur_runtime::host::run(platform, config, Exits::new()).await;
    assert!(
        complete.load(Ordering::Acquire),
        "acknowledged native fixture incomplete: {result:?}"
    );
    assert!(!hook_started.load(Ordering::Acquire));
    match result {
        Err(RuntimeError::EventSource(message))
            if message == "Accessibility ingress faulted during startup" =>
        {
            Ok(())
        }
        other => Err(format!("expected exact isolated retirement: {other:?}")),
    }
}
#[tokio::test(flavor = "current_thread")]
#[ignore = "previous exact native checkpoint passed; large forward case only"]
async fn chromium_ia2_charged_final_acknowledgement() -> Result<(), String> {
    run_acknowledged(false, 0, FixtureBrowser::Chrome).await
}
#[tokio::test(flavor = "current_thread")]
#[ignore = "previous exact native checkpoint passed; large forward case only"]
async fn chromium_ia2_charged_staged_child_cancellation() -> Result<(), String> {
    run_acknowledged(true, 0, FixtureBrowser::Chrome).await
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "previous exact native checkpoint passed; large forward case only"]
async fn chromium_ia2_closed_rich_semantic_publication() -> Result<(), String> {
    run_acknowledged(false, RICH_PARAGRAPHS.len(), FixtureBrowser::Chrome).await
}

#[tokio::test(flavor = "current_thread")]
async fn chromium_ia2_large_forward_semantic_coverage() -> Result<(), String> {
    run_acknowledged(false, LARGE_PARAGRAPHS, FixtureBrowser::Chrome).await
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "explicit installed native Edge qualification, no default browser fallback"]
async fn edge_ia2_closed_rich_semantic_publication() -> Result<(), String> {
    run_acknowledged(false, RICH_PARAGRAPHS.len(), FixtureBrowser::Edge).await
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "explicit installed native Edge qualification, actual large refetch and cleanup"]
async fn edge_ia2_large_forward_semantic_coverage() -> Result<(), String> {
    run_acknowledged(false, LARGE_PARAGRAPHS, FixtureBrowser::Edge).await
}

#[cfg(test)]
mod authority_refusal_tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "controlled original native Edge lease expiry; not historical causal proof"]
    async fn edge_authority_refusal_expired_lease() -> Result<(), String> {
        run_acknowledged_inner(
            false,
            RICH_PARAGRAPHS.len(),
            FixtureBrowser::Edge,
            Some(RefusalCase::ExpiredLease),
        )
        .await
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "actual original live writer, no provider query under writer"]
    async fn edge_authority_refusal_writer_busy() -> Result<(), String> {
        run_acknowledged_inner(
            false,
            RICH_PARAGRAPHS.len(),
            FixtureBrowser::Edge,
            Some(RefusalCase::WriterBusy),
        )
        .await
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "actual original native page credit cancelled before forward acquisition"]
    async fn edge_authority_refusal_cancelled_credit() -> Result<(), String> {
        run_acknowledged_inner(
            false,
            RICH_PARAGRAPHS.len(),
            FixtureBrowser::Edge,
            Some(RefusalCase::CancelledCredit),
        )
        .await
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "actual owned original Edge fixture cancellation"]
    async fn edge_authority_refusal_cancelled_origin() -> Result<(), String> {
        run_acknowledged_inner(
            false,
            RICH_PARAGRAPHS.len(),
            FixtureBrowser::Edge,
            Some(RefusalCase::CancelledOrigin),
        )
        .await
    }
}
