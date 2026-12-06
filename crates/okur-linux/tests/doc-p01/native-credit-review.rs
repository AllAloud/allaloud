// Included only in the temporary, isolated DOC-P01 native review harness.
// The parent credit remains in the caller until all local frame guards drain.
// No access to an existing accessibility session or production C1 authority.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;
use zbus::{
    blocking::{Connection, connection::Builder},
    connection::socket::ReceiveStorageReservation,
};

const PATH: &str = "/org/allaloud/DocumentFixture";
const TEXT: &str = "org.a11y.atspi.Text";
const CONTROL: &str = "org.allaloud.FixtureControl";
const FRAME: usize = 4096;
// Reserve the remainder of the existing scratch charge for non-frame work.
// This is a fixture partition, not proof that metadata/allocator costs fit.
const CONTROL_HEADROOM: usize = 8192;

#[derive(Debug)]
struct Counts {
    available: usize,
    live: AtomicUsize,
    peak: AtomicUsize,
}
#[derive(Debug)]
struct Guard {
    counts: Arc<Counts>,
    bytes: usize,
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.counts.live.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
#[derive(Debug)]
struct Reservation(Arc<Counts>);
impl ReceiveStorageReservation for Reservation {
    fn reserve(&self, bytes: usize) -> zbus::Result<Box<dyn std::fmt::Debug + Send + Sync>> {
        let old = self
            .0
            .live
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(bytes)
                    .filter(|next| *next <= self.0.available)
            })
            .map_err(|_| zbus::Error::ExcessData)?;
        self.0.peak.fetch_max(old + bytes, Ordering::Relaxed);
        Ok(Box::new(Guard {
            counts: Arc::clone(&self.0),
            bytes,
        }))
    }
}
fn drain(counts: &Counts) {
    // The independent lab supervisor enforces a total test deadline.
    // No return/release of the original shared credit while backing owners
    // still exist. An opaque stall is a failed fixture, not a safe release.
    while counts.live.load(Ordering::Acquire) != 0 {
        std::thread::sleep(Duration::from_millis(2));
    }
}
struct Scope<'credit> {
    conn: Option<Connection>,
    counts: Arc<Counts>,
    // The parent acquired page is mutably borrowed until Drop drains.
    output: &'credit mut [u8],
}
impl<'credit> Scope<'credit> {
    fn new(scratch: usize, output: &'credit mut [u8]) -> Result<Self, FixtureError> {
        let available = scratch
            .checked_sub(CONTROL_HEADROOM)
            .ok_or(FixtureError::Oracle)?;
        if available < FRAME {
            return Err(FixtureError::Oracle);
        }
        let counts = Arc::new(Counts {
            available,
            live: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        });
        let connection = (|| -> zbus::Result<Connection> {
            Builder::session()?
                .max_receive_frame_bytes(FRAME)?
                .receive_storage_reservation(Arc::new(Reservation(Arc::clone(&counts))))?
                .max_queued(1)
                .method_timeout(Duration::from_secs(2))
                .build()
        })();
        match connection {
            Ok(conn) => Ok(Self {
                conn: Some(conn),
                counts,
                output,
            }),
            Err(_) => {
                drain(&counts);
                Err(FixtureError::Oracle)
            }
        }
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
impl Drop for Scope<'_> {
    fn drop(&mut self) {
        self.close();
        drain(&self.counts);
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
        scratch_bytes: usize,
        current: &dyn Fn() -> bool,
    ) -> Result<Receipt<'_>, FixtureError> {
        if !current() || original != self.current() {
            return Err(Rejection::Stale.into());
        }
        let mut scope = Scope::new(scratch_bytes, output)?;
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
            scope
                .output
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
        drop(scope);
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
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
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
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}
#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_retained_cancel_pressure() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let credit = reserve(&transaction)?;
    let scratch = credit.request().scratch_bytes;
    credit.validate().map_err(|_| ErrorCode::Fault)?;
    // Hold the actual shared credit in acquired until ALL scopes/aliases end.
    let mut acquired = credit
        .allocate_bytes(OUTPUT)
        .map_err(|_| ErrorCode::Fault)?;
    let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let mut scope = Scope::new(scratch, acquired.bytes_mut()).map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    assert_eq!(source.revision(conn).map_err(|_| ErrorCode::Fault)?, 1);
    let first = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let first_size = first.data().len();
    let body = first.body();
    let held = body.data().slice(..);
    drop(body);
    drop(first);
    let second = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let third = source.range(conn, 0..UNITS).map_err(|_| ErrorCode::Fault)?;
    let retained_bytes = first_size + second.data().len() + third.data().len();
    assert_eq!(scope.counts.live.load(Ordering::Acquire), retained_bytes);
    assert!(source.range(conn, 0..UNITS).is_err());
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    scope.close();
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charged
    );
    drop(second);
    drop(third);
    assert_eq!(scope.counts.live.load(Ordering::Acquire), first_size);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charged
    );
    drop(held);
    drop(scope);
    assert!(acquired.validate().is_err());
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
    drop(transaction);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_provider_retirement() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let credit = reserve(&transaction)?;
    let scratch = credit.request().scratch_bytes;
    let mut acquired = credit
        .allocate_bytes(OUTPUT)
        .map_err(|_| ErrorCode::Fault)?;
    let mut scope = Scope::new(scratch, acquired.bytes_mut()).map_err(|_| ErrorCode::Fault)?;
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
    let start = std::time::Instant::now();
    while source.check_bus(conn).is_ok() {
        if start.elapsed() >= Duration::from_secs(2) {
            return Err(ErrorCode::Fault);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // The exact original unique destination is now retired, not retargeted.
    assert!(source.range(conn, 0..UNITS).is_err());
    assert!(transaction.terminate(DocumentTerminal::Superseded));
    let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    scope.close();
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charged
    );
    assert!(scope.counts.live.load(Ordering::Acquire) > 0);
    drop(held);
    drop(scope);
    assert!(acquired.validate().is_err());
    drop(acquired);
    drop(transaction);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_cancel_inflight() -> Result<(), ErrorCode> {
    let source = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let credit = reserve(&transaction)?;
    let scratch = credit.request().scratch_bytes;
    let mut acquired = credit
        .allocate_bytes(OUTPUT)
        .map_err(|_| ErrorCode::Fault)?;
    let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let scope = Scope::new(scratch, acquired.bytes_mut()).map_err(|_| ErrorCode::Fault)?;
    let conn = scope.conn().map_err(|_| ErrorCode::Fault)?;
    source.check_bus(conn).map_err(|_| ErrorCode::Fault)?;
    let owner = source.owner.as_str();
    conn.call_method(Some(owner), PATH, Some(CONTROL), "SetMode", &(4u32,))
        .map_err(|_| ErrorCode::Fault)?;
    let pending = || -> Result<u32, ErrorCode> {
        let msg = conn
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
    let held = std::thread::scope(|threads| -> Result<_, ErrorCode> {
        let worker = threads
            .spawn(|| conn.call_method(Some(owner), PATH, Some(TEXT), "GetText", &(0i32, 1024i32)));
        let start = std::time::Instant::now();
        while pending()? != 1 {
            if start.elapsed() >= Duration::from_secs(1) {
                return Err(ErrorCode::Fault);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        // The independent peer has entered the operation and cannot deliver
        // until explicitly released. This is not inferred from a client timer.
        assert!(transaction.terminate(DocumentTerminal::Cancelled));
        assert_eq!(pending()?, 1);
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            charged
        );
        assert!(reserve(&transaction).is_err());
        conn.call_method(Some(owner), PATH, Some(CONTROL), "Release", &())
            .map_err(|_| ErrorCode::Fault)?;
        let reply = worker
            .join()
            .map_err(|_| ErrorCode::Fault)?
            .map_err(|_| ErrorCode::Fault)?;
        assert_eq!(
            reply.header().sender().map(|name| name.as_str()),
            Some(owner)
        );
        let body = reply.body();
        let text: &str = body.deserialize().map_err(|_| ErrorCode::Fault)?;
        assert_eq!(text.chars().count(), 1024);
        assert!(
            text.chars()
                .enumerate()
                .all(|(i, c)| c == fixture_char(i as u64, 1))
        );
        assert_eq!(pending()?, 0);
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            charged
        );
        Ok(reply.data().slice(..))
    })?;
    assert!(scope.counts.live.load(Ordering::Acquire) > 0);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charged
    );
    drop(held);
    drop(scope);
    assert!(acquired.validate().is_err());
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
    drop(transaction);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    eprintln!(
        "PASS: provider pending at shared cancellation, original late reply returned, retained backing charged, rejected acceptance and final cache drain"
    );
    Ok(())
}
