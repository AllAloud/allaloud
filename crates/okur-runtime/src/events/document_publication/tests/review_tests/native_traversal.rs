use super::*;
use std::{cell::Cell, rc::Rc};

struct DropProbe {
    sink: EventSink,
    minimum_charge: usize,
    dropped: Rc<Cell<bool>>,
    pages: usize,
    acknowledgements: usize,
}

impl NativeTraversalCommit for DropProbe {
    fn commit_accepted(&mut self, _header: &DocumentPageHeader) -> Result<(), Rejection> {
        assert!(self
            .sink
            .document_cache_usage()
            .is_some_and(|(bytes, _)| bytes >= self.minimum_charge));
        if self.acknowledgements >= self.pages {
            return Err(Rejection::InvalidChunk);
        }
        self.acknowledgements += 1;
        Ok(())
    }
}

impl Drop for DropProbe {
    fn drop(&mut self) {
        assert!(self
            .sink
            .document_cache_usage()
            .is_some_and(|(bytes, _)| bytes >= self.minimum_charge));
        self.dropped.set(true);
    }
}

#[test]
fn traversal_survives_page_retry_and_admission_without_extra_worker() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    assert_eq!(
        DocumentTraversalAllowance::new(0, 1).err(),
        Some(Rejection::InvalidChunk)
    );
    assert_eq!(
        DocumentTraversalAllowance::new(64 * 1024, MAX_LIVE_NATIVE_TOKENS + 1).err(),
        Some(Rejection::InvalidChunk)
    );
    let allowance =
        DocumentTraversalAllowance::new(64 * 1024, 128).map_err(|_| ErrorCode::Fault)?;
    let pressure = CacheBudget::reserve(&t.state._lease.0, DOCUMENT_CACHE_BYTES - baseline)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        t.reserve_native_traversal(allowance).err(),
        Some(Rejection::WouldBlock)
    );
    drop(pressure);
    let permit = t
        .reserve_native_traversal(allowance)
        .map_err(|_| ErrorCode::Fault)?;
    let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    assert!(charged >= baseline + allowance.bytes());
    assert_eq!(permit.key(), key);
    assert_eq!(permit.allowance().handles(), 128);
    assert_eq!(
        t.reserve_native_traversal(allowance).err(),
        Some(Rejection::WouldBlock)
    );
    let other_source = SourceId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
    let (other, _) = begin(&sink, context, generation, other_source)?;
    let foreign_credit = reserve(&other)?;
    assert_eq!(permit.validate_page(&foreign_credit), Err(Rejection::Stale));
    drop((foreign_credit, other));
    let credit = reserve(&t)?;
    let dropped = Rc::new(Cell::new(false));
    let mut owner = permit
        .bind(&credit, |_| {
            Ok(DropProbe {
                sink: sink.clone(),
                minimum_charge: charged,
                dropped: dropped.clone(),
                pages: 0,
                acknowledgements: 0,
            })
        })
        .map_err(|_| ErrorCode::Fault)?;
    owner
        .native_mut(&credit)
        .map_err(|_| ErrorCode::Fault)?
        .pages += 1;
    assert_eq!(
        t.reserve_page(page_allowance()?).err(),
        Some(Rejection::WouldBlock)
    );
    let request = credit.request();
    let mut acquired = credit.allocate_bytes(2).map_err(|_| ErrorCode::Fault)?;
    acquired.bytes_mut().copy_from_slice(b"ab");
    let header = DocumentPageHeader {
        key,
        sequence: request.sequence,
        requested: request.continuation,
        next: Some(DocumentContinuation {
            key,
            id: ContinuationId::FIRST,
            native_range: None,
        }),
    };
    let locked = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    let acquired = match t.accept_bytes(&header, 1, acquired) {
        PageAcceptance::Retry(acquired) => acquired,
        _ => return Err(ErrorCode::Fault),
    };
    drop(locked);
    assert_eq!(
        t.reserve_page(page_allowance()?).err(),
        Some(Rejection::WouldBlock)
    );
    let retained = match t.accept_bytes(&header, 1, acquired) {
        PageAcceptance::Accepted(retained) => retained,
        _ => return Err(ErrorCode::Fault),
    };
    let receipt = retained.traversal_receipt().ok_or(ErrorCode::Fault)?;
    assert_eq!(receipt.header(), header);
    let next_credit = reserve(&t)?;
    assert_eq!(owner.native_mut(&next_credit).err(), Some(Rejection::Stale));
    let locked = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        owner.acknowledge_accepted(receipt),
        Err(Rejection::WouldBlock)
    );
    drop(locked);
    owner
        .acknowledge_accepted(receipt)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(owner.acknowledge_accepted(receipt), Err(Rejection::Stale));
    drop(next_credit);
    drop(retained);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charged
    );
    assert!(!dropped.get());
    let credit = reserve(&t)?;
    let request = credit.request();
    assert_eq!(request.continuation, header.next);
    let mut acquired = credit.allocate_bytes(2).map_err(|_| ErrorCode::Fault)?;
    {
        let (credit, destination) = acquired
            .native_destination()
            .map_err(|_| ErrorCode::Fault)?;
        let native = owner.native_mut(credit).map_err(|_| ErrorCode::Fault)?;
        assert_eq!(native.pages, 1);
        native.pages += 1;
        destination.copy_from_slice(b"cd");
    }
    acquired.set_reply_len(2).map_err(|_| ErrorCode::Fault)?;
    let final_page = DocumentPageHeader {
        key,
        sequence: request.sequence,
        requested: request.continuation,
        next: None,
    };
    let retained = match t.accept_bytes(&final_page, 0, acquired) {
        PageAcceptance::Accepted(retained) => retained,
        _ => return Err(ErrorCode::Fault),
    };
    let receipt = retained.traversal_receipt().ok_or(ErrorCode::Fault)?;
    assert_eq!(receipt.header(), final_page);
    owner
        .acknowledge_accepted(receipt)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(owner.acknowledge_accepted(receipt), Err(Rejection::Stale));
    drop(retained);
    assert!(t.declared_end());
    assert!(!t.terminate(DocumentTerminal::Complete));
    assert!(!dropped.get());
    drop(owner);
    assert!(dropped.get());
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        baseline
    );
    assert_eq!(
        t.reserve_native_traversal(allowance).err(),
        Some(Rejection::Stale)
    );
    drop(t);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[tokio::test]
