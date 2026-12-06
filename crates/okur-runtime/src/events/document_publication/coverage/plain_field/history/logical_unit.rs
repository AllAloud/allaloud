//! W2 handoff for one *closed* logical unit. Input pieces are not speech
//! units. A renderer must preserve whole-unit semantics and its own original
//! reading/output authority. Missing history is never synthesized.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlainLogicalUnit {
    Word(u64),
    Line(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlainUnitExtent {
    pub unit: PlainLogicalUnit,
    pub object: ObjectRef,
    pub occurrence: u64,
    pub line: u64,
    /// Absolute normalized field offsets, excluding inter-line separators.
    pub start: u64,
    pub end: u64,
}

/// Exact semantic coordinates of a closed logical unit in the restricted
/// unnamed-document/sole-plain-paragraph publication. These are original
/// VirtualBuffer coordinates, not native offsets or cursor authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlainGlobalUnit {
    pub key: DocumentTransferKey,
    pub object: ObjectRef,
    pub occurrence: u64,
    pub unit: PlainLogicalUnit,
    pub line: u64,
    pub start: u64,
    pub end: u64,
}

/// Only an actually observed closure mints a reader. This owns metadata
/// and one closure pin plus at most one charged input pin, never whole text.
#[allow(clippy::large_enum_variant)]
pub enum PlainUnitOpen {
    Ready(PlainUnitReader),
    Demand(PlainPieceDescriptor),
    Unknown,
}

#[allow(clippy::large_enum_variant)]
pub enum PlainUnitInput<'a> {
    /// Text is borrowed from the exact resident piece; W2 must not treat
    /// this as an independently rendered or dispatchable utterance.
    Slice {
        text: &'a str,
        start: u64,
        end: u64,
    },
    Demand(PlainPieceDescriptor),
    Unknown {
        offset: u64,
    },
    Exhausted,
}

/// Non-cloneable, cache-charged, exact original transfer and unit closure.
/// A pending input pin survives eviction/forget and retry; the renderer
/// acknowledges consumption, not native completion or cursor movement.
pub struct PlainUnitReader {
    state: Arc<TransferState>,
    extent: PlainUnitExtent,
    next: u64,
    rewound: bool,
    closure: Arc<PublishedPlainPiece>,
    pending: Option<(Arc<PublishedPlainPiece>, u64)>,
    _lease: CacheLease,
}

impl DocumentPlainFieldBuilder {
    pub fn open_logical_unit(
        &self,
        transaction: &DocumentTransaction,
        unit: PlainLogicalUnit,
    ) -> Result<PlainUnitOpen, Rejection> {
        let lookup = match unit {
            PlainLogicalUnit::Word(ordinal) => self.published_word(transaction, ordinal)?,
            PlainLogicalUnit::Line(ordinal) => self.published_line_end(transaction, ordinal)?,
        };
        let pin = match lookup {
            PlainHistoryLookup::Resident(pin) => pin,
            PlainHistoryLookup::Demand(desc) => return Ok(PlainUnitOpen::Demand(desc)),
            PlainHistoryLookup::Unknown => return Ok(PlainUnitOpen::Unknown),
        };
        pin.validate(transaction)?;
        let d = pin.descriptor();
        let (start, end) = match unit {
            PlainLogicalUnit::Word(ordinal) => {
                let index = usize::try_from(
                    ordinal
                        .checked_sub(d.word_ordinal_start)
                        .ok_or(Rejection::InvalidChunk)?,
                )
                .map_err(|_| Rejection::InvalidChunk)?;
                let &(a, b) = pin.words().get(index).ok_or(Rejection::InvalidChunk)?;
                (
                    d.line_start.checked_add(a).ok_or(Rejection::InvalidChunk)?,
                    d.line_start.checked_add(b).ok_or(Rejection::InvalidChunk)?,
                )
            }
            PlainLogicalUnit::Line(_) => {
                if !d.line_end {
                    return Err(Rejection::InvalidChunk);
                }
                (
                    d.line_start,
                    d.utf8_start
                        .checked_add(pin.text().len() as u64)
                        .ok_or(Rejection::InvalidChunk)?,
                )
            }
        };
        let end_bound = d
            .utf8_start
            .checked_add(pin.text().len() as u64)
            .ok_or(Rejection::InvalidChunk)?;
        if start > end || end > end_bound {
            return Err(Rejection::InvalidChunk);
        }
        let lease = CacheBudget::reserve(
            &self.state._lease.0,
            std::mem::size_of::<PlainUnitReader>() + 32,
        )?;
        self.state.validate(&self.sink)?;
        Ok(PlainUnitOpen::Ready(PlainUnitReader {
            state: self.state.clone(),
            extent: PlainUnitExtent {
                unit,
                object: d.object,
                occurrence: d.occurrence,
                line: d.line_ordinal,
                start,
                end,
            },
            next: start,
            rewound: false,
            closure: pin,
            pending: None,
            _lease: lease,
        }))
    }
}

impl PlainUnitReader {
    pub fn extent(&self) -> PlainUnitExtent {
        self.extent
    }
    /// The original sole plain paragraph has no title/role prefix and
    /// every previous observed logical line is nonempty. The original
    /// Builder inserts exactly one UTF-8 newline between such lines.
    /// No inferred raw/native position and no input-progress commitment.
    /// For richer future field publications this mapping must be replaced
    /// by an independently established document placement, not reused.
    pub fn global_unit(
        &self,
        transaction: &DocumentTransaction,
    ) -> Result<PlainGlobalUnit, Rejection> {
        self.validate(transaction)?;
        let e = self.extent;
        if e.occurrence != 1 || e.start >= e.end {
            return Err(Rejection::Unsupported);
        }
        let result = PlainGlobalUnit {
            key: self.state.key,
            object: e.object,
            occurrence: e.occurrence,
            unit: e.unit,
            line: e.line,
            start: e.start.checked_add(e.line).ok_or(Rejection::InvalidChunk)?,
            end: e.end.checked_add(e.line).ok_or(Rejection::InvalidChunk)?,
        };
        self.validate(transaction)?;
        Ok(result)
    }

