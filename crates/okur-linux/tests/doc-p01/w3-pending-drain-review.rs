// Included only after applying the exact approved d9f4da66
// retirement patch and experimental pending-map cleanup. Parallel
// callers are a bounded private transport regression, NOT a new
// production acquisition policy or scheduler.

#[test]
#[ignore = "private fixture; bounded pending-call correlation and terminal drain"]
fn native_w3_pending_map_correlation_and_drain() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, _key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let epoch = sink.document_epoch().current();
    let baseline = cache(&sink)?;
    let mut credit = reserve(&t)?;
    let mut binding =
        SharedBinding::open(&sink, generation, epoch, &mut credit).map_err(|_| ErrorCode::Fault)?;
    binding
        .observe_boundary(&source.owner)
        .map_err(|_| ErrorCode::Fault)?;
    let conn = binding.conn.as_ref().ok_or(ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    let controller = Builder::session()
        .and_then(|b| b.method_timeout(Duration::from_secs(2)).build())
        .map_err(|_| ErrorCode::Fault)?;
    let owner = source.owner.as_str();
    let control = |method: &str| -> Result<(), ErrorCode> {
        controller
            .call_method(Some(owner), PATH, Some(CONTROL), method, &())
            .map_err(|_| ErrorCode::Fault)?;
        Ok(())
    };
    let pending = || -> Result<u32, ErrorCode> {
        let msg = controller
            .call_method(
                Some(owner),
                PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(CONTROL, "Pending"),
            )
            .map_err(|_| ErrorCode::Fault)?;
        source
            .checked_reply(&msg, owner)
            .map_err(|_| ErrorCode::Fault)?;
        let value: zbus::zvariant::OwnedValue =
            msg.body().deserialize().map_err(|_| ErrorCode::Fault)?;
        u32::try_from(value).map_err(|_| ErrorCode::Fault)
    };
    controller
        .call_method(Some(owner), PATH, Some(CONTROL), "SetMode", &(9u32,))
        .map_err(|_| ErrorCode::Fault)?;
    let range = |start: i32| {
        conn.call_method(
            Some(owner),
            PATH,
            Some(TEXT),
            "GetText",
            &(start, start + 1),
        )
    };
    // Actual provider holds exactly three ordinary calls, then delivers
    // in reverse arrival order. Check each caller's own Unicode extent.
    std::thread::scope(|scope| -> Result<(), ErrorCode> {
        let calls = [0, 1, 2].map(|start| {
            let range = &range;
            scope.spawn(move || range(start))
        });
        wait_until(|| pending() == Ok(3))?;
        control("Release")?;
        for (call, expected) in calls.into_iter().zip(["א", "🙂", "a"]) {
            let msg = call
                .join()
                .map_err(|_| ErrorCode::Fault)?
                .map_err(|_| ErrorCode::Fault)?;
            source
                .checked_reply(&msg, owner)
                .map_err(|_| ErrorCode::Fault)?;
            let body = msg.body();
            let text: &str = body.deserialize().map_err(|_| ErrorCode::Fault)?;
            assert_eq!(text, expected);
        }
        assert_eq!(pending()?, 0);
        Ok(())
    })?;
    // Existing pre-reserved retirement worker must wake every original
    // pending call, even while no control allocation can be admitted.
    std::thread::scope(|scope| -> Result<(), ErrorCode> {
        let calls = [0, 1, 2].map(|start| {
            let range = &range;
            scope.spawn(move || range(start))
        });
        wait_until(|| pending() == Ok(3))?;
        let lock = sink.live.write().map_err(|_| ErrorCode::Fault)?;
        let retiring = std::time::Instant::now();
        control("EmitOneBoundary")?;
        wait_until(|| t.terminal() == Some(DocumentTerminal::Failed(ErrorCode::ProviderLost)))?;
        assert_eq!(binding.routing.pool.validate(), Err(Rejection::Stale));
        for call in calls {
            assert!(call.join().map_err(|_| ErrorCode::Fault)?.is_err());
        }
        assert!(
            retiring.elapsed() < Duration::from_secs(1),
            "terminal wake must precede the native call timeout"
        );
        // All local calls failed before remote work was released.
        assert_eq!(pending()?, 3);
        drop(lock);
        control("Release")?;
        assert_eq!(pending()?, 0);
        Ok(())
    })?;
    assert!(t.reserve_page_with_scratch(allowance()?, SCRATCH).is_err());
    binding.retire();
    drop(binding);
    drop(credit);
    wait_until(|| cache(&sink).ok() == Some(baseline))?;
    drop(t);
    final_drain(&sink)?;
    controller.close().map_err(|_| ErrorCode::Fault)?;
    eprintln!(
        "PASS: three reversed actual native replies correlate to original callers; three subsequent original pending callers fail before remote release; provider and common ledger drain"
    );
    Ok(())
}
