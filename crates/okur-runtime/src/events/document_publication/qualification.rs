//! Isolated native-refetch qualification seam. Not a production lock API.
//! Adapted from W1-HOST's reviewed crate-local writer fixture. No lock
//! handle leaves this module; no provider, speech or native call is allowed
//! within the synchronous assertion. The owner and timeout are bounded.
use super::DocumentTransaction;
use std::{sync::mpsc, time::Duration};

const BARRIER_LIMIT: Duration = Duration::from_millis(50);

impl DocumentTransaction {
    /// Exercise contention on this exact original transaction's sink.
    /// Only available under the explicit qualification feature.
    #[doc(hidden)]
    pub fn qualify_refetch_writer(&self, assertion: impl FnOnce()) -> Result<(), &'static str> {
        self.state
            .validate(&self.sink)
            .map_err(|_| "original transaction not current")?;
        let sink = &self.sink;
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
            if ready_rx.recv_timeout(BARRIER_LIMIT).is_err() {
                drop(release_tx);
                let _ = holder.join();
                return Err("writer acquisition not observed");
            }
            assertion();
            let released = release_tx.try_send(());
            drop(release_tx);
            holder.join().map_err(|_| "writer fixture panicked")??;
            released.map_err(|_| "writer released before assertion finished")?;
            Ok(())
        })
    }
}
