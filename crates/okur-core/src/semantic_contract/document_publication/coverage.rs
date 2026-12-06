//! Allocation-free logical coverage validation over caller-reserved stack
//! storage. This is a structural/fragment verifier, not a second AOM or
//! VirtualBuffer. Original native identity and provider end remain independent.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentFieldPresence {
    Absent,
    Present,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentFieldDeclarations {
    pub name: DocumentFieldPresence,
    pub text: DocumentFieldPresence,
    pub value: DocumentFieldPresence,
}
impl DocumentFieldDeclarations {
    fn required(self) -> Result<u8, ErrorCode> {
        let present = |field| match field {
            DocumentFieldPresence::Absent => Ok(false),
            DocumentFieldPresence::Present => Ok(true),
            DocumentFieldPresence::Unknown => Err(ErrorCode::UnknownCapability),
        };
        Ok(u8::from(present(self.name)?)
            | (u8::from(present(self.text)?) << 1)
            | (u8::from(present(self.value)?) << 2))
    }
}

fn field_bit(field: DocumentTextField) -> u8 {
    match field {
        DocumentTextField::Name => 1,
        DocumentTextField::Text => 2,
        DocumentTextField::Value => 4,
    }
}

/// A structural occurrence is not an object identity: a provider may expose
/// the same live object at multiple independently attested positions. Absolute
/// preorder ordinals make gaps, duplicate occurrences and parent links explicit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentNodeEnter {
    pub position: DocumentNodePosition,
    pub occurrence: u64,
    pub parent_occurrence: Option<u64>,
    pub known_children: Option<u64>,
    pub fields: DocumentFieldDeclarations,
}

#[derive(Clone, Copy)]
struct Frame {
    object: ObjectRef,
    occurrence: u64,
    children: u64,
    known_children: Option<u64>,
    fields_remaining: u8,
}

/// Opaque, caller-owned stack cell. Reserve its actual array capacity before
/// traversal. No text, native handles, recursive tree or derived index.
#[derive(Clone, Copy, Default)]
pub struct DocumentCoverageFrame(Option<Frame>);

/// A structural proof is not authority to declare provider end or publish.
/// Only a successful verifier can construct it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentStructuralCoverage {
    key: DocumentTransferKey,
    nodes: u64,
    utf8_bytes: u64,
}
impl DocumentStructuralCoverage {
    pub fn key(self) -> DocumentTransferKey {
        self.key
    }
    pub fn nodes(self) -> u64 {
        self.nodes
    }
    pub fn utf8_bytes(self) -> u64 {
        self.utf8_bytes
    }
}

/// Full-snapshot preorder coverage. Each node's declared fields are streamed
/// before its children. Child count, when known, is exact; an unknown count
/// still requires a provider-attested close. No dynamic allocation occurs here.
pub struct DocumentCoverageVerifier<'a> {
    begin: DocumentBegin,
    frames: &'a mut [DocumentCoverageFrame],
    depth: usize,
    nodes: u64,
    utf8_bytes: u64,
    closed_root: bool,
    fragment: Option<DocumentFragmentCoverage>,
}

impl<'a> DocumentCoverageVerifier<'a> {
    pub fn new(
        begin: DocumentBegin,
        frames: &'a mut [DocumentCoverageFrame],
    ) -> Result<Self, ErrorCode> {
        if begin.snapshot != DocumentSnapshot::Full {
            return Err(ErrorCode::Unsupported);
        }
        if frames.is_empty() || frames.len() > MAX_LIVE_NATIVE_TOKENS {
            return Err(ErrorCode::InvalidBudget);
        }
        frames.fill(DocumentCoverageFrame::default());
        Ok(Self {
            begin,
            frames,
            depth: 0,
            nodes: 0,
            utf8_bytes: 0,
            closed_root: false,
            fragment: None,
        })
    }

    fn top(&self) -> Option<Frame> {
        self.depth
            .checked_sub(1)
            .and_then(|index| self.frames.get(index))
            .and_then(|frame| frame.0)
    }
    fn top_mut(&mut self) -> Option<&mut Frame> {
        self.depth
            .checked_sub(1)
            .and_then(|index| self.frames.get_mut(index))
            .and_then(|frame| frame.0.as_mut())
    }

    pub fn active_occurrence(&self) -> Option<u64> {
        self.top().map(|frame| frame.occurrence)
    }

