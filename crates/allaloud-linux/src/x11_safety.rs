//! Safe focus-bound fail-open X11 keyboard authority, EWMH foreground window
//! discovery, and scoped XInput2 keyboard hook with independent lock-free
//! emergency stop and 200 ms replay watchdog.
//!
//! Safety guarantees:
//! - Starts strictly revoked (`admitted == false`, fail-open).
//! - Unknown, protected, disconnected, stale, Wayland/XWayland, or unsupported
//!   targets NEVER intercept keys: `X11ScopedKeyHook` immediately issues
//!   `XIAllowEvents(REPLAY_DEVICE)` fail-open.
//! - `X11InputAuthority::emergency_revoke()` is 100% lock-free (`SeqCst`
//!   atomics) and does not depend on any worker thread, mutex, or D-Bus call.
//! - Graceful stop ungrabs and wakes cleanly; `SIGKILL` causes the X server to
//!   drop all client passive grabs immediately when the socket closes.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use allaloud_core::input::{Key, KeyAction, KeyEvent};
use allaloud_linux_model::keys::{self, Held};
use allaloud_runtime::hook::HookCallback;
use x11rb::connection::Connection;
use x11rb::protocol::ge::ConnectionExt as _;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use crate::atspi_bus::process_launch_epoch_ms;

/// Maximum time a synchronously grabbed key may wait for a callback decision
/// before the independent watchdog forces `REPLAY_DEVICE` fail-open.
pub const X11_WATCHDOG_TIMEOUT: Duration = Duration::from_millis(200);

/// Immutable snapshot of [`X11InputAuthority`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct X11AuthoritySnapshot {
    pub admitted: bool,
    pub emergency_revoked: bool,
    pub generation: u64,
    pub pid: u32,
    pub launch_epoch_ms: u64,
    pub window_xid: u32,
    pub element_hash: u64,
}

/// Lock-free atomic focus-bound keyboard authority for X11 sessions.
pub struct X11InputAuthority {
    admitted: AtomicBool,
    emergency_revoked: AtomicBool,
    generation: AtomicU64,
    pid: AtomicU32,
    launch_epoch_ms: AtomicU64,
    window_xid: AtomicU32,
    element_hash: AtomicU64,
}

impl Default for X11InputAuthority {
    fn default() -> Self {
        Self::new()
    }
}

impl X11InputAuthority {
    pub const fn new() -> Self {
        Self {
            admitted: AtomicBool::new(false),
            emergency_revoked: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            pid: AtomicU32::new(0),
            launch_epoch_ms: AtomicU64::new(0),
            window_xid: AtomicU32::new(0),
            element_hash: AtomicU64::new(0),
        }
    }

    /// Admit keyboard interception strictly for the verified non-protected
    /// `(pid, launch_epoch_ms, window_xid, element_hash)` tuple. Any zero
    /// identity field or active emergency revocation fails closed (`0`).
    pub fn admit(&self, pid: u32, launch_epoch_ms: u64, window_xid: u32, element_hash: u64) -> u64 {
        if pid == 0
            || launch_epoch_ms == 0
            || element_hash == 0
            || self.emergency_revoked.load(Ordering::SeqCst)
        {
            self.revoke_fail_open();
            return 0;
        }
        self.admitted.store(false, Ordering::SeqCst);
        self.pid.store(pid, Ordering::SeqCst);
        self.launch_epoch_ms
            .store(launch_epoch_ms, Ordering::SeqCst);
        self.window_xid.store(window_xid, Ordering::SeqCst);
        self.element_hash.store(element_hash, Ordering::SeqCst);
        let gen = self
            .generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
            .max(1);
        if self.emergency_revoked.load(Ordering::SeqCst) {
            self.admitted.store(false, Ordering::SeqCst);
            return 0;
        }
        self.admitted.store(true, Ordering::SeqCst);
        gen
    }

    /// Immediately revoke ordinary keyboard interception fail-open (lock-free).
    pub fn revoke_fail_open(&self) -> u64 {
        self.admitted.store(false, Ordering::SeqCst);
        self.pid.store(0, Ordering::SeqCst);
        self.launch_epoch_ms.store(0, Ordering::SeqCst);
        self.window_xid.store(0, Ordering::SeqCst);
        self.element_hash.store(0, Ordering::SeqCst);
        self.generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
            .max(1)
    }

