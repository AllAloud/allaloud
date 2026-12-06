//! Proposed production adapter boundary for the reviewed f31285d8 common
//! document/output reference. The existing host owns the transaction,
//! assembly, directory and semantic cursor. No native object, independent
//! queue, cursor or budget is created by this module.
//!
//! Enable only after D0 reviews the exact native/common source delta and
//! supplies the host consumer attachment. Native acquisition is confined to
//! the original registered owner; unsupported AX revision evidence stays
//! unsupported. Do not compile against the older W1 runtime by substitution.
use crate::provider_registration::ProviderRegistration;
use okur_core::semantic_contract::{DocumentAdmissionError as Rejection, ErrorCode};
use okur_core::AomNode;
use okur_runtime::events::document_publication::{
    AdmittedDocumentPage, ClosedBlockInstallation, ClosedDocumentAssembly, ClosedLineLookup,
    ClosedPageProgress, ClosedRefetchCredit, ClosedRefetchInstallation, ClosedRefetchObservation,
    ClosedRefetchRequest, DocumentDirectory, DocumentTransaction, PendingClosedRefetch,
    PublishedDocumentSegment,
};
use okur_runtime::speech::output_port::{BoundDocumentReading, OutputPort, ReadingSession};
use std::sync::Arc;
use xa11y_macos::{ReaderObservationReceipt, ReaderSession};

