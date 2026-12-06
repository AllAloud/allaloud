//! Content-free passive lifetime observation on the existing AT-SPI transport.
//! No positive identity/permission grant, snapshot, or native action.
use super::*;
use std::sync::atomic::AtomicU64;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

const DAEMON: &str = "org.freedesktop.DBus";
const DAEMON_PATH: &str = "/org/freedesktop/DBus";
const ID_LIMIT: usize = 1024;
const CALL_TIMEOUT: Duration = Duration::from_secs(1);

// Only positions from this original connection are comparable. The
// existing worker publishes its position AFTER processing the message.
// No additional queue, scheduler, provider identity or positive grant.
#[derive(Default)]
struct ProcessedPosition<P = zbus::message::Sequence> {
    last: Mutex<P>,
    changed: Condvar,
}
impl<P: Copy + Ord> ProcessedPosition<P> {
    // Serialize predicate changes with the waiter's check-and-sleep.
    // Never retain this mutex across a native call, callback or join.
    fn retire(&self, stop: &AtomicBool) {
        let guard = self.last.lock().unwrap_or_else(|p| p.into_inner());
        stop.store(true, Ordering::Release);
        drop(guard);
        self.changed.notify_all();
    }

    fn invalidate(&self, stop: &AtomicBool, epoch: &AtomicU64, terminal: bool) -> bool {
        let guard = match self.last.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let guard = poisoned.into_inner();
                stop.store(true, Ordering::Release);
                drop(guard);
                self.changed.notify_all();
                return false;
            }
        };
        // Keep the vendored crate's Rust 1.88 MSRV.
        #[allow(deprecated)]
        let overflow = epoch
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(1)
            })
            .is_err();
        if terminal || overflow {
            stop.store(true, Ordering::Release);
        }
        drop(guard);
        self.changed.notify_all();
        !overflow
    }

    fn advance(&self, position: P, stop: &AtomicBool) -> bool {
        let mut last = match self.last.lock() {
            Ok(last) => last,
            Err(poisoned) => {
                let guard = poisoned.into_inner();
                stop.store(true, Ordering::Release);
                drop(guard);
                self.changed.notify_all();
                return false;
            }
        };
        if position <= *last {
            // Do not leave a window between detecting uncertainty and
            // terminal publication in the worker's outer loop.
            stop.store(true, Ordering::Release);
            drop(last);
            self.changed.notify_all();
            return false;
        }
        *last = position;
        drop(last);
        self.changed.notify_all();
        true
    }

    fn wait_through(
        &self,
        position: P,
        stop: &AtomicBool,
        epoch: &AtomicU64,
        original: u64,
    ) -> bool {
        self.wait_through_inner(position, stop, epoch, original, || {})
    }

    fn wait_through_inner(
        &self,
        position: P,
        stop: &AtomicBool,
        epoch: &AtomicU64,
        original: u64,
        mut before_sleep: impl FnMut(),
    ) -> bool {
        let Ok(last) = self.last.lock() else {
            return false;
        };
        let Ok((last, _)) = self.changed.wait_timeout_while(last, CALL_TIMEOUT, |last| {
            let pending = *last < position
                && !stop.load(Ordering::Acquire)
                && epoch.load(Ordering::Acquire) == original;
            // Only used by deterministic tests; production is a no-op.
            if pending {
                before_sleep();
            }
            pending
        }) else {
            return false;
        };
        *last >= position
            && !stop.load(Ordering::Acquire)
            && epoch.load(Ordering::Acquire) == original
    }
}

/// Borrowed, content-free notification. The daemon ID scopes unique names.
/// A signal is an invalidation hint, never proof of a live object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawLifetime<'a> {
    Boundary {
        bus_id: &'a str,
        sender: &'a str,
        path: &'a str,
    },
    ProviderLost {
        bus_id: &'a str,
        sender: &'a str,
    },
    Uncertain {
        bus_id: &'a str,
    },
    TransportLost {
        bus_id: &'a str,
    },
}

/// Called directly on the event owner, before any legacy payload decoding.
/// Must be nonblocking, never call the provider or retain borrowed fields.
pub type LifetimeObserver = Box<dyn for<'a> Fn(RawLifetime<'a>) + Send + Sync>;

