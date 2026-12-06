// Included only in the temporary, isolated DOC-P01 native review harness.
// Actual shared scratch lease survives parent and transport owner closure.
// No access to an existing accessibility session or production C1 authority.
use super::super::super::connection_control_review::{ControlLease, reserve_control};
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

// The previous page-scoped fixture remains available for its historical
// tests. The new mode uses independent, same-ledger control lifetime.
#[derive(Clone)]
enum ControlOwner {
    Page { _lease: Arc<DocumentScratchLease> },
    Connection { _lease: Arc<ControlLease> },
}
struct Guard {
    _lease: Arc<DocumentScratchLease>,
    _control: ControlOwner,
}
impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeFrameLease")
    }
}
struct Reservation {
    pool: DocumentScratchPool,
    control: ControlOwner,
}
impl std::fmt::Debug for Reservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedNativeReservation")
    }
}
impl ReceiveStorageReservation for Reservation {
    fn reserve_typed(
        &self,
        bytes: usize,
        kind: zbus::message::Type,
    ) -> zbus::Result<Box<dyn std::fmt::Debug + Send + Sync>> {
        if kind == zbus::message::Type::Signal {
            if let ControlOwner::Connection { _lease: control } = &self.control {
                let charge = bytes
                    .checked_add(frame_metadata_bytes())
                    .ok_or(zbus::Error::ExcessData)?;
                let lease = control
                    .reserve_signal(charge)
                    .map_err(|_| zbus::Error::ExcessData)?;
                return Ok(Box::new(lease));
            }
        }
        self.reserve(bytes)
    }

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
        Self::build(pool, ControlOwner::Page { _lease: control }, None, None)
    }
    fn new_controlled(
        pool: DocumentScratchPool,
        control: Arc<ControlLease>,
        credit: &DocumentCredit,
        address: Option<&str>,
    ) -> Result<Self, FixtureError> {
        control.claim_construction(credit)?;
        let result = Self::build(
            pool,
            ControlOwner::Connection {
                _lease: control.clone(),
            },
            Some(control.clone()),
            address,
        )?;
        control.validate(credit)?;
        let conn = result.conn()?;
        if conn.inner().initial_receive_queue_slots() != 1 || conn.max_queued() != 1 {
            return Err(FixtureError::Oracle);
        }
        Ok(result)
    }
    fn build_with_reservation(
        reservation: Arc<dyn ReceiveStorageReservation>,
        lifetime: Option<Arc<ControlLease>>,
        address: Option<&str>,
    ) -> Result<Self, FixtureError> {
        let connection = match address {
            Some(address) => Builder::address(address),
            None => Builder::session(),
        }
        .and_then(|builder| builder.max_receive_frame_bytes(FRAME))
        .and_then(|builder| match lifetime {
            Some(guard) => builder.connection_lifetime_guard(guard),
            None => Ok(builder),
        })
        .and_then(|builder| builder.receive_storage_reservation(reservation))
        .and_then(|builder| {
            builder
                .max_queued(1)
                .method_timeout(Duration::from_secs(2))
                .build()
        })
        .map_err(|_| FixtureError::Oracle)?;
        Ok(Self {
            conn: Some(connection),
        })
    }
    fn build(
        pool: DocumentScratchPool,
        control: ControlOwner,
        lifetime: Option<Arc<ControlLease>>,
        address: Option<&str>,
    ) -> Result<Self, FixtureError> {
        let scope = Self::build_with_reservation(
            Arc::new(Reservation {
                pool: pool.clone(),
                control,
            }),
            lifetime,
            address,
        )?;
        pool.validate()?;
        Ok(scope)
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
    service: &'static str,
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
            service: "org.allaloud.DocumentFixture",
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
        if msg.header().sender().map(|name| name.as_str()) != Some("org.freedesktop.DBus") {
            return Err(Rejection::Stale.into());
        }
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
                &(self.service,),
            )
            .map_err(|_| FixtureError::Shared(Rejection::Stale))?;
        if msg.header().sender().map(|name| name.as_str()) != Some("org.freedesktop.DBus") {
            return Err(Rejection::Stale.into());
        }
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