    pub fn next_offset(&self) -> u64 {
        self.next
    }
    pub fn key(&self) -> DocumentTransferKey {
        self.state.key
    }
    pub fn validate(&self, transaction: &DocumentTransaction) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        self.closure.validate(transaction)
    }
    /// Lookup never advances the logical input cursor. A held pin stays
    /// valid across eviction, but never across original authority retirement.
    pub fn input<'a>(
        &'a mut self,
        transaction: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
    ) -> Result<PlainUnitInput<'a>, Rejection> {
        self.validate(transaction)?;
        if !Arc::ptr_eq(&self.state, &builder.state) {
            return Err(Rejection::Stale);
        }
        if self.next == self.extent.end {
            return Ok(PlainUnitInput::Exhausted);
        }
        if self.pending.is_none() {
            let d = self.closure.descriptor();
            let closure_end = d
                .utf8_start
                .checked_add(self.closure.text().len() as u64)
                .ok_or(Rejection::InvalidChunk)?;
            let lookup = if d.utf8_start <= self.next && self.next < closure_end {
                PlainHistoryLookup::Resident(self.closure.clone())
            } else {
                builder.published_byte(transaction, self.next)?
            };
            let pin = match lookup {
                PlainHistoryLookup::Resident(pin) => pin,
                PlainHistoryLookup::Demand(desc) => return Ok(PlainUnitInput::Demand(desc)),
                PlainHistoryLookup::Unknown => {
                    return Ok(PlainUnitInput::Unknown { offset: self.next })
                }
            };
            pin.validate(transaction)?;
            let d = pin.descriptor();
            if d.object != self.extent.object
                || d.occurrence != self.extent.occurrence
                || d.line_ordinal != self.extent.line
            {
                return Err(Rejection::InvalidChunk);
            }
            let end = d
                .utf8_start
                .checked_add(pin.text().len() as u64)
                .ok_or(Rejection::InvalidChunk)?
                .min(self.extent.end);
            if self.next < d.utf8_start || self.next >= end {
                return Err(Rejection::InvalidChunk);
            }
            let from =
                usize::try_from(self.next - d.utf8_start).map_err(|_| Rejection::InvalidChunk)?;
            let to = usize::try_from(end - d.utf8_start).map_err(|_| Rejection::InvalidChunk)?;
            pin.text().get(from..to).ok_or(Rejection::InvalidChunk)?;
            self.pending = Some((pin, end));
        }
        self.validate(transaction)?;
        let (pin, end) = self.pending.as_ref().ok_or(Rejection::InvalidChunk)?;
        let base = pin.descriptor().utf8_start;
        let start = usize::try_from(self.next.checked_sub(base).ok_or(Rejection::InvalidChunk)?)
            .map_err(|_| Rejection::InvalidChunk)?;
        let stop = usize::try_from(end.checked_sub(base).ok_or(Rejection::InvalidChunk)?)
            .map_err(|_| Rejection::InvalidChunk)?;
        let text = pin.text().get(start..stop).ok_or(Rejection::InvalidChunk)?;
        Ok(PlainUnitInput::Slice {
            text,
            start: self.next,
            end: *end,
        })
    }
    /// W2 may perform one full grammar preflight followed by one
    /// rendering traversal over this exact closed original unit. Rewind
    /// only after exhausting the first traversal, without renewing any
    /// native/reading authority or retaining a second whole-unit buffer.
    /// Missing history remains Demand/Unknown on the second traversal.
    pub fn rewind_after_preflight(
        &mut self,
        transaction: &DocumentTransaction,
    ) -> Result<(), Rejection> {
        self.validate(transaction)?;
        if self.rewound || self.next != self.extent.end || self.pending.is_some() {
            return Err(Rejection::InvalidChunk);
        }
        let live = transaction
            .sink
            .live
            .try_read()
            .map_err(|_| Rejection::WouldBlock)?;
        validate_locked(
            &transaction.sink,
            &live,
            self.state.key,
            self.state.generation,
            self.state.epoch,
        )?;
        let _commit = self
            .state
            .commit
            .try_lock()
            .map_err(|_| Rejection::WouldBlock)?;
        if self.state.terminal.get().is_some() {
            return Err(Rejection::Stale);
        }
        self.next = self.extent.start;
        self.rewound = true;
        Ok(())
    }

    /// Only exact pending input consumption advances this internal
    /// renderer cursor. W2 independently commits actual native progress.
    pub fn consume(
        &mut self,
        transaction: &DocumentTransaction,
        start: u64,
        end: u64,
    ) -> Result<(), Rejection> {
        self.validate(transaction)?;
        if start != self.next || self.pending.as_ref().map(|(_, end)| *end) != Some(end) {
            return Err(Rejection::Stale);
        }
        // Short original authority fence; no native/render work under lock.
        {
            let live = transaction
                .sink
                .live
                .try_read()
                .map_err(|_| Rejection::WouldBlock)?;
            validate_locked(
                &transaction.sink,
                &live,
                self.state.key,
                self.state.generation,
                self.state.epoch,
            )?;
            let _commit = self
                .state
                .commit
                .try_lock()
                .map_err(|_| Rejection::WouldBlock)?;
            if self.state.terminal.get().is_some() {
                return Err(Rejection::Stale);
            }
            self.next = end;
        }
        self.pending = None;
        Ok(())
    }
}