fn failure(message: &str) -> Error {
    Error::Platform {
        code: -1,
        message: message.into(),
    }
}
fn daemon_reply(msg: &zbus::Message) -> bool {
    msg.header().sender().is_some_and(|s| s.as_str() == DAEMON)
}
fn raw_signal(msg: &zbus::Message, bus_id: &str, mut notify: impl for<'a> FnMut(RawLifetime<'a>)) {
    let header = msg.header();
    if msg.message_type() != MessageType::Signal {
        return;
    }
    let (Some(sender), Some(iface), Some(member), Some(path)) = (
        header.sender(),
        header.interface(),
        header.member(),
        header.path(),
    ) else {
        notify(RawLifetime::Uncertain { bus_id });
        return;
    };
    let sender = sender.as_str();
    let iface = iface.as_str();
    let path = path.as_str();
    if EVENT_INTERFACES.contains(&iface) {
        if sender.starts_with(':') && sender.len() <= ID_LIMIT && path.len() <= ID_LIMIT {
            // Do not inspect detail/any_data/properties. Includes unknown
            // state, role/parent, defunct, content and window boundaries.
            notify(RawLifetime::Boundary {
                bus_id,
                sender,
                path,
            });
        } else {
            notify(RawLifetime::Uncertain { bus_id });
        }
    } else if sender == DAEMON
        && iface == DAEMON
        && path == DAEMON_PATH
        && member.as_str() == "NameOwnerChanged"
    {
        let body = msg.body();
        // Only small identity-only daemon messages are decoded, borrowed.
        if body.data().len() > 4096
            || !body.data().fds().is_empty()
            || body.signature() != <(&str, &str, &str) as zbus::zvariant::Type>::SIGNATURE
        {
            notify(RawLifetime::Uncertain { bus_id });
            return;
        }
        match body.deserialize::<(&str, &str, &str)>() {
            Ok((name, old, new))
                if name.starts_with(':')
                    && name == old
                    && new.is_empty()
                    && name.len() <= ID_LIMIT =>
            {
                notify(RawLifetime::ProviderLost {
                    bus_id,
                    sender: name,
                })
            }
            // Even a still-connected old registry loses authority when
            // the well-known registration service changes owner.
            Ok((name, old, new)) if name == REGISTRY && !old.is_empty() && old != new => {
                notify(RawLifetime::Uncertain { bus_id });
            }
            Ok(_) => {}
            Err(_) => notify(RawLifetime::Uncertain { bus_id }),
        }
    }
}

/// Strict selection for the new passive path. No implicit session fallback.
/// The existing unpatched zbus receive implementation is NOT a byte bound.
fn connect() -> Result<Connection> {
    use zbus::blocking::connection::Builder;
    let session = Builder::session()
        .and_then(|b| b.method_timeout(CALL_TIMEOUT).build())
        .map_err(|_| failure("Passive accessibility launcher unavailable"))?;
    let owner_reply = session
        .call_method(
            Some(DAEMON),
            DAEMON_PATH,
            Some(DAEMON),
            "GetNameOwner",
            &("org.a11y.Bus",),
        )
        .map_err(|_| failure("Accessibility launcher owner unavailable"))?;
    if !daemon_reply(&owner_reply) {
        return Err(failure("Invalid launcher owner sender"));
    }
    let owner_body = owner_reply.body();
    let owner: &str = owner_body
        .deserialize()
        .map_err(|_| failure("Invalid launcher owner"))?;
    if !owner.starts_with(':') || owner.len() > ID_LIMIT {
        return Err(failure("Invalid launcher owner size"));
    }
    let reply = session
        .call_method(
            Some(owner),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )
        .map_err(|_| failure("Passive accessibility address unavailable"))?;
    if !reply.header().sender().is_some_and(|s| s.as_str() == owner) {
        return Err(failure("Launcher reply sender changed"));
    }
    let body = reply.body();
    let address: &str = body
        .deserialize()
        .map_err(|_| failure("Invalid accessibility address"))?;
    if address.len() > ID_LIMIT || !address.starts_with("unix:") {
        return Err(failure("Accessibility address exceeds allowance"));
    }
    let confirmed = session
        .call_method(
            Some(DAEMON),
            DAEMON_PATH,
            Some(DAEMON),
            "GetNameOwner",
            &("org.a11y.Bus",),
        )
        .map_err(|_| failure("Original accessibility launcher disappeared"))?;
    let confirmation = confirmed.body();
    if !daemon_reply(&confirmed)
        || confirmation.signature() != <&str as zbus::zvariant::Type>::SIGNATURE
        || confirmation.len() > ID_LIMIT + 5
        || !confirmation.data().fds().is_empty()
        || confirmation.deserialize::<&str>().ok() != Some(owner)
    {
        return Err(failure("Accessibility launcher incarnation changed"));
    }
    Builder::address(address)
        .and_then(|b| b.max_queued(32).method_timeout(CALL_TIMEOUT).build())
        .map_err(|_| failure("Passive accessibility connection unavailable"))
}