#[test]
#[ignore = "isolated private provider; connection control lease retained through native storage"]
fn native_shared_connection_control_lifetime() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let other = SourceId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
    let (other_transaction, _) = begin(&sink, context, generation, other)?;
    let baseline = cache(&sink)?;
    // Deterministic pressure uses the existing cache ledger, not another
    // counter. No native construction is attempted on failed admission.
    let blocker = CacheBudget::reserve(
        &transaction.state._lease.0,
        DOCUMENT_CACHE_BYTES
            .checked_sub(baseline + 1024)
            .ok_or(ErrorCode::Fault)?,
    )
    .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        reserve_control(&transaction),
        Err(Rejection::WouldBlock)
    ));
    drop(blocker);
    assert_eq!(cache(&sink)?, baseline);
    let control = reserve_control(&transaction).map_err(|_| ErrorCode::Fault)?;
    let charge = control.bytes();
    assert_eq!(cache(&sink)?, baseline + charge);
    assert!(matches!(
        reserve_control(&transaction),
        Err(Rejection::WouldBlock)
    ));
    // A different source ID does not grant another connection for the
    // original registered provider incarnation.
    assert!(matches!(
        reserve_control(&other_transaction),
        Err(Rejection::WouldBlock)
    ));
    let wrong_credit = reserve(&other_transaction)?;
    assert!(matches!(
        control.validate(&wrong_credit),
        Err(Rejection::Stale)
    ));
    drop(wrong_credit);
    let mut credit = reserve(&transaction)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let baseline_heap = crate::linux_fixture_heap::begin();
    let mut scope = Scope::new_controlled(pool.clone(), control.clone(), &credit, None)
        .map_err(|_| ErrorCode::Fault)?;
    // The retained Arc is not another construction permit. Reject
    // before entering the builder, even using the exact original credit.
    assert!(matches!(
        Scope::new_controlled(pool.clone(), control.clone(), &credit, None),
        Err(FixtureError::Shared(Rejection::Stale))
    ));
    let after_connect = crate::linux_fixture_heap::sample();
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    let msg = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let held = msg.data().slice(..);
    let native_clone = conn.clone();
    let after_receive = crate::linux_fixture_heap::sample();
    drop(msg);
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    assert!(control.validate(&credit).is_err());
    scope.close();
    drop(scope);
    drop(credit);
    drop(pool);
    drop(control);
    assert_eq!(cache(&sink)?, baseline + charge + SCRATCH);
    assert!(matches!(
        reserve_control(&other_transaction),
        Err(Rejection::WouldBlock)
    ));
    // Actual retained slice goes first; the still-retained Connection
    // keeps the control reservation independent of page scratch.
    drop(held);
    wait_until(|| cache(&sink).ok() == Some(baseline + charge))?;
    assert!(matches!(
        reserve_control(&other_transaction),
        Err(Rejection::WouldBlock)
    ));
    drop(native_clone);
    wait_until(|| cache(&sink).ok() == Some(baseline))?;
    assert!(matches!(
        reserve_control(&other_transaction),
        Err(Rejection::Stale)
    ));
    let final_heap = crate::linux_fixture_heap::sample();
    drop(other_transaction);
    drop(transaction);
    final_drain(&sink)?;
    eprintln!(
        "CONTROL_OBSERVATION control_charge={charge} scratch={SCRATCH} process_heap_baseline={} connected_live={} connected_peak={} received_live={} received_peak={} drained_live={} shared_final=0",
        baseline_heap.live,
        after_connect.live,
        after_connect.peak,
        after_receive.live,
        after_receive.peak,
        final_heap.live
    );
    eprintln!(
        "PASS: same-ledger pressure denial before construction; cross-source same-provider exclusion; original credit mismatch rejected; control survives native Connection clone after scratch release; final drain"
    );
    Ok(())
}

#[test]
#[ignore = "isolated private provider; partial connection construction and retained frame"]
fn native_shared_connection_control_failure() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let control = reserve_control(&transaction).map_err(|_| ErrorCode::Fault)?;
    let weak = Arc::downgrade(&control);
    let mut credit = reserve(&transaction)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    // A valid private address which cannot connect. This exercises
    // actual zbus construction error, not a synthetic reservation return.
    let lab = std::env::var("XDG_RUNTIME_DIR").map_err(|_| ErrorCode::Fault)?;
    let address = format!("unix:path={lab}/nonexistent-control-fixture.sock");
    assert!(Scope::new_controlled(pool.clone(), control.clone(), &credit, Some(&address)).is_err());
    // Even a native construction failure consumes the original attempt.
    assert!(matches!(
        Scope::new_controlled(pool.clone(), control.clone(), &credit, None),
        Err(FixtureError::Shared(Rejection::Stale))
    ));
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    drop(credit);
    drop(pool);
    drop(control);
    wait_until(|| weak.upgrade().is_none() && cache(&sink).ok() == Some(baseline))?;
    drop(transaction);
    final_drain(&sink)?;
    // Fresh independent fixture registration; original one-shot authority
    // never restarts. Hold an actual backing slice after all Connection
    // handles and parent page ownership have been dropped.
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let control = reserve_control(&t).map_err(|_| ErrorCode::Fault)?;
    let charge = control.bytes();
    let mut credit = reserve(&t)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let mut scope = Scope::new_controlled(pool.clone(), control.clone(), &credit, None)
        .map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    let msg = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let held = msg.data().slice(..);
    drop(msg);
    assert!(t.terminate(DocumentTerminal::Cancelled));
    scope.close();
    drop(scope);
    drop(credit);
    drop(pool);
    drop(control);
    assert_eq!(cache(&sink)?, baseline + charge + SCRATCH);
    drop(held);
    wait_until(|| cache(&sink).ok() == Some(baseline))?;
    drop(t);
    final_drain(&sink)?;
    eprintln!(
        "PASS: partial native builder failure drains control and scratch; distinct fresh registration; actual retained Data slice preserves both charges until final release"
    );
    Ok(())
}

