use super::*;
use crate::live_state::MAX_ACTIVE_PROVIDERS;

#[tokio::test]
async fn connection_storage_and_control_are_separate_and_retain_original_charge(
) -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let epoch = sink.document_epoch().current();
    let allowance =
        NativeConnectionAllowance::new(64 * 1024, 8 * 1024).map_err(|_| ErrorCode::Fault)?;
    let baseline = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    // Failure at the global ceiling must not consume the source claim.
    let pressure = CacheBudget::reserve(&t.state._lease.0, DOCUMENT_CACHE_BYTES - baseline)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        sink.reserve_native_connection(key.source, generation, epoch, allowance)
            .err(),
        Some(Rejection::WouldBlock)
    );
    drop(pressure);
    let owner = sink
        .reserve_native_connection(key.source, generation, epoch, allowance)
        .map_err(|_| ErrorCode::Fault)?;
    let pool = owner.pool();
    let original_charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    assert!(original_charge >= baseline + allowance.storage() + allowance.control());
    assert_eq!(
        sink.reserve_native_connection(key.source, generation, epoch, allowance)
            .err(),
        Some(Rejection::Stale)
    );
    let alias = SourceRef {
        source: key.source.source.checked_next().ok_or(ErrorCode::Fault)?,
        ..key.source
    };
    sink.register_live_source(generation, alias)?;
    assert_eq!(
        sink.reserve_native_connection(alias, generation, epoch, allowance)
            .err(),
        Some(Rejection::Stale)
    );
    // Actual bounded backing allocations under their original leases.
    let storage = pool
        .try_reserve_storage(60 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let bytes = vec![0u8; storage.payload_bytes()];
    let held = Arc::new((bytes, storage));
    assert_eq!(
        pool.try_reserve_storage(8 * 1024).err(),
        Some(Rejection::WouldBlock)
    );
    let control = pool
        .try_reserve_control(4096)
        .map_err(|_| ErrorCode::Fault)?;
    let control_bytes = vec![0u8; control.payload_bytes()];
    assert_eq!(
        pool.try_reserve_control(4096).err(),
        Some(Rejection::WouldBlock)
    );
    assert!(pool.usage().0 .0 > 60 * 1024);
    assert!(pool.usage().1 .0 > 4096);
    // A live connection does not take the page worker or ingress slot.
    let credit = reserve(&t)?;
    assert_eq!(owner.validate_page(&credit), Ok(()));
    assert_eq!(pool.validate_page(&credit), Ok(()));
    let (alias_transfer, _) = begin(&sink, context, generation, alias.source)?;
    let alias_credit = reserve(&alias_transfer)?;
    assert_eq!(pool.validate_page(&alias_credit), Err(Rejection::Stale));
    drop((alias_credit, alias_transfer));
    let (foreign_sink, _foreign_rx, foreign_context, foreign_generation) = fixture()?;
    let (foreign, foreign_key) = begin(
        &foreign_sink,
        foreign_context,
        foreign_generation,
        SourceId::FIRST,
    )?;
    assert_eq!(foreign_key, key);
    let foreign_credit = reserve(&foreign)?;
    assert_eq!(pool.validate_page(&foreign_credit), Err(Rejection::Stale));
    drop((foreign_credit, foreign));
    drop(credit);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        original_charge
    );
    let clone = held.clone();
    let (reason, _) = tokio::join!(pool.revoked(), async {
        tokio::task::yield_now().await;
        owner.retire();
    });
    assert_eq!(reason, Rejection::Stale);
    assert_eq!(pool.try_reserve_storage(1).err(), Some(Rejection::Stale));
    assert_eq!(pool.try_reserve_control(1).err(), Some(Rejection::Stale));
    assert_eq!(clone.1.validate(), Err(Rejection::Stale));
    drop((owner, pool, held, control_bytes, control));
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        original_charge
    );
    drop(clone);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        baseline
    );
    assert_eq!(
        sink.reserve_native_connection(key.source, generation, epoch, allowance)
            .err(),
        Some(Rejection::Stale)
    );
    drop(t);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[tokio::test]
