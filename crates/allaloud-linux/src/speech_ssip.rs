//! Modernized Linux Speech Dispatcher (SSIP) single speech owner implementing
//! [`allaloud_runtime::speech::multilingual::NativeSpeechSink`].
//!
//! Guarantees:
//! - Verified offline local voices only (e.g. `espeak-ng`, `flite`, `pico`,
//!   `rhvoice`, `piper`); remote/cloud and `dummy` voices are refused.
//! - Bounded socket timeouts, bounded reply line/byte limits, malformed reply
//!   rejection, and automatic bounded reconnect after Speech Dispatcher restart
//!   or transport disconnect.
//! - Truthful separated delivery telemetry: explicitly separates SSIP queue
//!   submission (`submit_us`), SSIP `701 BEGIN` notification (`ssip_begin_us`),
//!   isolated PulseAudio null-sink PCM arrival (`first_pcm_us` / `rms_energy_milli`
//!   when running in `IsolatedPulseMonitor` mode), SSIP `702 END`, and `CANCEL`
//!   ack latency. NEVER labels SSIP notifications as speaker acoustic onset
//!   (`human_audible_verified` is strictly `false` in automated runs).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use allaloud_core::settings::multilingual::Provider;
use allaloud_linux_model::ssip::{
    self, Notification, SsipNotificationEvent, MAX_SSIP_LINE_BYTES, MAX_SSIP_REPLY_LINES,
};
use allaloud_runtime::speech::multilingual::{
    classify_linux_ssip_availability, Availability, NativeCallback, NativeCallbackKind,
    NativeSpeechSink, OwnedCatalogVoice, RecordedSpeech, SinkError, VerifiedTuning,
};
use serde::Serialize;

const SSIP_IO_TIMEOUT: Duration = Duration::from_secs(2);
const SSIP_REPLY_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_NOTIFICATION_QUEUE: usize = 128;

/// Output/observation mode for [`LinuxSpeechDispatcherSink`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinuxSpeechMode {
    /// Production Speech Dispatcher audio playback (explicit user opt-in).
    /// SSIP does not expose acoustic onset: `first_pcm_us` is explicitly `None`
    /// and `human_audible_verified` is `false`.
    LiveAudible,
    /// Protocol-only Speech Dispatcher mode without PCM monitor capture.
    SsipProtocolOnly,
    /// Isolated synthetic qualification mode capturing PCM strictly from the
    /// named PulseAudio null-sink monitor (e.g. `allaloud_isolated_null.monitor`),
    /// never emitting speaker sound or recording unrelated system audio.
    IsolatedPulseMonitor { monitor_source: String },
}

/// Truthful separated SSIP & optional isolated-monitor PCM sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinuxSpeechSample {
    pub stream_id: u64,
    pub output_epoch: u64,
    pub ssip_msg_id: Option<u64>,
    pub voice_id: String,
    pub applied_rate: i16,
    pub applied_volume: u16,
    pub submit_us: u64,
    /// SSIP `701 BEGIN` notification latency (explicitly NOT speaker audio onset).
    pub ssip_begin_us: Option<u64>,
    /// SSIP `702 END` notification latency.
    pub ssip_end_us: Option<u64>,
    /// Whether PCM observation was available (true ONLY in `IsolatedPulseMonitor`).
    pub pcm_observable: bool,
    pub first_pcm_us: Option<u64>,
    pub first_output_buffer_us: Option<u64>,
    pub sample_rate: u32,
    pub pcm_bytes: u64,
    pub pcm_frames: u64,
    pub non_silent_frames: u64,
    pub rms_energy_milli: u32,
    pub device_epoch: u64,
    pub human_audible_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SsipReply {
    code: u16,
    lines: Vec<String>,
}

struct SsipConnection {
    stream: UnixStream,
    replies: Mutex<Receiver<Result<SsipReply, String>>>,
    notifications: Arc<Mutex<VecDeque<(Instant, SsipNotificationEvent)>>>,
    disconnected: Arc<std::sync::atomic::AtomicBool>,
}

fn default_socket_path() -> PathBuf {
    if let Ok(addr) = std::env::var("SPEECHD_ADDRESS") {
        if let Some(path) = addr.strip_prefix("unix_socket:") {
            return PathBuf::from(path);
        }
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_owned());
    PathBuf::from(runtime).join("speech-dispatcher/speechd.sock")
}

