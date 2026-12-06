// Included only in the temporary, isolated DOC-P01 native review harness.
// Actual shared scratch lease survives parent and transport owner closure.
// No access to an existing accessibility session or production C1 authority.
use super::*;
use std::sync::Arc;
use std::time::Duration;
use zbus::{
    blocking::{Connection, connection::Builder},
    connection::socket::ReceiveStorageReservation,
};

const PATH: &str = "/org/allaloud/DocumentFixture";
const TEXT: &str = "org.a11y.atspi.Text";
const CONTROL: &str = "org.allaloud.FixtureControl";
const FRAME: usize = 4096;
// Conservative fixture allowance, taken from the SAME pool. Not a
// measured upper bound on all native metadata or allocator rounding.
const CONTROL_HEADROOM: usize = 8192;
// Additional conservative fixture allowance for Arc counters, alignment
// and wrapper allocation overhead. Not an allocator-size proof.
const FRAME_WRAPPER: usize = 64;

fn frame_metadata_bytes() -> usize {
    zbus::Message::received_backing_layout_bytes() + std::mem::size_of::<Guard>() + FRAME_WRAPPER
}

struct Guard {
    _lease: Arc<DocumentScratchLease>,
    _control: Arc<DocumentScratchLease>,
}
impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeFrameLease")
    }
}
struct Reservation {
    pool: DocumentScratchPool,
    control: Arc<DocumentScratchLease>,
}
impl std::fmt::Debug for Reservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedNativeReservation")
    }
}
impl ReceiveStorageReservation for Reservation {
    fn reserve(&self, bytes: usize) -> zbus::Result<Box<dyn std::fmt::Debug + Send + Sync>> {
        let charge = bytes
            .checked_add(frame_metadata_bytes())
            .ok_or(zbus::Error::ExcessData)?;
        let lease = self
            .pool
            .try_reserve(charge)
            .map_err(|_| zbus::Error::ExcessData)?;
        lease.validate().map_err(|_| zbus::Error::ExcessData)?;
        // The backing Data Arc owns the guard. No independent byte counter.
        Ok(Box::new(Guard {
            _lease: lease,
            _control: self.control.clone(),
        }))
    }
}
fn wait_until(mut condition: impl FnMut() -> bool) -> Result<(), ErrorCode> {
    let start = std::time::Instant::now();
    while !condition() {
        if start.elapsed() >= Duration::from_secs(2) {
            return Err(ErrorCode::Fault);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}
struct Scope {
    conn: Option<Connection>,
}
impl Scope {
    fn new(pool: DocumentScratchPool) -> Result<Self, FixtureError> {
        let control = pool.try_reserve(CONTROL_HEADROOM)?;
        control.validate()?;
        let connection = Builder::session()
            .and_then(|builder| builder.max_receive_frame_bytes(FRAME))
            .and_then(|builder| {
                builder.receive_storage_reservation(Arc::new(Reservation {
                    pool: pool.clone(),
                    control,
                }))
            })
            .and_then(|builder| {
                builder
                    .max_queued(1)
                    .method_timeout(Duration::from_secs(2))
                    .build()
            })
            .map_err(|_| FixtureError::Oracle)?;
        if let Err(error) = pool.validate() {
            let _ = connection.close();
            return Err(error.into());
        }
        Ok(Self {
            conn: Some(connection),
        })
    }
    fn conn(&self) -> Result<&Connection, FixtureError> {
        self.conn.as_ref().ok_or(FixtureError::Oracle)
    }
    fn close(&mut self) {
        if let Some(conn) = self.conn.take() {
            let _ = conn.close();
        }
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        self.close();
    }
}
struct NativeSource {
    owner: String,
    bus: String,
    revision: std::cell::Cell<u64>,
    calls: std::cell::Cell<u64>,
    mutate: bool,
}
impl NativeSource {
    fn isolated(mutate: bool) -> Result<Self, ErrorCode> {
        if std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref() != Ok("1")
            || std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
            return Err(ErrorCode::Fault);
        }
        let owner = std::env::var("ALLALOUD_FIXTURE_OWNER").map_err(|_| ErrorCode::Fault)?;
        let bus = std::env::var("ALLALOUD_FIXTURE_BUS_ID").map_err(|_| ErrorCode::Fault)?;
        if !owner.starts_with(':') || bus.is_empty() {
            return Err(ErrorCode::Fault);
        }
        Ok(Self {
            owner,
            bus,
            revision: std::cell::Cell::new(1),
            calls: std::cell::Cell::new(0),
            mutate,
        })
    }
    fn check_bus(&self, conn: &Connection) -> Result<(), FixtureError> {
        let msg = conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetId",
                &(),
            )
            .map_err(|_| FixtureError::Oracle)?;
        let body = msg.body();
        let id: &str = body.deserialize().map_err(|_| FixtureError::Oracle)?;
        if id != self.bus {
            return Err(Rejection::Stale.into());
        }
        drop(body);
        drop(msg);
        let msg = conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &("org.allaloud.DocumentFixture",),
            )
            .map_err(|_| FixtureError::Shared(Rejection::Stale))?;
        let body = msg.body();
        let owner: &str = body.deserialize().map_err(|_| FixtureError::Oracle)?;
        if owner != self.owner {
            return Err(Rejection::Stale.into());
        }
        Ok(())
    }
    fn revision(&self, conn: &Connection) -> Result<u64, FixtureError> {
        let msg = conn
            .call_method(
                Some(self.owner.as_str()),
                PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(CONTROL, "Revision"),
            )
            .map_err(|_| FixtureError::Shared(Rejection::Stale))?;
        if msg.header().sender().map(|name| name.as_str()) != Some(self.owner.as_str()) {
            return Err(Rejection::Stale.into());
        }
        let value: zbus::zvariant::OwnedValue =
            msg.body().deserialize().map_err(|_| FixtureError::Oracle)?;
        Ok(u64::from(
            u32::try_from(value).map_err(|_| FixtureError::Oracle)?,
        ))
    }
    fn range(&self, conn: &Connection, range: Range<u64>) -> Result<zbus::Message, FixtureError> {
        let start = i32::try_from(range.start).map_err(|_| FixtureError::Oracle)?;
        let end = i32::try_from(range.end).map_err(|_| FixtureError::Oracle)?;
        let msg = conn
            .call_method(
                Some(self.owner.as_str()),
                PATH,
                Some(TEXT),
                "GetText",
                &(start, end),
            )
            .map_err(|_| FixtureError::Oracle)?;
        if msg.header().sender().map(|name| name.as_str()) != Some(self.owner.as_str()) {
            return Err(Rejection::Stale.into());
        }
        self.calls.set(self.calls.get() + 1);
        Ok(msg)
    }
}
impl FixtureSource for NativeSource {
    fn current(&self) -> Witness<'_> {
        Witness {
            bus: &self.bus,
            sender: &self.owner,
            revision: self.revision.get(),
        }
    }
    fn read(
        &self,
        original: Witness<'_>,
        range: Range<u64>,
        output: &mut [u8],
        pool: DocumentScratchPool,
        current: &dyn Fn() -> bool,
    ) -> Result<Receipt<'_>, FixtureError> {
        if !current() || original != self.current() {
            return Err(Rejection::Stale.into());
        }
        let mut scope = Scope::new(pool.clone())?;
        let conn = scope.conn()?;
        self.check_bus(conn)?;
        if self.revision(conn)? != original.revision || !current() {
            return Err(Rejection::Stale.into());
        }
        let start = range.start;
        let end = range.end;
        let initialized = {
            let msg = self.range(conn, range)?;
            let body = msg.body();
            let text: &str = body.deserialize().map_err(|_| FixtureError::Oracle)?;
            let n = text.len();
            pool.validate()?;
            output
                .get_mut(..n)
                .ok_or(FixtureError::Oracle)?
                .copy_from_slice(text.as_bytes());
            n
        };
        let conn = scope.conn()?;
        if self.mutate {
            let _ = conn
                .call_method(
                    Some(self.owner.as_str()),
                    PATH,
                    Some(CONTROL),
                    "Advance",
                    &(),
                )
                .map_err(|_| FixtureError::Oracle)?;
        }
        self.check_bus(conn)?;
        let revision = self.revision(conn)?;
        self.revision.set(revision);
        if revision != original.revision || !current() {
            return Err(Rejection::Stale.into());
        }
        // Local scoped backing storage must drain before the caller moves
        // its AcquiredDocumentBytes into acceptance.
        scope.close();
        drop(scope);
        wait_until(|| pool.usage().0 == 0).map_err(|_| FixtureError::Oracle)?;
        pool.validate()?;
        Ok(Receipt {
            witness: self.current(),
            start,
            end,
            initialized,
        })
    }
}
#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_full_unicode_and_retry() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let cancel = CancellationToken::new();
    let mut cursor = Cursor::new(&source, &cancel, key);
    let mut coverage = DocumentFragmentCoverage::new(
        key,
        key.root.object,
        DocumentTextField::Text,
        FragmentCoordinate::Numeric {
            unit: OffsetUnit::UnicodeScalar,
            start: 0,
            end: 0,
        },
    )?;
    while !cursor.end {
        sink.publish_live_contexts(generation, &[context])?;
        let start = cursor.offset;
        let utf8 = cursor.utf8;
        let pending = acquire(&cursor, reserve(&transaction)?).map_err(|_| ErrorCode::Fault)?;
        let lock = sink.live.write().map_err(|_| ErrorCode::Fault)?;
        let pending = match accept(&mut transaction, &mut cursor, pending) {
            Acceptance::Retry(pending) => pending,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!(cursor.offset, start);
        drop(lock);
        let retained = match accept(&mut transaction, &mut cursor, pending) {
            Acceptance::Accepted(retained) => retained,
            _ => return Err(ErrorCode::Fault),
        };
        coverage.accept(
            &DocumentTextFragment {
                key,
                object: key.root.object,
                field: DocumentTextField::Text,
                utf8_start: utf8,
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::UnicodeScalar,
                    start,
                    end: cursor.offset,
                },
                text: std::str::from_utf8(retained.bytes()).map_err(|_| ErrorCode::Fault)?,
                last: cursor.end,
            },
            false,
        )?;
        drop(retained);
    }
    assert_eq!(cursor.offset, EXTENT);
    assert_eq!(cursor.utf8, 1_350_000);
    assert_eq!(source.calls.get(), EXTENT.div_ceil(UNITS));
    assert!(coverage.is_complete() && transaction.declared_end());
    assert!(!transaction.terminate(DocumentTerminal::Complete));
    drop(transaction);
    final_drain(&sink)?;
    Ok(())
}
#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_revision_change() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(true)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let cancel = CancellationToken::new();
    let cursor = Cursor::new(&source, &cancel, key);
    assert!(matches!(
        acquire(&cursor, reserve(&transaction)?),
        Err(FixtureError::Shared(Rejection::Stale))
    ));
    assert_eq!(source.calls.get(), 1);
    assert_eq!(source.revision.get(), 2);
    assert_eq!(cursor.offset, 0);
    assert!(transaction.terminate(DocumentTerminal::Superseded));
    drop(transaction);
    final_drain(&sink)?;
    Ok(())
}