/// Same-connection, content-free observation owner. This is not a C1
/// registration or a proof of uninterrupted event delivery. Receive bounds
/// below are post-receive until the reviewed transport is adopted.
pub struct PassiveObservationOwner {
    subscription: Subscription,
    conn: Connection,
    bus_id: String,
    epoch: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    processed: Arc<ProcessedPosition>,
}

/// Native scalar evidence tied to this original owner's sampled epoch.
/// Neither role/state nor process credentials establish foreground authority.
pub struct PassiveScalarObservation<'a> {
    owner: &'a PassiveObservationOwner,
    epoch: u64,
    pub sender: &'a str,
    pub path: &'a str,
    pub pid: u32,
    pub uid: u32,
    pub role: u32,
    pub state: u64,
}
impl PassiveScalarObservation<'_> {
    /// False after any observed boundary or retirement; true is only
    /// a sampled check, not an atomic native effect/registration fence.
    pub fn is_current(&self) -> bool {
        self.owner.current(self.epoch)
    }
}
impl PassiveObservationOwner {
    fn current(&self, epoch: u64) -> bool {
        !self.stop.load(Ordering::Acquire) && self.epoch.load(Ordering::Acquire) == epoch
    }
    fn require_current(&self, epoch: u64) -> Result<()> {
        if self.current(epoch) {
            Ok(())
        } else {
            Err(failure("Native observation retired"))
        }
    }
    fn require_processed(&self, epoch: u64, reply: &zbus::Message) -> Result<()> {
        if self
            .processed
            .wait_through(reply.recv_position(), &self.stop, &self.epoch, epoch)
        {
            Ok(())
        } else {
            Err(failure("Native observation delivery not confirmed"))
        }
    }
    fn scalar(
        &self,
        epoch: u64,
        dest: &str,
        path: &str,
        iface: &str,
        member: &str,
        target: Option<&str>,
    ) -> Result<u32> {
        self.require_current(epoch)?;
        let reply = match target {
            Some(target) => {
                self.conn
                    .call_method(Some(dest), path, Some(iface), member, &(target,))
            }
            None => self
                .conn
                .call_method(Some(dest), path, Some(iface), member, &()),
        }
        .map_err(|_| failure("Native scalar acquisition failed"))?;
        if !reply.header().sender().is_some_and(|s| s.as_str() == dest) {
            return Err(failure("Native scalar sender changed"));
        }
        let body = reply.body();
        if body.len() != 4
            || body.signature() != <u32 as zbus::zvariant::Type>::SIGNATURE
            || !body.data().fds().is_empty()
        {
            return Err(failure("Invalid native scalar shape"));
        }
        let value = body
            .deserialize::<u32>()
            .map_err(|_| failure("Invalid native scalar"))?;
        self.require_processed(epoch, &reply)?;
        self.require_current(epoch)?;
        Ok(value)
    }
    fn state(&self, epoch: u64, sender: &str, path: &str) -> Result<u64> {
        self.require_current(epoch)?;
        let reply = self
            .conn
            .call_method(
                Some(sender),
                path,
                Some("org.a11y.atspi.Accessible"),
                "GetState",
                &(),
            )
            .map_err(|_| failure("Native state acquisition failed"))?;
        if !reply
            .header()
            .sender()
            .is_some_and(|s| s.as_str() == sender)
        {
            return Err(failure("Native state sender changed"));
        }
        let body = reply.body();
        // Exactly the two u32 state words (4-byte array extent + 8 bytes).
        // Decode only after the existing transport has received this shape.
        if body.len() != 12
            || body.signature() != <Vec<u32> as zbus::zvariant::Type>::SIGNATURE
            || !body.data().fds().is_empty()
        {
            return Err(failure("Invalid native state shape"));
        }
        // Fixed shape, checked serialized array extent, no dynamic
        // state-vector allocation after the native frame is received.
        let bytes = body.data().bytes();
        let word = |at: usize| -> Result<u32> {
            let word: [u8; 4] = bytes
                .get(at..at + 4)
                .and_then(|b| b.try_into().ok())
                .ok_or_else(|| failure("Invalid native state word"))?;
            Ok(match reply.primary_header().endian_sig() {
                zbus::message::EndianSig::Little => u32::from_le_bytes(word),
                zbus::message::EndianSig::Big => u32::from_be_bytes(word),
            })
        };
        if word(0)? != 8 {
            return Err(failure("Invalid native state extent"));
        }
        let low = word(4)?;
        let high = word(8)?;
        self.require_processed(epoch, &reply)?;
        self.require_current(epoch)?;
        Ok(u64::from(low) | (u64::from(high) << 32))
    }
    /// Only one synchronous scalar observation at a time; never call on
    /// the raw event callback or physical input thread. No content reads.
    pub fn observe<'a>(
        &'a mut self,
        bus: &str,
        sender: &'a str,
        path: &'a str,
    ) -> Result<PassiveScalarObservation<'a>> {
        if bus != self.bus_id
            || !sender.starts_with(':')
            || sender.len() > ID_LIMIT
            || !path.starts_with('/')
            || path.len() > ID_LIMIT
        {
            return Err(failure("Native observation identity mismatch"));
        }
        if self.is_retired() {
            return Err(failure("Native observation retired"));
        }
        let epoch = self.epoch.load(Ordering::Acquire);
        let (pid, uid, role, state) = match self.read_facts(epoch, sender, path) {
            Ok(facts) => facts,
            Err(error) => {
                // No retry or reuse of an owner with a failed native sample.
                // Mark retirement before closing; cleanup is on the
                // acquisition owner, never the event/input callback.
                self.processed.retire(&self.stop);
                let _ = self.conn.clone().close();
                return Err(error);
            }
        };
        Ok(PassiveScalarObservation {
            owner: self,
            epoch,
            sender,
            path,
            pid,
            uid,
            role,
            state,
        })
    }

    /// Diagnostic terminal state; no positive authority is represented.
    pub fn is_retired(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn read_facts(&self, epoch: u64, sender: &str, path: &str) -> Result<(u32, u32, u32, u64)> {
        let pid = self.scalar(
            epoch,
            DAEMON,
            DAEMON_PATH,
            DAEMON,
            "GetConnectionUnixProcessID",
            Some(sender),
        )?;
        let uid = self.scalar(
            epoch,
            DAEMON,
            DAEMON_PATH,
            DAEMON,
            "GetConnectionUnixUser",
            Some(sender),
        )?;
        if pid == 0 {
            return Err(failure("Native provider PID unavailable"));
        }
        const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
        let role = self.scalar(epoch, sender, path, ACCESSIBLE, "GetRole", None)?;
        let state = self.state(epoch, sender, path)?;
        // Independently recheck daemon-issued credentials, role and state on the
        // original unique sender before returning the sampled observation.
        if self.scalar(
            epoch,
            DAEMON,
            DAEMON_PATH,
            DAEMON,
            "GetConnectionUnixProcessID",
            Some(sender),
        )? != pid
            || self.scalar(
                epoch,
                DAEMON,
                DAEMON_PATH,
                DAEMON,
                "GetConnectionUnixUser",
                Some(sender),
            )? != uid
            || self.scalar(epoch, sender, path, ACCESSIBLE, "GetRole", None)? != role
            || self.state(epoch, sender, path)? != state
        {
            return Err(failure("Native observation changed"));
        }
        self.require_current(epoch)?;
        Ok((pid, uid, role, state))
    }
}