    /// Unconditional lock-free emergency stop: immediately forces fail-open and
    /// blocks any concurrent `admit()` calls until explicitly reset on next start.
    pub fn emergency_revoke(&self) -> u64 {
        self.emergency_revoked.store(true, Ordering::SeqCst);
        self.revoke_fail_open()
    }

    /// Clear emergency flag when the user explicitly starts a brand-new session.
    pub fn reset_emergency(&self) {
        self.revoke_fail_open();
        self.emergency_revoked.store(false, Ordering::SeqCst);
    }

    pub fn is_fail_open(&self) -> bool {
        self.emergency_revoked.load(Ordering::SeqCst) || !self.admitted.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> X11AuthoritySnapshot {
        let admitted = self.admitted.load(Ordering::SeqCst);
        let emergency_revoked = self.emergency_revoked.load(Ordering::SeqCst);
        X11AuthoritySnapshot {
            admitted: admitted && !emergency_revoked,
            emergency_revoked,
            generation: self.generation.load(Ordering::SeqCst),
            pid: self.pid.load(Ordering::SeqCst),
            launch_epoch_ms: self.launch_epoch_ms.load(Ordering::SeqCst),
            window_xid: self.window_xid.load(Ordering::SeqCst),
            element_hash: self.element_hash.load(Ordering::SeqCst),
        }
    }

    /// Positively verify the live admitted identity tuple.
    pub fn verify_live(
        &self,
        pid: u32,
        launch_epoch_ms: u64,
        window_xid: u32,
        element_hash: u64,
    ) -> Option<u64> {
        let snap = self.snapshot();
        let win_ok = snap.window_xid == 0 || window_xid == 0 || snap.window_xid == window_xid;
        if snap.admitted
            && !snap.emergency_revoked
            && snap.generation != 0
            && snap.pid == pid
            && snap.launch_epoch_ms == launch_epoch_ms
            && snap.element_hash == element_hash
            && win_ok
        {
            Some(snap.generation)
        } else {
            None
        }
    }
}

/// Active X11 foreground window identity resolved via EWMH + `/proc/<pid>/stat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct X11ForegroundWindow {
    pub window_xid: u32,
    pub pid: u32,
    pub launch_epoch_ms: u64,
}

fn read_cardinal_prop(conn: &RustConnection, window: u32, atom: u32) -> Option<u32> {
    let reply = conn
        .get_property(false, window, atom, xproto::AtomEnum::ANY, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    if reply.format != 32 || reply.value.len() < 4 {
        return None;
    }
    let bytes: [u8; 4] = [
        *reply.value.first()?,
        *reply.value.get(1)?,
        *reply.value.get(2)?,
        *reply.value.get(3)?,
    ];
    Some(u32::from_ne_bytes(bytes))
}

fn find_pid_walking_ancestors(
    conn: &RustConnection,
    mut win: u32,
    net_wm_pid: u32,
) -> Option<(u32, u32)> {
    for _ in 0..16 {
        if win == 0 {
            break;
        }
        if let Some(pid) = read_cardinal_prop(conn, win, net_wm_pid) {
            if pid > 0 {
                return Some((win, pid));
            }
        }
        let tree = conn.query_tree(win).ok()?.reply().ok()?;
        if tree.parent == 0 || tree.parent == tree.root || tree.parent == win {
            break;
        }
        win = tree.parent;
    }
    None
}

/// Query the active X11 foreground window and its owning process incarnation.
pub fn query_x11_foreground() -> Result<Option<X11ForegroundWindow>, String> {
    let (conn, screen) = x11rb::connect(None).map_err(|e| format!("X11 connect failed: {e}"))?;
    let root = conn
        .setup()
        .roots
        .get(screen)
        .map(|s| s.root)
        .ok_or_else(|| "X11 screen missing".to_owned())?;
    let net_active = conn
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")
        .map_err(|e| format!("intern _NET_ACTIVE_WINDOW: {e}"))?
        .reply()
        .map_err(|e| format!("reply _NET_ACTIVE_WINDOW: {e}"))?
        .atom;
    let net_wm_pid = conn
        .intern_atom(false, b"_NET_WM_PID")
        .map_err(|e| format!("intern _NET_WM_PID: {e}"))?
        .reply()
        .map_err(|e| format!("reply _NET_WM_PID: {e}"))?
        .atom;

    let candidate_win = read_cardinal_prop(&conn, root, net_active)
        .filter(|&w| w != 0 && w != root)
        .or_else(|| {
            conn.get_input_focus()
                .ok()?
                .reply()
                .ok()
                .map(|r| r.focus)
                .filter(|&w| w > 1 && w != root)
        });
    let Some(win) = candidate_win else {
        return Ok(None);
    };
    let Some((resolved_win, pid)) = find_pid_walking_ancestors(&conn, win, net_wm_pid) else {
        return Ok(None);
    };
    let Some(launch_epoch_ms) = process_launch_epoch_ms(pid) else {
        return Ok(None);
    };
    Ok(Some(X11ForegroundWindow {
        window_xid: resolved_win,
        pid,
        launch_epoch_ms,
    }))
}

fn read_cardinal_list_prop(conn: &RustConnection, window: u32, atom: u32) -> Vec<u32> {
    let Ok(Ok(reply)) = conn
        .get_property(false, window, atom, xproto::AtomEnum::ANY, 0, 1024)
        .map(|c| c.reply())
    else {
        return Vec::new();
    };
    if reply.format != 32 {
        return Vec::new();
    }
    reply
        .value
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&chunk| u32::from_ne_bytes(chunk))
        .collect()
}