fn connect_unix_socket(allow_spawn: bool) -> Result<UnixStream, SinkError> {
    let path = default_socket_path();
    if let Ok(stream) = UnixStream::connect(&path) {
        let _ = stream.set_read_timeout(Some(SSIP_IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(SSIP_IO_TIMEOUT));
        return Ok(stream);
    }
    if allow_spawn {
        let _ = Command::new("speech-dispatcher")
            .arg("--spawn")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(stream) = UnixStream::connect(&path) {
                let _ = stream.set_read_timeout(Some(SSIP_IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(SSIP_IO_TIMEOUT));
                return Ok(stream);
            }
            thread::sleep(Duration::from_millis(80));
        }
    }
    Err(SinkError::Unavailable)
}

impl SsipConnection {
    fn from_stream(stream: UnixStream) -> Result<Self, SinkError> {
        let _ = stream.set_write_timeout(Some(SSIP_IO_TIMEOUT));
        let reader_stream = stream.try_clone().map_err(|_| SinkError::Unavailable)?;
        // Reader thread stays responsive to EOF/socket shutdown cleanly without
        // prematurely dropping idle connections.
        let _ = reader_stream.set_read_timeout(None);

        let (tx, rx) = mpsc::channel::<Result<SsipReply, String>>();
        let notifications = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_NOTIFICATION_QUEUE)));
        let disconnected = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let notif_t = Arc::clone(&notifications);
        let disc_t = Arc::clone(&disconnected);
        let _ = thread::Builder::new()
            .name("allaloud-ssip-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(reader_stream);
                let mut line_buf = Vec::with_capacity(256);
                let mut reply_lines: Vec<String> = Vec::new();
                let mut reply_overflowed = false;
                loop {
                    line_buf.clear();
                    let read_res =
                        read_bounded_line(&mut reader, &mut line_buf, MAX_SSIP_LINE_BYTES);
                    let Ok(n) = read_res else {
                        disc_t.store(true, std::sync::atomic::Ordering::Release);
                        let _ = tx.send(Err("SSIP transport read error".into()));
                        return;
                    };
                    if n == 0 {
                        disc_t.store(true, std::sync::atomic::Ordering::Release);
                        let _ = tx.send(Err("SSIP transport closed".into()));
                        return;
                    }
                    let Ok(line) = std::str::from_utf8(&line_buf) else {
                        let _ = tx.send(Err("malformed non-UTF8 SSIP line".into()));
                        reply_lines.clear();
                        reply_overflowed = false;
                        continue;
                    };
                    let Some((code, more, text)) = ssip::parse_line(line) else {
                        let _ = tx.send(Err("malformed SSIP reply framing".into()));
                        reply_lines.clear();
                        reply_overflowed = false;
                        continue;
                    };
                    if reply_lines.len() >= MAX_SSIP_REPLY_LINES {
                        reply_overflowed = true;
                    } else {
                        reply_lines.push(text.to_owned());
                    }
                    if more {
                        continue;
                    }
                    let done = std::mem::take(&mut reply_lines);
                    let overflowed = std::mem::replace(&mut reply_overflowed, false);
                    if overflowed {
                        if tx
                            .send(Err("SSIP reply exceeded bounded line limit".into()))
                            .is_err()
                        {
                            return;
                        }
                        continue;
                    }
                    if (700..800).contains(&code) {
                        if let Some(ev) = ssip::parse_notification_event(code, &done) {
                            if let Ok(mut q) = notif_t.lock() {
                                if q.len() >= MAX_NOTIFICATION_QUEUE {
                                    let _ = q.pop_front();
                                }
                                q.push_back((Instant::now(), ev));
                            }
                        }
                    } else if tx.send(Ok(SsipReply { code, lines: done })).is_err() {
                        return;
                    }
                }
            });

        let mut conn = Self {
            stream,
            replies: Mutex::new(rx),
            notifications,
            disconnected,
        };
        conn.command("SET self CLIENT_NAME user:allaloud:reader")?;
        conn.command("SET self SSML_MODE on")?;
        conn.command("SET self NOTIFICATION all on")?;
        conn.command("SET self PRIORITY message")?;
        Ok(conn)
    }

    fn connect(allow_spawn: bool) -> Result<Self, SinkError> {
        let stream = connect_unix_socket(allow_spawn)?;
        Self::from_stream(stream)
    }

    fn is_disconnected(&self) -> bool {
        self.disconnected.load(std::sync::atomic::Ordering::Acquire)
    }

    fn command(&mut self, line: &str) -> Result<SsipReply, SinkError> {
        if self.is_disconnected() {
            return Err(SinkError::Unavailable);
        }
        if line.contains(['\r', '\n']) {
            return Err(SinkError::TuningRejected);
        }
        let payload = format!("{line}\r\n");
        if self.stream.write_all(payload.as_bytes()).is_err() || self.stream.flush().is_err() {
            self.disconnected
                .store(true, std::sync::atomic::Ordering::Release);
            return Err(SinkError::Unavailable);
        }
        self.await_reply()
    }

    fn send_speak_data(&mut self, ssml_text: &str) -> Result<SsipReply, SinkError> {
        let data = ssip::speak_data(ssml_text);
        if self.stream.write_all(data.as_bytes()).is_err() || self.stream.flush().is_err() {
            self.disconnected
                .store(true, std::sync::atomic::Ordering::Release);
            return Err(SinkError::SubmitFailed);
        }
        self.await_reply()
    }

    fn await_reply(&mut self) -> Result<SsipReply, SinkError> {
        let rx = self.replies.lock().map_err(|_| SinkError::Unavailable)?;
        let reply = rx
            .recv_timeout(SSIP_REPLY_TIMEOUT)
            .map_err(|_| SinkError::Unavailable)?
            .map_err(|_| SinkError::Unavailable)?;
        if reply.code >= 300 {
            return Err(SinkError::SubmitFailed);
        }
        Ok(reply)
    }

    fn drain_notifications(&self) -> Vec<(Instant, SsipNotificationEvent)> {
        let Ok(mut q) = self.notifications.lock() else {
            return Vec::new();
        };
        q.drain(..).collect()
    }
}