#[test]
#[ignore = "isolated private provider; verify unchanged default-mode builder behavior"]
fn native_shared_connection_control_default() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let conn = Builder::session()
        .and_then(|b| b.method_timeout(Duration::from_secs(2)).build())
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(conn.inner().initial_receive_queue_slots(), 64);
    assert_eq!(conn.max_queued(), 64);
    source.check_bus(&conn).map_err(|_| ErrorCode::Fault)?;
    let reply = source
        .range(&conn, 0..UNITS)
        .map_err(|_| ErrorCode::Fault)?;
    let body = reply.body();
    let text: &str = body.deserialize().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(text.chars().count(), UNITS as usize);
    drop(body);
    drop(reply);
    conn.close().map_err(|_| ErrorCode::Fault)?;
    let conn = Builder::session()
        .and_then(|b| {
            b.max_queued(1)
                .method_timeout(Duration::from_secs(2))
                .build()
        })
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(conn.inner().initial_receive_queue_slots(), 64);
    assert_eq!(conn.max_queued(), 1);
    conn.close().map_err(|_| ErrorCode::Fault)?;
    eprintln!(
        "PASS: default builder, explicit unguarded queue configuration and ordinary Unicode reply remain functional"
    );
    Ok(())
}

#[test]
#[ignore = "two independently supervised providers, same shared cache ledger"]
fn native_shared_connection_control_multiple() -> Result<(), ErrorCode> {
    let first = NativeSource::isolated(false)?;
    let second = NativeSource {
        service: "org.allaloud.DocumentFixture.Second",
        owner: std::env::var("ALLALOUD_FIXTURE_SECOND_OWNER").map_err(|_| ErrorCode::Fault)?,
        bus: first.bus.clone(),
        revision: std::cell::Cell::new(1),
        calls: std::cell::Cell::new(0),
        mutate: false,
    };
    assert!(second.owner.starts_with(':') && first.owner != second.owner);
    for round in 0..3 {
        let (sink, _rx, context, generation) = fixture()?;
        let mut other = context;
        let provider = ProviderInstanceId::FIRST
            .checked_next()
            .ok_or(ErrorCode::Fault)?;
        let process = ProcessIncarnation::FIRST
            .checked_next()
            .ok_or(ErrorCode::Fault)?;
        let window = WindowIncarnation::FIRST
            .checked_next()
            .ok_or(ErrorCode::Fault)?;
        other.resolved.scope.provider = Some(provider);
        other.resolved.scope.process = Some(process);
        other.resolved.scope.window = Some(window);
        let mut object = other.resolved.object.ok_or(ErrorCode::Fault)?;
        object.scope.provider = provider;
        object.scope.process = process;
        object.scope.window = window;
        other.resolved.object = Some(object);
        other.resolved.revision = Some(RevisionRef {
            object,
            revision: Revision::FIRST,
        });
        let generation = sink.publish_live_contexts(generation, &[context, other])?;
        let (mut a, _) = begin(&sink, context, generation, SourceId::FIRST)?;
        let (mut b, _) = begin(&sink, other, generation, SourceId::FIRST)?;
        let baseline = cache(&sink)?;
        let ac = reserve_control(&a).map_err(|_| ErrorCode::Fault)?;
        let bc = reserve_control(&b).map_err(|_| ErrorCode::Fault)?;
        let charge_a = ac.bytes();
        let charge_b = bc.bytes();
        assert_eq!(cache(&sink)?, baseline + charge_a + charge_b);
        let mut ap = reserve(&a)?;
        let mut bp = reserve(&b)?;
        let pool_a = ap.scratch_pool().map_err(|_| ErrorCode::Fault)?;
        let pool_b = bp.scratch_pool().map_err(|_| ErrorCode::Fault)?;
        let measured = crate::linux_fixture_heap::begin();
        let mut sa = Scope::new_controlled(pool_a.clone(), ac.clone(), &ap, None)
            .map_err(|_| ErrorCode::Fault)?;
        let mut sb = Scope::new_controlled(pool_b.clone(), bc.clone(), &bp, None)
            .map_err(|_| ErrorCode::Fault)?;
        first
            .check_bus(sa.conn().map_err(|_| ErrorCode::Fault)?)
            .map_err(|_| ErrorCode::Fault)?;
        second
            .check_bus(sb.conn().map_err(|_| ErrorCode::Fault)?)
            .map_err(|_| ErrorCode::Fault)?;
        let am = first
            .range(sa.conn().map_err(|_| ErrorCode::Fault)?, 0..UNITS)
            .map_err(|_| ErrorCode::Fault)?;
        let bm = second
            .range(sb.conn().map_err(|_| ErrorCode::Fault)?, 0..UNITS)
            .map_err(|_| ErrorCode::Fault)?;
        let held_a = am.data().slice(..);
        let held_b = bm.data().slice(..);
        drop(am);
        drop(bm);
        let retained = crate::linux_fixture_heap::sample();
        assert!(a.terminate(DocumentTerminal::Cancelled));
        // B's original provider remains eligible when A is cancelled.
        assert!(bc.validate(&bp).is_ok());
        assert!(b.terminate(DocumentTerminal::Cancelled));
        sa.close();
        sb.close();
        drop(sa);
        drop(sb);
        drop(ap);
        drop(bp);
        drop(pool_a);
        drop(pool_b);
        drop(ac);
        drop(bc);
        assert_eq!(cache(&sink)?, baseline + charge_a + charge_b + 2 * SCRATCH);
        drop(held_a);
        wait_until(|| cache(&sink).ok() == Some(baseline + charge_b + SCRATCH))?;
        drop(held_b);
        wait_until(|| cache(&sink).ok() == Some(baseline))?;
        let drained = crate::linux_fixture_heap::sample();
        drop(a);
        drop(b);
        final_drain(&sink)?;
        eprintln!(
            "CONTROL_MULTIPLE round={round} baseline={} retained_live={} observed_peak={} drained_live={} shared_charges={} shared_final=0",
            measured.live,
            retained.live,
            retained.peak,
            drained.live,
            charge_a + charge_b + 2 * SCRATCH
        );
    }
    eprintln!(
        "PASS: three repeated two-connection rounds on one cache ledger, exact independently owned providers, independent cancellation and retained release"
    );
    Ok(())
}

