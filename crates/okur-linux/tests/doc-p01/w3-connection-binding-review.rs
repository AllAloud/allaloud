// Source-only integration candidate for W3's 0c4a876f interface.
// Intentionally NOT included by the approved dc09f2af fixture runner.
// A D0-approved successor shared pin and exact native compilation are
// required before use. No production activation or provider registration.
use super::*;
use crate::events::document_publication::{
    NativeConnectionAllowance, NativeConnectionLease, NativeConnectionOwner, NativeConnectionPool,
};
use std::sync::Mutex;

// Retain a pre-acquired storage charge across actual native builder,
// connection inner, executor driver, and each page backing allocation.
// Provisional experimental capacities, NOT actual native heap bounds.
const STORAGE_CAPACITY: usize = 112 * 1024;
const CONTROL_CAPACITY: usize = 16 * 1024;
const STORAGE_PAYLOAD: usize = 111 * 1024;

struct StorageGuard {
    _lease: Arc<NativeConnectionLease>,
}
impl std::fmt::Debug for StorageGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalSharedConnectionStorage")
    }
}

struct ControlFrame {
    _lease: Arc<NativeConnectionLease>,
}
impl std::fmt::Debug for ControlFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalSharedControlFrame")
    }
}

struct PageFrame {
    _lease: Arc<DocumentScratchLease>,
    _storage: Arc<StorageGuard>,
}
impl std::fmt::Debug for PageFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalSharedPageFrame")
    }
}

struct Routing {
    page: Mutex<Option<DocumentScratchPool>>,
    pool: NativeConnectionPool,
    storage: Arc<StorageGuard>,
}
impl std::fmt::Debug for Routing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalSharedNativeRouting")
    }
}
impl ReceiveStorageReservation for Routing {
    fn reserve(&self, bytes: usize) -> zbus::Result<Box<dyn std::fmt::Debug + Send + Sync>> {
        let page = self.page.try_lock().map_err(|_| zbus::Error::ExcessData)?;
        let pool = page.as_ref().ok_or(zbus::Error::ExcessData)?;
        let charge = bytes
            .checked_add(zbus::Message::received_backing_layout_bytes())
            .and_then(|n| n.checked_add(std::mem::size_of::<PageFrame>() + FRAME_WRAPPER))
            .ok_or(zbus::Error::ExcessData)?;
        let lease = pool
            .try_reserve(charge)
            .map_err(|_| zbus::Error::ExcessData)?;
        lease.validate().map_err(|_| zbus::Error::ExcessData)?;
        Ok(Box::new(PageFrame {
            _lease: lease,
            _storage: self.storage.clone(),
        }))
    }

    fn reserve_typed(
        &self,
        bytes: usize,
        kind: zbus::message::Type,
    ) -> zbus::Result<Box<dyn std::fmt::Debug + Send + Sync>> {
        // This is storage classification only, not sender or semantic
        // authority. No document response may spend the control partition.
        if kind != zbus::message::Type::Signal {
            return self.reserve(bytes);
        }
        let charge = bytes
            .checked_add(zbus::Message::received_backing_layout_bytes())
            .and_then(|n| n.checked_add(std::mem::size_of::<ControlFrame>() + FRAME_WRAPPER))
            .ok_or(zbus::Error::ExcessData)?;
        let lease = self
            .pool
            .try_reserve_control(charge)
            .map_err(|_| zbus::Error::ExcessData)?;
        lease.validate().map_err(|_| zbus::Error::ExcessData)?;
        Ok(Box::new(ControlFrame { _lease: lease }))
    }
}

