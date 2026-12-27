//! Verified local SAPI 5 speech output with selected voice identity readback,
//! bounded output queue (capacity 32), generation-safe cancellation, and
//! content-free latency receipts. No silent/provider/network fallback.
use super::sapi5::Sapi5Engine;
use okur_runtime::{LatencyRing, LatencySummary, SessionGate, TtsEngine, TtsError};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_QUEUED_UTTERANCES: usize = 32;

#[derive(Clone, Debug)]
struct QueuedUtterance {
    text: String,
    interrupt: bool,
    epoch: u64,
}

/// Content-free receipt of verified SAPI 5 speech execution.
#[derive(Clone, Debug, Default)]
pub struct VerifiedSapiReceipt {
    pub voice_id: String,
    pub voice_name: String,
    pub spoken_count: u64,
    pub interrupted_count: u64,
    pub dropped_overflow: u64,
    pub stale_dropped: u64,
    pub onset_latency: LatencySummary,
    pub idle_on_exit: bool,
}

/// Generation-fenced, verified local SAPI 5 driver for supervised sessions.
pub struct VerifiedSapi5 {
    engine: Sapi5Engine,
    gate: Arc<SessionGate>,
    voice_id: String,
    voice_name: String,
    queue: VecDeque<QueuedUtterance>,
    spoken_count: u64,
    interrupted_count: u64,
    dropped_overflow: u64,
    stale_dropped: u64,
    onset: LatencyRing,
}

impl VerifiedSapi5 {
    /// Initialize SAPI 5 strictly: fails if COM/SAPI startup fails or if a
    /// requested voice cannot be selected and read back.
    pub fn start(gate: Arc<SessionGate>, requested_voice: Option<&str>) -> Result<Self, TtsError> {
        let mut engine = Sapi5Engine::new()?;
        let voices = engine.get_voices();
        if voices.is_empty() {
            return Err(TtsError::InitFailed(
                "No local SAPI 5 voices installed".into(),
            ));
        }
        let (voice_id, voice_name) = if let Some(wanted) = requested_voice {
            let found = voices
                .iter()
                .find(|v| v.id == wanted || v.name == wanted)
                .ok_or_else(|| TtsError::VoiceNotFound(wanted.to_owned()))?;
            engine.set_voice(&found.id)?;
            (found.id.clone(), found.name.clone())
        } else {
            let default_id = engine.default_voice().unwrap_or_default();
            let found = voices
                .iter()
                .find(|v| v.id == default_id)
                .or_else(|| voices.first())
                .ok_or_else(|| TtsError::InitFailed("No default SAPI 5 voice".into()))?;
            (found.id.clone(), found.name.clone())
        };
        if voice_id.is_empty() {
            return Err(TtsError::InitFailed(
                "Selected SAPI 5 voice identity could not be read back".into(),
            ));
        }
        Ok(Self {
            engine,
            gate,
            voice_id,
            voice_name,
            queue: VecDeque::with_capacity(MAX_QUEUED_UTTERANCES),
            spoken_count: 0,
            interrupted_count: 0,
            dropped_overflow: 0,
            stale_dropped: 0,
            onset: LatencyRing::new(256),
        })
    }

    pub fn voice_id(&self) -> &str {
        &self.voice_id
    }

    pub fn voice_name(&self) -> &str {
        &self.voice_name
    }

    /// Enqueue an utterance in the bounded queue. Interrupts advance the output
    /// epoch and flush prior queued items immediately.
    pub fn enqueue(&mut self, text: &str, interrupt: bool) -> bool {
        if self.gate.is_retired() {
            return false;
        }
        let clean = text.replace(['\u{001d}', '\u{001e}'], "");
        if clean.trim().is_empty() {
            return true;
        }
        let epoch = if interrupt {
            self.queue.clear();
            self.interrupted_count = self.interrupted_count.saturating_add(1);
            self.gate.advance_output_epoch()
        } else {
            self.gate.output_epoch()
        };
        if self.queue.len() >= MAX_QUEUED_UTTERANCES {
            self.dropped_overflow = self.dropped_overflow.saturating_add(1);
            return false;
        }
        self.queue.push_back(QueuedUtterance {
            text: clean,
            interrupt,
            epoch,
        });
        true
    }

    /// Immediately cancel ongoing speech, flush queued items, and advance output epoch.
    pub fn cancel_all(&mut self) -> Result<(), TtsError> {
        self.queue.clear();
        let _ = self.gate.advance_output_epoch();
        self.interrupted_count = self.interrupted_count.saturating_add(1);
        self.engine.stop()
    }

    /// Pump at most one ready utterance to SAPI 5 while discarding any stale-epoch items.
    pub fn pump(&mut self) -> Result<(), TtsError> {
        if self.gate.is_retired() {
            self.queue.clear();
            return Ok(());
        }
        let Some(front) = self.queue.front() else {
            return Ok(());
        };
        if !front.interrupt && self.engine.is_speaking() {
            return Ok(());
        }
        let Some(item) = self.queue.pop_front() else {
            return Ok(());
        };
        if !self.gate.accept_output_callback(item.epoch) {
            self.stale_dropped = self.stale_dropped.saturating_add(1);
            return Ok(());
        }
        let t0 = Instant::now();
        self.engine.speak(&item.text, item.interrupt)?;
        let elapsed_ms = t0.elapsed().as_millis() as u64;
        self.onset.push(elapsed_ms);
        self.spoken_count = self.spoken_count.saturating_add(1);
        Ok(())
    }

    pub fn is_speaking(&self) -> bool {
        self.engine.is_speaking() || !self.queue.is_empty()
    }

    /// Stop speech, wait boundedly for SAPI 5 idle, and return the content-free receipt.
    pub fn shutdown(mut self, timeout: Duration) -> VerifiedSapiReceipt {
        let _ = self.cancel_all();
        let wait_ms = u32::try_from(timeout.as_millis()).unwrap_or(2000).min(5000);
        let _ = self.engine.wait_until_done(wait_ms);
        let idle = !self.engine.is_speaking();
        VerifiedSapiReceipt {
            voice_id: self.voice_id,
            voice_name: self.voice_name,
            spoken_count: self.spoken_count,
            interrupted_count: self.interrupted_count,
            dropped_overflow: self.dropped_overflow,
            stale_dropped: self.stale_dropped,
            onset_latency: self.onset.summary(),
            idle_on_exit: idle,
        }
    }
}
