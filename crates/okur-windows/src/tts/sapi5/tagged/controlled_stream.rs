//! Disposable explicit file-output route for the private native fixture.
//! This is not an audio endpoint fallback, general output or acoustic proof.
use super::{failure, Sapi5Engine, TtsError};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{IUnknown, Interface, PCWSTR},
    Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        Media::{
            Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX},
            Speech::{
                ISpStream, SpStream, SPEI_END_INPUT_STREAM, SPEI_START_INPUT_STREAM, SPEVENT,
                SPFM_CREATE_ALWAYS, SPF_ASYNC, SPF_IS_NOT_XML, SPRS_DONE, SPVOICESTATUS,
            },
        },
        System::{
            Com::{CoCreateInstance, CLSCTX_ALL, STREAM_SEEK_CUR},
            Threading::WaitForSingleObject,
        },
    },
};

const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

pub(super) fn stage(operation: &str, error: impl std::fmt::Display) -> TtsError {
    failure(format!("{operation}: {error}"))
}

/// The actual current default endpoint and original SAPI output queries
/// are independent diagnostics. Neither an HRESULT alone nor an existing
/// endpoint proves audible output or selected route usability.
pub(super) fn diagnose_endpoint(engine: &Sapi5Engine) {
    unsafe {
        let endpoint =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .and_then(|enumerator| enumerator.GetDefaultAudioEndpoint(eRender, eConsole));
        match endpoint {
            Ok(device) => match device.GetState() {
                Ok(state) => eprintln!(
                    "SAPI endpoint diagnostic: GetDefaultAudioEndpoint=ok state={}",
                    state.0
                ),
                Err(e) => eprintln!("SAPI endpoint diagnostic: IMMDevice::GetState failed: {e}"),
            },
            Err(e) => {
                eprintln!("SAPI endpoint diagnostic: default render endpoint query failed: {e}")
            }
        }
        match engine.voice.GetOutputStream() {
            Ok(_) => eprintln!("SAPI endpoint diagnostic: original ISpVoice::GetOutputStream=ok; playback untested"),
            Err(e) => eprintln!("SAPI endpoint diagnostic: original ISpVoice::GetOutputStream failed: {e}"),
        }
    }
}

struct PrivateFile {
    directory: PathBuf,
    path: PathBuf,
}
impl PrivateFile {
    fn new() -> Result<Self, TtsError> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| stage("controlled file clock", e))?
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("AllAloud-reading-{}-{nonce}", std::process::id()));
        fs::create_dir(&directory)
            .map_err(|e| stage("create private fixture output directory", e))?;
        let path = directory.join("synthetic.wav");
        Ok(Self { directory, path })
    }
}
impl Drop for PrivateFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.directory);
    }
}

pub(crate) struct ControlledStream {
    stream: ISpStream,
    file: PrivateFile,
}