/// A single fixture transfer, on the original W3 provider-wide owner.
/// No replacement registration, no duplicate construction API, no
/// synthetic authority and no new budget. Sequential calls only.
struct SharedBinding {
    conn: Option<Connection>,
    routing: Arc<Routing>,
    owner: NativeConnectionOwner,
    transfer: DocumentTransferKey,
    failed: bool,
}
impl SharedBinding {
    fn open(
        sink: &EventSink,
        generation: u64,
        epoch: u64,
        credit: &mut DocumentCredit,
    ) -> Result<Self, FixtureError> {
        if std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref() != Ok("1")
            || std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
            return Err(FixtureError::Oracle);
        }
        credit.validate()?;
        let transfer = credit.request().key;
        let allowance = NativeConnectionAllowance::new(STORAGE_CAPACITY, CONTROL_CAPACITY)?;
        let owner =
            sink.reserve_native_connection(transfer.source, generation, epoch, allowance)?;
        owner.validate_page(credit)?;
        let pool = owner.pool();
        // NativeConnectionLease adds its own charged lease metadata.
        // Capacity failure is propagated BEFORE actual native construction.
        let lease = pool.try_reserve_storage(STORAGE_PAYLOAD)?;
        let storage = Arc::new(StorageGuard { _lease: lease });
        let routing = Arc::new(Routing {
            page: Mutex::new(Some(credit.scratch_pool()?)),
            pool,
            storage: storage.clone(),
        });
        let conn = Builder::session()
            .and_then(|b| b.max_receive_frame_bytes(FRAME))
            .and_then(|b| b.connection_lifetime_guard(storage))
            .and_then(|b| b.receive_storage_reservation(routing.clone()))
            .and_then(|b| {
                b.max_queued(1)
                    .method_timeout(Duration::from_secs(2))
                    .build()
            })
            .map_err(|_| FixtureError::Oracle)?;
        let binding = Self {
            conn: Some(conn),
            routing,
            owner,
            transfer,
            failed: false,
        };
        binding.owner.validate_page(credit)?;
        let conn = binding.conn.as_ref().ok_or(FixtureError::Oracle)?;
        if conn.inner().initial_receive_queue_slots() != 1 || conn.max_queued() != 1 {
            return Err(FixtureError::Oracle);
        }
        Ok(binding)
    }

    fn attach(&mut self, credit: &mut DocumentCredit) -> Result<(), FixtureError> {
        if self.failed || credit.request().key != self.transfer {
            return Err(Rejection::Stale.into());
        }
        self.owner.validate_page(credit)?;
        let mut slot = self
            .routing
            .page
            .try_lock()
            .map_err(|_| Rejection::WouldBlock)?;
        if slot.is_some() {
            return Err(Rejection::WouldBlock.into());
        }
        *slot = Some(credit.scratch_pool()?);
        Ok(())
    }

    fn detach(&mut self) -> Result<(), FixtureError> {
        self.owner.validate()?;
        let mut slot = self
            .routing
            .page
            .try_lock()
            .map_err(|_| Rejection::WouldBlock)?;
        let page = slot.as_ref().ok_or(FixtureError::Oracle)?;
        page.validate()?;
        if page.usage().0 != 0 {
            return Err(Rejection::WouldBlock.into());
        }
        slot.take();
        Ok(())
    }

    fn retire(&mut self) {
        self.failed = true;
        // Close reservations before native close; keep charge attached to
        // actual native backing/driver/retained Data until final drop.
        self.owner.retire();
        if let Some(conn) = self.conn.take() {
            let _ = conn.close();
        }
        if let Ok(mut page) = self.routing.page.lock() {
            page.take();
        }
    }
}
impl Drop for SharedBinding {
    fn drop(&mut self) {
        self.retire();
    }
}