fn cache(sink: &EventSink) -> Result<usize, ErrorCode> {
    Ok(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0)
}
fn final_drain(sink: &EventSink) -> Result<(), ErrorCode> {
    wait_until(|| {
        sink.document_cache_usage()
            .is_some_and(|(used, _)| used == 0)
    })
}
fn closed(pool: &DocumentScratchPool) -> Result<DocumentScratchEnd, ErrorCode> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|_| ErrorCode::Fault)?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), pool.wait_closed())
            .await
            .map_err(|_| ErrorCode::Fault)
    })
}
#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_retained_cancel_pressure() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let mut credit = reserve(&transaction)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let mut scope = Scope::new(pool.clone()).map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    let first = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let frame_bytes = first.data().len();
    let metadata = frame_metadata_bytes();
    assert!(metadata > FRAME_WRAPPER);
    let held = first.data().slice(..);
    let clone = held.clone();
    drop(first);
    let mut more = Vec::with_capacity(4);
    let mut rejected = false;
    for _ in 0..4 {
        match source.range(conn, 0..UNITS) {
            Ok(msg) => more.push(msg),
            Err(_) => {
                rejected = true;
                break;
            }
        }
    }
    assert!(rejected && !more.is_empty());
    let (used, limit) = pool.usage();
    assert!(used >= CONTROL_HEADROOM + frame_bytes + metadata && used <= limit);
    eprintln!(
        "ACCOUNTING: fixed native backing/guard layout plus allowance {metadata} bytes per frame; first serialized frame {frame_bytes} bytes; sampled shared pool {used}/{limit}"
    );

    // The original receive connection must independently retire under pressure.
    conn.closed();
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    assert!(matches!(
        closed(&pool)?,
        DocumentScratchEnd::Terminal(DocumentTerminal::Cancelled)
    ));
    assert!(pool.try_reserve(1).is_err());
    assert!(reserve(&transaction).is_err());
    let charged = cache(&sink)?;
    scope.close();
    drop(scope);
    assert_eq!(cache(&sink)?, charged);
    drop(more);
    drop(held);
    // Drop the actual parent AND every pool handle while the native Data clone
    // is still live. The scratch allocation and worker must not be recycled.
    drop(credit);
    drop(pool);
    assert_eq!(cache(&sink)?, baseline + SCRATCH);
    assert!(
        transaction
            .state
            .worker_active
            .load(std::sync::atomic::Ordering::Acquire)
    );
    drop(clone);
    wait_until(|| {
        cache(&sink).ok() == Some(baseline)
            && !transaction
                .state
                .worker_active
                .load(std::sync::atomic::Ordering::Acquire)
    })?;
    assert!(
        !transaction
            .state
            .worker_active
            .load(std::sync::atomic::Ordering::Acquire)
    );
    drop(transaction);
    final_drain(&sink)?;
    eprintln!(
        "PASS: actual native pressure, terminal, parent/owner/pool drop with retained clone; original scratch charge {SCRATCH}, final zero (peak sampled {used}/{limit})"
    );
    Ok(())
}