impl ControlledStream {
    pub(super) fn open(engine: &Sapi5Engine) -> Result<Self, TtsError> {
        let file = PrivateFile::new()?;
        let filename: Vec<u16> = file
            .path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let wave_id = windows::core::GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
        let wave = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: 24_000,
            nAvgBytesPerSec: 48_000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // Same documented SAPI BindToFile route as the independently
        // qualified Sapi5Engine::render_sample, on this exact voice.
        let stream: ISpStream = unsafe {
            let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL)
                .map_err(|e| stage("CoCreateInstance(SpStream)", e))?;
            stream
                .BindToFile(
                    PCWSTR(filename.as_ptr()),
                    SPFM_CREATE_ALWAYS,
                    Some(&wave_id),
                    Some(&wave),
                    // BindToFile has a separate native event-interest
                    // argument. The plain sample render deliberately
                    // uses zero; this tagged route must request events
                    // from both the destination and the voice.
                    super::INTEREST,
                )
                .map_err(|e| stage("ISpStream::BindToFile", e))?;
            engine
                .voice
                .SetOutput(&stream, false)
                .map_err(|e| stage("ISpVoice::SetOutput(controlled PCM)", e))?;
            stream
        };
        let route = Self { stream, file };
        route.check_selected(engine)?;
        Ok(route)
    }

    pub(super) fn identity(&self) -> Result<usize, TtsError> {
        let identity = self
            .stream
            .cast::<IUnknown>()
            .map_err(|e| stage("controlled stream IUnknown", e))?;
        Ok(identity.as_raw() as usize)
    }

    fn check_selected(&self, engine: &Sapi5Engine) -> Result<(), TtsError> {
        check_current(engine, self.identity()?)
    }

    /// Read the actual stream position only after native completion.
    /// A fixed stream extent is not a speech callback or audio onset.
    pub(super) fn position(&self) -> Result<u64, TtsError> {
        let mut position = 0u64;
        unsafe { self.stream.Seek(0, STREAM_SEEK_CUR, Some(&mut position)) }
            .map_err(|e| stage("ISpStream::Seek(current)", e))?;
        if position > MAX_FILE_BYTES {
            return Err(failure("controlled PCM exceeds existing diagnostic limit"));
        }
        Ok(position)
    }

    /// On the same explicitly bound route, before C1/W2 attachment,
    /// obtain independent actual start, end, completion and data growth.
    /// No W2 tag is fabricated for this separate fixture-only probe.
    pub(super) fn probe(engine: &Sapi5Engine, controlled: Option<&Self>) -> Result<u32, TtsError> {
        Self::probe_while(engine, controlled, &|| true, &mut false)
    }

    // The settings-only worker checks the original session stop at the
    // actual invocation and while observing the exact private probe.
    // 'attempted' is set before entering Speak, even if HRESULT is negative.
    pub(super) fn probe_while(
        engine: &Sapi5Engine,
        controlled: Option<&Self>,
        current: &dyn Fn() -> bool,
        attempted: &mut bool,
    ) -> Result<u32, TtsError> {
        if !current() {
            return Err(failure("original route probe retired before preparation"));
        }
        let before = controlled.map(Self::position).transpose()?;
        let text: Vec<u16> = "AllAloud synthetic speech route probe."
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut stream = 0u32;
        if !current() {
            return Err(failure("original route probe retired before invocation"));
        }
        *attempted = true;
        unsafe {
            engine.voice.Speak(
                PCWSTR(text.as_ptr()),
                (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32,
                Some(&mut stream),
            )
        }
        .map_err(|e| stage("ISpVoice::Speak(route probe)", e))?;
        Self::observe_probe_while(engine, controlled, stream, before, current)
    }

    /// Isolated serial render diagnostic only; never a synthetic playback receipt.
    #[cfg(test)]
    pub(super) fn observe_probe(
        engine: &Sapi5Engine,
        controlled: Option<&Self>,
        stream: u32,
        before: Option<u64>,
    ) -> Result<u32, TtsError> {
        Self::observe_probe_while(engine, controlled, stream, before, &|| true)
    }

    fn observe_probe_while(
        engine: &Sapi5Engine,
        controlled: Option<&Self>,
        stream: u32,
        before: Option<u64>,
        current: &dyn Fn() -> bool,
    ) -> Result<u32, TtsError> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let (mut started, mut ended) = (false, false);
        let notify = unsafe { engine.voice.GetNotifyEventHandle() };
        if notify.is_invalid() {
            return Err(failure("route probe notification handle unavailable"));
        }
        let mut notifications = 0u32;
        let mut maximum_queued = 0u32;
        loop {
            if !current() {
                return Err(failure("original route probe retired during observation"));
            }
            let info = super::event_source_info(engine)?;
            maximum_queued = maximum_queued.max(info.ulCount);
            if Instant::now() >= deadline {
                let mut status = SPVOICESTATUS::default();
                let query = unsafe { engine.voice.GetStatus(&mut status, std::ptr::null_mut()) };
                let done = unsafe { WaitForSingleObject(engine.voice.SpeakCompleteEvent(), 0) };
                let position = controlled.map(Self::position).transpose();
                return Err(failure(format!(
                    "SAPI route probe deadline: started={started} ended={ended} stream={stream} status={query:?} native_result={:?} running={} queued={} done={done:?} before={before:?} position={position:?} notify_signals={notifications} maximum_queued={maximum_queued}",
                    status.hrLastResult, status.dwRunningState, status.ulLastStreamQueued
                )));
            }
            let mut event = SPEVENT::default();
            let mut fetched = 0;
            unsafe { engine.voice.GetEvents(1, &mut event, &mut fetched) }
                .map_err(|e| stage("ISpVoice::GetEvents(route probe)", e))?;
            if fetched != 0 {
                let kind = super::event_kind(&event, fetched)?;
                eprintln!(
                    "SAPI route probe native event: kind={kind} stream={} offset={}",
                    event.ulStreamNum, event.ullAudioStreamOffset
                );
                if event.ulStreamNum != stream {
                    return Err(failure("route probe foreign stream"));
                }
                if kind == SPEI_START_INPUT_STREAM.0 && !started && !ended {
                    started = true;
                } else if kind == SPEI_END_INPUT_STREAM.0 && started && !ended {
                    ended = true;
                } else {
                    return Err(failure("route probe unexpected event order"));
                }
                continue;
            }
            let done = unsafe { WaitForSingleObject(engine.voice.SpeakCompleteEvent(), 0) };
            if done == WAIT_OBJECT_0 && started && ended {
                let mut status = SPVOICESTATUS::default();
                unsafe { engine.voice.GetStatus(&mut status, std::ptr::null_mut()) }
                    .map_err(|e| stage("ISpVoice::GetStatus(route probe)", e))?;
                status
                    .hrLastResult
                    .ok()
                    .map_err(|e| stage("SAPI route probe native result", e))?;
                if status.ulLastStreamQueued == stream
                    && status.dwRunningState == SPRS_DONE.0 as u32
                {
                    if stream == 0 {
                        return Err(failure("route probe stream identity absent"));
                    }
                    match (before, controlled.map(Self::position).transpose()?) {
                        (Some(before), Some(after)) if after > before => {
                            eprintln!("SAPI controlled route probe: exact START/END and completed stream; bytes_delta={}", after - before);
                        }
                        (None, None) => {
                            eprintln!("SAPI endpoint route probe: actual original START/END and completed stream; no acoustic claim");
                        }
                        _ => return Err(failure("route probe produced no PCM extent")),
                    }
                    if !current() {
                        return Err(failure("original route probe retired before receipt"));
                    }
                    return Ok(stream);
                }
            } else if done != WAIT_TIMEOUT && done != WAIT_OBJECT_0 {
                return Err(failure("route probe completion handle failed"));
            }
            let signal = unsafe { WaitForSingleObject(notify, 2) };
            if signal == WAIT_OBJECT_0 {
                notifications = notifications.saturating_add(1);
            } else if signal != WAIT_TIMEOUT {
                return Err(failure("SAPI route probe notification wait failed"));
            }
        }
    }

    /// Voice has already been destroyed on its original MTA. Seal the
    /// actual WAV and scan PCM in bounded chunks; do not retain samples.
    pub(crate) fn finish(self) -> Result<(), TtsError> {
        unsafe { self.stream.Close() }.map_err(|e| stage("ISpStream::Close", e))?;
        drop(self.stream);
        let bytes = check_pcm(&self.file.path)?;
        fs::remove_file(&self.file.path).map_err(|e| stage("remove private PCM file", e))?;
        fs::remove_dir(&self.file.directory)
            .map_err(|e| stage("remove private PCM directory", e))?;
        eprintln!("SAPI controlled native PCM drained: bytes={bytes}, non-silent PCM16, no acoustic claim");
        Ok(())
    }
}