#[test]
#[ignore = "private provider, actual signal reception while page scratch is full"]
fn native_shared_control_signal_pressure() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let control = reserve_control(&t).map_err(|_| ErrorCode::Fault)?;
    let charge = control.bytes();
    let mut credit = reserve(&t)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let mut scope = Scope::new_controlled(pool.clone(), control.clone(), &credit, None)
        .map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(source.owner.as_str())
        .map_err(|_| ErrorCode::Fault)?
        .interface("org.a11y.atspi.Event.Object")
        .map_err(|_| ErrorCode::Fault)?
        .member("StateChanged")
        .map_err(|_| ErrorCode::Fault)?
        .build();
    let mut signals = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(1))
        .map_err(|_| ErrorCode::Fault)?;
    wait_until(|| pool.usage().0 == 0 && control.signal_usage() == 0)?;
    // Hold an actual original document backing and reserve the rest of
    // its allowance. No page bytes are available for a new native reply.
    let reply = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let held = reply.data().slice(..);
    drop(reply);
    let mut pressure = Vec::new();
    while let Ok(lease) = pool.try_reserve(1024) {
        pressure.push(lease);
    }
    assert!(pool.try_reserve(1024).is_err());
    // Exhaust even the smallest legal subordinate allocation; the
    // remaining capacity cannot accommodate any new native backing.
    while let Ok(lease) = pool.try_reserve(1) {
        pressure.push(lease);
    }
    assert!(pool.try_reserve(1).is_err());
    let before = pool.usage().0;
    let controller = Builder::session()
        .and_then(|b| b.method_timeout(Duration::from_secs(2)).build())
        .map_err(|_| ErrorCode::Fault)?;
    controller
        .call_method(
            Some(source.owner.as_str()),
            PATH,
            Some(CONTROL),
            "EmitOneBoundary",
            &(),
        )
        .map_err(|_| ErrorCode::Fault)?;
    // Supervisor's independent test deadline also bounds the blocking
    // iterator. This is the same socket and no second event queue.
    let signal = signals
        .next()
        .ok_or(ErrorCode::Fault)?
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        signal.header().sender().map(|s| s.as_str()),
        Some(source.owner.as_str())
    );
    assert_eq!(signal.header().path().map(|p| p.as_str()), Some(PATH));
    assert_eq!(
        signal.header().member().map(|m| m.as_str()),
        Some("StateChanged")
    );
    assert_eq!(pool.usage().0, before);
    assert!(control.signal_usage() > 0);
    let signal_slice = signal.data().slice(..);
    drop(signal);
    // The exact received boundary terminates the original transfer.
    assert!(t.terminate(DocumentTerminal::Superseded));
    assert!(credit.validate().is_err());
    drop(pressure);
    scope.close();
    drop(scope);
    drop(signals);
    drop(credit);
    drop(pool);
    drop(control);
    assert_eq!(cache(&sink)?, baseline + charge + SCRATCH);
    drop(held);
    wait_until(|| cache(&sink).ok() == Some(baseline + charge))?;
    drop(signal_slice);
    wait_until(|| cache(&sink).ok() == Some(baseline))?;
    drop(t);
    final_drain(&sink)?;
    controller.close().map_err(|_| ErrorCode::Fault)?;
    eprintln!(
        "PASS: actual exact-source raw signal arrived during page scratch pressure on original connection; independent signal backing survives page drain and final release"
    );
    Ok(())
}