#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_parent_close_race() -> Result<(), ErrorCode> {
    // The corrected atomic shared close/reserve word warrants targeted
    // repetition with actual native backing held across every race.
    let rounds = if std::env::var("ALLALOUD_ATOMIC_SCRATCH_ONLY").as_deref() == Ok("1") {
        16
    } else {
        1
    };
    for _ in 0..rounds {
        parent_close_race_once()?;
    }
    eprintln!("PASS: {rounds} independent parent-close/native backing races");
    Ok(())
}

fn parent_close_race_once() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let mut credit = reserve(&transaction)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let mut scope = Scope::new(pool.clone()).map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    let msg = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let held = msg.data().slice(..);
    drop(msg);
    // A reservation won before parent closure retains its original lease.
    let won = pool.try_reserve(32).map_err(|_| ErrorCode::Fault)?;
    let barrier = std::sync::Barrier::new(2);
    let result = std::thread::scope(|threads| {
        let contender = threads.spawn(|| {
            barrier.wait();
            pool.try_reserve(32)
        });
        barrier.wait();
        drop(credit);
        contender.join().map_err(|_| ErrorCode::Fault)
    })?;
    assert_eq!(closed(&pool)?, DocumentScratchEnd::ParentReleased);
    assert!(won.validate().is_err());
    if let Ok(lease) = result {
        assert!(lease.validate().is_err());
        drop(lease);
    }
    assert!(pool.try_reserve(1).is_err());
    assert_eq!(cache(&sink)?, baseline + SCRATCH);
    assert!(reserve(&transaction).is_err());
    // A native response after observed parent closure must fail at receive.
    assert!(source.range(conn, 0..UNITS).is_err());
    conn.closed();
    scope.close();
    drop(scope);
    drop(pool);
    drop(won);
    assert_eq!(cache(&sink)?, baseline + SCRATCH);
    drop(held);
    wait_until(|| {
        cache(&sink).ok() == Some(baseline)
            && !transaction
                .state
                .worker_active
                .load(std::sync::atomic::Ordering::Acquire)
    })?;
    assert!(
        !transaction
            .state
            .worker_active
            .load(std::sync::atomic::Ordering::Acquire)
    );
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    drop(transaction);
    final_drain(&sink)?;
    eprintln!(
        "PASS: parent-close reservation race, pre-close charge survives, post-close allocation denied, retained native slice drains last"
    );
    Ok(())
}