pub(super) fn check_current(engine: &Sapi5Engine, expected: usize) -> Result<(), TtsError> {
    let output = unsafe { engine.voice.GetOutputStream() }
        .map_err(|e| stage("ISpVoice::GetOutputStream(controlled PCM)", e))?;
    let identity = output
        .cast::<IUnknown>()
        .map_err(|e| stage("output IUnknown", e))?;
    if identity.as_raw() as usize != expected {
        return Err(failure(
            "selected output is not the original controlled stream",
        ));
    }
    Ok(())
}

pub(super) fn current_position(engine: &Sapi5Engine, expected: usize) -> Result<u64, TtsError> {
    let output = unsafe { engine.voice.GetOutputStream() }
        .map_err(|e| stage("ISpVoice::GetOutputStream(position)", e))?;
    let identity = output
        .cast::<IUnknown>()
        .map_err(|e| stage("output IUnknown", e))?;
    if identity.as_raw() as usize != expected {
        return Err(failure("selected output changed"));
    }
    let mut position = 0u64;
    unsafe { output.Seek(0, STREAM_SEEK_CUR, Some(&mut position)) }
        .map_err(|e| stage("selected ISpStreamFormat::Seek(current)", e))?;
    if position > MAX_FILE_BYTES {
        return Err(failure("controlled PCM exceeds existing diagnostic limit"));
    }
    Ok(position)
}