// One original connection and one attached credit at a time. The
// transport reader holds the routing cell, not a permanent page pool.
// No retry after native failure, no new cursor or second transport.
struct PersistentReservation {
    page: std::sync::Mutex<Option<DocumentScratchPool>>,
    control: Arc<ControlLease>,
}
impl std::fmt::Debug for PersistentReservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalPersistentReservation")
    }
}
impl ReceiveStorageReservation for PersistentReservation {
    fn reserve(&self, bytes: usize) -> zbus::Result<Box<dyn std::fmt::Debug + Send + Sync>> {
        let slot = self.page.try_lock().map_err(|_| zbus::Error::ExcessData)?;
        let pool = slot.as_ref().ok_or(zbus::Error::ExcessData)?;
        let charge = bytes
            .checked_add(frame_metadata_bytes())
            .ok_or(zbus::Error::ExcessData)?;
        let lease = pool
            .try_reserve(charge)
            .map_err(|_| zbus::Error::ExcessData)?;
        lease.validate().map_err(|_| zbus::Error::ExcessData)?;
        Ok(Box::new(Guard {
            _lease: lease,
            _control: ControlOwner::Connection {
                _lease: self.control.clone(),
            },
        }))
    }
    fn reserve_typed(
        &self,
        bytes: usize,
        kind: zbus::message::Type,
    ) -> zbus::Result<Box<dyn std::fmt::Debug + Send + Sync>> {
        if kind == zbus::message::Type::Signal {
            let charge = bytes
                .checked_add(frame_metadata_bytes())
                .ok_or(zbus::Error::ExcessData)?;
            return Ok(Box::new(
                self.control
                    .reserve_signal(charge)
                    .map_err(|_| zbus::Error::ExcessData)?,
            ));
        }
        self.reserve(bytes)
    }
}
struct PersistentSource {
    native: NativeSource,
    routing: Arc<PersistentReservation>,
    scope: std::cell::RefCell<Option<Scope>>,
    opened: std::cell::Cell<bool>,
    failed: std::cell::Cell<bool>,
    // Opt-in fixture event consumer, not a new production scheduler.
    watch_boundary: bool,
    exact_boundary: Arc<std::sync::atomic::AtomicBool>,
    observer: std::cell::RefCell<Option<std::thread::JoinHandle<()>>>,
}
impl PersistentSource {
    fn new(native: NativeSource, control: Arc<ControlLease>) -> Self {
        Self {
            native,
            routing: Arc::new(PersistentReservation {
                page: std::sync::Mutex::new(None),
                control,
            }),
            scope: std::cell::RefCell::new(None),
            opened: std::cell::Cell::new(false),
            failed: std::cell::Cell::new(false),
            watch_boundary: false,
            exact_boundary: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            observer: std::cell::RefCell::new(None),
        }
    }
    fn install_observer(&self, scope: &Scope) -> Result<(), FixtureError> {
        let conn = scope.conn()?;
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(self.native.owner.as_str())
            .map_err(|_| FixtureError::Oracle)?
            .interface("org.a11y.atspi.Event.Object")
            .map_err(|_| FixtureError::Oracle)?
            .build();
        let mut stream = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(1))
            .map_err(|_| FixtureError::Oracle)?;
        let original = self.native.owner.clone();
        let control = self.routing.control.clone();
        let close = conn.clone();
        let exact_boundary = self.exact_boundary.clone();
        let observer = std::thread::Builder::new()
            .name("fixture-native-boundary".into())
            .spawn(move || {
                // Only an exact original source may supply this fixture
                // boundary. Any uncertain delivery or end fails closed.
                if let Some(Ok(message)) = stream.next() {
                    let exact = message
                        .header()
                        .sender()
                        .is_some_and(|s| s.as_str() == original)
                        && message.header().path().is_some_and(|p| p.as_str() == PATH)
                        && message
                            .header()
                            .interface()
                            .is_some_and(|i| i.as_str() == "org.a11y.atspi.Event.Object");
                    exact_boundary.store(exact, std::sync::atomic::Ordering::Release);
                    eprintln!("FIXTURE persistent boundary exact_source={exact}");
                }
                control.revoke_original();
                let _ = close.close();
            })
            .map_err(|_| FixtureError::Oracle)?;
        *self.observer.borrow_mut() = Some(observer);
        Ok(())
    }
    fn detach(&self) -> Result<(), FixtureError> {
        let mut slot = self
            .routing
            .page
            .try_lock()
            .map_err(|_| Rejection::WouldBlock)?;
        let pool = slot.as_ref().ok_or(FixtureError::Oracle)?;
        pool.validate()?;
        if pool.usage().0 != 0 {
            return Err(Rejection::WouldBlock.into());
        }
        slot.take();
        Ok(())
    }
    fn retire(&self) {
        self.failed.set(true);
        if let Some(mut scope) = self.scope.borrow_mut().take() {
            scope.close();
        }
        if let Some(observer) = self.observer.borrow_mut().take() {
            let _ = observer.join();
        }
        // Native Data owns its original charge even if still retained.
        if let Ok(mut slot) = self.routing.page.lock() {
            slot.take();
        }
    }
    fn connection_name(&self) -> Result<String, FixtureError> {
        let scope = self.scope.borrow();
        let conn = scope.as_ref().ok_or(FixtureError::Oracle)?.conn()?;
        Ok(conn
            .unique_name()
            .ok_or(FixtureError::Oracle)?
            .as_str()
            .to_owned())
    }
}
impl FixtureSource for PersistentSource {
    fn abort_acquisition(&self) {
        self.retire();
    }