    pub fn enter(&mut self, node: DocumentNodeEnter) -> Result<(), ErrorCode> {
        let object = node.position.object;
        if !object.belongs_to(self.begin.key.scope) {
            return Err(ErrorCode::Stale);
        }
        if self.closed_root || self.fragment.is_some() || node.occurrence != self.nodes {
            return Err(ErrorCode::InvalidBoundary);
        }
        if self.depth >= self.frames.len() {
            // Provider-supplied depth budget exhausted. Never pretend complete
            // or allocate a recursive tree to evade that limit.
            return Err(ErrorCode::InvalidBudget);
        }
        if self
            .frames
            .iter()
            .take(self.depth)
            .any(|frame| frame.0.is_some_and(|ancestor| ancestor.object == object))
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let required = node.fields.required()?;
        let next_nodes = self
            .nodes
            .checked_add(1)
            .ok_or(ErrorCode::InvalidBoundary)?;
        if self
            .begin
            .known_nodes
            .is_some_and(|total| next_nodes > total)
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        match self.top() {
            Some(parent) => {
                if parent.fields_remaining != 0
                    || node.position.parent != Some(parent.object)
                    || node.parent_occurrence != Some(parent.occurrence)
                    || node.position.ordinal != parent.children
                    || parent
                        .known_children
                        .is_some_and(|count| parent.children >= count)
                {
                    return Err(ErrorCode::InvalidBoundary);
                }
                let children = parent
                    .children
                    .checked_add(1)
                    .ok_or(ErrorCode::InvalidBoundary)?;
                self.top_mut().ok_or(ErrorCode::Fault)?.children = children;
            }
            None => {
                if self.nodes != 0
                    || object != self.begin.key.root.object
                    || node.position.parent.is_some()
                    || node.parent_occurrence.is_some()
                    || node.position.ordinal != 0
                {
                    return Err(ErrorCode::InvalidBoundary);
                }
            }
        }
        self.frames
            .get_mut(self.depth)
            .ok_or(ErrorCode::InvalidBudget)?
            .0 = Some(Frame {
            object,
            occurrence: node.occurrence,
            children: 0,
            known_children: node.known_children,
            fields_remaining: required,
        });
        self.depth = self.depth.checked_add(1).ok_or(ErrorCode::InvalidBudget)?;
        self.nodes = next_nodes;
        Ok(())
    }

    pub fn fragment(
        &mut self,
        fragment: &DocumentTextFragment<'_>,
        native_continuity_attested: bool,
    ) -> Result<(), ErrorCode> {
        let top = self.top().ok_or(ErrorCode::InvalidBoundary)?;
        if fragment.key != self.begin.key || fragment.object != top.object {
            return Err(ErrorCode::Stale);
        }
        let bit = field_bit(fragment.field);
        // Field order is explicit and cannot interleave with child traversal.
        if top.fields_remaining & bit == 0
            || top.fields_remaining & (bit - 1) != 0
            || top.children != 0
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let next_total = self
            .utf8_bytes
            .checked_add(document_fragment_units(
                fragment.text,
                OffsetUnit::Utf8Byte,
            )?)
            .ok_or(ErrorCode::InvalidBoundary)?;
        if let Some(coverage) = self.fragment.as_mut() {
            coverage.accept(fragment, native_continuity_attested)?;
        } else {
            let initial = match fragment.coordinate {
                FragmentCoordinate::Numeric { unit, start, .. } => FragmentCoordinate::Numeric {
                    unit,
                    start,
                    end: start,
                },
                FragmentCoordinate::Opaque { token } => FragmentCoordinate::Opaque { token },
            };
            let mut coverage =
                DocumentFragmentCoverage::new(self.begin.key, top.object, fragment.field, initial)?;
            coverage.accept(fragment, native_continuity_attested)?;
            self.fragment = Some(coverage);
        }
        self.utf8_bytes = next_total;
        if self
            .fragment
            .as_ref()
            .is_some_and(DocumentFragmentCoverage::is_complete)
        {
            self.top_mut().ok_or(ErrorCode::Fault)?.fields_remaining &= !bit;
            self.fragment = None;
        }
        Ok(())
    }

    pub fn leave(&mut self, object: ObjectRef, occurrence: u64) -> Result<(), ErrorCode> {
        let top = self.top().ok_or(ErrorCode::InvalidBoundary)?;
        if top.object != object
            || top.occurrence != occurrence
            || top.fields_remaining != 0
            || self.fragment.is_some()
            || top
                .known_children
                .is_some_and(|expected| expected != top.children)
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let next = self
            .depth
            .checked_sub(1)
            .ok_or(ErrorCode::InvalidBoundary)?;
        self.frames.get_mut(next).ok_or(ErrorCode::Fault)?.0 = None;
        self.depth = next;
        self.closed_root = next == 0;
        Ok(())
    }

    pub fn proof(&self) -> Result<DocumentStructuralCoverage, ErrorCode> {
        if !self.closed_root
            || self.depth != 0
            || self.fragment.is_some()
            || self
                .begin
                .known_nodes
                .is_some_and(|known| known != self.nodes)
        {
            return Err(ErrorCode::Partial);
        }
        Ok(DocumentStructuralCoverage {
            key: self.begin.key,
            nodes: self.nodes,
            utf8_bytes: self.utf8_bytes,
        })
    }
}
