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
    let (t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let epoch = sink.document_epoch().current();
    let allowance =
        NativeConnectionAllowance::new(16 * 1024, 4096).map_err(|_| ErrorCode::Fault)?;
    let baseline = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let mut source = key.source;
    let mut pins = Vec::new();
    for _ in 0..MAX_ACTIVE_PROVIDERS {
        sink.register_live_source(generation, source)?;
        let owner = sink
            .reserve_native_connection(source, generation, epoch, allowance)
            .map_err(|_| ErrorCode::Fault)?;
        let pool = owner.pool();
        pins.push(
            pool.try_reserve_storage(128)
                .map_err(|_| ErrorCode::Fault)?,
        );
        drop((owner, pool));
        source.source = source.source.checked_next().ok_or(ErrorCode::Fault)?;
    }
    sink.register_live_source(generation, source)?;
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
    drop(t);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}