pub(super) fn subscribe_lifetime(notify: LifetimeObserver) -> Result<Subscription> {
    Ok(open_lifetime(notify)?.subscription)
}

pub(super) fn open_lifetime(notify: LifetimeObserver) -> Result<PassiveObservationOwner> {
    let conn = connect()?;
    let reply = conn
        .call_method(Some(DAEMON), DAEMON_PATH, Some(DAEMON), "GetId", &())
        .map_err(|_| failure("Cannot identify accessibility daemon"))?;
    if !daemon_reply(&reply) {
        return Err(failure("Invalid daemon identity sender"));
    }
    let body = reply.body();
    let id: &str = body
        .deserialize()
        .map_err(|_| failure("Invalid daemon identity"))?;
    if id.is_empty() || id.len() > ID_LIMIT {
        return Err(failure("Invalid daemon identity size"));
    }
    let id = id.to_owned();
    drop(body);
    drop(reply);
    // Registration belongs to one registry incarnation. A surviving bus
    // cannot make a replaced registry equivalent to the original one.
    let registry_reply = conn
        .call_method(
            Some(DAEMON),
            DAEMON_PATH,
            Some(DAEMON),
            "GetNameOwner",
            &(REGISTRY,),
        )
        .map_err(|_| failure("Accessibility registry owner unavailable"))?;
    if !daemon_reply(&registry_reply) {
        return Err(failure("Invalid registry owner sender"));
    }
    let registry_body = registry_reply.body();
    let registry: &str = registry_body
        .deserialize()
        .map_err(|_| failure("Invalid registry owner"))?;
    if !registry.starts_with(':') || registry.len() > ID_LIMIT {
        return Err(failure("Invalid registry owner size"));
    }
    let registry = registry.to_owned();
    drop(registry_body);
    drop(registry_reply);
    let worker_registry = registry.clone();
    let (tx, rx) = std::sync::mpsc::channel::<Event>();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = stop.clone();
    let epoch = Arc::new(AtomicU64::new(0));
    let worker_epoch = epoch.clone();
    let processed = Arc::new(ProcessedPosition::default());
    let worker_processed = processed.clone();
    let owner_id = id.clone();
    let iter = MessageIterator::from(conn.clone());
    // Start draining before match registration. No foreign snapshots or
    // calls on this thread and no content-bearing Event is ever enqueued.
    let handle = thread::Builder::new()
        .name("xa11y-passive-lifetime".into())
        .spawn(move || {
            for msg in iter {
                if worker_stop.load(Ordering::Acquire) {
                    break;
                }
                match msg {
                    Ok(msg) => {
                        let mut terminal = false;
                        // The callback stays content-free. Registry loss is
                        // terminal for this subscription, not just an app hint.
                        raw_signal(&msg, &id, |event| {
                            if matches!(event, RawLifetime::ProviderLost { sender, .. } if sender == worker_registry)
                                || matches!(event, RawLifetime::Uncertain { .. }) {
                                terminal = true;
                            }
                            if !worker_processed.invalidate(&worker_stop, &worker_epoch, terminal) {
                                terminal = true;
                            }
                            notify(event);
                        });
                        if terminal || !worker_processed.advance(msg.recv_position(), &worker_stop) { break; }
                    }
                    Err(_) => break,
                }
            }
            worker_processed.retire(&worker_stop);
            notify(RawLifetime::TransportLost { bus_id: &id });
            drop(tx);
        })
        .map_err(|_| failure("Cannot start passive lifetime owner"))?;
    // Use existing registry registration helper and daemon match rules.
    // On failure close the original connection; do not retry or fall back.
    let registered = (|| -> Result<()> {
        let dbus =
            DBusProxy::new(&conn).map_err(|_| failure("Cannot access accessibility daemon"))?;
        for iface in EVENT_INTERFACES {
            let rule = MatchRule::builder()
                .msg_type(MessageType::Signal)
                .interface(*iface)
                .map_err(|_| failure("Invalid event match"))?
                .build();
            dbus.add_match_rule(rule)
                .map_err(|_| failure("Cannot register event match"))?;
        }
        let rule = MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(DAEMON)
            .map_err(|_| failure("Invalid daemon sender match"))?
            .interface(DAEMON)
            .map_err(|_| failure("Invalid daemon interface match"))?
            .member("NameOwnerChanged")
            .map_err(|_| failure("Invalid daemon member match"))?
            .path(DAEMON_PATH)
            .map_err(|_| failure("Invalid daemon path match"))?
            .build();
        dbus.add_match_rule(rule)
            .map_err(|_| failure("Cannot observe provider loss"))?;
        // Match registration is complete before sending registry requests;
        // every reply must come from the original registry unique name.
        for event in REGISTERED_EVENTS {
            let receipt = conn
                .call_method(
                    Some(registry.as_str()),
                    REGISTRY_PATH,
                    Some(REGISTRY),
                    "RegisterEvent",
                    &(*event, Vec::<&str>::new(), ""),
                )
                .map_err(|_| failure("Cannot register original accessibility events"))?;
            if !receipt
                .header()
                .sender()
                .is_some_and(|s| s.as_str() == registry)
            {
                return Err(failure("Accessibility registration sender changed"));
            }
        }
        // Covers loss between resolving the original name and installing
        // the NameOwnerChanged match. Never silently register a replacement.
        let current = conn
            .call_method(
                Some(DAEMON),
                DAEMON_PATH,
                Some(DAEMON),
                "GetNameOwner",
                &(REGISTRY,),
            )
            .map_err(|_| failure("Original accessibility registry disappeared"))?;
        if !daemon_reply(&current) {
            return Err(failure("Invalid registry confirmation sender"));
        }
        let body = current.body();
        let owner: &str = body
            .deserialize()
            .map_err(|_| failure("Invalid registry confirmation"))?;
        if owner != registry {
            return Err(failure("Accessibility registry incarnation changed"));
        }
        Ok(())
    })();
    let owner_conn = conn.clone();
    let owner_stop = stop.clone();
    let cancel_processed = processed.clone();
    let cancel = CancelHandle::new(move || {
        cancel_processed.retire(&stop);
        // Registry forgets registrations on connection close. No blocking
        // deregistration requests, Ping, or legacy snapshot cleanup.
        let _ = conn.close();
        let _ = handle.join();
    });
    registered?;
    if owner_stop.load(Ordering::Acquire) {
        return Err(failure("Native lifetime retired during startup"));
    }
    Ok(PassiveObservationOwner {
        subscription: Subscription::new(EventReceiver::new(rx), cancel),
        conn: owner_conn,
        bus_id: owner_id,
        epoch,
        stop: owner_stop,
        processed,
    })
}