    fn current(&self) -> Witness<'_> {
        self.native.current()
    }
    fn prepare_credit(&self, credit: &mut DocumentCredit) -> Result<(), FixtureError> {
        if self.failed.get() {
            return Err(Rejection::Stale.into());
        }
        self.routing.control.validate(credit)?;
        {
            let mut slot = self
                .routing
                .page
                .try_lock()
                .map_err(|_| Rejection::WouldBlock)?;
            if slot.is_some() {
                return Err(Rejection::WouldBlock.into());
            }
            *slot = Some(credit.scratch_pool()?);
        }
        if !self.opened.get() {
            if let Err(e) = self.routing.control.claim_construction(credit) {
                self.retire();
                return Err(e.into());
            }
            self.opened.set(true);
            match Scope::build_with_reservation(
                self.routing.clone(),
                Some(self.routing.control.clone()),
                None,
            ) {
                Ok(scope) => {
                    if self.watch_boundary {
                        if let Err(e) = self.install_observer(&scope) {
                            drop(scope);
                            self.retire();
                            return Err(e);
                        }
                    }
                    *self.scope.borrow_mut() = Some(scope);
                }
                Err(e) => {
                    self.retire();
                    return Err(e);
                }
            }
        }
        if let Err(e) = self.routing.control.validate(credit) {
            self.retire();
            return Err(e.into());
        }
        Ok(())
    }
    fn read(
        &self,
        original: Witness<'_>,
        range: Range<u64>,
        output: &mut [u8],
        pool: DocumentScratchPool,
        current: &dyn Fn() -> bool,
    ) -> Result<Receipt<'_>, FixtureError> {
        let result = (|| {
            if !current() || original != self.current() {
                return Err(Rejection::Stale.into());
            }
            let scope = self.scope.borrow();
            let conn = scope.as_ref().ok_or(FixtureError::Oracle)?.conn()?;
            self.native.check_bus(conn)?;
            if self.native.revision(conn)? != original.revision || !current() {
                return Err(Rejection::Stale.into());
            }
            let start = range.start;
            let end = range.end;
            let initialized = {
                let msg = self.native.range(conn, range)?;
                let body = msg.body();
                let text: &str = body.deserialize().map_err(|_| FixtureError::Oracle)?;
                pool.validate()?;
                let n = text.len();
                output
                    .get_mut(..n)
                    .ok_or(FixtureError::Oracle)?
                    .copy_from_slice(text.as_bytes());
                n
            };
            self.native.check_bus(conn)?;
            let revision = self.native.revision(conn)?;
            self.native.revision.set(revision);
            if revision != original.revision || !current() {
                return Err(Rejection::Stale.into());
            }
            wait_until(|| pool.usage().0 == 0).map_err(|_| FixtureError::Oracle)?;
            self.detach()?;
            Ok(Receipt {
                witness: self.current(),
                start,
                end,
                initialized,
            })
        })();
        if result.is_err() {
            self.retire();
        }
        result
    }
}
impl Drop for PersistentSource {
    fn drop(&mut self) {
        self.retire();
    }
}

