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
fn cache(sink: &EventSink) -> Result<usize, ErrorCode> {
    Ok(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0)
}
fn final_drain(sink: &EventSink) -> Result<(), ErrorCode> {
    wait_until(|| {
        sink.document_cache_usage()
            .is_some_and(|(used, _)| used == 0)
    })
}