fn rejection(error: ErrorCode) -> Rejection {
    match error {
        ErrorCode::Busy => Rejection::WouldBlock,
        ErrorCode::Protected | ErrorCode::PermissionDenied => Rejection::Protected,
        ErrorCode::Unsupported => Rejection::Unsupported,
        _ => Rejection::Stale,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InstallPhase {
    Ingest,
    Prepare,
    Install,
    Drained,
    Rejected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowProgress {
    /// Original state is retained. Host scheduler may service existing
    /// demand or wait for credit, not re-read or restamp the source page.
    Busy,
    /// One bounded shared consumer step finished; continue with the
    /// same original admitted page on the next scheduling opportunity.
    Progress,
    /// All records on this page consumed. This is not document completion.
    PageDrained,
    /// Shared structural assembly observed end. Provider-end and host
    /// installation evidence remain separate.
    EndObserved,
    /// This exact operation is no longer resumable.
    Rejected(Rejection),
}

/// Holds precisely the already charged admitted page, never another
/// allocation or copy. Host retains the same assembly and directory on
/// each step. An abandoned partial operation requires original transfer
/// cancellation by the host, not a replacement page.
pub struct AdmittedWindowInstall<'a> {
    transaction: &'a DocumentTransaction,
    assembly: &'a mut ClosedDocumentAssembly,
    directory: &'a mut DocumentDirectory,
    page: Option<AdmittedDocumentPage>,
    original_ingested: bool,
    phase: InstallPhase,
}

impl<'a> AdmittedWindowInstall<'a> {
    pub fn new(
        transaction: &'a DocumentTransaction,
        assembly: &'a mut ClosedDocumentAssembly,
        directory: &'a mut DocumentDirectory,
        page: AdmittedDocumentPage,
    ) -> Self {
        Self {
            transaction,
            assembly,
            directory,
            page: Some(page),
            original_ingested: false,
            phase: InstallPhase::Ingest,
        }
    }

    /// These borrows bind all future steps to the same original shared
    /// consumer objects. Existing host demand can still be serviced on
    /// the same directory while an installation waits on build credit.
    pub fn with_directory<R>(
        &mut self,
        service: impl FnOnce(&DocumentTransaction, &mut DocumentDirectory) -> R,
    ) -> R {
        service(self.transaction, self.directory)
    }

    pub fn step(&mut self) -> WindowProgress {
        if matches!(self.phase, InstallPhase::Drained | InstallPhase::Rejected) {
            // An accidental extra step cannot turn an already drained
            // page into an abandoned partial operation on Drop.
            return WindowProgress::Rejected(Rejection::Stale);
        }
        let transaction = self.transaction;
        let assembly = &mut *self.assembly;
        let directory = &mut *self.directory;
        if transaction.terminal().is_some() {
            self.phase = InstallPhase::Rejected;
            return WindowProgress::Rejected(Rejection::Stale);
        }
        let result = match self.phase {
            InstallPhase::Ingest => {
                let Some(page) = self.page.as_ref() else {
                    return WindowProgress::Rejected(Rejection::Stale);
                };
                match assembly.ingest_page(transaction, page) {
                    Ok(ClosedPageProgress::NeedPage) => {
                        self.original_ingested = true;
                        self.phase = InstallPhase::Drained;
                        WindowProgress::PageDrained
                    }
                    Ok(ClosedPageProgress::End) => {
                        self.original_ingested = true;
                        self.phase = InstallPhase::Drained;
                        WindowProgress::EndObserved
                    }
                    Ok(ClosedPageProgress::UnitReady) => {
                        self.original_ingested = true;
                        self.phase = InstallPhase::Prepare;
                        WindowProgress::Progress
                    }
                    Err(Rejection::WouldBlock) => WindowProgress::Busy,
                    Err(error) => WindowProgress::Rejected(error),
                }
            }
            InstallPhase::Prepare => match assembly.prepare_staged(transaction, directory) {
                Ok(()) => {
                    self.phase = InstallPhase::Install;
                    WindowProgress::Progress
                }
                Err(Rejection::WouldBlock) => WindowProgress::Busy,
                Err(error) => WindowProgress::Rejected(error),
            },
            InstallPhase::Install => match assembly.install(transaction, directory) {
                ClosedBlockInstallation::Installed { retired } => {
                    // The existing cache ledger keeps any independently
                    // retained resident pins charged after eviction.
                    drop(retired);
                    if assembly.needs_same_page() {
                        self.phase = InstallPhase::Ingest;
                        WindowProgress::Progress
                    } else {
                        self.phase = InstallPhase::Drained;
                        WindowProgress::PageDrained
                    }
                }
                ClosedBlockInstallation::Retry => WindowProgress::Busy,
                ClosedBlockInstallation::Rejected(error) => WindowProgress::Rejected(error),
            },
            InstallPhase::Drained | InstallPhase::Rejected => {
                WindowProgress::Rejected(Rejection::Stale)
            }
        };
        if matches!(result, WindowProgress::Rejected(_)) {
            self.phase = InstallPhase::Rejected;
        }
        if self.phase == InstallPhase::Drained {
            drop(self.page.take());
        }
        result
    }
}

impl Drop for AdmittedWindowInstall<'_> {
    fn drop(&mut self) {
        // Shared ingest has checked exact page/transaction instance.
        // Only after that proof may we cancel an abandoned partial
        // original operation. Before it, the host retains responsibility
        // for its own original page/transfer retirement.
        if self.original_ingested && self.phase != InstallPhase::Drained {
            self.transaction.cancellation().cancel();
        }
        drop(self.page.take());
    }
}

#[allow(clippy::large_enum_variant)]
pub enum HostLine {
    Resident {
        segment: Arc<PublishedDocumentSegment>,
        local_line: usize,
    },
    Demand(ClosedRefetchRequest),
    Unknown {
        line: u64,
    },
}

/// Select through W2's actual original reading binding. No cursor movement
/// or output occurs here. Demand is registered in the existing W3 directory;
/// Unknown is not a native ordinal or a request to guess the missing range.
pub fn select_host_line(
    binding: &BoundDocumentReading,
    output: &OutputPort,
    session: &ReadingSession,
    transaction: &DocumentTransaction,
    directory: &mut DocumentDirectory,
    ordinal: u64,
) -> Result<HostLine, ErrorCode> {
    match binding.line(output, session, transaction, directory, ordinal)? {
        ClosedLineLookup::Resident {
            segment,
            local_line,
        } => Ok(HostLine::Resident {
            segment,
            local_line,
        }),
        ClosedLineLookup::Demand(descriptor) => binding
            .request_refetch(output, session, transaction, directory, descriptor)
            .map(HostLine::Demand),
        ClosedLineLookup::Unknown { line } => Ok(HostLine::Unknown { line }),
    }
}

/// Trusted provider-specific native acquisition implementation. No blanket
/// AX implementation: an independent positive original revision, sensitivity,
/// native range and root witness must exist for this exact provider. The
/// credit must cover every actual allocation/copy before native work.
/// Never fill before/after/range by echoing the request. The host must
/// decline unsupported providers; observer silence is not revision proof.
pub trait OriginalClosedRefetch {
    fn acquire(
        &mut self,
        reader: &ReaderSession,
        receipt: &ReaderObservationReceipt,
        credit: &ClosedRefetchCredit,
        allowed: &dyn Fn() -> bool,
    ) -> Result<(ClosedRefetchObservation, AomNode), Rejection>;

    /// Independently revalidate the original native revision/range after
    /// a retained acquisition, before consuming it in the shared finish.
    /// This must not acquire replacement content or refresh the request.
    fn revalidate(
        &mut self,
        reader: &ReaderSession,
        receipt: &ReaderObservationReceipt,
        credit: &ClosedRefetchCredit,
        observation: &ClosedRefetchObservation,
        allowed: &dyn Fn() -> bool,
    ) -> Result<(), Rejection>;
}

/// A real original acquisition result and its original credit, held
/// together. No retry reread, uncharged AOM copy or new descriptor.
pub struct AcquiredNativeRefetch {
    observation: ClosedRefetchObservation,
    root: AomNode,
    credit: ClosedRefetchCredit,
    original: (u64, okur_runtime::events::LiveContext, u64),
}

#[allow(clippy::large_enum_variant)]
pub enum NativeRefetchAcquisition {
    Acquired(AcquiredNativeRefetch),
    /// Busy before any native acquisition: preserve exact original credit.
    Retry(ClosedRefetchCredit),
    /// Host retires this original demand/transfer; never retry the native
    /// read as a replacement after a potentially consumed operation.
    Retire(Rejection),
}

/// Called only on the registered native AX owner. The host reserves the
/// original ClosedRefetchCredit and transfers that owned credit to this
/// existing owner through the D0-approved servicing route, not a new queue.
pub fn acquire_refetch(
    owner: &mut ProviderRegistration<'_>,
    credit: ClosedRefetchCredit,
    provider: &mut impl OriginalClosedRefetch,
    allowed: impl Fn() -> bool,
) -> NativeRefetchAcquisition {
    let preflight = (|| {
        owner.validate_original(&allowed).map_err(rejection)?;
        let (generation, context, epoch) = owner.original_authority().map_err(rejection)?;
        let request = credit.request();
        if owner.source() != request.source()
            || context.resolved.revision != Some(request.revision())
        {
            return Err(Rejection::Stale);
        }
        credit.validate()?;
        Ok((generation, context, epoch))
    })();
    let original = match preflight {
        Ok(original) => original,
        Err(Rejection::WouldBlock) => return NativeRefetchAcquisition::Retry(credit),
        Err(error) => return NativeRefetchAcquisition::Retire(error),
    };
    let result = (|| {
        let (reader, receipt) = owner.original_reader().map_err(rejection)?;
        let guard = || {
            owner.original_native_policy(&allowed)
                && reader.observation_unrevoked(receipt)
                && owner
                    .original_authority()
                    .is_ok_and(|current| current == original)
                && credit.validate().is_ok()
        };
        if !guard() {
            return Err(Rejection::Stale);
        }
        let result = provider.acquire(reader, receipt, &credit, &guard)?;
        if !guard() {
            return Err(Rejection::Stale);
        }
        Ok(result)
    })();
    let (observation, root) = match result {
        Ok(result) => result,
        Err(error) => return NativeRefetchAcquisition::Retire(error),
    };
    NativeRefetchAcquisition::Acquired(AcquiredNativeRefetch {
        observation,
        root,
        credit,
        original,
    })
}

#[allow(clippy::large_enum_variant)]
pub enum NativeRefetchPreparation {
    Prepared(PendingClosedRefetch),
    Retry(AcquiredNativeRefetch),
    /// Shared finish currently consumes its inputs even on late Busy.
    /// Until W3 provides retained finish retry, terminate this original
    /// operation instead of silently reading the native range again.
    Retire(Rejection),
}

impl AcquiredNativeRefetch {
    /// Preserve exact original backing on preflight Busy. The shared
    /// consumer validates actual original before/after/range and content
    /// equality; an unchanged digest does not grant native authority.
    pub fn prepare(
        self,
        owner: &mut ProviderRegistration<'_>,
        provider: &mut impl OriginalClosedRefetch,
        allowed: impl Fn() -> bool,
    ) -> NativeRefetchPreparation {
        let result = (|| {
            owner.validate_original(&allowed).map_err(rejection)?;
            if owner.original_authority().map_err(rejection)? != self.original {
                return Err(Rejection::Stale);
            }
            self.credit.validate()?;
            let (reader, receipt) = owner.original_reader().map_err(rejection)?;
            let guard = || {
                owner.original_native_policy(&allowed)
                    && reader.observation_unrevoked(receipt)
                    && owner
                        .original_authority()
                        .is_ok_and(|actual| actual == self.original)
                    && self.credit.validate().is_ok()
            };
            if !guard() {
                return Err(Rejection::Stale);
            }
            provider.revalidate(reader, receipt, &self.credit, &self.observation, &guard)?;
            if !guard() {
                return Err(Rejection::Stale);
            }
            self.credit.validate()
        })();
        match result {
            Ok(()) => {}
            Err(Rejection::WouldBlock) => return NativeRefetchPreparation::Retry(self),
            Err(error) => return NativeRefetchPreparation::Retire(error),
        }
        match self.credit.finish(self.observation, self.root) {
            Ok(pending) => NativeRefetchPreparation::Prepared(pending),
            Err(error) => NativeRefetchPreparation::Retire(error),
        }
    }
}

/// Called by the existing host consumer. On Busy the original prepared
/// window is returned by the shared installation API. Do not duplicate it,
/// reacquire native data, or advance the semantic cursor here.
pub fn install_refetch(
    transaction: &DocumentTransaction,
    directory: &mut DocumentDirectory,
    pending: PendingClosedRefetch,
) -> ClosedRefetchInstallation {
    directory.install_closed_refetch(transaction, pending)
}