// Bind the existing fixture cursor and its noncloneable credit; this
// candidate replaces the temporary local control-lease implementation
// rather than creating an alternate cursor or another native transport.
struct SharedSource {
    native: NativeSource,
    sink: EventSink,
    generation: u64,
    epoch: u64,
    binding: std::cell::RefCell<Option<SharedBinding>>,
    retired: std::cell::Cell<bool>,
}
impl FixtureSource for SharedSource {
    fn current(&self) -> Witness<'_> {
        self.native.current()
    }
    fn abort_acquisition(&self) {
        self.retired.set(true);
        if let Some(mut binding) = self.binding.borrow_mut().take() {
            binding.retire();
        }
    }
    fn prepare_credit(&self, credit: &mut DocumentCredit) -> Result<(), FixtureError> {
        if self.retired.get() {
            return Err(Rejection::Stale.into());
        }
        let mut slot = self.binding.borrow_mut();
        if let Some(binding) = slot.as_mut() {
            binding.attach(credit)?;
        } else {
            *slot = Some(SharedBinding::open(
                &self.sink,
                self.generation,
                self.epoch,
                credit,
            )?);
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
        if !current() || self.current() != original {
            return Err(Rejection::Stale.into());
        }
        let mut slot = self.binding.borrow_mut();
        let binding = slot.as_mut().ok_or(FixtureError::Oracle)?;
        binding.owner.validate()?;
        let conn = binding.conn.as_ref().ok_or(FixtureError::Oracle)?;
        self.native.check_bus(conn)?;
        if self.native.revision(conn)? != original.revision || !current() {
            return Err(Rejection::Stale.into());
        }
        let start = range.start;
        let end = range.end;
        let initialized = {
            let message = self.native.range(conn, range)?;
            let body = message.body();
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
        binding.detach()?;
        Ok(Receipt {
            witness: self.current(),
            start,
            end,
            initialized,
        })
    }
}

#[test]
#[ignore = "requires D0-approved W3 shared pin and private native fixture"]
fn native_w3_shared_binding_persistent_pages() -> Result<(), ErrorCode> {
    let native = NativeSource::isolated(false)?;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = cache(&sink)?;
    let source = SharedSource {
        native,
        sink: sink.clone(),
        generation,
        epoch: sink.document_epoch().current(),
        binding: std::cell::RefCell::new(None),
        retired: std::cell::Cell::new(false),
    };
    let cancel = CancellationToken::new();
    let mut cursor = Cursor::new(&source, &cancel, key);
    let mut original_name = None;
    let mut idle_charge = None;
    for page in 0..2 {
        let pending = acquire(&cursor, reserve(&transaction)?).map_err(|_| ErrorCode::Fault)?;
        {
            let slot = source.binding.borrow();
            let binding = slot.as_ref().ok_or(ErrorCode::Fault)?;
            let conn = binding.conn.as_ref().ok_or(ErrorCode::Fault)?;
            let name = conn
                .unique_name()
                .ok_or(ErrorCode::Fault)?
                .as_str()
                .to_owned();
            if let Some(original) = &original_name {
                assert_eq!(original, &name);
            } else {
                original_name = Some(name);
            }
            assert!(
                binding
                    .routing
                    .page
                    .lock()
                    .map_err(|_| ErrorCode::Fault)?
                    .is_none()
            );
            assert!(binding.routing.pool.usage().0.0 >= STORAGE_PAYLOAD);
        }
        let lock = sink.live.write().map_err(|_| ErrorCode::Fault)?;
        let pending = match accept(&mut transaction, &mut cursor, pending) {
            Acceptance::Retry(pending) => pending,
            _ => return Err(ErrorCode::Fault),
        };
        drop(lock);
        assert_eq!(cursor.offset, page * UNITS);
        assert_eq!(source.native.calls.get(), page + 1);
        let retained = match accept(&mut transaction, &mut cursor, pending) {
            Acceptance::Accepted(retained) => retained,
            _ => return Err(ErrorCode::Fault),
        };
        drop(retained);
        let charged = cache(&sink)?;
        if let Some(original) = idle_charge {
            assert_eq!(charged, original);
        } else {
            assert!(charged >= baseline + STORAGE_CAPACITY + CONTROL_CAPACITY);
            idle_charge = Some(charged);
        }
    }
    assert_eq!(cursor.offset, 2 * UNITS);
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    source.abort_acquisition();
    assert!(source.retired.get());
    assert!(source.binding.borrow().is_none());
    wait_until(|| cache(&sink).ok() == Some(baseline))?;
    drop(cursor);
    drop(source);
    drop(transaction);
    final_drain(&sink)?;
    eprintln!(
        "PASS: actual W3 provider-wide owner and existing original cursor; two native pages, Busy exact retry, per-page drain, same connection and final shared release"
    );
    Ok(())
}