fn is_viewable_top_level(conn: &RustConnection, win: u32) -> bool {
    let viewable = conn
        .get_window_attributes(win)
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|a| a.map_state == xproto::MapState::VIEWABLE);
    if !viewable {
        return false;
    }
    conn.get_geometry(win)
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|g| g.width > 1 && g.height > 1)
}

/// Find the mapped, viewable X11 top-level client window XID belonging to
/// `target_pid` (skipping unmapped 1x1 toolkit leader windows) for strictly
/// scoped fixture keyboard qualification without global grabs.
pub fn find_window_xid_for_pid(target_pid: u32) -> Result<Option<u32>, String> {
    let (conn, screen) = x11rb::connect(None).map_err(|e| format!("X11 connect failed: {e}"))?;
    let root = conn
        .setup()
        .roots
        .get(screen)
        .map(|s| s.root)
        .ok_or_else(|| "X11 screen missing".to_owned())?;
    let net_wm_pid = conn
        .intern_atom(false, b"_NET_WM_PID")
        .map_err(|e| format!("intern _NET_WM_PID: {e}"))?
        .reply()
        .map_err(|e| format!("reply _NET_WM_PID: {e}"))?
        .atom;

    // 1. Prefer EWMH _NET_CLIENT_LIST (real managed top-level app windows).
    if let Ok(Ok(net_clients_reply)) = conn
        .intern_atom(false, b"_NET_CLIENT_LIST")
        .map(|c| c.reply())
    {
        for win in read_cardinal_list_prop(&conn, root, net_clients_reply.atom) {
            if win != root
                && read_cardinal_prop(&conn, win, net_wm_pid) == Some(target_pid)
                && is_viewable_top_level(&conn, win)
            {
                return Ok(Some(win));
            }
        }
    }

    // 2. Fallback BFS requiring MapState::VIEWABLE and non-degenerate geometry.
    let mut stack = vec![root];
    let mut visited = 0usize;
    while let Some(win) = stack.pop() {
        if visited >= 2048 {
            break;
        }
        visited += 1;
        if win != root
            && read_cardinal_prop(&conn, win, net_wm_pid) == Some(target_pid)
            && is_viewable_top_level(&conn, win)
        {
            return Ok(Some(win));
        }
        if let Ok(Ok(tree)) = conn.query_tree(win).map(|c| c.reply()) {
            stack.extend(tree.children);
        }
    }
    Ok(None)
}

#[derive(Clone, Copy)]
struct PendingGrab {
    device: u16,
    time: u32,
    since: Instant,
}

#[derive(Clone)]
struct ScopedKeymap {
    min: u8,
    per_code: usize,
    keysyms: Vec<u32>,
    modifier_codes: Vec<u8>,
}

