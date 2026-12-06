//! Content-free passive lifetime observation on the existing AT-SPI transport.
//! No positive identity/permission grant, snapshot, or native action.
use super::*;
use std::time::Duration;

const DAEMON: &str = "org.freedesktop.DBus";
const DAEMON_PATH: &str = "/org/freedesktop/DBus";
const ID_LIMIT: usize = 1024;
const CALL_TIMEOUT: Duration = Duration::from_secs(1);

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
        if body.data().len() > 4096 {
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
    Builder::address(address)
        .and_then(|b| b.max_queued(32).method_timeout(CALL_TIMEOUT).build())
        .map_err(|_| failure("Passive accessibility connection unavailable"))
}

pub(super) fn subscribe_lifetime(notify: LifetimeObserver) -> Result<Subscription> {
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
                            notify(event);
                        });
                        if terminal { break; }
                    }
                    Err(_) => break,
                }
            }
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
    let cancel = CancelHandle::new(move || {
        stop.store(true, Ordering::Release);
        // Registry forgets registrations on connection close. No blocking
        // deregistration requests, Ping, or legacy snapshot cleanup.
        let _ = conn.close();
        let _ = handle.join();
    });
    registered?;
    Ok(Subscription::new(EventReceiver::new(rx), cancel))
}
