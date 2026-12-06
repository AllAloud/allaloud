// Test-only module inside the pinned command_admission tests. Real
// private-bus scalar replies, existing C1 broker and focus route.
// Fixture registration is not positive authority for a user desktop.
use super::*;
use std::time::Duration;
use zbus::blocking::{Connection, connection::Builder};

const ROOT: &str = "/org/allaloud/DocumentFixture";
const ACC: &str = "org.a11y.atspi.Accessible";
const CONTROL: &str = "org.allaloud.FixtureControl";
struct NativeScalar {
    conn: Connection,
    owner: String,
    bus: String,
}
impl NativeScalar {
    fn open() -> Result<Self, String> {
        assert_eq!(
            std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref(),
            Ok("1")
        );
        assert!(
            std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none()
        );
        let owner = std::env::var("ALLALOUD_FIXTURE_OWNER").checked()?;
        let bus = std::env::var("ALLALOUD_FIXTURE_BUS_ID").checked()?;
        assert!(owner.starts_with(':') && !bus.is_empty());
        let conn = Builder::session()
            .checked()?
            .max_receive_frame_bytes(4096)
            .checked()?
            .max_queued(1)
            .method_timeout(Duration::from_secs(2))
            .build()
            .checked()?;
        let this = Self { conn, owner, bus };
        this.verify()?;
        Ok(this)
    }
    fn verify(&self) -> Result<(), String> {
        let msg = self
            .conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetId",
                &(),
            )
            .checked()?;
        let body = msg.body();
        let id: &str = body.deserialize().checked()?;
        if id != self.bus {
            return Err("original bus changed".into());
        }
        drop(body);
        drop(msg);
        let msg = self
            .conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &("org.allaloud.DocumentFixture",),
            )
            .checked()?;
        let body = msg.body();
        let owner: &str = body.deserialize().checked()?;
        if owner != self.owner {
            return Err("original provider changed".into());
        }
        drop(body);
        drop(msg);
        let msg = self
            .conn
            .call_method(
                Some(self.owner.as_str()),
                ROOT,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(CONTROL, "Revision"),
            )
            .checked()?;
        self.sender(&msg)?;
        let value: zbus::zvariant::OwnedValue = msg.body().deserialize().checked()?;
        if u32::try_from(value).checked()? != 1 {
            return Err("original fixture revision changed".into());
        }
        Ok(())
    }
    fn sender(&self, msg: &zbus::Message) -> Result<(), String> {
        if msg.header().sender().map(|name| name.as_str()) == Some(self.owner.as_str()) {
            Ok(())
        } else {
            Err("wrong reply sender".into())
        }
    }
    fn role(&self) -> Result<okur_core::Role, String> {
        self.verify()?;
        let msg = self
            .conn
            .call_method(Some(self.owner.as_str()), ROOT, Some(ACC), "GetRole", &())
            .checked()?;
        self.sender(&msg)?;
        let role: u32 = msg.body().deserialize().checked()?;
        self.verify()?;
        match role {
            43 => Ok(okur_core::Role::Button),
            _ => Err("non-ordinary fixture role".into()),
        }
    }
    fn name(&self) -> Result<String, String> {
        // A name is never requested solely because a prior role query passed.
        self.role()?;
        let msg = self
            .conn
            .call_method(
                Some(self.owner.as_str()),
                ROOT,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(ACC, "Name"),
            )
            .checked()?;
        self.sender(&msg)?;
        let body = msg.body();
        let value: zbus::zvariant::Value<'_> = body.deserialize().checked()?;
        let name: &str = <&str>::try_from(&value).checked()?;
        if name.len() > 64 {
            return Err("fixture name exceeds scalar allowance".into());
        }
        self.verify()?;
        Ok(name.to_owned())
    }
}
#[test]
#[ignore = "requires independently supervised private D-Bus range peer"]
fn native_shared_typed_focus() -> Result<(), String> {
    let peer = NativeScalar::open()?;
    // The existing contract-test registration supplies fixture IDs, not
    // discovered foreground/composition permission for a real application.
    let (mut f, source) = native_focus_fixture()?;
    let broker = f.sink.native_broker();
    let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
    let work = commit_focus(&mut f)?;
    let id = work.id();
    let mut route = work.begin_focus_read().checked()?;
    let first = owner.pending_command_request().checked()?.checked()?;
    assert!(first.typed_query && first.request.capability == Capability::Role);
    peer.verify()?;
    owner
        .query_command(
            first.request.id,
            f.context,
            CapabilityState::Supported,
            |_| {
                let result = match peer.role() {
                    Ok(role) => QueryResult::Complete {
                        facts: crate::native_requests::CommandQueryFacts::Role(ProviderFact {
                            source,
                            provider_kind: ProviderKind::Application,
                            capability: Capability::Role,
                            fact: Fact::Known(role),
                        }),
                        revision: f.context.resolved.revision,
                    },
                    Err(_) => QueryResult::Error {
                        code: ErrorCode::Stale,
                    },
                };
                (
                    f.context,
                    Usage {
                        items: 1,
                        bytes: 1024,
                        depth: 1,
                    },
                    result,
                )
            },
        )
        .checked()?;
    assert_eq!(
        route.poll(|_, _| Err(ErrorCode::Fault)).checked()?,
        FocusReadPoll::Progress
    );
    let second = owner.pending_command_request().checked()?.checked()?;
    assert!(second.typed_query && second.request.capability == Capability::Name);
    assert_eq!(second.request.target, first.request.target);
    assert_eq!(second.request.revision, first.request.revision);
    assert_eq!(second.original_generation, first.original_generation);
    peer.verify()?;
    owner
        .query_command(
            second.request.id,
            f.context,
            CapabilityState::Supported,
            |_| {
                let result = match peer.name() {
                    Ok(name) => QueryResult::Complete {
                        facts: typed_name(source, name),
                        revision: f.context.resolved.revision,
                    },
                    Err(_) => QueryResult::Error {
                        code: ErrorCode::Stale,
                    },
                };
                (
                    f.context,
                    Usage {
                        items: 1,
                        bytes: 1024,
                        depth: 1,
                    },
                    result,
                )
            },
        )
        .checked()?;
    let mut outputs = 0;
    assert_eq!(
        route
            .poll(|role, name| {
                outputs += 1;
                assert_eq!(role.fact, Fact::Known(okur_core::Role::Button));
                assert_eq!(name.fact, Fact::Known("Fixture button".into()));
                assert_eq!(broker.outstanding(ProviderInstanceId::FIRST), Ok(2));
                Ok(())
            })
            .checked()?,
        FocusReadPoll::Finished(TerminalOutcome::Completed)
    );
    assert_eq!(outputs, 1);
    let terminal = f.reducer.take_terminal().checked()?;
    assert_eq!(terminal.id, id);
    assert_eq!(terminal.outcome, TerminalOutcome::Completed);
    assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
    assert_eq!(
        broker.reserved_bytes(ProviderInstanceId::FIRST).checked()?,
        0
    );
    peer.conn.close().checked()?;
    Ok(())
}
