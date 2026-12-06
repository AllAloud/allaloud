// Shared native provider and drain helpers for exact isolated fixtures.
const PATH: &str = "/org/allaloud/DocumentFixture";
const TEXT: &str = "org.a11y.atspi.Text";
const CONTROL: &str = "org.allaloud.FixtureControl";
const FRAME: usize = 4096;
// Additional conservative fixture allowance for Arc counters, alignment
// and wrapper allocation overhead. Not an allocator-size proof.
const FRAME_WRAPPER: usize = 64;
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
struct NativeSource {
    service: &'static str,
    owner: String,
    bus: String,
    revision: std::cell::Cell<u64>,
    calls: std::cell::Cell<u64>,
    mutate: bool,
}
impl NativeSource {
    fn current(&self) -> Witness<'_> {
        Witness {
            bus: &self.bus,
            sender: &self.owner,
            revision: self.revision.get(),
        }
    }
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
    fn checked_reply(&self, msg: &zbus::Message, sender: &str) -> Result<(), FixtureError> {
        let header = msg.header();
        if msg.message_type() != zbus::message::Type::MethodReturn
            || header.sender().map(|name| name.as_str()) != Some(sender)
            || header.reply_serial().is_none()
            || !msg.data().fds().is_empty()
            || msg.data().len() > FRAME
        {
            return Err(Rejection::Stale.into());
        }
        Ok(())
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
        self.checked_reply(&msg, "org.freedesktop.DBus")?;
        let body = msg.body();
        if body.signature() != <&str as zbus::zvariant::Type>::SIGNATURE || body.len() > 1029 {
            return Err(FixtureError::Oracle);
        }
        let id: &str = body.deserialize().map_err(|_| FixtureError::Oracle)?;
        if body.len() != id.len() + 5 {
            return Err(FixtureError::Oracle);
        }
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
        self.checked_reply(&msg, "org.freedesktop.DBus")?;
        let body = msg.body();
        if body.signature() != <&str as zbus::zvariant::Type>::SIGNATURE || body.len() > 1029 {
            return Err(FixtureError::Oracle);
        }
        let owner: &str = body.deserialize().map_err(|_| FixtureError::Oracle)?;
        if body.len() != owner.len() + 5 {
            return Err(FixtureError::Oracle);
        }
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
        self.checked_reply(&msg, &self.owner)?;
        // This fixture property is exactly a variant containing one u32.
        // Do not invoke the general dynamic-value decoder for a scalar.
        let body = msg.body();
        if body.signature() != <zbus::zvariant::OwnedValue as zbus::zvariant::Type>::SIGNATURE
            || body.len() != 8
        {
            return Err(FixtureError::Oracle);
        }
        let bytes = body.data().bytes();
        if bytes.get(..4) != Some(&[1, b'u', 0, 0][..]) {
            return Err(FixtureError::Oracle);
        }
        let scalar: [u8; 4] = bytes[4..8].try_into().map_err(|_| FixtureError::Oracle)?;
        let value = match msg.primary_header().endian_sig() {
            zbus::message::EndianSig::Little => u32::from_le_bytes(scalar),
            zbus::message::EndianSig::Big => u32::from_be_bytes(scalar),
        };
        Ok(u64::from(value))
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
        self.checked_reply(&msg, &self.owner)?;
        let body = msg.body();
        if body.signature() != <&str as zbus::zvariant::Type>::SIGNATURE {
            return Err(FixtureError::Oracle);
        }
        let text: &str = body.deserialize().map_err(|_| FixtureError::Oracle)?;
        if body.len() != text.len() + 5 {
            return Err(FixtureError::Oracle);
        }
        self.calls.set(self.calls.get() + 1);
        drop(body);
        Ok(msg)
    }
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