#[test]
#[ignore = "private native peer; original cursor, persistent connection and independent page drain"]
fn native_shared_persistent_page_handoff() -> Result<(), ErrorCode> {
    let native = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let control = reserve_control(&t).map_err(|_| ErrorCode::Fault)?;
    let charge = control.bytes();
    let source = PersistentSource::new(native, control.clone());
    let cancel = CancellationToken::new();
    let mut cursor = Cursor::new(&source, &cancel, key);
    let mut name = None;
    // The existing single cursor and acceptance path perform each
    // actual read and exact Busy retry; no cloned page or alternate cursor.
    for page in 0..3 {
        let pending = acquire(&cursor, reserve(&t)?).map_err(|_| ErrorCode::Fault)?;
        let actual = source.connection_name().map_err(|_| ErrorCode::Fault)?;
        if let Some(ref original) = name {
            assert_eq!(original, &actual);
        } else {
            name = Some(actual);
        }
        assert!(
            source
                .routing
                .page
                .lock()
                .map_err(|_| ErrorCode::Fault)?
                .is_none()
        );
        let lock = sink.live.write().map_err(|_| ErrorCode::Fault)?;
        let pending = match accept(&mut t, &mut cursor, pending) {
            Acceptance::Retry(pending) => pending,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!(cursor.offset, page * UNITS);
        assert_eq!(source.native.calls.get(), page + 1);
        drop(lock);
        let retained = match accept(&mut t, &mut cursor, pending) {
            Acceptance::Accepted(retained) => retained,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!(cursor.offset, (page + 1) * UNITS);
        drop(retained);
        wait_until(|| cache(&sink).ok() == Some(baseline + charge))?;
    }
    assert_eq!(source.native.calls.get(), 3);
    assert_eq!(cursor.utf8, 3 * 2304);
    // Independent provider revision change between accepted pages. No
    // replacement registration or further GetText may be issued.
    let controller = Builder::session()
        .and_then(|b| b.method_timeout(Duration::from_secs(2)).build())
        .map_err(|_| ErrorCode::Fault)?;
    controller
        .call_method(
            Some(source.native.owner.as_str()),
            PATH,
            Some(CONTROL),
            "Advance",
            &(),
        )
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        acquire(&cursor, reserve(&t)?),
        Err(FixtureError::Shared(Rejection::Stale))
    ));
    assert!(source.failed.get());
    assert!(source.scope.borrow().is_none());
    assert_eq!(source.native.calls.get(), 3);
    assert_eq!(cursor.offset, 3 * UNITS);
    controller.close().map_err(|_| ErrorCode::Fault)?;
    assert!(t.terminate(DocumentTerminal::Superseded));
    assert!(
        source
            .routing
            .page
            .lock()
            .map_err(|_| ErrorCode::Fault)?
            .is_none()
    );
    drop(cursor);
    drop(source);
    drop(control);
    wait_until(|| cache(&sink).ok() == Some(baseline))?;
    drop(t);
    final_drain(&sink)?;
    eprintln!(
        "PASS: three native pages on exact original connection/cursor; Busy preserves original acquired page, one native read per page; scratch drains between pages, independent revision change rejects next acquisition without GetText, final control drain"
    );
    Ok(())
}

#[test]
#[ignore = "private provider; independent native boundary while original Busy page retained"]
fn native_shared_persistent_busy_revocation() -> Result<(), ErrorCode> {
    let native = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let control = reserve_control(&t).map_err(|_| ErrorCode::Fault)?;
    let charge = control.bytes();
    let mut source = PersistentSource::new(native, control.clone());
    source.watch_boundary = true;
    let cancel = CancellationToken::new();
    let mut cursor = Cursor::new(&source, &cancel, key);
    let pending = acquire(&cursor, reserve(&t)?).map_err(|_| ErrorCode::Fault)?;
    assert!(
        source
            .routing
            .page
            .lock()
            .map_err(|_| ErrorCode::Fault)?
            .is_none()
    );
    let lock = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    let pending = match accept(&mut t, &mut cursor, pending) {
        Acceptance::Retry(pending) => pending,
        _ => return Err(ErrorCode::Fault),
    };
    drop(lock);
    assert_eq!(cursor.offset, 0);
    assert_eq!(source.native.calls.get(), 1);
    assert!(cache(&sink)? > baseline + charge);
    let controller = Builder::session()
        .and_then(|b| b.method_timeout(Duration::from_secs(2)).build())
        .map_err(|_| ErrorCode::Fault)?;
    controller
        .call_method(
            Some(source.native.owner.as_str()),
            PATH,
            Some(CONTROL),
            "EmitOneBoundary",
            &(),
        )
        .map_err(|_| ErrorCode::Fault)?;
    // Actual native observer, not the page supervisor, commits terminal
    // state to the original shared transfer while no pool is attached.
    wait_until(|| t.terminal() == Some(DocumentTerminal::Superseded))?;
    assert!(
        source
            .exact_boundary
            .load(std::sync::atomic::Ordering::Acquire)
    );
    assert!(matches!(
        accept(&mut t, &mut cursor, pending),
        Acceptance::Rejected(FixtureError::Shared(Rejection::Stale))
    ));
    assert_eq!(cursor.offset, 0);
    assert_eq!(source.native.calls.get(), 1);
    assert!(t.reserve_page_with_scratch(allowance()?, SCRATCH).is_err());
    drop(cursor);
    drop(source);
    drop(control);
    wait_until(|| cache(&sink).ok() == Some(baseline))?;
    drop(t);
    final_drain(&sink)?;
    controller.close().map_err(|_| ErrorCode::Fault)?;
    eprintln!(
        "PASS: independent native boundary while original Busy page held with no attached pool; original transfer revoked, no re-read or cursor advancement, final zero"
    );
    Ok(())
}

