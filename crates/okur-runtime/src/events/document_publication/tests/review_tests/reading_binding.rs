use super::*;
use crate::command_admission::CommandAdmission;
use crate::command_profile::CommandProfile;
use okur_core::settings::KeyboardSettings;

fn admission(sink: &EventSink) -> Result<CommandAdmission, ErrorCode> {
    let profile = CommandProfile::new(1, 1, KeyboardSettings::default(), Vec::new())
        .map_err(|_| ErrorCode::Fault)?;
    CommandAdmission::new(sink.clone(), profile).map_err(|_| ErrorCode::Fault)
}

#[tokio::test]
async fn reading_binding_requires_original_runtime_and_transfer() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let lane = admission(&sink)?;
    let (t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let (foreign_sink, _foreign_rx, foreign_context, foreign_generation) = fixture()?;
    let foreign_lane = admission(&foreign_sink)?;
    let (foreign, foreign_key) = begin(
        &foreign_sink,
        foreign_context,
        foreign_generation,
        SourceId::FIRST,
    )?;
    assert_eq!(key, foreign_key);
    let origin = DocumentReadingOrigin {
        root: key.root,
        scope: key.scope,
        generation,
        document_epoch: sink.document_epoch().current(),
    };
    assert_eq!(
        t.bind_reading(&foreign_lane, origin).err(),
        Some(Rejection::Stale)
    );
    let wrong = DocumentReadingOrigin {
        generation: generation + 1,
        ..origin
    };
    assert_eq!(t.bind_reading(&lane, wrong).err(), Some(Rejection::Stale));
    let wrong = DocumentReadingOrigin {
        document_epoch: origin.document_epoch + 1,
        ..origin
    };
    assert_eq!(t.bind_reading(&lane, wrong).err(), Some(Rejection::Stale));
    let wrong = DocumentReadingOrigin {
        root: RevisionRef {
            revision: key.root.revision.checked_next().ok_or(ErrorCode::Fault)?,
            ..key.root
        },
        ..origin
    };
    assert_eq!(t.bind_reading(&lane, wrong).err(), Some(Rejection::Stale));
    let baseline = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let binding = t
        .bind_reading(&lane, origin)
        .map_err(|_| ErrorCode::Fault)?;
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 > baseline);
    assert_eq!(binding.origin(), origin);
    assert_eq!(binding.key(), key);
    assert_eq!(binding.validate(&lane), Ok(()));
    assert_eq!(binding.validate(&foreign_lane), Err(Rejection::Stale));
    assert_eq!(
        binding.validate_transaction(&lane, &foreign),
        Err(Rejection::Stale)
    );
    let mut directory = t.reserve_directory(2).map_err(|_| ErrorCode::Fault)?;
    let assembly = directory
        .reserve_closed_assembly(&t)
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        binding.line(&lane, &t, &directory, 0),
        Ok(ClosedLineLookup::Unknown { line: 0 })
    ));
    let locked = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(binding.validate(&lane), Err(Rejection::WouldBlock));
    drop(locked);
    let (outcome, _) = tokio::join!(binding.revoked(), async {
        tokio::task::yield_now().await;
        assert!(t.cancellation().cancel());
    });
    assert_eq!(outcome, DocumentTerminal::Cancelled);
    assert_eq!(binding.terminal(), Some(DocumentTerminal::Cancelled));
    assert_eq!(binding.validate(&lane), Err(Rejection::Stale));
    assert!(matches!(
        binding.line(&lane, &t, &directory, 0),
        Err(Rejection::Stale)
    ));
    drop((assembly, directory, t));
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 > 0);
    drop(binding);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[tokio::test]
async fn reading_binding_epoch_retirement_is_independent_of_new_transfer() -> Result<(), ErrorCode>
{
    let (sink, _rx, context, generation) = fixture()?;
    let lane = admission(&sink)?;
    let (t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let origin = DocumentReadingOrigin {
        root: key.root,
        scope: key.scope,
        generation,
        document_epoch: sink.document_epoch().current(),
    };
    let binding = t
        .bind_reading(&lane, origin)
        .map_err(|_| ErrorCode::Fault)?;
    let (outcome, _) = tokio::join!(binding.revoked(), async {
        tokio::task::yield_now().await;
        sink.document_epoch().advance();
    });
    assert_eq!(outcome, DocumentTerminal::Superseded);
    let next_source = SourceId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
    let (replacement, _) = begin(&sink, context, generation, next_source)?;
    let new_origin = DocumentReadingOrigin {
        document_epoch: sink.document_epoch().current(),
        ..origin
    };
    let fresh = replacement
        .bind_reading(&lane, new_origin)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(fresh.validate(&lane), Ok(()));
    assert_eq!(
        binding.validate_transaction(&lane, &replacement),
        Err(Rejection::Stale)
    );
    assert_eq!(binding.validate(&lane), Err(Rejection::Stale));
    drop((fresh, binding, t, replacement));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[tokio::test]
async fn reading_revocation_is_not_delayed_by_live_lock_contention() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let lane = admission(&sink)?;
    let (t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let origin = DocumentReadingOrigin {
        root: key.root,
        scope: key.scope,
        generation,
        document_epoch: sink.document_epoch().current(),
    };
    let binding = t
        .bind_reading(&lane, origin)
        .map_err(|_| ErrorCode::Fault)?;
    let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    sink.document_epoch().advance();
    assert_eq!(binding.validate(&lane), Err(Rejection::Stale));
    drop(held);
    assert_eq!(binding.revoked().await, DocumentTerminal::Superseded);
    drop((binding, t));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}