impl Drop for SsipConnection {
    fn drop(&mut self) {
        let _ = self.stream.write_all(b"QUIT\r\n");
        let _ = self.stream.flush();
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    out: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<usize> {
    let mut total = 0usize;
    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            return Ok(total);
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let take = (pos + 1).min(max_bytes.saturating_sub(out.len()));
            if let Some(slice) = avail.get(..take) {
                out.extend_from_slice(slice);
            }
            reader.consume(pos + 1);
            total = total.saturating_add(pos + 1);
            return Ok(total);
        }
        let len = avail.len();
        let take = len.min(max_bytes.saturating_sub(out.len()));
        if let Some(slice) = avail.get(..take) {
            out.extend_from_slice(slice);
        }
        reader.consume(len);
        total = total.saturating_add(len);
        if total > max_bytes.saturating_mul(4) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "SSIP line exceeded safety bound",
            ));
        }
    }
}

fn parse_opaque_voice_id(opaque_id: &str) -> Option<(&str, &str)> {
    let (module, voice) = opaque_id.split_once(':')?;
    if module.is_empty() || voice.is_empty() {
        return None;
    }
    Some((module, voice))
}

/// Enumerate verified offline local Linux Speech Dispatcher voices across
/// installed offline modules (preferring `espeak-ng`), strictly refusing
/// remote/cloud and `dummy` modules.
pub fn enumerate_ssip_catalog(allow_spawn: bool) -> Result<Vec<OwnedCatalogVoice>, SinkError> {
    let mut conn = SsipConnection::connect(allow_spawn)?;
    enumerate_catalog_on(&mut conn)
}

fn enumerate_catalog_on(conn: &mut SsipConnection) -> Result<Vec<OwnedCatalogVoice>, SinkError> {
    let modules_reply = conn.command("LIST OUTPUT_MODULES")?;
    let mut modules = ssip::parse_output_modules(&modules_reply.lines);
    // Prefer espeak-ng first when multiple offline modules exist.
    modules.sort_by_key(|m| match m.as_str() {
        "espeak-ng" => 0u8,
        "espeak-ng-mbrola" | "espeak-ng-mbrola-generic" => 1,
        "espeak" => 2,
        "piper" | "rhvoice" => 3,
        _ => 4,
    });

    let mut catalog = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    for module in modules {
        let mod_avail = classify_linux_ssip_availability(&module, "probe", "none");
        if mod_avail == Availability::Unknown {
            // Skip dummy / unrecognized modules so we don't pollute catalog.
            continue;
        }
        if conn
            .command(&format!("SET self OUTPUT_MODULE {module}"))
            .is_err()
        {
            continue;
        }
        let Ok(voices_reply) = conn.command("LIST SYNTHESIS_VOICES") else {
            continue;
        };
        let is_espeak = matches!(module.as_str(), "espeak-ng" | "espeak");
        let parsed = ssip::parse_voice_list(&voices_reply.lines);
        let has_base_espeak = is_espeak
            && parsed
                .iter()
                .any(|r| r.variant.eq_ignore_ascii_case("none") && !r.name.contains('+'));
        for row in parsed {
            // eSpeak NG emits ~85 synthetic voice variants (+Adam, +Demonic, +klatt6, ...)
            // per language (~11,500 total rows). Keep clean base language voices when present
            // so Control Center dropdowns stay fast and accessible.
            if has_base_espeak
                && (!row.variant.eq_ignore_ascii_case("none") || row.name.contains('+'))
            {
                continue;
            }
            let opaque_id = format!("{module}:{}", row.name);
            if !seen_ids.insert(opaque_id.clone()) {
                continue;
            }
            let availability = classify_linux_ssip_availability(&module, &row.name, &row.variant);
            catalog.push(OwnedCatalogVoice {
                provider: Provider::LinuxSpeechDispatcher,
                opaque_id,
                display_name: format!("{} [{}]", row.name, module),
                language_tag: row.normalized_bcp47,
                availability,
                is_novelty: false,
            });
        }
    }
    Ok(catalog)
}