#[test]
#[ignore = "private provider; original persistent second page pending during native boundary"]
fn native_shared_persistent_inflight_revocation() -> Result<(), ErrorCode> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let native = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let control = reserve_control(&t).map_err(|_| ErrorCode::Fault)?;
    let charge = control.bytes();
    let mut source = PersistentSource::new(native, control.clone());
    source.watch_boundary = true;
    let cancel = CancellationToken::new();
    let mut cursor = Cursor::new(&source, &cancel, key);
    let pending = acquire(&cursor, reserve(&t)?).map_err(|_| ErrorCode::Fault)?;
    let retained = match accept(&mut t, &mut cursor, pending) {
        Acceptance::Accepted(retained) => retained,
        _ => return Err(ErrorCode::Fault),
    };
    drop(retained);
    wait_until(|| cache(&sink).ok() == Some(baseline + charge))?;
    assert_eq!(cursor.offset, UNITS);
    assert_eq!(source.native.calls.get(), 1);
    let owner = source.native.owner.as_str();
    let controller = Builder::session()
        .and_then(|b| b.max_receive_frame_bytes(FRAME))
        .and_then(|b| b.method_timeout(Duration::from_secs(2)).build())
        .map_err(|_| ErrorCode::Fault)?;
    controller
        .call_method(Some(owner), PATH, Some(CONTROL), "SetMode", &(4u32,))
        .map_err(|_| ErrorCode::Fault)?;
    let pending_count = || -> Result<u32, ErrorCode> {
        let reply = controller
            .call_method(
                Some(owner),
                PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(CONTROL, "Pending"),
            )
            .map_err(|_| ErrorCode::Fault)?;
        if reply.header().sender().map(|s| s.as_str()) != Some(owner) {
            return Err(ErrorCode::Fault);
        }
        let value: zbus::zvariant::OwnedValue =
            reply.body().deserialize().map_err(|_| ErrorCode::Fault)?;
        u32::try_from(value).map_err(|_| ErrorCode::Fault)
    };
    let local_returned = AtomicBool::new(false);
    let exact_boundary = source.exact_boundary.clone();
    let credit = reserve(&t)?;
    std::thread::scope(|threads| -> Result<(), ErrorCode> {
        let supervisor = threads.spawn(|| -> Result<(), ErrorCode> {
            wait_until(|| pending_count() == Ok(1))?;
            controller
                .call_method(Some(owner), PATH, Some(CONTROL), "EmitOneBoundary", &())
                .map_err(|_| ErrorCode::Fault)?;
            // Remote reply remains held until the original acquisition
            // has actually returned and its exact event was observed.
            wait_until(|| local_returned.load(Ordering::Acquire))?;
            assert!(exact_boundary.load(Ordering::Acquire));
            assert_eq!(pending_count()?, 1);
            controller
                .call_method(Some(owner), PATH, Some(CONTROL), "Release", &())
                .map_err(|_| ErrorCode::Fault)?;
            assert_eq!(pending_count()?, 0);
            Ok(())
        });
        let result = acquire(&cursor, credit);
        local_returned.store(true, Ordering::Release);
        supervisor.join().map_err(|_| ErrorCode::Fault)??;
        assert!(result.is_err());
        Ok(())
    })?;
    assert_eq!(t.terminal(), Some(DocumentTerminal::Superseded));
    assert!(source.failed.get());
    assert!(source.scope.borrow().is_none());
    assert_eq!(cursor.offset, UNITS);
    assert_eq!(source.native.calls.get(), 1);
    assert!(t.reserve_page_with_scratch(allowance()?, SCRATCH).is_err());
    drop(cursor);
    drop(source);
    drop(control);
    wait_until(|| cache(&sink).ok() == Some(baseline))?;
    drop(t);
    final_drain(&sink)?;
    controller.close().map_err(|_| ErrorCode::Fault)?;
    eprintln!(
        "PASS: persistent second native page independently pending; exact original boundary retires local owner before remote release, no cursor advance or accepted late reply; remote and shared drain verified"
    );
    Ok(())
}