#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_provider_retirement() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let mut credit = reserve(&transaction)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let mut scope = Scope::new(pool.clone()).map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    let msg = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let held = msg.data().slice(..);
    drop(msg);
    conn.call_method(
        Some(source.owner.as_str()),
        PATH,
        Some(CONTROL),
        "Retire",
        &(),
    )
    .map_err(|_| ErrorCode::Fault)?;
    wait_until(|| source.check_bus(conn).is_err())?;
    assert!(source.range(conn, 0..UNITS).is_err());
    assert!(transaction.terminate(DocumentTerminal::Superseded));
    assert!(matches!(
        closed(&pool)?,
        DocumentScratchEnd::Terminal(DocumentTerminal::Superseded)
    ));
    scope.close();
    drop(scope);
    drop(credit);
    drop(pool);
    assert_eq!(cache(&sink)?, baseline + SCRATCH);
    drop(held);
    wait_until(|| {
        cache(&sink).ok() == Some(baseline)
            && !transaction
                .state
                .worker_active
                .load(std::sync::atomic::Ordering::Acquire)
    })?;
    drop(transaction);
    final_drain(&sink)?;
    Ok(())
}

#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_cancel_inflight() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut credit = reserve(&transaction)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let acquired = credit
        .allocate_bytes(OUTPUT)
        .map_err(|_| ErrorCode::Fault)?;
    let charged = cache(&sink)?;
    let mut scope = Scope::new(pool.clone()).map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    // Independent fixture control only. Never acquires document content.
    let controller = Builder::session()
        .and_then(|b| b.max_receive_frame_bytes(FRAME))
        .and_then(|b| b.method_timeout(Duration::from_secs(2)).build())
        .map_err(|_| ErrorCode::Fault)?;
    let owner = source.owner.as_str();
    controller
        .call_method(Some(owner), PATH, Some(CONTROL), "SetMode", &(4u32,))
        .map_err(|_| ErrorCode::Fault)?;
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
        if msg.header().sender().map(|name| name.as_str()) != Some(owner) {
            return Err(ErrorCode::Fault);
        }
        let value: zbus::zvariant::OwnedValue =
            msg.body().deserialize().map_err(|_| ErrorCode::Fault)?;
        u32::try_from(value).map_err(|_| ErrorCode::Fault)
    };
    std::thread::scope(|threads| -> Result<(), ErrorCode> {
        let worker = threads
            .spawn(|| conn.call_method(Some(owner), PATH, Some(TEXT), "GetText", &(0i32, 1024i32)));
        wait_until(|| pending() == Ok(1))?;
        assert!(transaction.terminate(DocumentTerminal::Cancelled));
        assert_eq!(pending()?, 1);
        assert_eq!(cache(&sink)?, charged);
        assert!(pool.try_reserve(1).is_err());
        assert!(matches!(
            closed(&pool)?,
            DocumentScratchEnd::Terminal(DocumentTerminal::Cancelled)
        ));
        controller
            .call_method(Some(owner), PATH, Some(CONTROL), "Release", &())
            .map_err(|_| ErrorCode::Fault)?;
        // Late receive must refuse a NEW backing lease, not accept stale text.
        assert!(worker.join().map_err(|_| ErrorCode::Fault)?.is_err());
        conn.closed();
        assert_eq!(pending()?, 0);
        Ok(())
    })?;
    scope.close();
    drop(scope);
    let header = DocumentPageHeader {
        key,
        sequence: Sequence::FIRST,
        requested: None,
        next: None,
    };
    assert!(matches!(
        transaction.accept_bytes(&header, 1, acquired),
        PageAcceptance::Rejected(Rejection::Stale)
    ));
    drop(pool);
    drop(transaction);
    controller.close().map_err(|_| ErrorCode::Fault)?;
    final_drain(&sink)?;
    eprintln!(
        "PASS: independently pending native call at cancel; remote drain confirmed; new late frame reservation refused and publication rejected"
    );
    Ok(())
}

