//! Staged production page-consumer adapter, exact W3 259aaee0.
//! Integrate into the existing serial Windows page worker after D0 review.
//! Accepts an existing original transaction, verifier, native traversal
//! owner and charged directory; never establishes provider permission,
//! creates a second receiver or acquires content outside the shared credit.
//! Native acquisition and independently observed end evidence remain the
//! native owner's responsibility. No activation or Complete terminal.
mod host_handoff;
use crate::native_context::NativeObservationTicket;
pub use host_handoff::{HostDocumentParts, WindowsDocumentHandoff};
use okur_core::semantic_contract::{
    DocumentAdmissionError as Rejection, DocumentPageAllowance, DocumentPageHeader,
};
use okur_runtime::events::document_publication::{
    AdmittedDocumentPage, ClosedBlockInstallation, ClosedDocumentAssembly, ClosedEndReceipt,
    ClosedPageProgress, ClosedProviderEndObservation, DocumentCredit, DocumentDirectory,
    DocumentNativeTraversal, DocumentTransaction, LinkedDocumentConsumer, NativeTraversalCommit,
    StructuredAdmission, StructuredDocumentPage, StructuredStage,
};

/// Each pending state owns the exact original page; never rebuild a
/// provider reply after Busy. The enum moves existing charged storage.
// Existing charged page storage is moved inline, never boxed or copied.
#[allow(clippy::large_enum_variant)]
enum Pending {
    Stage(DocumentPageHeader, StructuredDocumentPage),
    Accept,
    Acknowledge(AdmittedDocumentPage),
    Ingest(AdmittedDocumentPage),
    Prepare(AdmittedDocumentPage),
    Install(AdmittedDocumentPage),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PublicationStep {
    Progress,
    Busy,
    NeedPage,
    ForwardEnd,
}

/// Returned pages retain the original reservation. An inline variant is
/// intentional: boxing the page would introduce another allocation.
#[allow(clippy::large_enum_variant)]
#[must_use]
pub enum Submission {
    Queued,
    Returned {
        reason: Rejection,
        page: StructuredDocumentPage,
    },
}

/// Keep the original transaction borrowed for the entire linked walk.
/// One owner, one page in flight, one directory. The caller services
/// demand using the existing directory API on this same serial worker.
/// No separate scheduler, cursor, buffer or semantic reducer.
pub struct WindowsBoundedDocumentConsumer<'a, T> {
    linked: LinkedDocumentConsumer<'a>,
    original_native: Option<NativeObservationTicket>,
    owner: Option<DocumentNativeTraversal<T>>,
    directory: Option<DocumentDirectory>,
    assembly: ClosedDocumentAssembly,
    pending: Option<Pending>,
    forward_end: bool,
    end_observation: Option<ClosedProviderEndObservation>,
    installed: bool,
}

impl<'a, T: NativeTraversalCommit> WindowsBoundedDocumentConsumer<'a, T> {
    pub fn new(
        linked: LinkedDocumentConsumer<'a>,
        original_native: NativeObservationTicket,
        owner: DocumentNativeTraversal<T>,
        directory: DocumentDirectory,
        assembly: ClosedDocumentAssembly,
    ) -> Self {
        Self {
            linked,
            original_native: Some(original_native),
            owner: Some(owner),
            directory: Some(directory),
            assembly,
            pending: None,
            forward_end: false,
            end_observation: None,
            installed: false,
        }
    }

    /// The original receipt must have been issued before provider
    /// acquisition. A still-current receipt is only negative evidence;
    /// the shared transfer and independent provider witness remain required.
    fn fence_original(&mut self) -> Result<(), Rejection> {
        if self.installed {
            return Err(Rejection::Stale);
        }
        if self
            .original_native
            .as_ref()
            .is_none_or(|ticket| ticket.validate().is_err())
            || self.linked.transaction().terminal().is_some()
        {
            return self.reject(Rejection::Stale);
        }
        Ok(())
    }