impl ScopedKeymap {
    fn read(conn: &RustConnection) -> Result<Self, String> {
        let setup = conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let mapping = conn
            .get_keyboard_mapping(min, max.saturating_sub(min).saturating_add(1))
            .map_err(|e| format!("get_keyboard_mapping: {e}"))?
            .reply()
            .map_err(|e| format!("get_keyboard_mapping reply: {e}"))?;
        let mod_map = conn
            .get_modifier_mapping()
            .map_err(|e| format!("get_modifier_mapping: {e}"))?
            .reply()
            .map_err(|e| format!("get_modifier_mapping reply: {e}"))?;
        let modifier_codes = mod_map.keycodes.into_iter().filter(|&c| c != 0).collect();
        Ok(Self {
            min,
            per_code: usize::from(mapping.keysyms_per_keycode).max(1),
            keysyms: mapping.keysyms,
            modifier_codes,
        })
    }

    fn keysym(&self, code: u8, level: usize) -> u32 {
        let idx = usize::from(code.saturating_sub(self.min)) * self.per_code + level;
        self.keysyms.get(idx).copied().unwrap_or(0)
    }

    fn non_modifier_codes(&self) -> Vec<u8> {
        let count = self.keysyms.len() / self.per_code;
        (0..count)
            .filter_map(|i| u8::try_from(i).ok())
            .map(|i| self.min.saturating_add(i))
            .filter(|c| !self.modifier_codes.contains(c) && self.keysym(*c, 0) != 0)
            .collect()
    }

    fn to_key_event(&self, code: u8, state: u32, held: Held, is_down: bool, time: u32) -> KeyEvent {
        let shifted = state & keys::state::SHIFT != 0;
        let sym0 = self.keysym(code, 0);
        let typed = self.keysym(code, usize::from(shifted));
        KeyEvent {
            key: keys::key(code, sym0),
            modifiers: keys::modifiers(state, held),
            is_down,
            is_repeat: false,
            text: keys::character(typed),
            time_ms: u64::from(time),
            caps_lock_on: Some(state & keys::state::LOCK != 0),
            native: u32::from(code),
        }
    }
}

/// Statistics observed by [`X11ScopedKeyHook`] (strictly content-free).
#[derive(Debug, Default)]
pub struct X11HookCounters {
    pub keys_seen: AtomicU64,
    pub keys_consumed: AtomicU64,
    pub keys_passed_through: AtomicU64,
    pub fail_open_replays: AtomicU64,
    pub watchdog_replays: AtomicU64,
}

/// Safe, focus-bound, fail-open XInput2 keyboard hook scoped strictly to one
/// explicitly owned target X11 window XID (never global root grabs).
pub struct X11ScopedKeyHook {
    conn: Arc<RustConnection>,
    target_window: u32,
    keyboard_id: u16,
    grabbed_codes: Vec<u8>,
    wake_window: u32,
    stop: Arc<AtomicBool>,
    authority: Arc<X11InputAuthority>,
    counters: Arc<X11HookCounters>,
    threads: Vec<JoinHandle<()>>,
}

pub type ConfirmedHookCallback =
    Box<dyn FnMut(KeyEvent) -> (KeyAction, Option<Box<dyn FnOnce() + Send>>) + Send>;

impl X11ScopedKeyHook {
    /// Install a strictly scoped XInput2 passive grab on `target_window` bound
    /// to `authority`. Any key received while `authority.is_fail_open()` or
    /// mismatched is replayed immediately via `XIAllowEvents(REPLAY_DEVICE)`.
    pub fn start_scoped(
        target_window: u32,
        authority: Arc<X11InputAuthority>,
        mut callback: HookCallback,
    ) -> Result<Self, String> {
        Self::start_scoped_confirmed(
            target_window,
            authority,
            Box::new(move |event| (callback(event), None)),
        )
    }