#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_header_refusal_recovery() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let mut credit = reserve(&transaction)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let mut scope = Scope::new(pool.clone()).map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    let msg = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let held = msg.data().slice(..);
    let original_bytes = held.len();
    drop(msg);
    // The controller is the independently supervised fixture control path,
    // never the document acquisition owner.
    let controller = Builder::session()
        .and_then(|b| b.max_receive_frame_bytes(FRAME))
        .and_then(|b| b.method_timeout(Duration::from_secs(2)).build())
        .map_err(|_| ErrorCode::Fault)?;
    let mode = |value: u32| {
        controller
            .call_method(
                Some(source.owner.as_str()),
                PATH,
                Some(CONTROL),
                "SetMode",
                &(value,),
            )
            .map_err(|_| ErrorCode::Fault)
    };
    mode(2)?;
    // The original provider responds with its independently defined
    // oversized fixture field; bounded receive refuses the frame.
    assert!(source.range(conn, 0..UNITS).is_err());
    conn.closed();
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    assert!(source.range(conn, 0..UNITS).is_err());
    scope.close();
    drop(scope);
    drop(credit);
    drop(pool);
    assert_eq!(held.len(), original_bytes);
    assert_eq!(cache(&sink)?, baseline + SCRATCH);
    drop(held);
    wait_until(|| {
        cache(&sink).ok() == Some(baseline)
            && !transaction
                .state
                .worker_active
                .load(std::sync::atomic::Ordering::Acquire)
    })?;
    drop(transaction);
    final_drain(&sink)?;
    mode(0)?;
    controller.close().map_err(|_| ErrorCode::Fault)?;
    // A distinct test registration and original shared reservation, not
    // a retry or replacement on the retired transaction.
    let (fresh_sink, _fresh_rx, context, generation) = fixture()?;
    let (mut fresh, _) = begin(&fresh_sink, context, generation, SourceId::FIRST)?;
    let mut credit = reserve(&fresh)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let mut scope = Scope::new(pool.clone()).map_err(|_| ErrorCode::Fault)?;
    source
        .check_bus(scope.conn().map_err(|_| ErrorCode::Fault)?)
        .map_err(|_| ErrorCode::Fault)?;
    let msg = source
        .range(scope.conn().map_err(|_| ErrorCode::Fault)?, 0..UNITS)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(msg.data().len(), original_bytes);
    drop(msg);
    scope.close();
    drop(scope);
    assert!(fresh.terminate(DocumentTerminal::Cancelled));
    drop(credit);
    drop(pool);
    drop(fresh);
    final_drain(&fresh_sink)?;
    eprintln!(
        "PASS: oversized frame refused, original owner retired, retained backing charged until final release, distinct fresh registration succeeds"
    );
    Ok(())
}