    pub fn reserve_next(
        &mut self,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<DocumentCredit, Rejection> {
        self.fence_original()?;
        if self.forward_end || self.owner.is_none() {
            return Err(Rejection::Stale);
        }
        if self.pending.is_some() {
            return Err(Rejection::WouldBlock);
        }
        let credit = self.linked.reserve_page(allowance, scratch_bytes)?;
        self.fence_original()?;
        Ok(credit)
    }

    pub fn native_mut<'b>(
        &'b mut self,
        credit: &'b DocumentCredit,
    ) -> Result<&'b mut T, Rejection> {
        self.fence_original()?;
        if self.pending.is_some() {
            return Err(Rejection::WouldBlock);
        }
        self.owner
            .as_mut()
            .ok_or(Rejection::Stale)?
            .native_mut(credit)
    }

    /// Returns the original page when the consumer cannot accept it.
    /// No new provider acquisition until the existing page is drained.
    pub fn submit(
        &mut self,
        header: DocumentPageHeader,
        page: StructuredDocumentPage,
    ) -> Submission {
        if let Err(reason) = self.fence_original() {
            // Retire the native owner while the supplied page still
            // owns the original reservation, then return that page.
            return Submission::Returned { reason, page };
        }
        if self.forward_end || self.owner.is_none() || self.installed {
            return Submission::Returned {
                reason: Rejection::Stale,
                page,
            };
        }
        if self.pending.is_some() {
            return Submission::Returned {
                reason: Rejection::WouldBlock,
                page,
            };
        }
        self.pending = Some(Pending::Stage(header, page));
        Submission::Queued
    }

    /// Only the existing shared directory is used for demand/eviction.
    /// It independently checks transaction identity at every operation.
    pub fn directory_mut(
        &mut self,
    ) -> Result<(&DocumentTransaction, &mut DocumentDirectory), Rejection> {
        self.fence_original()?;
        Ok((
            self.linked.transaction(),
            self.directory.as_mut().ok_or(Rejection::Stale)?,
        ))
    }

    fn reject<R>(&mut self, reason: Rejection) -> Result<R, Rejection> {
        // Retirement precedes release of charged native ownership. Dropping
        // the owner still executes actual local resource drainage; no retry
        // on an unknown native acknowledgement or partial semantic mutation.
        self.linked.transaction().cancellation().cancel();
        // Keep the original admitted page and its backing credit alive
        // through native release, including cancellation during install.
        drop(self.owner.take());
        self.pending = None;
        Err(reason)
    }

    fn retain(
        &mut self,
        pending: Pending,
        reason: Rejection,
    ) -> Result<PublicationStep, Rejection> {
        if reason == Rejection::WouldBlock && self.linked.transaction().terminal().is_none() {
            self.pending = Some(pending);
            self.fence_original()?;
            Ok(PublicationStep::Busy)
        } else {
            // Do not release the original page before logical retirement.
            self.pending = Some(pending);
            self.reject(reason)
        }
    }

    fn drained(&mut self, page: AdmittedDocumentPage) -> Result<PublicationStep, Rejection> {
        // A callback can retire the receipt during a native acknowledgement
        // or shared installation. Do not report progress on that receipt.
        self.fence_original()?;
        self.forward_end = page.header().next.is_none();
        drop(page);
        Ok(if self.forward_end {
            PublicationStep::ForwardEnd
        } else {
            PublicationStep::NeedPage
        })
    }

    /// Execute one shared transition, then return to the existing worker.
    /// Busy keeps the exact original page or prepared block. No spin, sleep,
    /// new queue, or lease refresh. Caller services demand before retry.
    pub fn step(&mut self) -> Result<PublicationStep, Rejection> {
        self.fence_original()?;
        let Some(pending) = self.pending.take() else {
            return Ok(if self.forward_end {
                PublicationStep::ForwardEnd
            } else {
                PublicationStep::NeedPage
            });
        };
        match pending {
            Pending::Stage(header, page) => match self.linked.stage(header, page) {
                StructuredStage::Ready => self.pending = Some(Pending::Accept),
                StructuredStage::Retry(page) => {
                    return self.retain(Pending::Stage(header, page), Rejection::WouldBlock)
                }
                StructuredStage::Rejected(reason) => return self.reject(reason),
            },
            Pending::Accept => match self.linked.accept_pending() {
                StructuredAdmission::Accepted(page) => {
                    self.pending = Some(Pending::Acknowledge(page))
                }
                StructuredAdmission::Retry => {
                    return self.retain(Pending::Accept, Rejection::WouldBlock)
                }
                StructuredAdmission::Rejected(reason) => return self.reject(reason),
            },
            Pending::Acknowledge(page) => {
                let result = match (self.owner.as_mut(), page.traversal_receipt()) {
                    (Some(owner), Some(receipt)) => owner.acknowledge_accepted(receipt),
                    _ => Err(Rejection::Stale),
                };
                match result {
                    Ok(()) => self.pending = Some(Pending::Ingest(page)),
                    Err(reason) => return self.retain(Pending::Acknowledge(page), reason),
                }
            }
            Pending::Ingest(page) => {
                match self.assembly.ingest_page(self.linked.transaction(), &page) {
                    Ok(ClosedPageProgress::UnitReady) => {
                        self.pending = Some(Pending::Prepare(page))
                    }
                    Ok(ClosedPageProgress::NeedPage | ClosedPageProgress::End) => {
                        return self.drained(page)
                    }
                    Err(reason) => return self.retain(Pending::Ingest(page), reason),
                }
            }
            Pending::Prepare(page) => {
                let result = match self.directory.as_mut() {
                    Some(directory) => self
                        .assembly
                        .prepare_staged(self.linked.transaction(), directory),
                    None => Err(Rejection::Stale),
                };
                match result {
                    Ok(()) => self.pending = Some(Pending::Install(page)),
                    Err(reason) => return self.retain(Pending::Prepare(page), reason),
                }
            }
            Pending::Install(page) => {
                let result = match self.directory.as_mut() {
                    Some(directory) => self.assembly.install(self.linked.transaction(), directory),
                    None => ClosedBlockInstallation::Rejected(Rejection::Stale),
                };
                match result {
                    ClosedBlockInstallation::Installed { retired } => {
                        drop(retired);
                        if self.assembly.needs_same_page() {
                            self.pending = Some(Pending::Ingest(page));
                        } else {
                            return self.drained(page);
                        }
                    }
                    ClosedBlockInstallation::Retry => {
                        return self.retain(Pending::Install(page), Rejection::WouldBlock)
                    }
                    ClosedBlockInstallation::Rejected(reason) => {
                        return self.retain(Pending::Install(page), reason)
                    }
                }
            }
        }
        self.fence_original()?;
        Ok(PublicationStep::Progress)
    }

    /// Once only: retain the independently observed original provider
    /// end, and actually release the final acknowledged native owner.
    /// No proof is synthesized from page.next or current document focus.
    pub fn drain_at_end(
        &mut self,
        observation: ClosedProviderEndObservation,
    ) -> Result<(), Rejection> {
        self.fence_original()?;
        if !self.forward_end
            || self.pending.is_some()
            || self.end_observation.is_some()
            || self.linked.transaction().terminal().is_some()
            || self.owner.is_none()
        {
            return Err(Rejection::Stale);
        }
        self.end_observation = Some(observation);
        drop(self.owner.take());
        self.fence_original()
    }

    /// The same stored native end observation is used on every Busy retry.
    /// Hand the existing shared directory and exact end receipt to the
    /// existing document lifecycle, not a second copy of a VirtualBuffer.
    /// Move the original native receipt to the existing native owner too;
    /// the subsequent demand path must keep that exact receipt. This
    /// handoff alone is not an atomic production host installation.
    pub fn take_installation(
        &mut self,
    ) -> Result<(DocumentDirectory, ClosedEndReceipt, NativeObservationTicket), Rejection> {
        self.fence_original()?;
        if self.installed || self.owner.is_some() || self.pending.is_some() {
            return Err(Rejection::Stale);
        }
        let observation = self.end_observation.ok_or(Rejection::Stale)?;
        let result = self.linked.accepted_coverage().and_then(|proof| {
            self.assembly
                .confirm_provider_end(self.linked.transaction(), proof, observation)
        });
        let end = match result {
            Ok(end) => end,
            Err(reason) => {
                if reason != Rejection::WouldBlock || self.linked.transaction().terminal().is_some()
                {
                    self.linked.transaction().cancellation().cancel();
                }
                return Err(reason);
            }
        };
        self.fence_original()?;
        let directory = self.directory.take().ok_or(Rejection::Stale)?;
        let original = self.original_native.take().ok_or(Rejection::Stale)?;
        self.installed = true;
        Ok((directory, end, original))
    }

    /// Move the exact publication with its negative native receipt and
    /// original cancellation handle. Host attachment remains independent.
    pub fn take_host_installation(&mut self) -> Result<WindowsDocumentHandoff, Rejection> {
        let cancellation = self.linked.transaction().cancellation();
        let (directory, end, original) = self.take_installation()?;
        Ok(WindowsDocumentHandoff::new(
            directory,
            end,
            original,
            cancellation,
        ))
    }
}

impl<T> Drop for WindowsBoundedDocumentConsumer<'_, T> {
    fn drop(&mut self) {
        if !self.installed {
            self.linked.transaction().cancellation().cancel();
        }
        // Release native ownership before any remaining page/directory
        // storage is returned. Shared owner Drop holds the original charge.
        drop(self.owner.take());
    }
}