async fn connection_owner_ceiling_includes_retired_backing_and_epoch_revocation(
) -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let allowance =
        NativeConnectionAllowance::new(16 * 1024, 4096).map_err(|_| ErrorCode::Fault)?;
    let baseline = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let mut generation = generation;
    let mut provider = ProviderInstanceId::FIRST;
    let mut pins = Vec::new();
    // Distinct original provider incarnations, not aliases of the same
    // one. Old payload allocations survive each foreground replacement.
    let publish = |provider, generation| -> Result<(u64, SourceRef), ErrorCode> {
        let mut next = context;
        next.resolved.scope.provider = Some(provider);
        let mut object = next.resolved.object.ok_or(ErrorCode::Fault)?;
        object.scope.provider = provider;
        next.resolved.object = Some(object);
        next.resolved.revision = Some(RevisionRef {
            object,
            revision: Revision::FIRST,
        });
        let generation = sink.publish_live_contexts(generation, &[next])?;
        let source = SourceRef {
            session: next.resolved.scope.session,
            provider: Some(provider),
            source: SourceId::FIRST,
        };
        sink.register_live_source(generation, source)?;
        Ok((generation, source))
    };
    for _ in 0..MAX_ACTIVE_PROVIDERS {
        let (next, source) = publish(provider, generation)?;
        generation = next;
        let owner = sink
            .reserve_native_connection(
                source,
                generation,
                sink.document_epoch().current(),
                allowance,
            )
            .map_err(|_| ErrorCode::Fault)?;
        let pool = owner.pool();
        pins.push(
            pool.try_reserve_storage(128)
                .map_err(|_| ErrorCode::Fault)?,
        );
        drop((owner, pool));
        provider = provider.checked_next().ok_or(ErrorCode::Fault)?;
    }
    let (generation, source) = publish(provider, generation)?;
    let epoch = sink.document_epoch().current();
    assert_eq!(
        sink.reserve_native_connection(source, generation, epoch, allowance)
            .err(),
        Some(Rejection::WouldBlock)
    );
    drop(pins.pop());
    let owner = sink
        .reserve_native_connection(source, generation, epoch, allowance)
        .map_err(|_| ErrorCode::Fault)?;
    let pool = owner.pool();
    let (reason, _) = tokio::join!(pool.revoked(), async {
        tokio::task::yield_now().await;
        sink.document_epoch().advance();
    });
    assert_eq!(reason, Rejection::Stale);
    assert_eq!(pool.validate(), Err(Rejection::Stale));
    drop((pool, owner, pins));
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        baseline
    );
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[tokio::test]
async fn pre_reserved_retirement_rejects_busy_original_reply_without_live_lock(
) -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let allowance =
        NativeConnectionAllowance::new(16 * 1024, 4096).map_err(|_| ErrorCode::Fault)?;
    let owner = sink
        .reserve_native_connection(
            key.source,
            generation,
            sink.document_epoch().current(),
            allowance,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let pool = owner.pool();
    let credit = reserve(&t)?;
    let retirement = pool
        .reserve_retirement(&credit)
        .map_err(|_| ErrorCode::Fault)?;
    let cancel = t.cancellation();
    let request = credit.request();
    let mut acquired = credit.allocate_bytes(2).map_err(|_| ErrorCode::Fault)?;
    acquired.bytes_mut().copy_from_slice(b"ab");
    let header = DocumentPageHeader {
        key,
        sequence: request.sequence,
        requested: request.continuation,
        next: None,
    };
    let data = pool
        .try_reserve_storage(15 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let backing = Arc::new((vec![0u8; data.payload_bytes()], data));
    let clone = backing.clone();
    // Consume the remainder of both partitions; notification is already
    // charged and cannot be prevented by later allocation pressure.
    let overhead = arc_charge_for_test();
    let (storage, control) = pool.usage();
    let fill_storage = pool
        .try_reserve_storage(storage.1 - storage.0 - overhead)
        .map_err(|_| ErrorCode::Fault)?;
    let fill_control = pool
        .try_reserve_control(control.1 - control.0 - overhead)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        pool.try_reserve_storage(0).err(),
        Some(Rejection::WouldBlock)
    );
    assert_eq!(
        pool.try_reserve_control(0).err(),
        Some(Rejection::WouldBlock)
    );
    let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    let acquired = match t.accept_bytes(&header, 1, acquired) {
        PageAcceptance::Retry(acquired) => acquired,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(
        pool.try_reserve_control(0).err(),
        Some(Rejection::WouldBlock)
    );
    assert!(retirement.signal_loss());
    assert!(!retirement.signal_loss());
    assert_eq!(
        t.terminal(),
        Some(DocumentTerminal::Failed(ErrorCode::ProviderLost))
    );
    assert_eq!(pool.validate(), Err(Rejection::Stale));
    assert!(matches!(
        t.accept_bytes(&header, 1, acquired),
        PageAcceptance::Rejected(Rejection::Stale)
    ));
    assert!(!t.declared_end());
    drop(held);
    assert_eq!(
        cancel.revoked().await,
        DocumentTerminal::Failed(ErrorCode::ProviderLost)
    );
    assert_eq!(pool.revoked().await, Rejection::Stale);
    drop((
        backing,
        fill_storage,
        fill_control,
        pool,
        owner,
        t,
        cancel,
        retirement,
    ));
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 > 0);
    drop(clone);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

fn arc_charge_for_test() -> usize {
    std::mem::size_of::<NativeConnectionLease>() + 2 * std::mem::size_of::<usize>() + 32
}
