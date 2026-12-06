//! Owner-end evidence and semantic publication linkage for the isolated
//! closed-window pipeline. This does not enable a Complete terminal:
//! production owner attestation and revision-pinned recovery remain gates.
use super::*;
use okur_core::semantic_contract::ScopeState;

/// Independently observed by the registered native owner when the original
/// traversal actually exhausts. A page's next=None is not this observation.
/// No synthetic request echo in a production adapter. All fields are
/// fixture-only until D0 approves a native owner binding.
#[derive(Clone, Copy)]
pub struct ClosedProviderEndObservation {
    pub source: SourceRef,
    pub before: ScopeState,
    pub after: ScopeState,
    pub permission: Permission,
    pub sensitivity: Sensitivity,
    pub final_sequence: Sequence,
    pub observed_nodes: u64,
    pub observed_utf8_bytes: u64,
    pub root_exhausted: bool,
}

/// Private-construction end evidence, tied to the exact transfer instance.
/// Holds charged metadata only. This is not authority for actions/output.
pub struct ClosedEndReceipt {
    state: Arc<TransferState>,
    coverage: ClosedSemanticCoverage,
    _lease: CacheLease,
}
impl ClosedEndReceipt {
    pub fn coverage(&self) -> ClosedSemanticCoverage {
        self.coverage
    }
}

/// A verified end is distinct from the ability to read all prior content.
#[allow(clippy::large_enum_variant)]
pub enum ClosedCoverageStatus {
    AllResident,
    Demand(ClosedWindowDescriptor),
    Unknown { occurrence: u64 },
}

impl ClosedDocumentAssembly {
    /// Bind independently observed provider exhaustion to the exact accepted
    /// structural proof and installed semantic coverage. Neither proof alone
    /// nor a caller-supplied end flag can establish this receipt.
    pub fn confirm_provider_end(
        &self,
        transaction: &DocumentTransaction,
        structural: AcceptedDocumentCoverage,
        observation: ClosedProviderEndObservation,
    ) -> Result<ClosedEndReceipt, Rejection> {
        if !self.same_transfer(transaction) {
            return Err(Rejection::Stale);
        }
        let coverage = self.coverage(transaction, structural)?;
        let key = coverage.key();
        if observation.source != key.source {
            return Err(Rejection::Stale);
        }
        if observation.permission != Permission::Granted
            || observation.sensitivity != Sensitivity::Ordinary
        {
            return Err(Rejection::Protected);
        }
        for resolved in [&observation.before, &observation.after] {
            key.validate(resolved, observation.sensitivity)
                .map_err(|_| Rejection::Stale)?;
        }
        if !observation.root_exhausted
            || observation.final_sequence != coverage.final_sequence()
            || observation.observed_nodes != coverage.nodes()
            || observation.observed_utf8_bytes != coverage.source_utf8_bytes()
        {
            return Err(Rejection::InvalidChunk);
        }
        if transaction.state.worker_active.load(Ordering::Acquire) {
            return Err(Rejection::WouldBlock);
        }
        let lease = CacheBudget::reserve(
            &transaction.state._lease.0,
            std::mem::size_of::<ClosedEndReceipt>() + 32,
        )?;
        let state = transaction
            .sink
            .live
            .try_read()
            .map_err(|_| Rejection::WouldBlock)?;
        validate_locked(
            &transaction.sink,
            &state,
            key,
            transaction.state.generation,
            transaction.state.epoch,
        )?;
        let _commit = transaction
            .state
            .commit
            .try_lock()
            .map_err(|_| Rejection::WouldBlock)?;
        if transaction.terminal().is_some() {
            return Err(Rejection::Stale);
        }
        match transaction.state.native_traversal.load(Ordering::Acquire) {
            native_traversal::OWNED => return Err(Rejection::WouldBlock),
            native_traversal::DRAINED => return Err(Rejection::InvalidChunk),
            _ => {}
        }
        Ok(ClosedEndReceipt {
            state: transaction.state.clone(),
            coverage,
            _lease: lease,
        })
    }
}

impl DocumentDirectory {
    fn validate_end(
        &self,
        transaction: &DocumentTransaction,
        receipt: &ClosedEndReceipt,
    ) -> Result<(), Rejection> {
        self.validate(transaction)?;
        if !self.closed_mode || !Arc::ptr_eq(&receipt.state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        Ok(())
    }

    /// Whole-document operations can use this only while the original
    /// revision is current. Stop at the first evicted/forgotten interval,
    /// even when the end receipt proves total logical coverage.
    pub fn closed_coverage_status(
        &self,
        transaction: &DocumentTransaction,
        receipt: &ClosedEndReceipt,
    ) -> Result<ClosedCoverageStatus, Rejection> {
        self.validate_end(transaction, receipt)?;
        let mut occurrence = 0;
        for _ in 0..self.entries.len() {
            let Some(entry) = self
                .entries
                .iter()
                .find(|entry| entry.anchor.range.logical_start == occurrence)
            else {
                return Ok(ClosedCoverageStatus::Unknown { occurrence });
            };
            let descriptor = entry.descriptor().ok_or(Rejection::InvalidChunk)?;
            if entry.resident.is_none() {
                return Ok(ClosedCoverageStatus::Demand(descriptor));
            }
            occurrence = descriptor.anchor.range.logical_end;
            if occurrence == receipt.coverage.nodes() {
                if descriptor.end != receipt.coverage.position() {
                    return Err(Rejection::InvalidChunk);
                }
                self.validate_end(transaction, receipt)?;
                return Ok(ClosedCoverageStatus::AllResident);
            }
            if occurrence > receipt.coverage.nodes() {
                return Err(Rejection::InvalidChunk);
            }
        }
        Ok(ClosedCoverageStatus::Unknown { occurrence })
    }

    /// A verified end permits exact logical unit bounds even after
    /// eviction. Inside the known total, missing coverage is still Unknown
    /// or Demand; it is never a false end. A caller must use the original
    /// end receipt rather than infer completeness from a local window.
    pub fn closed_text_unit_to_end(
        &self,
        transaction: &DocumentTransaction,
        receipt: &ClosedEndReceipt,
        unit: ClosedTextUnit,
        index: u64,
    ) -> Result<Option<ClosedTextLookup>, Rejection> {
        self.validate_end(transaction, receipt)?;
        let total = unit.ordinal(receipt.coverage.position());
        if index >= total {
            self.validate_end(transaction, receipt)?;
            return Ok(None);
        }
        let result = self.closed_text_unit(transaction, unit, index)?;
        self.validate_end(transaction, receipt)?;
        Ok(Some(result))
    }

    /// A forward structure search may report end only if its existing
    /// gap-aware traversal reached the exact verified logical boundary.
    pub fn next_closed_structure_to_end(
        &self,
        transaction: &DocumentTransaction,
        receipt: &ClosedEndReceipt,
        origin: DocumentSegmentRange,
        local_offset: usize,
        kind: ClosedStructure,
    ) -> Result<Option<ClosedStructureLookup>, Rejection> {
        self.validate_end(transaction, receipt)?;
        if !self
            .entries
            .iter()
            .any(|entry| entry.anchor.range == origin)
        {
            return Ok(Some(ClosedStructureLookup::Unknown {
                occurrence: origin.logical_start,
            }));
        }
        let result = self.next_closed_structure(transaction, origin, local_offset, kind)?;
        if matches!(result, ClosedStructureLookup::Unknown { occurrence } if occurrence == receipt.coverage.nodes())
        {
            self.validate_end(transaction, receipt)?;
            return Ok(None); // verified end, not a missing window
        }
        Ok(Some(result))
    }
}