#[test]
#[ignore = "private single-test process; diagnostic requested-layout measurement, not a memory bound"]
fn native_shared_heap_observation() -> Result<(), ErrorCode> {
    use crate::linux_fixture_heap as heap;
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let mut credit = reserve(&transaction)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let start = heap::begin();
    let mut scope = Scope::new(pool.clone()).map_err(|_| ErrorCode::Fault)?;
    let connected = heap::sample();
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    let frame = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let text_body = frame.body();
    let text: &str = text_body.deserialize().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(text.chars().count(), UNITS as usize);
    let held = frame.data().slice(..);
    let frame_bytes = frame.data().len();
    let retained = heap::sample();
    let (pool_used, pool_limit) = pool.usage();
    drop(text_body);
    drop(frame);
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    scope.close();
    drop(scope);
    drop(credit);
    drop(pool);
    assert_eq!(cache(&sink)?, baseline + SCRATCH);
    let closed_with_slice = heap::sample();
    drop(held);
    wait_until(|| {
        cache(&sink).ok() == Some(baseline)
            && !transaction
                .state
                .worker_active
                .load(std::sync::atomic::Ordering::Acquire)
    })?;
    drop(transaction);
    final_drain(&sink)?;
    let drained = heap::sample();
    eprintln!(
        "HEAP_OBSERVATION requested-layout process-wide baseline={} connected_live={} connected_peak={} retained_live={} retained_peak={} closed_with_slice_live={} drained_live={} peak={} calls_delta={} frame={} pool_sample={}/{} scratch={} shared_final=0",
        start.live,
        connected.live,
        connected.peak,
        retained.live,
        retained.peak,
        closed_with_slice.live,
        drained.live,
        drained.peak,
        drained.calls.saturating_sub(start.calls),
        frame_bytes,
        pool_used,
        pool_limit,
        SCRATCH
    );
    // A positive diagnostic result means measurement and shared ownership
    // checks executed, NOT that actual allocations fit the shared charge.
    // Compare requested-layout peak with the provisional scratch allowance
    // explicitly; process-wide concurrency and native non-Rust allocations
    // prevent this observation from establishing a complete memory bound.
    let delta = drained.peak.saturating_sub(start.live);
    eprintln!(
        "HEAP_OBSERVATION peak_delta={delta} exceeds_original_scratch={}",
        delta > SCRATCH
    );
    assert!(drained.calls > start.calls);
    Ok(())
}
