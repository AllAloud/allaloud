//! Synthetic backing-store and held-consumer regression. The fixture
//! allowance substitutes for a shared scratch reservation ONLY in this lab.
use std::{
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use zbus::{
    blocking::{Connection, MessageIterator, connection::Builder},
    connection::socket::ReceiveStorageReservation,
};

const PATH: &str = "/org/allaloud/DocumentFixture";
const TEXT: &str = "org.a11y.atspi.Text";
const CONTROL: &str = "org.allaloud.FixtureControl";
const FRAME: usize = 4096;
const ALLOWANCE: usize = 8192;

#[derive(Debug, Default)]
struct Counts {
    live: AtomicUsize,
    peak: AtomicUsize,
    acquired: AtomicUsize,
    released: AtomicUsize,
}
#[derive(Debug)]
struct Guard {
    counts: Arc<Counts>,
    bytes: usize,
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.counts.released.fetch_add(1, Ordering::Relaxed);
        self.counts.live.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
#[derive(Debug)]
struct FixtureReservation(Arc<Counts>);
impl ReceiveStorageReservation for FixtureReservation {
    fn reserve(&self, bytes: usize) -> zbus::Result<Box<dyn std::fmt::Debug + Send + Sync>> {
        let before = self
            .0
            .live
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                n.checked_add(bytes).filter(|n| *n <= ALLOWANCE)
            })
            .map_err(|_| zbus::Error::ExcessData)?;
        self.0.peak.fetch_max(before + bytes, Ordering::Relaxed);
        self.0.acquired.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(Guard {
            counts: Arc::clone(&self.0),
            bytes,
        }))
    }
}
fn connect(counts: &Arc<Counts>) -> Result<Connection, Box<dyn Error>> {
    Ok(Builder::session()?
        .max_receive_frame_bytes(FRAME)?
        .receive_storage_reservation(Arc::new(FixtureReservation(Arc::clone(counts))))?
        .max_queued(1)
        .method_timeout(Duration::from_secs(2))
        .build()?)
}
fn request(conn: &Connection, owner: &str) -> zbus::Result<zbus::Message> {
    conn.call_method(Some(owner), PATH, Some(TEXT), "GetText", &(0i32, 1024i32))
}
fn wait_empty(counts: &Counts) -> Result<(), Box<dyn Error>> {
    let start = std::time::Instant::now();
    while counts.live.load(Ordering::Acquire) != 0 {
        if start.elapsed() >= Duration::from_secs(2) {
            return Err("serialized storage not released".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        counts.acquired.load(Ordering::Acquire),
        counts.released.load(Ordering::Acquire)
    );
    Ok(())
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
        return Err("unique fixture owner required".into());
    }
    let counts = Arc::new(Counts::default());
    let conn = connect(&counts)?;
    let first = request(&conn, &owner)?;
    let first_size = first.data().len();
    let body = first.body();
    let retained = body.data().slice(..);
    let copy = retained.clone();
    drop(body);
    drop(first);
    assert!(counts.live.load(Ordering::Acquire) >= first_size);
    drop(retained);
    assert!(counts.live.load(Ordering::Acquire) >= first_size);
    let second = request(&conn, &owner)?;
    let third = request(&conn, &owner)?;
    let expected = first_size + second.data().len() + third.data().len();
    assert_eq!(counts.live.load(Ordering::Acquire), expected);
    assert!(matches!(
        request(&conn, &owner),
        Err(zbus::Error::ExcessData)
    ));
    conn.closed();
    conn.close()?;
    assert_eq!(counts.live.load(Ordering::Acquire), expected);
    drop(second);
    drop(third);
    assert_eq!(counts.live.load(Ordering::Acquire), first_size);
    drop(copy);
    wait_empty(&counts)?;
    assert!(counts.peak.load(Ordering::Acquire) <= ALLOWANCE);
    println!(
        "PASS: retained Data slices preserve charges, {} bytes live at exhaustion, peak {}, final zero",
        expected,
        counts.peak.load(Ordering::Acquire)
    );

    // Concurrent outstanding fixture calls use the same reservation owner.
    // The lab holds all successful replies until every worker has returned.
    let counts = Arc::new(Counts::default());
    let conn = connect(&counts)?;
    let barrier = Arc::new(std::sync::Barrier::new(4));
    let outcomes = std::thread::scope(|scope| {
        let mut workers = Vec::with_capacity(4);
        for _ in 0..4 {
            let barrier = Arc::clone(&barrier);
            let conn = &conn;
            let owner = &owner;
            workers.push(scope.spawn(move || {
                barrier.wait();
                request(conn, owner)
            }));
        }
        workers
            .into_iter()
            .map(|worker| worker.join())
            .collect::<Vec<_>>()
    });
    let mut retained = Vec::new();
    let mut rejected = 0;
    for outcome in outcomes {
        match outcome.map_err(|_| "fixture worker panicked")? {
            Ok(message) => retained.push(message),
            Err(_) => rejected += 1,
        }
    }
    assert_eq!(retained.len(), 3);
    assert_eq!(rejected, 1);
    conn.closed();
    conn.close()?;
    let live: usize = retained.iter().map(|message| message.data().len()).sum();
    assert_eq!(counts.live.load(Ordering::Acquire), live);
    assert!(counts.peak.load(Ordering::Acquire) <= ALLOWANCE);
    drop(retained);
    wait_empty(&counts)?;
    println!(
        "PASS: four concurrent fixture calls, three retained replies, one rejection, aggregate charge {live}, final zero"
    );

    let counts = Arc::new(Counts::default());
    let conn = connect(&counts)?;
    let controller = Builder::session()?
        .method_timeout(Duration::from_secs(2))
        .build()?;
    let sender = controller
        .unique_name()
        .ok_or("missing sender")?
        .to_string();
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(sender.as_str())?
        .interface(CONTROL)?
        .member("FixtureSignal")?
        .build();
    let held = MessageIterator::for_match_rule(rule, &conn, Some(1))?;
    controller.emit_signal(None::<&str>, PATH, CONTROL, "FixtureSignal", &("one",))?;
    controller.emit_signal(None::<&str>, PATH, CONTROL, "FixtureSignal", &("two",))?;
    // The enclosing isolated runner enforces the deadline independently.
    conn.closed();
    conn.close()?;
    drop(held);
    wait_empty(&counts)?;
    println!(
        "PASS: held one-slot consumer did not block terminal notification; all serialized charges released"
    );
    Ok(())
}
