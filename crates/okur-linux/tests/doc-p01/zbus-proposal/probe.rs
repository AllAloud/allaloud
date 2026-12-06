//! Isolated prototype of the opt-in upstream zbus receive ceiling.
//! This is not a provider implementation, C1 authority or document transport.
use std::{error::Error, time::Duration};
use zbus::blocking::{Connection, connection::Builder};

const PATH: &str = "/org/allaloud/DocumentFixture";
const TEXT: &str = "org.a11y.atspi.Text";
const CONTROL: &str = "org.allaloud.FixtureControl";

fn connect() -> Result<Connection, Box<dyn Error>> {
    Ok(Builder::session()?
        .max_receive_frame_bytes(4096)?
        .max_queued(1)
        .method_timeout(Duration::from_secs(2))
        .build()?)
}

fn mode(connection: &Connection, owner: &str, mode: u32) -> zbus::Result<()> {
    connection
        .call_method(Some(owner), PATH, Some(CONTROL), "SetMode", &(mode,))?
        .body()
        .deserialize()
}

fn main() -> Result<(), Box<dyn Error>> {
    if std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref() != Ok("1")
        || std::env::var_os("DISPLAY").is_some()
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
    {
        return Err("isolated fixture only".into());
    }
    let owner = std::env::args().nth(1).ok_or("missing fixture owner")?;
    if !owner.starts_with(':') {
        return Err("unique fixture destination required".into());
    }
    assert!(Builder::session()?.max_receive_frame_bytes(4095).is_err());
    let controller = Builder::session()?
        .method_timeout(Duration::from_secs(2))
        .build()?;
    let connection = connect()?;
    let message = connection.call_method(
        Some(owner.as_str()),
        PATH,
        Some(TEXT),
        "GetText",
        &(0i32, 1024i32),
    )?;
    assert_eq!(
        message.header().sender().map(|name| name.as_str()),
        Some(owner.as_str())
    );
    let original_reader = connection
        .unique_name()
        .ok_or("missing reader identity")?
        .to_string();
    let body = message.body();
    let text: &str = body.deserialize()?;
    assert_eq!(text.chars().count(), 1024);
    assert_eq!(text.len(), 2304);
    println!(
        "PASS: ordinary bounded native reply; frame {} bytes, body {} bytes",
        message.data().len(),
        body.len()
    );
    drop(body);
    drop(message);
    mode(&controller, &owner, 2)?;
    let result = connection.call_method(
        Some(owner.as_str()),
        PATH,
        Some(TEXT),
        "GetText",
        &(0i32, 1i32),
    );
    assert!(
        matches!(result, Err(zbus::Error::ExcessData)),
        "expected receive ceiling rejection: {:?}",
        result.as_ref().err()
    );
    mode(&controller, &owner, 0)?;
    assert!(
        connection
            .call_method(
                Some(owner.as_str()),
                PATH,
                Some(TEXT),
                "GetText",
                &(0i32, 1i32)
            )
            .is_err()
    );
    println!(
        "PASS: oversized fixture response rejected by existing framing path; retired reader cannot accept subsequent normal reply"
    );
    // Verify local reader retirement separately from actual bus connection
    // retirement. The original fixture provider remains alive throughout.
    connection.close()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        let active: bool = controller
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &(&original_reader,),
            )?
            .body()
            .deserialize()?;
        if !active {
            break;
        }
        if std::time::Instant::now() >= deadline {
            return Err("retired fixture connection still owns its bus identity".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("PASS: explicit close removed original reader identity from native bus");
    // New explicit fixture connection, not a production retry or authorization.
    let next = connect()?;
    assert_ne!(
        next.unique_name().map(|name| name.as_str()),
        Some(original_reader.as_str())
    );
    let reply = next.call_method(
        Some(owner.as_str()),
        PATH,
        Some(TEXT),
        "GetText",
        &(0i32, 1i32),
    )?;
    let body = reply.body();
    let text: &str = body.deserialize()?;
    assert_eq!(text, "\u{05d0}");
    println!(
        "PASS: explicit independent bounded test connection works after rejected-frame retirement"
    );
    drop(body);
    drop(reply);

    // The same ceiling applies to fixture signals, not just method replies.
    let sender = controller
        .unique_name()
        .ok_or("missing fixture sender")?
        .to_string();
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(sender.as_str())?
        .interface(CONTROL)?
        .member("FixtureSignal")?
        .build();
    let mut signals = zbus::blocking::MessageIterator::for_match_rule(rule, &next, Some(1))?;
    controller.emit_signal(None::<&str>, PATH, CONTROL, "FixtureSignal", &("fixture",))?;
    let signal = signals.next().ok_or("missing ordinary fixture signal")??;
    let body = signal.body();
    let value: &str = body.deserialize()?;
    assert_eq!(value, "fixture");
    drop(body);
    drop(signal);
    controller.emit_signal(
        None::<&str>,
        PATH,
        CONTROL,
        "FixtureSignal",
        &("x".repeat(8192),),
    )?;
    assert!(matches!(signals.next(), Some(Err(zbus::Error::ExcessData))));
    drop(signals);
    next.close()?;
    println!("PASS: same receive ceiling rejects an oversized synthetic signal");
    Ok(())
}