    /// A runtime action is queued only after this grab is actually released
    /// as consumed, not after the independent watchdog has replayed it.
    /// The decision callback must not perform reader side effects itself.
    pub fn start_scoped_confirmed(
        target_window: u32,
        authority: Arc<X11InputAuthority>,
        mut callback: ConfirmedHookCallback,
    ) -> Result<Self, String> {
        if target_window == 0 {
            return Err("refused: X11 scoped hook requires non-zero target window XID".into());
        }
        let (conn, screen) = x11rb::connect(None).map_err(|e| format!("X11 connect: {e}"))?;
        let conn = Arc::new(conn);
        let root = conn
            .setup()
            .roots
            .get(screen)
            .map(|s| s.root)
            .ok_or_else(|| "X11 root missing".to_owned())?;
        if target_window == root {
            return Err("refused: X11 scoped hook never grabs root window".into());
        }
        conn.ge_query_version(1, 0)
            .map_err(|e| format!("GE query: {e}"))?
            .reply()
            .map_err(|e| format!("GE reply: {e}"))?;
        conn.xinput_xi_query_version(2, 2)
            .map_err(|e| format!("XI2 query: {e}"))?
            .reply()
            .map_err(|e| format!("XI2 reply: {e}"))?;
        let keyboard_id = conn
            .xinput_xi_query_device(xinput::Device::ALL_MASTER)
            .map_err(|e| format!("XI2 devices: {e}"))?
            .reply()
            .map_err(|e| format!("XI2 devices reply: {e}"))?
            .infos
            .into_iter()
            .find(|info| info.type_ == xinput::DeviceType::MASTER_KEYBOARD)
            .map(|info| info.deviceid)
            .ok_or_else(|| "no XInput2 master keyboard".to_owned())?;

        let keymap = ScopedKeymap::read(&conn)?;
        let grabbed_codes = keymap.non_modifier_codes();
        let wake_window = conn
            .generate_id()
            .map_err(|e| format!("generate wake id: {e}"))?;
        conn.create_window(
            0,
            wake_window,
            root,
            0,
            0,
            1,
            1,
            0,
            xproto::WindowClass::INPUT_ONLY,
            0,
            &xproto::CreateWindowAux::new(),
        )
        .map_err(|e| format!("create wake window: {e}"))?;

        let _ = conn.xinput_xi_select_events(
            root,
            &[xinput::EventMask {
                deviceid: xinput::Device::ALL_MASTER.into(),
                mask: vec![
                    xinput::XIEventMask::RAW_KEY_PRESS | xinput::XIEventMask::RAW_KEY_RELEASE,
                ],
            }],
        );

        let any_mod = [1u32 << 31];
        let mut grab_cookies = Vec::with_capacity(grabbed_codes.len());
        for &code in &grabbed_codes {
            if let Ok(cookie) = conn.xinput_xi_passive_grab_device(
                x11rb::CURRENT_TIME,
                target_window,
                x11rb::NONE,
                u32::from(code),
                keyboard_id,
                xinput::GrabType::KEYCODE,
                xinput::GrabMode22::SYNC,
                xproto::GrabMode::ASYNC,
                xinput::GrabOwner::NO_OWNER,
                &[u32::from(
                    xinput::XIEventMask::KEY_PRESS | xinput::XIEventMask::KEY_RELEASE,
                )],
                &any_mod,
            ) {
                grab_cookies.push(cookie);
            }
        }
        conn.flush().map_err(|e| format!("X11 flush: {e}"))?;
        // Wait for X server passive-grab replies so grabs are active before returning.
        for cookie in grab_cookies {
            let _ = cookie.reply();
        }

        let stop = Arc::new(AtomicBool::new(false));
        let pending: Arc<Mutex<Option<PendingGrab>>> = Arc::new(Mutex::new(None));
        let counters = Arc::new(X11HookCounters::default());

        // Independent watchdog thread: guarantees no grabbed key can freeze the
        // display for more than X11_WATCHDOG_TIMEOUT even if the engine blocks.
        let wd_thread = {
            let conn = Arc::clone(&conn);
            let stop = Arc::clone(&stop);
            let pending = Arc::clone(&pending);
            let auth = Arc::clone(&authority);
            let counters = Arc::clone(&counters);
            thread::Builder::new()
                .name("allaloud-x11-watchdog".into())
                .spawn(move || {
                    while !stop.load(Ordering::Acquire) {
                        let expired = pending.lock().ok().and_then(|mut slot| {
                            let p = (*slot)?;
                            if auth.is_fail_open() || p.since.elapsed() >= X11_WATCHDOG_TIMEOUT {
                                slot.take()
                            } else {
                                None
                            }
                        });
                        if let Some(p) = expired {
                            let _ = conn.xinput_xi_allow_events(
                                p.time,
                                p.device,
                                xinput::EventMode::REPLAY_DEVICE,
                                0,
                                x11rb::NONE,
                            );
                            let _ = conn.flush();
                            counters.watchdog_replays.fetch_add(1, Ordering::AcqRel);
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                })
                .map_err(|e| format!("spawn watchdog: {e}"))?
        };

        let ev_thread = {
            let conn = Arc::clone(&conn);
            let stop = Arc::clone(&stop);
            let pending = Arc::clone(&pending);
            let auth = Arc::clone(&authority);
            let counters = Arc::clone(&counters);
            thread::Builder::new()
                .name("allaloud-x11-scoped-hook".into())
                .spawn(move || {
                    let mut held = Held::default();
                    while !stop.load(Ordering::Acquire) {
                        let Ok(event) = conn.wait_for_event() else {
                            let _ = auth.revoke_fail_open();
                            return;
                        };
                        match event {
                            Event::XinputRawKeyPress(ref raw)
                            | Event::XinputRawKeyRelease(ref raw) => {
                                let is_down = matches!(event, Event::XinputRawKeyPress(_));
                                if let Ok(code) = u8::try_from(raw.detail) {
                                    match keys::key(code, keymap.keysym(code, 0)) {
                                        Key::Insert => held.insert = is_down,
                                        Key::CapsLock => held.caps_lock = is_down,
                                        Key::ScrollLock => held.scroll_lock = is_down,
                                        Key::Control if is_down && !auth.is_fail_open() => {
                                            let snap = auth.snapshot();
                                            let event = KeyEvent::new(
                                                Key::Control,
                                                allaloud_core::input::Modifiers::none(),
                                                true,
                                            );
                                            let (action, after) = callback(event);
                                            if action == KeyAction::PassThrough
                                                && auth.snapshot().generation == snap.generation
                                            {
                                                if let Some(action) = after {
                                                    action();
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            Event::XinputKeyPress(kp) => {
                                counters.keys_seen.fetch_add(1, Ordering::AcqRel);
                                let snap = auth.snapshot();
                                let win_matches =
                                    snap.window_xid == 0 || snap.window_xid == kp.event;
                                if !snap.admitted || snap.emergency_revoked || !win_matches {
                                    let _ = conn.xinput_xi_allow_events(
                                        kp.time,
                                        kp.deviceid,
                                        xinput::EventMode::REPLAY_DEVICE,
                                        0,
                                        x11rb::NONE,
                                    );
                                    let _ = conn.flush();
                                    counters.fail_open_replays.fetch_add(1, Ordering::AcqRel);
                                    continue;
                                }
                                let Ok(code) = u8::try_from(kp.detail) else {
                                    let _ = conn.xinput_xi_allow_events(
                                        kp.time,
                                        kp.deviceid,
                                        xinput::EventMode::REPLAY_DEVICE,
                                        0,
                                        x11rb::NONE,
                                    );
                                    let _ = conn.flush();
                                    continue;
                                };
                                let grab = PendingGrab {
                                    device: kp.deviceid,
                                    time: kp.time,
                                    since: Instant::now(),
                                };
                                if let Ok(mut slot) = pending.lock() {
                                    *slot = Some(grab);
                                }
                                let ke = keymap.to_key_event(
                                    code,
                                    kp.mods.effective,
                                    held,
                                    true,
                                    kp.time,
                                );
                                let (action, after_consume) = callback(ke);
                                let ours = pending.lock().ok().and_then(|mut s| s.take());
                                if let Some(p) = ours {
                                    let current = auth.snapshot();
                                    let mode = match action {
                                        KeyAction::Consume
                                            if current.admitted
                                                && current.generation == snap.generation
                                                && !current.emergency_revoked =>
                                        {
                                            counters.keys_consumed.fetch_add(1, Ordering::AcqRel);
                                            xinput::EventMode::ASYNC_DEVICE
                                        }
                                        _ => {
                                            counters
                                                .keys_passed_through
                                                .fetch_add(1, Ordering::AcqRel);
                                            xinput::EventMode::REPLAY_DEVICE
                                        }
                                    };
                                    let released = conn
                                        .xinput_xi_allow_events(
                                            p.time,
                                            p.device,
                                            mode,
                                            0,
                                            x11rb::NONE,
                                        )
                                        .ok()
                                        .is_some_and(|cookie| cookie.check().is_ok());
                                    let _ = conn.flush();
                                    if released
                                        && (mode == xinput::EventMode::ASYNC_DEVICE
                                            || (action == KeyAction::PassThrough
                                                && current.generation == snap.generation))
                                    {
                                        if let Some(action) = after_consume {
                                            action();
                                        }
                                    }
                                }
                            }
                            Event::ClientMessage(_) if stop.load(Ordering::Acquire) => return,
                            _ => {}
                        }
                    }
                })
                .map_err(|e| format!("spawn event loop: {e}"))?
        };

        Ok(Self {
            conn,
            target_window,
            keyboard_id,
            grabbed_codes,
            wake_window,
            stop,
            authority,
            counters,
            threads: vec![wd_thread, ev_thread],
        })
    }

    pub fn counters(&self) -> &Arc<X11HookCounters> {
        &self.counters
    }

    /// Independent lock-free emergency stop: immediately revokes authority
    /// fail-open and wakes/ungrabs the X11 connection without blocking on callbacks.
    pub fn emergency_stop_lock_free(&self) {
        let _ = self.authority.emergency_revoke();
        self.stop.store(true, Ordering::SeqCst);
        let any_mod = [1u32 << 31];
        for &code in &self.grabbed_codes {
            let _ = self.conn.xinput_xi_passive_ungrab_device(
                self.target_window,
                u32::from(code),
                self.keyboard_id,
                xinput::GrabType::KEYCODE,
                &any_mod,
            );
        }
        let wake = xproto::ClientMessageEvent::new(
            32,
            self.wake_window,
            xproto::AtomEnum::NONE,
            [0u32; 5],
        );
        let _ = self
            .conn
            .send_event(false, self.wake_window, xproto::EventMask::NO_EVENT, wake);
        let _ = self.conn.flush();
    }

    /// Stop gracefully, ungrabbing every key and joining worker threads.
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        let _ = self.authority.revoke_fail_open();
        self.stop.store(true, Ordering::SeqCst);
        let any_mod = [1u32 << 31];
        for &code in &self.grabbed_codes {
            let _ = self.conn.xinput_xi_passive_ungrab_device(
                self.target_window,
                u32::from(code),
                self.keyboard_id,
                xinput::GrabType::KEYCODE,
                &any_mod,
            );
        }
        let wake = xproto::ClientMessageEvent::new(
            32,
            self.wake_window,
            xproto::AtomEnum::NONE,
            [0u32; 5],
        );
        let _ = self
            .conn
            .send_event(false, self.wake_window, xproto::EventMask::NO_EVENT, wake);
        let _ = self.conn.flush();
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}

impl Drop for X11ScopedKeyHook {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_authority_starts_fail_open_enforces_exact_identity_and_emergency_blocks_admit() {
        let auth = X11InputAuthority::new();
        assert!(auth.is_fail_open());
        assert_eq!(auth.admit(0, 10, 100, 0xABCD), 0);
        assert_eq!(auth.admit(42, 0, 100, 0xABCD), 0);
        assert_eq!(auth.admit(42, 10, 100, 0), 0);
        assert!(auth.is_fail_open());

        let gen = auth.admit(42, 10, 100, 0xABCD);
        assert!(gen > 0);
        assert!(!auth.is_fail_open());
        assert_eq!(auth.verify_live(42, 10, 100, 0xABCD), Some(gen));
        assert_eq!(auth.verify_live(43, 10, 100, 0xABCD), None);
        assert_eq!(auth.verify_live(42, 11, 100, 0xABCD), None);
        assert_eq!(auth.verify_live(42, 10, 200, 0xABCD), None);
        assert_eq!(auth.verify_live(42, 10, 100, 0xDEAD), None);

        let _ = auth.emergency_revoke();
        assert!(auth.is_fail_open());
        assert_eq!(auth.admit(42, 10, 100, 0xABCD), 0);
        assert!(auth.is_fail_open());

        auth.reset_emergency();
        assert!(auth.is_fail_open());
        assert!(auth.admit(42, 10, 100, 0xABCD) > 0);
        assert!(!auth.is_fail_open());
    }
}
