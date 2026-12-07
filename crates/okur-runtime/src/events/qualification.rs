//! Proposed crate-local qualification-only module (events/qualification.rs).
//! Tests and explicit native qualification feature only. No lock handle, generic production
//! extension or change to live-state lock policy. Caller performs only
//! synchronous portable assertions, never provider/native/speech work.
use super::EventSink;
use std::{sync::mpsc, time::Duration};

const BARRIER_LIMIT: Duration = Duration::from_millis(50);

/// Exercise actual contention on this exact original EventSink. Another
/// scoped fixture thread holds its live writer; the calling test observes
/// an acknowledged acquisition before testing the shared Busy boundary.
/// No success if the bounded hold timed out, even if assertions passed.
pub(crate) fn with_live_writer<T>(
    sink: &EventSink,
    assertions: impl FnOnce() -> T,
) -> Result<T, &'static str> {
    std::thread::scope(|scope| {
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (release_tx, release_rx) = mpsc::sync_channel(1);
        let holder = scope.spawn(move || -> Result<(), &'static str> {
            let _writer = sink.live.try_write().map_err(|_| "writer unavailable")?;
            ready_tx
                .try_send(())
                .map_err(|_| "missing qualification consumer")?;
            release_rx
                .recv_timeout(BARRIER_LIMIT)
                .map_err(|_| "writer hold expired")
        });
        // If assertions panic, dropping the sender releases the writer.
        // The scoped holder never outlives this function; its own timeout
        // also bounds accidental caller abandonment.
        let ready = ready_rx.recv_timeout(BARRIER_LIMIT);
        if ready.is_err() {
            drop(release_tx);
            let _ = holder.join();
            return Err("writer acquisition not observed");
        }
        let value = assertions();
        let released = release_tx.try_send(());
        drop(release_tx);
        holder.join().map_err(|_| "writer fixture panicked")??;
        released.map_err(|_| "writer released before assertions finished")?;
        Ok(value)
    })
}