#[cfg(test)]
mod processed_position_tests {
    use super::*;

    // Deterministic check-to-sleep race: the notifier and waiter share
    // the same short mutex. Test both already-retired and concurrent
    // retirement/epoch invalidation, without requiring a native session.
    #[test]
    fn negative_wake_before_or_during_wait() -> std::result::Result<(), &'static str> {
        for terminal in [false, true] {
            for early in [false, true] {
                for _ in 0..32 {
                    let position = ProcessedPosition::<u64>::default();
                    let stop = AtomicBool::new(false);
                    let epoch = AtomicU64::new(7);
                    let invalidate = || {
                        if terminal {
                            position.retire(&stop);
                        } else {
                            assert!(position.invalidate(&stop, &epoch, false));
                        }
                    };
                    let started = std::time::Instant::now();
                    if early {
                        invalidate();
                        assert!(!position.wait_through(5, &stop, &epoch, 7));
                    } else {
                        std::thread::scope(|scope| -> std::result::Result<(), &'static str> {
                            let (tx, rx) = std::sync::mpsc::sync_channel(0);
                            let (position, stop, epoch) = (&position, &stop, &epoch);
                            let waiting = scope.spawn(move || {
                                let mut first = Some(tx);
                                position.wait_through_inner(5, stop, epoch, 7, || {
                                    if let Some(tx) = first.take() {
                                        let _ = tx.send(());
                                    }
                                })
                            });
                            rx.recv().map_err(|_| "waiter did not reach predicate")?;
                            invalidate();
                            assert!(!waiting.join().map_err(|_| "waiter failed")?);
                            Ok(())
                        })?;
                    }
                    assert!(
                        started.elapsed() < CALL_TIMEOUT / 2,
                        "negative wake waited for the native deadline"
                    );
                    assert_eq!(stop.load(Ordering::Acquire), terminal);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn stale_or_uncertain_position_never_renews_sample() {
        let position = ProcessedPosition::<u64>::default();
        let stop = AtomicBool::new(false);
        let epoch = AtomicU64::new(7);
        assert!(position.advance(4, &stop));
        assert!(position.wait_through(4, &stop, &epoch, 7));
        assert!(!position.advance(4, &stop));
        assert!(stop.load(Ordering::Acquire));
        assert!(!position.advance(3, &stop));
        assert!(!position.wait_through(4, &stop, &epoch, 7));
        let position = ProcessedPosition::<u64>::default();
        let stop = AtomicBool::new(false);
        let epoch = AtomicU64::new(u64::MAX);
        assert!(!position.invalidate(&stop, &epoch, false));
        assert!(stop.load(Ordering::Acquire));
        assert!(!position.wait_through(0, &stop, &epoch, u64::MAX));
    }
}