fn check_pcm(path: &std::path::Path) -> Result<u64, TtsError> {
    let mut file = fs::File::open(path).map_err(|e| stage("open sealed PCM", e))?;
    let length = file
        .metadata()
        .map_err(|e| stage("sealed PCM length", e))?
        .len();
    if !(44..=MAX_FILE_BYTES).contains(&length) {
        return Err(failure("invalid sealed PCM extent"));
    }
    let mut header = [0u8; 12];
    file.read_exact(&mut header)
        .map_err(|e| stage("RIFF header", e))?;
    let [r, i, f1, f2, _, _, _, _, w, a, v, e] = header;
    if [r, i, f1, f2] != *b"RIFF" || [w, a, v, e] != *b"WAVE" {
        return Err(failure("invalid RIFF WAVE"));
    }
    let mut position = 12u64;
    let mut format_ok = false;
    while position.checked_add(8).is_some_and(|end| end <= length) {
        let mut chunk = [0u8; 8];
        file.read_exact(&mut chunk)
            .map_err(|e| stage("PCM chunk", e))?;
        let [a, b, c, d, n0, n1, n2, n3] = chunk;
        let size = u64::from(u32::from_le_bytes([n0, n1, n2, n3]));
        let end = position
            .checked_add(8)
            .and_then(|p| p.checked_add(size + (size & 1)))
            .filter(|end| *end <= length)
            .ok_or_else(|| failure("invalid WAV chunk extent"))?;
        match [a, b, c, d] {
            [b'f', b'm', b't', b' '] if size >= 16 => {
                let mut fmt = [0u8; 16];
                file.read_exact(&mut fmt)
                    .map_err(|e| stage("PCM format", e))?;
                let [t0, t1, c0, c1, s0, s1, s2, s3, _, _, _, _, a0, a1, b0, b1] = fmt;
                format_ok = u16::from_le_bytes([t0, t1]) == 1
                    && u16::from_le_bytes([c0, c1]) == 1
                    && u32::from_le_bytes([s0, s1, s2, s3]) == 24_000
                    && u16::from_le_bytes([a0, a1]) == 2
                    && u16::from_le_bytes([b0, b1]) == 16;
            }
            [b'd', b'a', b't', b'a'] if format_ok && size > 0 && size.is_multiple_of(2) => {
                let mut left = size;
                let mut non_silent = false;
                let mut buffer = [0u8; 4096];
                while left > 0 {
                    let count = usize::try_from(left.min(buffer.len() as u64)).map_err(failure)?;
                    let part = buffer
                        .get_mut(..count)
                        .ok_or_else(|| failure("PCM scan bounds"))?;
                    file.read_exact(part).map_err(|e| stage("PCM samples", e))?;
                    non_silent |= part
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .any(|sample| i16::from_le_bytes(*sample).unsigned_abs() > 64);
                    left -= count as u64;
                }
                return if non_silent {
                    Ok(size)
                } else {
                    Err(failure("sealed stream has no non-silent PCM"))
                };
            }
            _ => {}
        }
        file.seek(SeekFrom::Start(end))
            .map_err(|e| stage("skip WAV chunk", e))?;
        position = end;
    }
    Err(failure("sealed stream missing valid PCM data"))
}