async fn traversal_cancel_wakes_before_native_drain_and_blocks_owner_replacement(
) -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (t, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let allowance = DocumentTraversalAllowance::new(64 * 1024, 64).map_err(|_| ErrorCode::Fault)?;
    let permit = t
        .reserve_native_traversal(allowance)
        .map_err(|_| ErrorCode::Fault)?;
    let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let credit = reserve(&t)?;
    let dropped = Rc::new(Cell::new(false));
    let mut owner = permit
        .bind(&credit, |_| {
            Ok(DropProbe {
                sink: sink.clone(),
                minimum_charge: charged,
                dropped: dropped.clone(),
                pages: 0,
                acknowledgements: 0,
            })
        })
        .map_err(|_| ErrorCode::Fault)?;
    let (terminal, _) = tokio::join!(owner.revoked(), async {
        tokio::task::yield_now().await;
        assert!(t.cancellation().cancel());
    });
    assert_eq!(terminal, DocumentTerminal::Cancelled);
    assert_eq!(owner.native_mut(&credit).err(), Some(Rejection::Stale));
    assert!(!dropped.get());
    assert_eq!(
        t.reserve_native_traversal(allowance).err(),
        Some(Rejection::Stale)
    );
    drop(t);
    drop(credit);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charged
    );
    let second = SourceId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
    let (replacement, _) = begin(&sink, context, generation, second)?;
    let fresh = replacement
        .reserve_native_traversal(allowance)
        .map_err(|_| ErrorCode::Fault)?;
    let replacement_credit = reserve(&replacement)?;
    assert_eq!(
        owner.validate_page(&replacement_credit),
        Err(Rejection::Stale)
    );
    drop(replacement_credit);
    drop(fresh);
    // No same-transfer replacement even when the unused permit drains.
    assert_eq!(
        replacement.reserve_native_traversal(allowance).err(),
        Some(Rejection::Stale)
    );
    drop(replacement);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charged
    );
    drop(owner);
    assert!(dropped.get());
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn traversal_constructor_cancellation_drains_native_before_cache_and_cannot_resume(
) -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (t, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let allowance = DocumentTraversalAllowance::new(16 * 1024, 16).map_err(|_| ErrorCode::Fault)?;
    let permit = t
        .reserve_native_traversal(allowance)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = reserve(&t)?;
    let dropped = Rc::new(Cell::new(false));
    let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let result = permit.bind(&credit, |_| {
        assert!(t.cancellation().cancel());
        Ok(DropProbe {
            sink: sink.clone(),
            minimum_charge: charged,
            dropped: dropped.clone(),
            pages: 0,
            acknowledgements: 0,
        })
    });
    assert!(matches!(result, Err(Rejection::Stale)));
    assert!(dropped.get());
    drop(credit);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        baseline
    );
    drop(t);
    let second = SourceId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
    let (replacement, _) = begin(&sink, context, generation, second)?;
    let permit = replacement
        .reserve_native_traversal(allowance)
        .map_err(|_| ErrorCode::Fault)?;
    drop(permit);
    assert_eq!(
        replacement.reserve_page(page_allowance()?).err(),
        Some(Rejection::Stale)
    );
    assert_eq!(
        replacement.reserve_native_traversal(allowance).err(),
        Some(Rejection::Stale)
    );
    drop(replacement);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn traversal_ack_rejects_reacquired_same_sequence_and_cancelled_receipt() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let allowance = DocumentTraversalAllowance::new(16 * 1024, 16).map_err(|_| ErrorCode::Fault)?;
    let permit = t
        .reserve_native_traversal(allowance)
        .map_err(|_| ErrorCode::Fault)?;
    let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let credit = reserve(&t)?;
    let dropped = Rc::new(Cell::new(false));
    let mut owner = permit
        .bind(&credit, |_| {
            Ok(DropProbe {
                sink: sink.clone(),
                minimum_charge: charged,
                dropped: dropped.clone(),
                pages: 1,
                acknowledgements: 0,
            })
        })
        .map_err(|_| ErrorCode::Fault)?;
    let original = credit.request();
    drop(credit);
    let replacement = reserve(&t)?;
    assert_eq!(replacement.request(), original);
    assert_eq!(owner.native_mut(&replacement).err(), Some(Rejection::Stale));
    let acquired = replacement
        .allocate_bytes(0)
        .map_err(|_| ErrorCode::Fault)?;
    let header = DocumentPageHeader {
        key,
        sequence: original.sequence,
        requested: original.continuation,
        next: None,
    };
    let retained = match t.accept_bytes(&header, 0, acquired) {
        PageAcceptance::Accepted(retained) => retained,
        _ => return Err(ErrorCode::Fault),
    };
    let receipt = retained.traversal_receipt().ok_or(ErrorCode::Fault)?;
    assert_eq!(owner.acknowledge_accepted(receipt), Err(Rejection::Stale));
    assert!(t.cancellation().cancel());
    assert_eq!(owner.acknowledge_accepted(receipt), Err(Rejection::Stale));
    drop((retained, owner, t));
    assert!(dropped.get());
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}