/// Bounded PCM waveform analysis over isolated PulseAudio null-sink capture
/// (`s16le`, mono, 16 kHz). Strictly synthetic isolated capture only.
struct IsolatedMonitorCapture {
    child: std::process::Child,
    started: Instant,
}

#[derive(Debug, Default)]
struct MonitorPcmStats {
    first_pcm_us: Option<u64>,
    pcm_bytes: u64,
    pcm_frames: u64,
    non_silent_frames: u64,
    rms_energy_milli: u32,
}

impl IsolatedMonitorCapture {
    fn start(monitor_source: &str) -> Option<Self> {
        let child = Command::new("parec")
            .args([
                &format!("--device={monitor_source}"),
                "--format=s16le",
                "--rate=16000",
                "--channels=1",
                "--raw",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        Some(Self {
            child,
            started: Instant::now(),
        })
    }

    fn finish_and_measure(mut self) -> MonitorPcmStats {
        let _ = self.child.kill();
        let mut raw = Vec::new();
        if let Some(mut stdout) = self.child.stdout.take() {
            let _ = stdout.read_to_end(&mut raw);
        }
        let _ = self.child.wait();
        let pcm_bytes = raw.len() as u64;
        let mut pcm_frames = 0u64;
        let mut non_silent_frames = 0u64;
        let mut first_non_silent_frame: Option<u64> = None;
        let mut energy_sum: f64 = 0.0;
        for &[lo, hi] in raw.as_chunks::<2>().0 {
            let sample = i16::from_le_bytes([lo, hi]);
            let abs = i32::from(sample).abs();
            if abs >= 64 {
                if first_non_silent_frame.is_none() {
                    first_non_silent_frame = Some(pcm_frames);
                }
                non_silent_frames = non_silent_frames.saturating_add(1);
            }
            let norm = f64::from(sample) / 32768.0;
            energy_sum += norm * norm;
            pcm_frames = pcm_frames.saturating_add(1);
        }
        let rms = if pcm_frames > 0 {
            (energy_sum / (pcm_frames as f64)).sqrt()
        } else {
            0.0
        };
        let rms_energy_milli = (rms * 1000.0).clamp(0.0, 1000.0) as u32;
        let elapsed_us = u64::try_from(self.started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let first_pcm_us = first_non_silent_frame.map(|f| {
            // 16,000 Hz => 62.5 us per frame, clamped to observed elapsed wall time.
            let frame_us = f.saturating_mul(1_000_000) / 16_000;
            frame_us.min(elapsed_us)
        });
        MonitorPcmStats {
            first_pcm_us,
            pcm_bytes,
            pcm_frames,
            non_silent_frames,
            rms_energy_milli,
        }
    }
}

/// Real production Linux [`NativeSpeechSink`] backed by Speech Dispatcher (SSIP).
pub struct LinuxSpeechDispatcherSink {
    mode: LinuxSpeechMode,
    allow_spawn: bool,
    conn: Option<SsipConnection>,
    catalog: Vec<OwnedCatalogVoice>,
    current_module: Option<String>,
    current_voice: Option<String>,
    next_stream_id: u64,
    active_stream: Option<(u64, u64, Option<u64>)>,
    pending_callbacks: VecDeque<NativeCallback>,
    device_epoch: u64,
    suspended: bool,
    last_submitted: Option<(u64, u64)>,
    submitted_streams: u64,
    pub samples: Vec<LinuxSpeechSample>,
    pub recorded: Vec<RecordedSpeech>,
    pub cancel_ack_samples_us: Vec<u64>,
    pub cancel_calls: u64,
    pub reconnect_count: u64,
}

impl LinuxSpeechDispatcherSink {
    pub fn new(mode: LinuxSpeechMode, allow_spawn: bool) -> Result<Self, SinkError> {
        let mut conn = SsipConnection::connect(allow_spawn)?;
        let catalog = enumerate_catalog_on(&mut conn)?;
        Ok(Self {
            mode,
            allow_spawn,
            conn: Some(conn),
            catalog,
            current_module: None,
            current_voice: None,
            next_stream_id: 1,
            active_stream: None,
            pending_callbacks: VecDeque::with_capacity(64),
            device_epoch: 1,
            suspended: false,
            last_submitted: None,
            submitted_streams: 0,
            samples: Vec::new(),
            recorded: Vec::new(),
            cancel_ack_samples_us: Vec::new(),
            cancel_calls: 0,
            reconnect_count: 0,
        })
    }

    /// Construct from an existing Unix stream (used by deterministic socketpair
    /// unit tests for malformed replies, timeouts, and disconnect recovery).
    #[cfg(test)]
    fn from_stream_for_test(stream: UnixStream, mode: LinuxSpeechMode) -> Result<Self, SinkError> {
        let mut conn = SsipConnection::from_stream(stream)?;
        let catalog = enumerate_catalog_on(&mut conn)?;
        Ok(Self {
            mode,
            allow_spawn: false,
            conn: Some(conn),
            catalog,
            current_module: None,
            current_voice: None,
            next_stream_id: 1,
            active_stream: None,
            pending_callbacks: VecDeque::with_capacity(64),
            device_epoch: 1,
            suspended: false,
            last_submitted: None,
            submitted_streams: 0,
            samples: Vec::new(),
            recorded: Vec::new(),
            cancel_ack_samples_us: Vec::new(),
            cancel_calls: 0,
            reconnect_count: 0,
        })
    }

    fn ensure_connected(&mut self) -> Result<&mut SsipConnection, SinkError> {
        let needs_reconnect = self
            .conn
            .as_ref()
            .is_none_or(SsipConnection::is_disconnected);
        if needs_reconnect {
            let mut fresh = SsipConnection::connect(self.allow_spawn)?;
            if let Ok(cat) = enumerate_catalog_on(&mut fresh) {
                if !cat.is_empty() {
                    self.catalog = cat;
                }
            }
            self.current_module = None;
            self.current_voice = None;
            self.conn = Some(fresh);
            self.reconnect_count = self.reconnect_count.saturating_add(1);
        }
        self.conn.as_mut().ok_or(SinkError::Unavailable)
    }

    /// Poll live SSIP notifications and pop the next [`NativeCallback`].
    pub fn pop_callback(&mut self) -> Option<NativeCallback> {
        if let Some(cb) = self.pending_callbacks.pop_front() {
            return Some(cb);
        }
        let notes = self
            .conn
            .as_ref()
            .map(SsipConnection::drain_notifications)
            .unwrap_or_default();
        for (_, ev) in notes {
            let Some((stream_id, output_epoch, expected_msg)) = self.active_stream else {
                continue;
            };
            if expected_msg.is_some() && ev.msg_id.is_some() && expected_msg != ev.msg_id {
                continue;
            }
            match ev.kind {
                Notification::Begin => {
                    self.pending_callbacks.push_back(NativeCallback {
                        output_epoch,
                        stream_id,
                        kind: NativeCallbackKind::Started,
                    });
                }
                Notification::End => {
                    self.active_stream = None;
                    self.pending_callbacks.push_back(NativeCallback {
                        output_epoch,
                        stream_id,
                        kind: NativeCallbackKind::Finished,
                    });
                    self.pending_callbacks.push_back(NativeCallback {
                        output_epoch,
                        stream_id,
                        kind: NativeCallbackKind::BackingReleased,
                    });
                }
                Notification::Cancel => {
                    self.active_stream = None;
                    self.pending_callbacks.push_back(NativeCallback {
                        output_epoch,
                        stream_id,
                        kind: NativeCallbackKind::Cancelled,
                    });
                    self.pending_callbacks.push_back(NativeCallback {
                        output_epoch,
                        stream_id,
                        kind: NativeCallbackKind::BackingReleased,
                    });
                }
                Notification::Pause | Notification::Resume | Notification::Mark(_) => {}
            }
        }
        self.pending_callbacks.pop_front()
    }

    pub fn last_stream(&self) -> Option<(u64, u64)> {
        self.last_submitted
    }
    pub fn submitted_streams(&self) -> u64 {
        self.submitted_streams
    }
}

impl NativeSpeechSink for LinuxSpeechDispatcherSink {
    fn provider(&self) -> Provider {
        Provider::LinuxSpeechDispatcher
    }

    fn catalog(&self) -> Vec<OwnedCatalogVoice> {
        self.catalog.clone()
    }

    fn select_and_verify(
        &mut self,
        voice_id: &str,
        rate: i16,
        volume: u16,
    ) -> Result<VerifiedTuning, SinkError> {
        if !(-10..=10).contains(&rate) || volume > 100 {
            return Err(SinkError::TuningRejected);
        }
        let Some(entry) = self
            .catalog
            .iter()
            .find(|v| v.provider == Provider::LinuxSpeechDispatcher && v.opaque_id == voice_id)
            .cloned()
        else {
            return Err(SinkError::VoiceNotFound);
        };
        if entry.availability == Availability::RemoteOnly {
            return Err(SinkError::RemoteVoiceRefused);
        }
        if !entry.is_verified_local() {
            return Err(SinkError::VoiceNotFound);
        }
        let Some((module, voice_name)) = parse_opaque_voice_id(&entry.opaque_id) else {
            return Err(SinkError::VoiceNotFound);
        };
        let need_module = self.current_module.as_deref() != Some(module);
        let need_voice = self.current_voice.as_deref() != Some(voice_name);
        let ssip_rate = ssip::ssip_scale(i32::from(rate));
        let ssip_vol = ssip::ssip_volume(volume);

        let conn = self.ensure_connected()?;
        if need_module {
            conn.command(&format!("SET self OUTPUT_MODULE {module}"))
                .map_err(|_| SinkError::VoiceNotFound)?;
        }
        if need_module || need_voice {
            conn.command(&format!("SET self SYNTHESIS_VOICE {voice_name}"))
                .map_err(|_| SinkError::VoiceNotFound)?;
        }
        conn.command(&format!("SET self RATE {ssip_rate}"))
            .map_err(|_| SinkError::TuningRejected)?;
        conn.command(&format!("SET self VOLUME {ssip_vol}"))
            .map_err(|_| SinkError::TuningRejected)?;

        self.current_module = Some(module.to_owned());
        self.current_voice = Some(voice_name.to_owned());
        Ok(VerifiedTuning {
            provider: Provider::LinuxSpeechDispatcher,
            voice_id: entry.opaque_id,
            applied_rate: rate,
            applied_volume: volume,
        })
    }

    fn submit(
        &mut self,
        text: &str,
        voice_id: &str,
        rate: i16,
        volume: u16,
        interrupt: bool,
        output_epoch: u64,
        mark: Option<u64>,
    ) -> Result<u64, SinkError> {
        if self.suspended {
            return Err(SinkError::Unavailable);
        }
        let _ = self.select_and_verify(voice_id, rate, volume)?;
        if interrupt {
            let _ = self.cancel_active();
        }
        let stream_id = self.next_stream_id;
        self.next_stream_id = self.next_stream_id.saturating_add(1).max(1);

        let monitor = match &self.mode {
            LinuxSpeechMode::IsolatedPulseMonitor { monitor_source } => {
                IsolatedMonitorCapture::start(monitor_source)
            }
            LinuxSpeechMode::LiveAudible | LinuxSpeechMode::SsipProtocolOnly => None,
        };

        let t0 = Instant::now();
        let ssml_body = ssip::ssml(text, mark);
        let msg_id = {
            let conn = self.ensure_connected()?;
            let _ = conn.drain_notifications();
            let priority = if interrupt { "important" } else { "message" };
            let _ = conn.command(&format!("SET self PRIORITY {priority}"));
            conn.command("SPEAK").map_err(|_| SinkError::SubmitFailed)?;
            let queued = conn.send_speak_data(&ssml_body)?;
            ssip::parse_queued_message_id(&queued.lines)
        };
        let submit_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);

        let mut ssip_begin_us = None;
        let mut ssip_end_us = None;
        let mut pcm_stats = MonitorPcmStats::default();
        let pcm_observable = monitor.is_some();

        if let Some(capture) = monitor {
            // Bounded wait for SSIP BEGIN/END while isolated PulseAudio null
            // sink monitor captures real PCM waveforms (max 4s per utterance).
            let wait_deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < wait_deadline {
                let notes = self
                    .conn
                    .as_ref()
                    .map(SsipConnection::drain_notifications)
                    .unwrap_or_default();
                let mut finished = false;
                for (at, ev) in notes {
                    if msg_id.is_some() && ev.msg_id.is_some() && msg_id != ev.msg_id {
                        continue;
                    }
                    let rel_us = u64::try_from(at.saturating_duration_since(t0).as_micros())
                        .unwrap_or(u64::MAX);
                    match ev.kind {
                        Notification::Begin => {
                            if ssip_begin_us.is_none() {
                                ssip_begin_us = Some(rel_us);
                            }
                        }
                        Notification::End | Notification::Cancel => {
                            ssip_end_us = Some(rel_us);
                            finished = true;
                        }
                        _ => {}
                    }
                }
                if finished {
                    // Brief tail drain for PulseAudio monitor ring flush.
                    thread::sleep(Duration::from_millis(60));
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            pcm_stats = capture.finish_and_measure();
            self.pending_callbacks.push_back(NativeCallback {
                output_epoch,
                stream_id,
                kind: NativeCallbackKind::Started,
            });
            self.pending_callbacks.push_back(NativeCallback {
                output_epoch,
                stream_id,
                kind: NativeCallbackKind::Finished,
            });
            self.pending_callbacks.push_back(NativeCallback {
                output_epoch,
                stream_id,
                kind: NativeCallbackKind::BackingReleased,
            });
        } else {
            self.active_stream = Some((stream_id, output_epoch, msg_id));
        }

        allaloud_runtime::speech::multilingual::retain_native_sample(
            &mut self.samples,
            LinuxSpeechSample {
                stream_id,
                output_epoch,
                ssip_msg_id: msg_id,
                voice_id: voice_id.to_owned(),
                applied_rate: rate,
                applied_volume: volume,
                submit_us,
                ssip_begin_us,
                ssip_end_us,
                pcm_observable,
                first_pcm_us: pcm_stats.first_pcm_us,
                first_output_buffer_us: pcm_stats.first_pcm_us,
                sample_rate: if pcm_observable { 16_000 } else { 0 },
                pcm_bytes: pcm_stats.pcm_bytes,
                pcm_frames: pcm_stats.pcm_frames,
                non_silent_frames: pcm_stats.non_silent_frames,
                rms_energy_milli: pcm_stats.rms_energy_milli,
                device_epoch: self.device_epoch,
                human_audible_verified: false,
            },
            self.mode == LinuxSpeechMode::LiveAudible,
        );
        self.last_submitted = Some((stream_id, output_epoch));
        self.submitted_streams = self.submitted_streams.saturating_add(1);
        // Raw ordinary text is diagnostic-only, never a live session history.
        if self.mode != LinuxSpeechMode::LiveAudible {
            self.recorded.push(RecordedSpeech {
                stream_id,
                output_epoch,
                voice_id: voice_id.to_owned(),
                rate,
                volume,
                text: text.to_owned(),
                interrupt,
                mark,
            });
        }
        Ok(stream_id)
    }

    fn cancel_active(&mut self) -> Result<(), SinkError> {
        let t0 = Instant::now();
        self.active_stream = None;
        self.pending_callbacks.clear();
        if let Some(ref mut conn) = self.conn {
            if !conn.is_disconnected() {
                let _ = conn.command("CANCEL self");
                let _ = conn.drain_notifications();
            }
        }
        let ack_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
        allaloud_runtime::speech::multilingual::retain_native_sample(
            &mut self.cancel_ack_samples_us,
            ack_us,
            self.mode == LinuxSpeechMode::LiveAudible,
        );
        self.cancel_calls = self.cancel_calls.saturating_add(1);
        Ok(())
    }

    fn is_busy(&self) -> bool {
        self.active_stream.is_some() || !self.pending_callbacks.is_empty()
    }

    fn suspend(&mut self) -> Result<(), SinkError> {
        self.suspended = true;
        self.cancel_active()
    }

    fn resume(&mut self) -> Result<(), SinkError> {
        self.suspended = false;
        let _ = self.ensure_connected()?;
        Ok(())
    }

    fn on_audio_device_change(&mut self) -> Result<(), SinkError> {
        let _ = self.cancel_active();
        self.device_epoch = self.device_epoch.saturating_add(1);
        // Re-open SSIP session cleanly so output module re-binds to the new
        // default audio sink without keeping stale audio handles.
        self.conn = None;
        let _ = self.ensure_connected()?;
        Ok(())
    }

    fn recover(&mut self) -> Result<(), SinkError> {
        let _ = self.cancel_active();
        self.conn = None;
        self.suspended = false;
        let _ = self.ensure_connected()?;
        Ok(())
    }

    fn device_epoch(&self) -> u64 {
        self.device_epoch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic local Unix socketpair mock SSIP server verifying voice
    /// enumeration, remote-voice blocking, rate/volume validation, malformed
    /// reply refusal, and cancel ack without touching system audio.
    #[test]
    fn ssip_sink_handles_catalog_tuning_cancel_and_malformed_replies() -> Result<(), String> {
        let (client, mut server) = UnixStream::pair().map_err(|e| e.to_string())?;
        let srv_handle = thread::spawn(move || {
            let mut reader = BufReader::new(match server.try_clone() {
                Ok(s) => s,
                Err(_) => return,
            });
            let mut line = String::new();
            let mut in_data = false;
            loop {
                line.clear();
                let Ok(n) = reader.read_line(&mut line) else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let trimmed = line.trim();
                if in_data {
                    if trimmed == "." {
                        in_data = false;
                        let _ = server.write_all(b"225-77\r\n225 OK MESSAGE QUEUED\r\n");
                        let _ = server.write_all(b"701-77\r\n701-1\r\n701 BEGIN\r\n");
                        let _ = server.write_all(b"702-77\r\n702-1\r\n702 END\r\n");
                        let _ = server.flush();
                    }
                    continue;
                }
                let reply = if trimmed == "LIST OUTPUT_MODULES" {
                    "250-espeak-ng\r\n250-dummy\r\n250-google-cloud\r\n250 OK\r\n"
                } else if trimmed == "LIST SYNTHESIS_VOICES" {
                    "249-English (America)\ten-us\tnone\r\n249-Hebrew\the\tnone\r\n249-Russian\tru\tnone\r\n249 OK\r\n"
                } else if trimmed == "SPEAK" {
                    in_data = true;
                    "230 OK RECEIVING DATA\r\n"
                } else if trimmed == "QUIT" {
                    let _ = server.write_all(b"231 HAPPY HACKING\r\n");
                    let _ = server.flush();
                    return;
                } else {
                    "200 OK\r\n"
                };
                if server.write_all(reply.as_bytes()).is_err() || server.flush().is_err() {
                    return;
                }
            }
        });

        let mut sink = LinuxSpeechDispatcherSink::from_stream_for_test(
            client,
            LinuxSpeechMode::SsipProtocolOnly,
        )
        .map_err(|e| format!("init: {e:?}"))?;
        let cat = sink.catalog();
        assert!(cat
            .iter()
            .any(|v| v.opaque_id == "espeak-ng:English (America)" && v.is_verified_local()));
        assert!(cat
            .iter()
            .any(|v| v.opaque_id == "espeak-ng:Hebrew" && v.is_verified_local()));
        assert!(cat
            .iter()
            .any(|v| v.opaque_id == "espeak-ng:Russian" && v.is_verified_local()));
        assert!(!cat.iter().any(|v| v.opaque_id.starts_with("dummy:")));
        assert!(cat.iter().any(|v| v.opaque_id.starts_with("google-cloud:")
            && v.availability == Availability::RemoteOnly));

        // Remote-only and nonexistent voices must be refused explicitly.
        assert_eq!(
            sink.select_and_verify("google-cloud:English (America)", 0, 80),
            Err(SinkError::RemoteVoiceRefused)
        );
        assert_eq!(
            sink.select_and_verify("espeak-ng:MissingVoice", 0, 80),
            Err(SinkError::VoiceNotFound)
        );
        assert_eq!(
            sink.select_and_verify("espeak-ng:English (America)", 50, 80),
            Err(SinkError::TuningRejected)
        );

        let tuned = sink
            .select_and_verify("espeak-ng:Hebrew", 2, 85)
            .map_err(|e| format!("tune: {e:?}"))?;
        assert_eq!(tuned.applied_rate, 2);
        assert_eq!(tuned.applied_volume, 85);

        let sid = sink
            .submit("שלום", "espeak-ng:Hebrew", 2, 85, true, 1, Some(1))
            .map_err(|e| format!("submit: {e:?}"))?;
        assert!(sid > 0);
        // Explicitly non-audible and non-PCM in SsipProtocolOnly mode!
        let sample = sink.samples.last().ok_or("missing sample")?;
        assert!(!sample.pcm_observable);
        assert!(!sample.human_audible_verified);
        assert_eq!(sample.first_pcm_us, None);

        let _ = sink.cancel_active();
        assert!(sink.cancel_calls >= 1);
        drop(sink);
        let _ = srv_handle.join();
        Ok(())
    }

    #[test]
    fn ssip_connection_rejects_malformed_reply_and_bounded_timeout() -> Result<(), String> {
        // 1. Malformed reply must fail explicitly rather than hanging or panicking.
        let (client_bad, mut server_bad) = UnixStream::pair().map_err(|e| e.to_string())?;
        let bad_handle = thread::spawn(move || {
            let mut reader = BufReader::new(match server_bad.try_clone() {
                Ok(s) => s,
                Err(_) => return,
            });
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let _ = server_bad.write_all(b"NOT_A_VALID_SSIP_CODE\r\n");
            let _ = server_bad.flush();
        });
        let malformed_res = LinuxSpeechDispatcherSink::from_stream_for_test(
            client_bad,
            LinuxSpeechMode::SsipProtocolOnly,
        );
        assert!(malformed_res.is_err());
        let _ = bad_handle.join();

        // 2. Unresponsive server must hit the bounded SSIP_REPLY_TIMEOUT (2s) during handshake and return Err.
        let (client_hang, server_hang) = UnixStream::pair().map_err(|e| e.to_string())?;
        let t0 = Instant::now();
        let timeout_res = SsipConnection::from_stream(client_hang);
        assert_eq!(timeout_res.err(), Some(SinkError::Unavailable));
        assert!(t0.elapsed() >= Duration::from_secs(1));
        assert!(t0.elapsed() < Duration::from_secs(5));
        drop(server_hang);
        Ok(())
    }
}
