//! [`okur_core::actions::ApplicationActions`] for Chromium pages, through MSAA/IA2.
//!
//! Buffer nodes mapped from IA2 carry the object's IA2 `uniqueID`
//! (`okur_core::aom::UNIQUE_ID_ATTR`, read by `okur_windows_model::node_ids`). An action resolves it with `accChild(uniqueID)` on the foreground
//! window's document (Chromium's IDs are negative, which makes them valid child ids) and
//! calls `accSelect(SELFLAG_TAKEFOCUS)` or `accDoDefaultAction`. The calls cross into the browser process, so they run on a worker
//! thread: the engine calls actions from the keyboard hook, which must return at once.

/// Whether two reads of a field have the same text, caret and selection: what a key
/// changes. The font is left out: the read the engine knows can carry what a poll does not
/// look up (a page paragraph's alignment, `text_context::with_paragraph_alignment`).
fn same_place(a: &Option<okur_core::TextContext>, b: &Option<okur_core::TextContext>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.text == b.text && a.caret == b.caret && a.selection == b.selection,
        (None, None) => true,
        _ => false,
    }
}

pub use windows_actions::WindowsActions;

mod windows_actions {
    use crate::key_input::Stroke;
    use crate::text_context::{
        focus_has_taken_its_keys, read_focused, read_focused_outside_page, read_place_outside_page,
    };
    use okur_core::{AccessibilityEvent, TextContext};
    use okur_runtime::EventSink;
    use okur_windows_model::node_ids::{runtime_id, unique_id};
    use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Accessibility::IUIAutomation;
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use xa11y_windows::ia2::{perform_chromium_action_if, Ia2Action};

    /// How long to wait for the application to act on a key.
    const SETTLE: Duration = Duration::from_millis(250);
    const POLL: Duration = Duration::from_millis(15);
    /// How often a page's field is polled while a key takes effect: a poll is a few calls.
    const FIELD_POLL: Duration = Duration::from_millis(2);
    /// The application's head start on the first read: an idle application has acted on a
    /// key within a millisecond or two of the hook passing it on.
    const HEAD_START: Duration = Duration::from_millis(3);
    /// How long a page action waits for a page to be in front.
    const PAGE_WAIT: Duration = Duration::from_millis(500);
    /// How long Chromium takes to scroll a page object into view and report its new bounds,
    /// before the reading highlight asks where it is.
    const TRACK_SETTLE: Duration = Duration::from_millis(80);
    /// How often a scrolled object's place is asked for while the page moves.
    const TRACK_POLL: Duration = Duration::from_millis(10);

    /// Whether `rect` (`[left, top, width, height]` on the screen) is in the page's view: its
    /// top inside the window where Chromium draws the page shown (each tab has one, the
    /// others hidden), and as much of it as the view holds. Without that window, nothing is.
    fn in_page_view(window: HWND, rect: [i32; 4]) -> bool {
        use windows::core::w;
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowExW, GetWindowRect, IsWindowVisible,
        };
        /// Tabs looked at, at most.
        const PAGES: usize = 64;
        let [left, top, width, height] = rect;
        // SAFETY: plain Win32 queries on window handles; a window that is gone gives none.
        let view = unsafe {
            let mut page = None;
            let mut after = None;
            for _ in 0..PAGES {
                let Ok(next) =
                    FindWindowExW(Some(window), after, w!("Chrome_RenderWidgetHostHWND"), None)
                else {
                    break;
                };
                if IsWindowVisible(next).as_bool() {
                    page = Some(next);
                    break;
                }
                after = Some(next);
            }
            let Some(page) = page else {
                return false;
            };
            let mut view = RECT::default();
            if GetWindowRect(page, &mut view).is_err() {
                return false;
            }
            view
        };
        let shown = height.min(view.bottom - view.top);
        width > 0
            && height > 0
            && left >= view.left
            && left < view.right
            && top >= view.top
            && top + shown <= view.bottom
    }

    /// Identity captured from the accepted document, not from a later key.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct PageTarget {
        window: isize,
        pid: u32,
        epoch: u64,
    }

    fn window_pid(window: HWND) -> u32 {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let mut pid = 0;
        // SAFETY: valid out-pointer; an invalid HWND yields no process.
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        pid
    }

    impl PageTarget {
        fn hwnd(self) -> HWND {
            HWND(self.window as *mut core::ffi::c_void)
        }

        fn current(self, front: isize, pid: u32, epoch: u64, returning: bool) -> bool {
            self.window != 0
                && self.pid != 0
                && front == self.window
                && self.pid == pid
                && (returning || epoch == self.epoch)
        }
    }

    #[derive(Clone, Copy)]
    struct PageActionOrigin {
        target: PageTarget,
        /// Only the actual helper PID may be in front during dialog dismissal.
        helper: Option<u32>,
    }

    impl PageActionOrigin {
        fn valid(self, events: &EventSink) -> bool {
            // SAFETY: read-only window query.
            let front = unsafe { GetForegroundWindow() };
            !events.is_closed()
                && self.target.current(
                    front.0 as isize,
                    window_pid(front),
                    events.document_epoch().current(),
                    self.helper.is_some(),
                )
        }

        fn window(self, events: &EventSink) -> Option<HWND> {
            let started = Instant::now();
            loop {
                if self.valid(events) {
                    return Some(self.target.hwnd());
                }
                // Wait only while the reader's own dialog remains foreground.
                // Never wait for an arbitrary Chromium window to appear.
                // SAFETY: read-only window identity.
                let front = unsafe { GetForegroundWindow() };
                let helper = self.helper.filter(|pid| *pid != 0);
                if events.is_closed()
                    || helper != Some(window_pid(front))
                    || helper != Some(crate::ui_spawner::helper_pid())
                    || started.elapsed() >= PAGE_WAIT
                {
                    return None;
                }
                std::thread::sleep(POLL);
            }
        }
    }

    enum Request {
        Object(i32, Ia2Action),
        /// The same, for a page object read through UIA, found by its RuntimeId.
        UiaObject(Vec<i32>, Ia2Action),
        /// The field's text once the application has acted on a key, compared with the
        /// field as the engine last knew it.
        Text(Option<Box<TextContext>>, bool, Option<u64>),
        /// The focused text as it is now, answered even when there is none.
        TextNow,
        /// The caret to a cell of the focused document's table (row, column, from 1), then
        /// the field's text, compared with the field as the engine last knew it.
        Cell(Option<Box<TextContext>>, usize, usize),
        /// The focused document's headings, answered even when there are none.
        DocumentHeadings,
        /// The focused document's links, answered even when there are none.
        DocumentLinks,
        /// The line spacing at the focused document's caret, answered always.
        LineSpacing,
        /// What one of Word's keys left in the focused document, read once Word has acted on
        /// it, answered always.
        WordKey(okur_core::WordKey),
        /// The focused document's fields, answered even when there are none.
        DocumentFields,
        /// The caret to a field of the focused document (from 0), then the field's text.
        Field(Option<Box<TextContext>>, usize),
        /// The focused document's comments or footnotes, answered even when there are none.
        DocumentNotes(okur_core::NoteKind),
        /// The caret to a comment's or footnote's mark in the focused document (from 0), then
        /// the field's text.
        Note(Option<Box<TextContext>>, okur_core::NoteKind, usize),
        /// The focused document's link (from 0, as its links are listed) followed.
        ActivateDocumentLink(usize),
        /// The focused document's paragraphs, answered even when there are none.
        DocumentParagraphs,
        /// The view Word's window in front shows its document in, answered always.
        DocumentView,
        /// The texts in the core window of the Store app in front, answered always.
        AppWindowTexts,
        StatusBar,
        SheetPlace(okur_core::actions::SheetCells),
        SheetList(okur_core::SheetListKind),
        SheetEntry(okur_core::SheetListKind, String),
        /// The active cell's note written (Edit note's OK), taken away when empty.
        SheetNote(String),
        /// The sheet tabs' context menu of the spreadsheet in front opened.
        SheetTabsMenu,
        /// The caret to a paragraph of the focused document (from 0), then the field's text.
        Paragraph(Option<Box<TextContext>>, usize),
        /// A chord of virtual keys, sent marked as the screen reader's own.
        Keys(Vec<u16>),
        /// The Virtual Viewer's lines for the window in front (`true`) or the focused
        /// control, answered even when nothing could be read.
        Window(bool),
        /// The page's elements with these DOM ids, answered even when none was found.
        PageElements(Vec<String>),
        /// The page's object with this child id and those above it, for Element Information,
        /// answered even when none was read.
        ElementInformation(i32),
        /// Text for the clipboard. Not set in the keyboard hook: emptying the clipboard tells
        /// its last owner at once, and a hung owner would hold the hook (responsiveness
        /// review, 2026-10-19).
        Copy(String),
        /// The focused edit's caret to a character offset of its text as last read.
        Caret(String, usize),
        /// The applications' top-level windows, answered even when there are none.
        ListWindows,
        /// A window to the front.
        SwitchTo(u64),
        /// A window to the front, asked to close.
        Close(u64),
        /// The notification area's icons, answered even when there are none.
        ListTray,
        /// What the mouse points to at a point of the screen (mouse echo), answered when
        /// something is there.
        Point(i32, i32),
        /// The mouse onto the focused edit's character at an offset of its text as last read
        /// (the Okur cursor).
        MouseToText(String, usize),
        /// The mouse onto a page object, by its IA2 uniqueID or, read through UIA, its
        /// RuntimeId (the Okur cursor on a page).
        MouseToObject(i32),
        MouseToUiaObject(Vec<i32>),
        /// A page object scrolled into view by its IA2 uniqueID, then its place on the screen
        /// sent for the reading highlight, with the buffer node it frames.
        Track(i32, usize),
        /// The text the window in front shows, each piece where it is drawn (the Okur cursor's
        /// model), answered even when nothing could be read.
        Screen,
        /// The controls of the window in front, in its order, for Say Window in a window that
        /// is not a dialog box, answered even when nothing could be read.
        Controls,
        /// The words recognized in an area of the screen, in a language, answered even when
        /// none was.
        Recognize(okur_core::actions::RecognitionArea, String),
        /// The text recognized in the file selected in the window in front, in a language,
        /// answered always.
        RecognizeFile(String),
    }

    impl Request {
        /// Whether the request is a long read for the bulk lane. A whole document's or sheet's
        /// read is: Word's paragraphs for Say All took about 13 ms each, and every key's text
        /// read waited behind them (second review, 2026-11-03).
        fn is_bulk(&self) -> bool {
            matches!(
                self,
                Request::Screen
                    | Request::Controls
                    | Request::Recognize(..)
                    | Request::RecognizeFile(_)
                    | Request::Window(_)
                    | Request::PageElements(_)
                    | Request::Point(..)
                    | Request::ListWindows
                    | Request::ListTray
                    | Request::Track(..)
                    | Request::DocumentParagraphs
                    | Request::DocumentHeadings
                    | Request::DocumentLinks
                    | Request::DocumentFields
                    | Request::DocumentNotes(_)
                    | Request::SheetList(_)
            )
        }

        /// The request's kind, for the log.
        fn kind(&self) -> &'static str {
            match self {
                Request::Object(..) | Request::UiaObject(..) => "page action",
                Request::Text(..) | Request::TextNow => "text read",
                Request::Cell(..) => "table cell",
                Request::DocumentHeadings => "document headings",
                Request::DocumentLinks => "document links",
                Request::LineSpacing => "line spacing",
                Request::WordKey(_) => "word key",
                Request::DocumentFields => "document fields",
                Request::Field(..) => "field",
                Request::DocumentNotes(_) => "document notes",
                Request::Note(..) => "note",
                Request::ActivateDocumentLink(_) => "document link",
                Request::DocumentParagraphs => "document paragraphs",
                Request::DocumentView => "document view",
                Request::AppWindowTexts => "app window texts",
                Request::StatusBar => "status bar",
                Request::SheetPlace(_) => "sheet place",
                Request::SheetList(_) => "sheet list",
                Request::SheetEntry(..) => "sheet entry",
                Request::SheetNote(..) => "sheet note write",
                Request::SheetTabsMenu => "sheet tabs menu",
                Request::Paragraph(..) => "paragraph",
                Request::Keys(_) => "keys",
                Request::Window(_) => "viewer read",
                Request::PageElements(_) => "page elements",
                Request::ElementInformation(_) => "element information",
                Request::Copy(_) => "copy",
                Request::Caret(..) => "caret",
                Request::ListWindows => "window list",
                Request::SwitchTo(_) => "switch",
                Request::Close(_) => "close",
                Request::ListTray => "tray list",
                Request::Point(..) => "mouse point",
                Request::MouseToText(..)
                | Request::MouseToObject(_)
                | Request::MouseToUiaObject(_) => "mouse move",
                Request::Track(..) => "reading highlight",
                Request::Screen => "screen read",
                Request::Controls => "window controls",
                Request::Recognize(..) => "recognition",
                Request::RecognizeFile(_) => "file recognition",
            }
        }
    }

    /// The virtual key of a key the screen reader sends: a reading command's, or one held for
    /// a dialog. Every key the keyboard hook reports has one, the inverse of its
    /// `translate_vk_code`: the punctuation places by their scan codes, in the layout in use.
    fn virtual_key(key: &okur_core::Key) -> Option<u16> {
        use okur_core::Key;
        use windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VSC_TO_VK};
        let place = |scan: u32| {
            // SAFETY: a plain query of the keyboard layout in use.
            let vk = unsafe { MapVirtualKeyW(scan, MAPVK_VSC_TO_VK) };
            u16::try_from(vk).ok().filter(|vk| *vk != 0)
        };
        Some(match key {
            Key::UpArrow => 0x26,
            Key::DownArrow => 0x28,
            Key::LeftArrow => 0x25,
            Key::RightArrow => 0x27,
            Key::Home => 0x24,
            Key::End => 0x23,
            Key::PageUp => 0x21,
            Key::PageDown => 0x22,
            Key::Tab => 0x09,
            Key::Enter => 0x0D,
            Key::Escape => 0x1B,
            Key::Space => 0x20,
            Key::Backspace => 0x08,
            Key::Delete => 0x2E,
            Key::Insert => 0x2D,
            Key::CapsLock => 0x14,
            Key::ScrollLock => 0x91,
            Key::Alpha(c) if c.is_ascii_uppercase() => u16::from(*c as u8),
            Key::Alpha(_) => return None,
            Key::Digit(d) if *d <= 9 => 0x30 + u16::from(*d),
            Key::Digit(_) => return None,
            Key::F(n) if (1..=24).contains(n) => 0x6F + u16::from(*n),
            Key::F(_) => return None,
            Key::Semicolon => 0xBA,
            Key::Apostrophe => 0xDE,
            Key::Comma => place(0x33)?,
            Key::Period => place(0x34)?,
            Key::Minus => place(0x0C)?,
            Key::Equals => place(0x0D)?,
            Key::Slash => place(0x35)?,
            Key::Backslash => place(0x2B)?,
            Key::LeftBracket => place(0x1A)?,
            Key::RightBracket => place(0x1B)?,
            Key::Numpad5 => 0x0C,
            Key::NumpadPlus => 0x6B,
            Key::NumpadMinus => 0x6D,
            Key::NumpadSlash => 0x6F,
            Key::NumpadStar => 0x6A,
            Key::Control => 0x11,
            Key::Alt => 0x12,
            Key::Shift => 0x10,
            Key::Windows => 0x5B,
            Key::Other(vk) => u16::try_from(*vk).ok()?,
        })
    }

    /// The key strokes that press `event` again as it was pressed, pushed onto `strokes`: the
    /// Ctrl, Alt, Shift and Windows keys it was pressed with that are not down now pressed
    /// around it, then the key by its virtual key, scan code and extended flag as it came. A
    /// modifier the user holds now is never let go or pressed again: put back on the left
    /// while the user held the right one, it stayed down after them (the code review of
    /// 2026-11-09, sixth pass, 1). A key pressed without a modifier the user holds now is
    /// pressed with it. False for a key that cannot be pressed again (an input method's
    /// VK_PROCESSKEY).
    fn strokes_again(event: &okur_core::input::KeyEvent, strokes: &mut Vec<Stroke>) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        // SAFETY: a plain query of the keyboard's state.
        let down = |vk: i32| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
        let m = &event.modifiers;
        let added: Vec<u16> = [
            (0x11, m.ctrl, down(0x11)),
            (0x12, m.alt, down(0x12)),
            (0x10, m.shift, down(0x10)),
            (0x5B, m.win, down(0x5B) || down(0x5C)),
        ]
        .into_iter()
        .filter(|(_, wanted, now)| *wanted && !now)
        .map(|(vk, _, _)| vk)
        .collect();
        let vk = u16::try_from(event.native & 0xFF).unwrap_or(0);
        let scan = u16::try_from((event.native >> 8) & 0xFFFF).unwrap_or(0);
        let key: Vec<Stroke> = match vk {
            // An input method's key: its composition is gone with it.
            0xE5 => return false,
            // A character an on-screen keyboard or voice typing sent: the UTF-16 unit it
            // carried in its scan code.
            0xE7 => [false, true]
                .into_iter()
                .map(|up| Stroke::Unicode { unit: scan, up })
                .collect(),
            0 => match virtual_key(&event.key) {
                Some(vk) => [false, true]
                    .into_iter()
                    .map(|up| Stroke::Key { vk, scan: None, up })
                    .collect(),
                None => return false,
            },
            vk => {
                let extended = event.native >> 31 != 0;
                [false, true]
                    .into_iter()
                    .map(|up| Stroke::Key {
                        vk,
                        scan: Some((scan, extended)),
                        up,
                    })
                    .collect()
            }
        };
        let modifier = |vk: u16, up: bool| Stroke::Key { vk, scan: None, up };
        strokes.extend(added.iter().map(|&vk| modifier(vk, false)));
        strokes.extend(key);
        strokes.extend(added.iter().rev().map(|&vk| modifier(vk, true)));
        true
    }

    struct QueuedRequest {
        request: Request,
        text_origin: Option<TextOrigin>,
        key_origin: Option<isize>,
        page_origin: Option<PageActionOrigin>,
    }

    #[derive(Clone, Copy)]
    struct TextOrigin {
        foreground: isize,
        focus: isize,
        epoch: u64,
    }

    impl TextOrigin {
        fn capture(events: &EventSink) -> Self {
            // SAFETY: read-only window identity query, no provider call on the hook thread.
            Self {
                foreground: unsafe { GetForegroundWindow() }.0 as isize,
                focus: crate::event_capture::keyboard_focus_window().0 as isize,
                epoch: events.document_epoch().current(),
            }
        }

        fn current(self, events: &EventSink) -> bool {
            let now = Self::capture(events);
            self.foreground == now.foreground && self.focus == now.focus && self.epoch == now.epoch
        }
    }

    /// Acts on the foreground application from a COM worker thread: page objects by IA2
    /// uniqueID, and the focused text field's text, caret and selection after edit keys.
    pub struct WindowsActions {
        /// The keys, the text reads after them, the caret and page actions: what a key waits
        /// for.
        requests: SyncSender<QueuedRequest>,
        /// The long reads (the window's text, recognition, the viewer's, the mouse's point,
        /// window and tray lists), on a lane of their own, so that none of them comes
        /// before an edit key's text read (performance review 2026-10-24, 2).
        bulk: SyncSender<QueuedRequest>,
        mouse: SyncSender<super::MouseRequest>,
        mouse_stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        mouse_thread: Option<std::thread::JoinHandle<()>>,
        events: Option<EventSink>,
        page_target: std::sync::Mutex<Option<PageTarget>>,
    }

    impl WindowsActions {
        /// `events` receives the text contexts read after edit keys.
        pub fn start(events: Option<EventSink>) -> Self {
            let (tx, rx) = sync_channel::<QueuedRequest>(128);
            let (bulk_tx, bulk_rx) = sync_channel::<QueuedRequest>(32);
            let (mouse, mouse_rx) = sync_channel::<super::MouseRequest>(32);
            let mouse_events = events.clone();
            let mouse_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_stop = mouse_stop.clone();
            let mouse_thread = std::thread::Builder::new()
                .name("okur-mouse-actions".into())
                .spawn(move || super::serve_mouse(mouse_rx, mouse_events.as_ref(), &worker_stop))
                .ok();
            if mouse_thread.is_none() {
                if let Some(events) = &events {
                    events.fault("Windows mouse action worker start");
                }
            }
            let own_events = events.clone();
            let bulk_events = events.clone();
            std::thread::spawn(move || Self::serve(&bulk_rx, bulk_events.as_ref(), true));
            std::thread::spawn(move || Self::serve(&rx, events.as_ref(), false));
            Self {
                requests: tx,
                bulk: bulk_tx,
                mouse,
                mouse_stop,
                mouse_thread,
                events: own_events,
                page_target: std::sync::Mutex::new(None),
            }
        }

        fn queue_mouse(&self, request: super::MouseRequest) -> bool {
            if self.events.as_ref().is_some_and(EventSink::is_closed) {
                return false;
            }
            if self.mouse.try_send(request).is_ok() {
                return true;
            }
            if let Some(events) = self.events.as_ref() {
                events.fault("Windows mouse action queue unavailable");
            }
            false
        }

        /// One lane of the worker: its requests in order, each in a panic guard, so one that
        /// panics is logged and the lane goes on (performance review 2026-10-24, 5).
        fn serve(rx: &Receiver<QueuedRequest>, events: Option<&EventSink>, bulk: bool) {
            let watch = events.and_then(|events| {
                events.watch_worker(
                    if bulk {
                        "Windows bulk action deadline"
                    } else {
                        "Windows action deadline"
                    },
                    Duration::from_secs(if bulk { 60 } else { 15 }),
                )
            });
            let startup = watch.as_ref().map(|watch| watch.begin());
            let _apartment = match crate::com::Mta::enter() {
                Ok(apartment) => apartment,
                Err(error) => {
                    tracing::error!(%error, "application action worker COM initialization failed");
                    if let Some(events) = events {
                        events.fault("Windows action worker COM");
                    }
                    return;
                }
            };
            // UI Automation's default lets an application take 20 s over an answer, and
            // every read and injected key queued behind it waited (performance review
            // 2026-10-23, P6); 5 s is long enough for a big window's whole tree.
            let uia: Option<IUIAutomation> = crate::uia_capture::automation_within(2000, 5000).ok();
            drop(startup);
            while let Ok(first) = rx.recv() {
                // Keys arrive faster than a read settles (key repeat): of the text reads
                // queued meanwhile only the newest matters, since the engine speaks for
                // the latest key. Page actions still run, in order.
                let mut batch = vec![first];
                batch.extend(rx.try_iter().take(127));
                // The same for the mouse's point, the window's text and a recognition: the
                // newest answers for all (performance review 2026-10-24, 2).
                let last =
                    |kind: fn(&Request) -> bool| batch.iter().rposition(|r| kind(&r.request));
                let newest = [
                    last(|r| matches!(r, Request::Text(..))),
                    last(|r| matches!(r, Request::Point(..))),
                    last(|r| matches!(r, Request::Screen)),
                    last(|r| matches!(r, Request::Recognize(..))),
                    // H pressed in quick succession: the highlight frames the last heading.
                    last(|r| matches!(r, Request::Track(..))),
                ];
                let batch = batch.into_iter().enumerate().filter_map(|(i, r)| {
                    let coalesced = matches!(
                        r.request,
                        Request::Text(..)
                            | Request::Point(..)
                            | Request::Screen
                            | Request::Recognize(..)
                            | Request::Track(..)
                    );
                    (!coalesced || newest.contains(&Some(i))).then_some(r)
                });
                for QueuedRequest {
                    request,
                    text_origin,
                    key_origin,
                    page_origin,
                } in batch
                {
                    if events.is_some_and(EventSink::is_closed) {
                        return;
                    }
                    let _work = watch.as_ref().map(|watch| watch.begin());
                    let kind = request.kind();
                    // Each page action is bound to one accepted buffer's window.
                    let operation_epoch = std::cell::Cell::new(None);
                    let page_window = || {
                        let (origin, events) = page_origin.zip(events)?;
                        let window = origin.window(events)?;
                        operation_epoch.set(Some(events.document_epoch().current()));
                        Some(window)
                    };
                    let page_current = || {
                        page_origin.zip(events).is_some_and(|(origin, events)| {
                            operation_epoch.get().is_some_and(|epoch| {
                                events.document_epoch().accepts(Some(epoch)) && origin.valid(events)
                            })
                        })
                    };
                    let served = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        match request {
                            Request::Keys(keys) => {
                                use crate::hook::windows::INJECTED_MARK;
                                // Never send a queued chord to another application.
                                // SAFETY: read-only foreground identity query.
                                let window = unsafe { GetForegroundWindow() };
                                if window.is_invalid() || key_origin != Some(window.0 as isize) {
                                    tracing::warn!(
                                        "queued chord cancelled after foreground changed"
                                    );
                                    return;
                                }
                                let strokes: Vec<Stroke> = keys
                                    .iter()
                                    .map(|&vk| Stroke::Key {
                                        vk,
                                        scan: None,
                                        up: false,
                                    })
                                    .chain(keys.iter().rev().map(|&vk| Stroke::Key {
                                        vk,
                                        scan: None,
                                        up: true,
                                    }))
                                    .collect();
                                if !crate::key_input::send_strokes(&strokes, INJECTED_MARK) {
                                    // Do not retry a potentially partially injected chord.
                                    if let Some(events) = events {
                                        events.fault("Windows injected chord incomplete");
                                    }
                                }
                            }
                            Request::Object(id, action) => {
                                let Some(window) = page_window() else {
                                    return;
                                };
                                if let Err(e) =
                                    perform_chromium_action_if(window, id, action, page_current)
                                {
                                    tracing::warn!("{action:?} on IA2 object {id} failed: {e}");
                                }
                            }
                            Request::UiaObject(id, action) => {
                                let Some(uia) = uia.as_ref() else {
                                    return;
                                };
                                let Some(window) = page_window() else {
                                    return;
                                };
                                if let Err(e) =
                                    perform_uia_action(uia, window, &id, action, page_current)
                                {
                                    tracing::warn!("{action:?} on UIA object {id:?} failed: {e}");
                                }
                            }
                            Request::Text(before, in_page, request) => {
                                let Some(events) = events else {
                                    return;
                                };
                                let started = Instant::now();
                                let current =
                                    || text_origin.is_none_or(|origin| origin.current(events));
                                let context = if current() {
                                    uia.as_ref().and_then(|uia| {
                                        read_after_key(uia, before.map(|b| *b), in_page)
                                    })
                                } else {
                                    None
                                };
                                let context = context.filter(|_| current());
                                tracing::debug!(
                                    request,
                                    chars = context.as_ref().map(|c| c.text.chars().count()),
                                    caret = context.as_ref().map(|c| c.caret),
                                    ms = started.elapsed().as_millis(),
                                    "text context read"
                                );
                                // A cancelled tagged request also completes its own token,
                                // never a later key. Old epochs are discarded by ingress.
                                let scope = text_origin.map(|origin| origin.epoch);
                                if let Some(request) = request {
                                    let _ = events.send_scoped(
                                        AccessibilityEvent::TextReadResult { request, context },
                                        scope,
                                    );
                                } else if let Some(context) = context {
                                    let _ = events.send_scoped(
                                        AccessibilityEvent::TextContext(context),
                                        scope,
                                    );
                                }
                            }
                            Request::Cell(before, row, column) => {
                                let (Some(uia), Some(events)) = (uia.as_ref(), events.as_ref())
                                else {
                                    return;
                                };
                                if !crate::text_context::move_to_cell(uia, row, column) {
                                    tracing::debug!(row, column, "caret not moved to the cell");
                                    return;
                                }
                                if let Some(context) =
                                    read_after_key(uia, before.map(|b| *b), false)
                                {
                                    let _ = events.send(AccessibilityEvent::TextContext(context));
                                }
                            }
                            Request::DocumentHeadings => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let started = Instant::now();
                                let headings = uia
                                    .as_ref()
                                    .and_then(|uia| {
                                        crate::text_context::word_document_headings(uia, None)
                                    })
                                    .unwrap_or_default();
                                tracing::debug!(
                                    headings = headings.len(),
                                    ms = started.elapsed().as_millis(),
                                    "document headings read"
                                );
                                let _ = events.send(AccessibilityEvent::DocumentHeadings(headings));
                            }
                            Request::DocumentLinks => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let started = Instant::now();
                                let links = uia
                                    .as_ref()
                                    .and_then(|uia| {
                                        crate::text_context::word_document_links(uia, None)
                                    })
                                    .unwrap_or_default();
                                tracing::debug!(
                                    links = links.len(),
                                    ms = started.elapsed().as_millis(),
                                    "document links read"
                                );
                                let _ = events.send(AccessibilityEvent::DocumentLinks(links));
                            }
                            Request::LineSpacing => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let started = Instant::now();
                                let spacing = crate::text_context::word_line_spacing();
                                tracing::debug!(
                                    ?spacing,
                                    ms = started.elapsed().as_millis(),
                                    "line spacing read"
                                );
                                let _ = events.send(AccessibilityEvent::LineSpacing(spacing));
                            }
                            Request::WordKey(key) => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let now =
                                    after_word_key(|| crate::text_context::word_key_state(key));
                                tracing::debug!(?key, ?now, "word key read");
                                let _ = events.send(AccessibilityEvent::WordKeyState(now));
                            }
                            Request::DocumentFields => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let started = Instant::now();
                                let fields =
                                    crate::text_context::word_document_fields().unwrap_or_default();
                                tracing::debug!(
                                    fields = fields.len(),
                                    ms = started.elapsed().as_millis(),
                                    "document fields read"
                                );
                                let _ = events.send(AccessibilityEvent::DocumentFields(fields));
                            }
                            Request::Field(before, index) => {
                                let (Some(uia), Some(events)) = (uia.as_ref(), events.as_ref())
                                else {
                                    return;
                                };
                                if !crate::text_context::word_select_field(index) {
                                    tracing::debug!(index, "caret not moved to the field");
                                    return;
                                }
                                if let Some(context) =
                                    read_after_key(uia, before.map(|b| *b), false)
                                {
                                    let _ = events.send(AccessibilityEvent::TextContext(context));
                                }
                            }
                            Request::DocumentNotes(kind) => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let started = Instant::now();
                                let notes = crate::text_context::word_document_notes(kind)
                                    .unwrap_or_default();
                                tracing::debug!(
                                    ?kind,
                                    notes = notes.len(),
                                    ms = started.elapsed().as_millis(),
                                    "document notes read"
                                );
                                let _ = events.send(AccessibilityEvent::DocumentNotes(kind, notes));
                            }
                            Request::Note(before, kind, index) => {
                                let (Some(uia), Some(events)) = (uia.as_ref(), events.as_ref())
                                else {
                                    return;
                                };
                                if !crate::text_context::word_select_note(kind, index) {
                                    tracing::debug!(?kind, index, "caret not moved to the note");
                                    return;
                                }
                                if let Some(context) =
                                    read_after_key(uia, before.map(|b| *b), false)
                                {
                                    let _ = events.send(AccessibilityEvent::TextContext(context));
                                }
                            }
                            Request::ActivateDocumentLink(index) => {
                                let followed = uia.as_ref().is_some_and(|uia| {
                                    crate::text_context::activate_word_document_link(uia, index)
                                });
                                tracing::debug!(index, followed, "document link followed");
                            }
                            Request::DocumentParagraphs => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let started = Instant::now();
                                let paragraphs = uia
                                    .as_ref()
                                    .and_then(|uia| {
                                        crate::text_context::word_document_paragraphs(uia, None)
                                    })
                                    .unwrap_or_default();
                                tracing::debug!(
                                    paragraphs = paragraphs.len(),
                                    ms = started.elapsed().as_millis(),
                                    "document paragraphs read"
                                );
                                let _ =
                                    events.send(AccessibilityEvent::DocumentParagraphs(paragraphs));
                            }
                            Request::DocumentView => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let view = uia
                                    .as_ref()
                                    .and_then(|uia| crate::text_context::word_view(uia, None));
                                tracing::debug!(?view, "document view read");
                                let _ = events.send(AccessibilityEvent::DocumentView(view));
                            }
                            Request::AppWindowTexts => {
                                use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                // As a trace reads them with each focus in a Store app.
                                const APP_WINDOW_CHILDREN: usize = 32;
                                // SAFETY: plain Win32 call with no preconditions.
                                let front = unsafe { GetForegroundWindow() };
                                let texts = uia
                                    .as_ref()
                                    .zip(crate::event_capture::core_window(front))
                                    .map(|(uia, core)| {
                                        xa11y_windows::uia_element::window_texts(
                                            uia,
                                            core,
                                            APP_WINDOW_CHILDREN,
                                        )
                                    })
                                    .unwrap_or_default();
                                tracing::debug!(texts = texts.len(), "app window texts read");
                                let _ = events.send(AccessibilityEvent::AppWindowTexts(texts));
                            }
                            Request::StatusBar => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let items = uia
                                    .as_ref()
                                    .and_then(|uia| crate::text_context::word_status_bar(uia, None))
                                    .unwrap_or_default();
                                tracing::debug!(items = items.len(), "status bar read");
                                let _ = events.send(AccessibilityEvent::StatusBar(items));
                            }
                            Request::SheetPlace(cells) => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let place = crate::actions::sheet_place_now(cells);
                                tracing::debug!(read = place.is_some(), ?cells, "sheet place read");
                                let _ = events.send(AccessibilityEvent::SheetPlace(place));
                            }
                            Request::SheetList(kind) => {
                                let Some(events) = events.as_ref() else {
                                    return;
                                };
                                let (column, entries) =
                                    crate::actions::sheet_list_now(kind).unwrap_or_default();
                                tracing::debug!(?kind, entries = entries.len(), "sheet list read");
                                let _ = events.send(AccessibilityEvent::SheetList {
                                    kind,
                                    column,
                                    entries,
                                });
                            }
                            Request::SheetNote(text) => {
                                use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                                // SAFETY: a plain query.
                                let top = unsafe { GetForegroundWindow() };
                                let written = crate::excel_om::grid_window(top)
                                    .is_some_and(|grid| crate::excel_om::write_note(grid, &text));
                                tracing::debug!(written, "sheet note written");
                            }
                            Request::SheetEntry(kind, target) => {
                                use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                                // SAFETY: a plain query.
                                let top = unsafe { GetForegroundWindow() };
                                let went = crate::excel_om::grid_window(top).is_some_and(|grid| {
                                    crate::excel_om::go_to(grid, kind, &target)
                                });
                                tracing::debug!(?kind, went, "sheet entry gone to");
                            }
                            Request::SheetTabsMenu => {
                                use windows::Win32::Foundation::HWND;
                                use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                                // SAFETY: a plain query.
                                let top = unsafe { GetForegroundWindow() };
                                let Some(grid) = crate::excel_om::grid_window(top) else {
                                    tracing::debug!("no sheet for its tabs' menu");
                                    return;
                                };
                                let grid = grid.0 as isize;
                                // Excel holds the call until the menu closes: on a thread of its
                                // own, so that the reads queued behind it go on meanwhile.
                                let spawned = std::thread::Builder::new()
                                    .name("sheet tabs menu".to_owned())
                                    .spawn(move || {
                                        crate::com::init_mta();
                                        let shown = crate::excel_om::show_sheet_tabs_menu(HWND(
                                            grid as *mut core::ffi::c_void,
                                        ));
                                        tracing::debug!(shown, "sheet tabs menu closed");
                                    });
                                if let Err(error) = spawned {
                                    tracing::debug!(%error, "sheet tabs menu not opened");
                                }
                            }
                            Request::Paragraph(before, paragraph) => {
                                let (Some(uia), Some(events)) = (uia.as_ref(), events.as_ref())
                                else {
                                    return;
                                };
                                if !crate::text_context::move_to_paragraph(uia, paragraph) {
                                    tracing::debug!(paragraph, "caret not moved to the paragraph");
                                    return;
                                }
                                if let Some(context) =
                                    read_after_key(uia, before.map(|b| *b), false)
                                {
                                    let _ = events.send(AccessibilityEvent::TextContext(context));
                                }
                            }
                            Request::TextNow => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("text read impossible: no event channel");
                                    return;
                                };
                                let started = Instant::now();
                                let context = uia.as_ref().and_then(read_focused);
                                tracing::debug!(
                                    chars = context.as_ref().map(|c| c.text.chars().count()),
                                    ms = started.elapsed().as_millis(),
                                    "focused text read"
                                );
                                // Answered even when empty: the engine waits for it.
                                let context = context.unwrap_or(okur_core::TextContext {
                                    text: String::new(),
                                    caret: 0,
                                    selection: None,
                                    font: None,
                                    word: None,
                                    misspelled: Vec::new(),
                                    structure: None,
                                    line: None,
                                });
                                let _ = events.send(AccessibilityEvent::TextContext(context));
                            }
                            Request::Window(window) => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("window read impossible: no event channel");
                                    return;
                                };
                                let started = Instant::now();
                                let lines = uia.as_ref().and_then(|uia| {
                                    if window {
                                        // SAFETY: plain Win32 call with no preconditions.
                                        let hwnd = unsafe { GetForegroundWindow() };
                                        crate::window_text::window_lines(uia, hwnd)
                                    } else {
                                        crate::window_text::control_lines(uia)
                                    }
                                });
                                tracing::debug!(
                                    window,
                                    lines = lines.as_ref().map(Vec::len),
                                    ms = started.elapsed().as_millis(),
                                    "viewer text read"
                                );
                                // Answered even when empty: the engine waits for it.
                                let lines = lines.unwrap_or_default();
                                let _ = events.send(AccessibilityEvent::ViewerText(lines));
                            }
                            Request::PageElements(ids) => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("page read impossible: no event channel");
                                    return;
                                };
                                let started = Instant::now();
                                let elements: Vec<okur_core::AomNode> = uia
                                    .as_ref()
                                    .map(|uia| crate::uia_capture::page_elements(uia, &ids))
                                    .unwrap_or_default()
                                    .iter()
                                    .map(okur_windows_model::uia_snapshot::to_aom)
                                    .collect();
                                tracing::debug!(
                                    asked = ids.len(),
                                    found = elements.len(),
                                    ms = started.elapsed().as_millis(),
                                    "page elements read"
                                );
                                // Answered even when none was found: the engine waits for it.
                                let _ = events.send(AccessibilityEvent::PageElements(elements));
                            }
                            Request::Screen => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("screen read impossible: no event channel");
                                    return;
                                };
                                let started = Instant::now();
                                // SAFETY: plain Win32 call with no preconditions.
                                let hwnd = unsafe { GetForegroundWindow() };
                                let text = uia
                                    .as_ref()
                                    .and_then(|uia| crate::window_text::window_runs(uia, hwnd))
                                    .unwrap_or_default();
                                tracing::debug!(
                                    runs = text.runs.len(),
                                    layout = ?text.layout,
                                    ms = started.elapsed().as_millis(),
                                    "screen text read"
                                );
                                // Answered even when empty: the engine keeps the window's model.
                                let _ = events.send(AccessibilityEvent::ScreenText(text));
                            }
                            Request::Controls => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("window read impossible: no event channel");
                                    return;
                                };
                                let started = Instant::now();
                                // SAFETY: plain Win32 call with no preconditions.
                                let hwnd = unsafe { GetForegroundWindow() };
                                let controls = uia
                                    .as_ref()
                                    .and_then(|uia| crate::uia_capture::window_subtree(uia, hwnd))
                                    .map(|tree| {
                                        okur_windows_model::window_walk::window_controls(&tree)
                                    })
                                    .unwrap_or_default();
                                tracing::debug!(
                                    controls = controls.len(),
                                    ms = started.elapsed().as_millis(),
                                    "window controls read"
                                );
                                // Answered even when empty: Say Window then says nothing.
                                let _ = events.send(AccessibilityEvent::WindowControls(controls));
                            }
                            Request::Recognize(area, language) => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("recognition impossible: no event channel");
                                    return;
                                };
                                let started = Instant::now();
                                let words =
                                    crate::ocr::recognize(area, &language).unwrap_or_else(|e| {
                                        tracing::warn!("recognition failed: {e}");
                                        Vec::new()
                                    });
                                tracing::debug!(
                                    ?area,
                                    words = words.len(),
                                    ms = started.elapsed().as_millis(),
                                    "screen recognized"
                                );
                                // Answered even when none: the engine waits for it.
                                let _ = events.send(AccessibilityEvent::Recognized(words));
                            }
                            Request::RecognizeFile(language) => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("recognition impossible: no event channel");
                                    return;
                                };
                                let started = Instant::now();
                                let recognition =
                                    crate::file_text::recognize_selected_file(&language, || {
                                        let _ =
                                            events.send(AccessibilityEvent::FileRecognitionStarted);
                                    });
                                tracing::debug!(
                                    lines = recognition.lines().count(),
                                    ms = started.elapsed().as_millis(),
                                    "file recognized"
                                );
                                let _ =
                                    events.send(AccessibilityEvent::FileRecognized(recognition));
                            }
                            Request::Copy(text) => {
                                if let Err(e) = super::set_clipboard_text(&text) {
                                    tracing::warn!("copy to the clipboard failed: {e}");
                                }
                            }
                            Request::MouseToText(text, offset) => {
                                if !text_origin
                                    .zip(events)
                                    .is_some_and(|(origin, events)| origin.current(events))
                                {
                                    return;
                                }
                                if !crate::text_context::mouse_to_character_in_edit(&text, offset) {
                                    tracing::debug!(offset, "mouse not moved: not a Win32 edit");
                                }
                            }
                            Request::MouseToObject(id) => {
                                let Some(window) = page_window() else {
                                    return;
                                };
                                match xa11y_windows::ia2::chromium_object_location(window, id) {
                                    Ok(place) if page_current() => mouse_onto(place),
                                    Ok(_) => {}
                                    Err(e) => tracing::debug!("no place for IA2 object {id}: {e}"),
                                }
                            }
                            Request::MouseToUiaObject(id) => {
                                let Some(uia) = uia.as_ref() else {
                                    return;
                                };
                                let Some(window) = page_window() else {
                                    return;
                                };
                                match uia_object_location(uia, window, &id) {
                                    Ok(place) if page_current() => mouse_onto(place),
                                    Ok(_) => {}
                                    Err(e) => {
                                        tracing::debug!("no place for UIA object {id:?}: {e}")
                                    }
                                }
                            }
                            Request::Track(id, node) => {
                                let Some(events) = events else {
                                    return;
                                };
                                let Some(window) = page_window() else {
                                    return;
                                };
                                let started = Instant::now();
                                let place = xa11y_windows::ia2::chromium_object_location;
                                let before = place(window, id).ok();
                                // An object in view is framed at once: the scroll would not
                                // move it (IA2's "anywhere"), and waiting for the page held
                                // this lane 80 ms on every move (second review, 2026-11-03).
                                let in_view = before.is_some_and(|rect| in_page_view(window, rect));
                                if !in_view && page_current() {
                                    if let Err(e) = xa11y_windows::ia2::chromium_scroll_to_object_if(
                                        window,
                                        id,
                                        page_current,
                                    ) {
                                        tracing::debug!("IA2 object {id} not scrolled to: {e}");
                                    }
                                    // Chromium scrolls in the page's own process: the place
                                    // is asked for until the page has moved and told its new
                                    // bounds, at most TRACK_SETTLE.
                                    while page_current() && started.elapsed() < TRACK_SETTLE {
                                        std::thread::sleep(TRACK_POLL);
                                        if place(window, id).ok() != before {
                                            break;
                                        }
                                    }
                                }
                                if !page_current() {
                                    return;
                                }
                                match place(window, id) {
                                    Ok(rect) if page_current() => {
                                        tracing::debug!(
                                            node,
                                            ?rect,
                                            ms = started.elapsed().as_millis(),
                                            "reading highlight placed"
                                        );
                                        let _ = events.send_scoped(
                                            AccessibilityEvent::TrackedPlace { node, rect },
                                            operation_epoch.get(),
                                        );
                                    }
                                    Ok(_) => {}
                                    Err(e) => tracing::debug!("no place for IA2 object {id}: {e}"),
                                }
                            }
                            Request::Caret(text, offset) => {
                                if !text_origin
                                    .zip(events)
                                    .is_some_and(|(origin, events)| origin.current(events))
                                {
                                    return;
                                }
                                if !crate::text_context::move_caret_in_edit(&text, offset) {
                                    tracing::debug!(offset, "caret not moved: not a Win32 edit");
                                }
                            }
                            Request::ListWindows => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("window list impossible: no event channel");
                                    return;
                                };
                                let windows = crate::top_windows::list();
                                tracing::debug!(windows = windows.len(), "windows listed");
                                let _ = events.send(AccessibilityEvent::TopWindows(windows));
                            }
                            Request::SwitchTo(id) => crate::top_windows::switch_to(id),
                            Request::Close(id) => crate::top_windows::close(id),
                            Request::ElementInformation(id) => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!(
                                        "element information impossible: no event channel"
                                    );
                                    return;
                                };
                                let started = Instant::now();
                                // SAFETY: plain Win32 call with no preconditions.
                                let window = unsafe {
                                    windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()
                                };
                                let elements: Vec<okur_core::event::ElementDetails> =
                                    xa11y_windows::ia2::chromium_object_chain(window, id)
                                        .map_err(|e| {
                                            tracing::debug!("element information not read: {e}")
                                        })
                                        .unwrap_or_default()
                                        .iter()
                                        .filter_map(okur_windows_model::element_info::details)
                                        .collect();
                                tracing::debug!(
                                    elements = elements.len(),
                                    ms = started.elapsed().as_millis(),
                                    "element information read"
                                );
                                // Answered even when empty: the engine waits for it.
                                let _ =
                                    events.send(AccessibilityEvent::ElementInformation(elements));
                            }
                            Request::Point(x, y) => {
                                let (Some(uia), Some(events)) = (uia.as_ref(), events.as_ref())
                                else {
                                    return;
                                };
                                let started = Instant::now();
                                let Some((chain, texts)) = crate::mouse_point::read(uia, x, y)
                                else {
                                    return;
                                };
                                tracing::debug!(
                                    ms = started.elapsed().as_millis(),
                                    "mouse point read"
                                );
                                let point = okur_windows_model::event_trace::TracePoint {
                                    at: [x, y],
                                    texts,
                                };
                                let _ = events.send(
                                    okur_windows_model::event_trace::mouse_point_event(
                                        &chain, &point,
                                    ),
                                );
                            }
                            Request::ListTray => {
                                let Some(events) = events.as_ref() else {
                                    tracing::warn!("tray list impossible: no event channel");
                                    return;
                                };
                                let icons = uia
                                    .as_ref()
                                    .map(crate::uia_capture::tray_icons)
                                    .unwrap_or_default();
                                tracing::debug!(icons = icons.len(), "tray icons listed");
                                let _ = events.send(AccessibilityEvent::TrayIcons(icons));
                            }
                        }
                    }));
                    if served.is_err() {
                        if let Some(events) = events {
                            events.fault("Windows application action panic");
                        }
                        tracing::error!(kind, "application action panicked; worker stops");
                        return;
                    }
                }
            }
        }

        fn send(&self, request: Request) -> bool {
            let lane = if request.is_bulk() {
                &self.bulk
            } else {
                &self.requests
            };
            if self.events.as_ref().is_some_and(EventSink::is_closed) {
                return false;
            }
            let text_origin = if matches!(
                request,
                Request::Text(..) | Request::Caret(..) | Request::MouseToText(..)
            ) {
                self.events.as_ref().map(TextOrigin::capture)
            } else {
                None
            };
            // SAFETY: read-only foreground query, never a provider call.
            let key_origin = matches!(request, Request::Keys(..))
                .then(|| unsafe { GetForegroundWindow() }.0 as isize);
            let page_origin = if matches!(
                request,
                Request::Object(..)
                    | Request::UiaObject(..)
                    | Request::MouseToObject(..)
                    | Request::MouseToUiaObject(..)
                    | Request::Track(..)
            ) {
                let Some(events) = self.events.as_ref() else {
                    return false;
                };
                let Some(target) = self.page_target.try_lock().ok().and_then(|target| *target)
                else {
                    return false;
                };
                // SAFETY: read-only window identity, no native provider access.
                let front = unsafe { GetForegroundWindow() };
                let pid = window_pid(front);
                let helper = crate::ui_spawner::helper_pid();
                let returning = pid != 0 && pid == helper && front.0 as isize != target.window;
                if !returning
                    && !target.current(
                        front.0 as isize,
                        pid,
                        events.document_epoch().current(),
                        false,
                    )
                {
                    return false;
                }
                Some(PageActionOrigin {
                    target,
                    helper: returning.then_some(helper),
                })
            } else {
                None
            };
            match lane.try_send(QueuedRequest {
                request,
                text_origin,
                key_origin,
                page_origin,
            }) {
                Ok(()) => true,
                Err(_) => {
                    if let Some(events) = &self.events {
                        events.fault("Windows application actions");
                    } else {
                        tracing::error!("Windows application action queue unavailable");
                    }
                    false
                }
            }
        }

        /// Acts on a page node's live object: by its IA2 uniqueID, or, for a page read through
        /// UIA (while its IA2 capture is still running), by its UIA RuntimeId.
        fn act(&self, node: &okur_core::AomNode, action: Ia2Action) -> bool {
            if let Some(id) = unique_id(node) {
                return self.send(Request::Object(id, action));
            }
            runtime_id(node).is_some_and(|id| self.send(Request::UiaObject(id, action)))
        }
    }

    /// Where the UIA element with RuntimeId `id` in the window in front is on the screen:
    /// `[left, top, width, height]`.
    fn uia_object_location(
        uia: &IUIAutomation,
        window: HWND,
        id: &[i32],
    ) -> Result<[i32; 4], String> {
        use xa11y_windows::uia_element::find_by_runtime_id;
        // SAFETY: plain Win32 and UIA calls on valid objects.
        let root = unsafe { uia.ElementFromHandle(window) }.map_err(|e| e.to_string())?;
        let element = find_by_runtime_id(uia, &root, id).ok_or("not found")?;
        if xa11y_windows::uia_element::runtime_id(&element).as_deref() != Some(id) {
            return Err("page location identity mismatch".into());
        }
        // SAFETY: a UIA property read on a valid element.
        let rect = unsafe { element.CurrentBoundingRectangle() }.map_err(|e| e.to_string())?;
        Ok([
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        ])
    }

    /// The mouse onto the start of a place `[left, top, width, height]`: a pixel in, half its
    /// first line down (a line taken as 20 pixels at most).
    fn mouse_onto([left, top, _width, height]: [i32; 4]) {
        use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
        let y = top + height.clamp(0, 20) / 2;
        // SAFETY: a plain Win32 call moving the pointer.
        let _ = unsafe { SetCursorPos(left + 1, y) };
    }

    /// Focuses or activates the UIA element with RuntimeId `id` in the window in front.
    fn perform_uia_action(
        uia: &IUIAutomation,
        window: HWND,
        id: &[i32],
        action: Ia2Action,
        current: impl Fn() -> bool,
    ) -> Result<(), String> {
        use xa11y_windows::uia_element::{do_default_action, find_by_runtime_id};
        // SAFETY: plain Win32 and UIA calls on valid objects.
        let root = unsafe { uia.ElementFromHandle(window) }.map_err(|e| e.to_string())?;
        let element = find_by_runtime_id(uia, &root, id).ok_or("not found")?;
        if !current()
            || xa11y_windows::uia_element::runtime_id(&element).as_deref() != Some(id)
            || !current()
        {
            return Err("page action target changed".into());
        }
        match action {
            // SAFETY: a UIA call on a valid element.
            Ia2Action::Focus => unsafe { element.SetFocus() }.map_err(|e| e.to_string()),
            // Focus first, as IA2's default action leaves it on the object: its state
            // changes are then the focused control's, which are read.
            Ia2Action::DefaultAction => {
                // SAFETY: a UIA call on a valid element.
                let _ = unsafe { element.SetFocus() };
                if !current() {
                    return Err("page action target changed".into());
                }
                do_default_action(&element).map_err(|e| e.to_string())
            }
        }
    }

    /// A state of Word's that a key just passed on changes (Track Changes, a paragraph's
    /// alignment, a font size), read once Word has acted on it: polled until it differs from its first read,
    /// or the settle time passes (Word had acted before the first read, or nothing changed).
    fn after_word_key<T: PartialEq>(read: impl Fn() -> Option<T>) -> Option<T> {
        let started = Instant::now();
        let first = read();
        while started.elapsed() < SETTLE {
            std::thread::sleep(POLL);
            let now = read();
            if now != first {
                return now;
            }
        }
        first
    }

    /// The field's state once the application has acted on the key.
    ///
    /// An idle application acts on a key before a read made as the key is passed on can
    /// reach it, so such a read is no "before": with it, an arrow key often waited the whole
    /// settle time for a change that had already happened (p90 280 ms, `okur-lab latency`). The
    /// field as the engine last knew it (`known`) is the "before". After a short head start
    /// the field is read; unchanged, it is polled until it changes or the settle time passes
    /// (a key at a boundary changes nothing). Without a known state, a first read is the
    /// "before", as it was.
    fn read_after_key(
        uia: &IUIAutomation,
        known: Option<TextContext>,
        in_page: bool,
    ) -> Option<TextContext> {
        if crate::text_context::focus_is_password(uia) {
            return None;
        }
        // A key can have changed a form field the text shows nothing of.
        crate::text_context::forget_form_fields();
        if !in_page {
            return read_other_after_key(uia, known);
        }
        // SAFETY: plain Win32 call with no preconditions.
        let window = unsafe { GetForegroundWindow() };
        match xa11y_windows::ia2::ChromiumTextField::focused(window) {
            // A field whose paragraphs are objects of their own (Google Docs with braille
            // support): its IA2 text is those objects, and UIA reads it as one text, with
            // the caret where it is in it and the font there.
            Ok(Some(field)) if field.is_compound() => {
                read_other_after_key(uia, known).map(crate::text_context::with_paragraph_alignment)
            }
            Ok(Some(field)) => read_chromium_after_key(&field, known),
            Ok(None) => None,
            // Not a Chromium window.
            Err(_) => read_other_after_key(uia, known),
        }
    }

    /// A page's field (a web editor, a text area) after a key. The field is found once,
    /// and its caret, selection and length are polled every couple of milliseconds until
    /// they differ from what the engine knew; then its text is read once. Reading the whole
    /// field each time (a window's object, its focus, all its text: about 7 ms) every 15 ms
    /// kept a web editor's arrow keys at 33–43 ms (vscode.dev, `okur-lab latency`).
    fn read_chromium_after_key(
        field: &xa11y_windows::ia2::ChromiumTextField,
        known: Option<TextContext>,
    ) -> Option<TextContext> {
        use crate::text_context::{from_ia2, ia2_position};
        let started = Instant::now();
        let before = match &known {
            Some(known) => {
                std::thread::sleep(HEAD_START);
                Some(ia2_position(known))
            }
            None => field.position().ok(),
        };
        let mut now = field.position().ok();
        while now == before && started.elapsed() < SETTLE {
            std::thread::sleep(FIELD_POLL);
            now = field.position().ok();
        }
        // A selection still being extended is read once two reads agree.
        if now != before && now.is_some_and(|p| p.selection.is_some()) {
            loop {
                std::thread::sleep(POLL);
                let again = field.position().ok();
                if again == now || started.elapsed() >= SETTLE * 2 {
                    break;
                }
                now = again;
            }
        }
        field.state().ok().map(from_ia2)
    }

    /// Any other field after a key, read whole each time.
    fn read_other_after_key(
        uia: &IUIAutomation,
        known: Option<TextContext>,
    ) -> Option<TextContext> {
        let started = Instant::now();
        // Until the key has acted, only the text, the caret and the selection are compared
        // (`same_place`): each poll reads them alone, and the place settled is read whole once.
        let (before, mut now) = match known {
            Some(known) => {
                std::thread::sleep(HEAD_START);
                (Some(known), read_place_outside_page(uia))
            }
            None => {
                let before = read_place_outside_page(uia);
                (before.clone(), before)
            }
        };
        // A key at an edge (Home at a line's start, Down on the last line) changes nothing,
        // and the field was read again and again for the whole settle time, 250 ms before
        // speech (performance review 2026-10-23, P3). Once the application has taken the key
        // and the field read after is still the same, twice over, the key changed nothing.
        let mut unchanged_after_taken = 0;
        while super::same_place(&now, &before) && started.elapsed() < SETTLE {
            if unchanged_after_taken < 2 && focus_has_taken_its_keys() {
                now = read_place_outside_page(uia);
                if super::same_place(&now, &before) {
                    unchanged_after_taken += 1;
                    if unchanged_after_taken == 2 {
                        tracing::debug!(
                            ms = started.elapsed().as_millis(),
                            "the key changed nothing"
                        );
                        break;
                    }
                }
                continue;
            }
            std::thread::sleep(POLL);
            now = read_place_outside_page(uia);
        }
        // A selection still being extended (Ctrl+Shift+End over many lines) is read once two
        // reads agree; a caret move is read at once.
        if !super::same_place(&now, &before) && now.as_ref().is_some_and(|c| c.selection.is_some())
        {
            loop {
                std::thread::sleep(POLL);
                let again = read_place_outside_page(uia);
                if super::same_place(&again, &now) || started.elapsed() >= SETTLE * 2 {
                    break;
                }
                now = again;
            }
        }
        // The place settled, read whole: its font, its word and Word's structure.
        now.and_then(|_| read_focused_outside_page(uia))
    }

    impl Drop for WindowsActions {
        fn drop(&mut self) {
            self.mouse_stop
                .store(true, std::sync::atomic::Ordering::Release);
            if let Some(thread) = self.mouse_thread.take() {
                crate::join_within(thread, Duration::from_millis(500));
            }
        }
    }

    impl okur_core::actions::ApplicationActions for WindowsActions {
        fn bind_live_page(&self, epoch: u64) {
            let target = crate::events::windows::source_window(epoch).and_then(|window| {
                let pid = window_pid(HWND(window as *mut core::ffi::c_void));
                (pid != 0).then_some(PageTarget { window, pid, epoch })
            });
            if let Ok(mut known) = self.page_target.lock() {
                *known = target;
            }
        }

        fn foreground_title_if_changed(&self, known_window: Option<&str>) -> Option<String> {
            use windows::Win32::System::Threading::GetCurrentProcessId;
            use windows::Win32::UI::WindowsAndMessaging::{
                GetClassNameW, GetWindowTextW, GetWindowThreadProcessId,
            };
            // SAFETY: local Win32 identity/caption queries. For another process,
            // GetWindowTextW reads the system caption rather than sending WM_GETTEXT.
            unsafe {
                let window = GetForegroundWindow();
                if window.is_invalid() {
                    return None;
                }
                let identity = (window.0 as isize).to_string();
                if known_window == Some(identity.as_str()) {
                    return None;
                }
                let mut pid = 0u32;
                if GetWindowThreadProcessId(window, Some(&mut pid)) == 0
                    || pid == 0
                    || pid == GetCurrentProcessId()
                {
                    return None;
                }
                let mut class = [0u16; 128];
                let count = usize::try_from(GetClassNameW(window, &mut class)).ok()?;
                let class = String::from_utf16_lossy(class.get(..count)?);
                if matches!(class.as_str(), "Progman" | "WorkerW" | "#32768") {
                    return None;
                }
                let mut caption = [0u16; 512];
                let count = usize::try_from(GetWindowTextW(window, &mut caption)).ok()?;
                let title = String::from_utf16_lossy(caption.get(..count)?);
                (!title.trim().is_empty() && window == GetForegroundWindow()).then_some(title)
            }
        }

        fn focus(&self, node: &okur_core::AomNode) -> bool {
            self.act(node, Ia2Action::Focus)
        }

        fn activate(&self, node: &okur_core::AomNode) -> bool {
            self.act(node, Ia2Action::DefaultAction)
        }

        fn correlates_text_reads(&self) -> bool {
            true
        }

        fn read_at_caret_tagged(
            &self,
            before: Option<&TextContext>,
            in_page: bool,
            request: u64,
        ) -> bool {
            self.send(Request::Text(
                before.cloned().map(Box::new),
                in_page,
                Some(request),
            ))
        }

        fn read_at_caret(&self, before: Option<&TextContext>, in_page: bool) -> bool {
            self.send(Request::Text(before.cloned().map(Box::new), in_page, None))
        }

        fn read_text(&self) -> bool {
            self.send(Request::TextNow)
        }

        fn move_to_cell(&self, before: Option<&TextContext>, row: usize, column: usize) -> bool {
            self.send(Request::Cell(before.cloned().map(Box::new), row, column))
        }

        fn read_document_headings(&self) -> bool {
            self.send(Request::DocumentHeadings)
        }

        fn read_document_links(&self) -> bool {
            self.send(Request::DocumentLinks)
        }

        fn read_line_spacing(&self) -> bool {
            self.send(Request::LineSpacing)
        }

        fn activate_document_link(&self, index: usize) -> bool {
            self.send(Request::ActivateDocumentLink(index))
        }

        fn read_document_fields(&self) -> bool {
            self.send(Request::DocumentFields)
        }

        fn move_to_document_field(&self, before: Option<&TextContext>, index: usize) -> bool {
            self.send(Request::Field(before.cloned().map(Box::new), index))
        }

        fn read_document_notes(&self, kind: okur_core::NoteKind) -> bool {
            self.send(Request::DocumentNotes(kind))
        }

        fn move_to_document_note(
            &self,
            before: Option<&TextContext>,
            kind: okur_core::NoteKind,
            index: usize,
        ) -> bool {
            self.send(Request::Note(before.cloned().map(Box::new), kind, index))
        }

        fn read_document_view(&self) -> bool {
            self.send(Request::DocumentView)
        }

        fn read_app_window_texts(&self) -> bool {
            self.send(Request::AppWindowTexts)
        }

        fn read_status_bar(&self) -> bool {
            self.send(Request::StatusBar)
        }

        fn read_sheet_place(&self, cells: okur_core::actions::SheetCells) -> bool {
            self.send(Request::SheetPlace(cells))
        }

        fn read_sheet_list(&self, kind: okur_core::SheetListKind) -> bool {
            self.send(Request::SheetList(kind))
        }

        fn move_to_sheet_entry(&self, kind: okur_core::SheetListKind, target: &str) -> bool {
            self.send(Request::SheetEntry(kind, target.to_owned()))
        }

        fn write_sheet_note(&self, text: &str) -> bool {
            self.send(Request::SheetNote(text.to_owned()))
        }

        fn open_sheet_tabs_menu(&self) -> bool {
            self.send(Request::SheetTabsMenu)
        }

        fn read_word_key(&self, key: okur_core::WordKey) -> bool {
            self.send(Request::WordKey(key))
        }

        fn read_document_paragraphs(&self) -> bool {
            self.send(Request::DocumentParagraphs)
        }

        fn move_to_paragraph(&self, before: Option<&TextContext>, paragraph: usize) -> bool {
            self.send(Request::Paragraph(before.cloned().map(Box::new), paragraph))
        }

        fn move_caret(&self, context: &TextContext, offset: usize) -> bool {
            self.send(Request::Caret(context.text.clone(), offset))
        }

        fn move_mouse_to_text(&self, context: &TextContext, offset: usize) -> bool {
            self.send(Request::MouseToText(context.text.clone(), offset))
        }

        fn move_mouse_to_node(&self, node: &okur_core::AomNode) -> bool {
            if let Some(id) = unique_id(node) {
                return self.send(Request::MouseToObject(id));
            }
            runtime_id(node).is_some_and(|id| self.send(Request::MouseToUiaObject(id)))
        }

        /// A page read through IA2 (Chromium's); not yet one read through UIA.
        fn track_node(&self, node: &okur_core::AomNode) -> bool {
            unique_id(node).is_some_and(|id| self.send(Request::Track(id, node.id)))
        }

        fn read_window(&self, window: bool) -> bool {
            self.send(Request::Window(window))
        }

        fn list_windows(&self) -> bool {
            self.send(Request::ListWindows)
        }

        fn switch_to_window(&self, id: u64) -> bool {
            self.send(Request::SwitchTo(id))
        }

        fn close_window(&self, id: u64) -> bool {
            self.send(Request::Close(id))
        }

        fn list_tray_icons(&self) -> bool {
            self.send(Request::ListTray)
        }

        fn read_at_point(&self, x: i32, y: i32) -> bool {
            self.send(Request::Point(x, y))
        }

        fn read_screen(&self) -> bool {
            self.send(Request::Screen)
        }

        fn read_window_controls(&self) -> bool {
            self.send(Request::Controls)
        }

        fn recognize(&self, area: okur_core::actions::RecognitionArea, language: &str) -> bool {
            self.send(Request::Recognize(area, language.to_owned()))
        }

        fn recognize_selected_file(&self, language: &str) -> bool {
            self.send(Request::RecognizeFile(language.to_owned()))
        }

        /// At once, not queued: the bulk lane is busy with the file.
        fn cancel_file_recognition(&self) {
            crate::file_text::cancel();
        }

        fn click_mouse(&self, x: i32, y: i32, click: okur_core::actions::MouseClick) -> bool {
            // SAFETY: read-only window identity. Delay only for our own closing UI.
            let front = unsafe { GetForegroundWindow() };
            let helper = crate::ui_spawner::helper_pid();
            let own_dialog = helper != 0 && window_pid(front) == helper;
            self.queue_mouse(super::MouseRequest::Click {
                x,
                y,
                click,
                front: front.0 as isize,
                own_dialog,
            })
        }

        fn read_element_information(&self, unique_id: &str) -> bool {
            unique_id
                .parse::<i32>()
                .is_ok_and(|id| self.send(Request::ElementInformation(id)))
        }

        fn read_page_elements(&self, ids: &[&str]) -> bool {
            self.send(Request::PageElements(
                ids.iter().map(|id| (*id).to_owned()).collect(),
            ))
        }

        fn refresh_page(&self) -> bool {
            crate::events::windows::refresh_page_for_focus()
        }

        fn page_changed(&self, now: bool) -> bool {
            crate::events::windows::refresh_changed_page(now)
        }

        fn presses_keys(&self) -> bool {
            true
        }

        /// The keys held for one of Okur's dialogs, in one `SendInput` call, marked as the
        /// screen reader's own.
        fn press_again(&self, events: &[okur_core::input::KeyEvent]) -> bool {
            let mut strokes = Vec::new();
            let unpressable = events
                .iter()
                .filter(|event| !strokes_again(event, &mut strokes))
                .count();
            crate::key_input::send_strokes(&strokes, crate::hook::windows::INJECTED_MARK)
                && unpressable == 0
        }

        fn press(&self, chord: &[okur_core::Key]) -> bool {
            let keys: Option<Vec<u16>> = chord.iter().map(virtual_key).collect();
            keys.is_some_and(|keys| self.send(Request::Keys(keys)))
        }

        fn copy_text(&self, text: &str) -> bool {
            self.send(Request::Copy(text.to_owned()))
        }

        fn clipboard_text(&self) -> Option<String> {
            crate::actions::clipboard_text()
        }

        fn clipboard_change_stamp(&self) -> Option<u64> {
            use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
            // SAFETY: content-free, read-only window-station metadata.
            let stamp = unsafe { GetClipboardSequenceNumber() };
            (stamp != 0).then_some(u64::from(stamp))
        }

        fn clipboard_copy_observed(&self, before: u64, expected: &str) -> bool {
            super::observed_clipboard_copy(before, expected)
        }

        fn drag_mouse(&self, from: (i32, i32), to: (i32, i32)) -> bool {
            // SAFETY: read-only window identity.
            let front = unsafe { GetForegroundWindow() };
            self.queue_mouse(super::MouseRequest::Drag {
                from,
                to,
                front: front.0 as isize,
            })
        }

        fn move_mouse(&self, x: i32, y: i32) -> bool {
            use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
            // SAFETY: plain Win32 call; it only moves the pointer.
            unsafe { SetCursorPos(x, y) }.is_ok()
        }

        fn mouse_landing(&self, x: i32, y: i32) -> (i32, i32) {
            match crate::actions::primary_screen_size() {
                Some((width, height)) => (
                    okur_core::actions::normalized_landing(x, width),
                    okur_core::actions::normalized_landing(y, height),
                ),
                None => (x, y),
            }
        }
    }

    #[cfg(test)]
    mod target_tests {
        use super::PageTarget;

        #[test]
        fn page_target_rejects_other_window_process_or_document() {
            let target = PageTarget {
                window: 1,
                pid: 2,
                epoch: 3,
            };
            assert!(target.current(1, 2, 3, false));
            assert!(!target.current(2, 2, 3, false));
            assert!(!target.current(1, 3, 3, false));
            assert!(!target.current(1, 2, 4, false));
            assert!(target.current(1, 2, 4, true));
            assert!(!target.current(2, 2, 4, true));
        }
    }
}

/// The primary screen's width and height in pixels, over which an absolute mouse move's
/// coordinates go; `None` when Windows gives none.
pub fn primary_screen_size() -> Option<(i32, i32)> {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    // SAFETY: plain metric queries.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    (width > 0 && height > 0).then_some((width, height))
}

/// The active cell of Excel's window in front and `cells` around it, read right away on the
/// calling thread.
fn sheet_place_now(cells: okur_core::actions::SheetCells) -> Option<okur_core::SheetPlace> {
    crate::excel_om::sheet_place(front_sheet_grid()?, cells)
}

/// Excel's grid window in the window in front.
fn front_sheet_grid() -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: a plain query.
    crate::excel_om::grid_window(unsafe { GetForegroundWindow() })
}

/// One of JAWS's lists of Excel's window in front, with the active cell's column's letters,
/// read right away on the calling thread.
fn sheet_list_now(kind: okur_core::SheetListKind) -> Option<(String, Vec<okur_core::SheetEntry>)> {
    crate::excel_om::sheet_list(front_sheet_grid()?, kind)
}

/// Captures the foreground Chromium window's page through IA2 and maps it with
/// [`okur_windows_model::ia2_snapshot::ia2_to_aom`]: the same pipeline the parity harness verifies.
///
/// When IA2 yields no page (only Chrome's "Chrome Legacy Window" placeholder), the UIA
/// capture and [`okur_windows_model::uia_snapshot::to_aom`] are used instead. Page actions need IA2
/// uniqueIDs, so a UIA page can be read but not acted on.
pub fn capture_foreground_page() -> Result<okur_core::AomNode, crate::PlatformError> {
    // SAFETY: plain Win32 foreground query.
    let window = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    capture_window_page(window, || true)
}

/// The original window survives both provider paths; cancellation/epoch
/// validation occurs before the fallback, never a new foreground lookup.
pub(crate) fn capture_window_page(
    window: windows::Win32::Foundation::HWND,
    current: impl Fn() -> bool,
) -> Result<okur_core::AomNode, crate::PlatformError> {
    if !current() {
        return Err(crate::PlatformError::NoDocumentFound);
    }
    let ia2 = crate::ia2_capture::capture_window_document(window, None, None);
    if !current() {
        return Err(crate::PlatformError::NoDocumentFound);
    }
    match ia2 {
        Ok(snapshot) if snapshot.root.node_count() > 1 => {
            Ok(okur_windows_model::ia2_snapshot::ia2_to_aom(&snapshot.root))
        }
        other => {
            tracing::warn!(
                "IA2 page capture unusable ({} node(s)); falling back to UIA",
                other.as_ref().map(|s| s.root.node_count()).unwrap_or(0)
            );
            let snapshot = crate::uia_capture::capture_window_document(window, None, None)?;
            if !current() {
                return Err(crate::PlatformError::NoDocumentFound);
            }
            Ok(okur_windows_model::uia_snapshot::to_aom(&snapshot.root))
        }
    }
}

/// How long [`clipboard_text`] waits for the clipboard: well within the time the keyboard
/// hook, which asks for it, may take over a key.
const CLIPBOARD_WAIT: std::time::Duration = std::time::Duration::from_millis(150);

/// The clipboard's Unicode text (CF_UNICODETEXT), if it holds any and answers within
/// [`CLIPBOARD_WAIT`]. Read on a thread of its own: text put on the clipboard for later
/// rendering is asked of its owner (`WM_RENDERFORMAT`), and a hung owner would hold the
/// keyboard hook that asks (performance review 2026-10-23, P2); such a read finishes, or not,
/// on its own thread.
pub fn clipboard_text() -> Option<String> {
    clipboard_text_with_limit(None)
}

/// Existing single in-flight clipboard acquisition; the feedback path adds a
/// native-size bound before mapping or copying the clipboard payload.
fn clipboard_text_with_limit(max_units: Option<usize>) -> Option<String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    // One read at a time: a hung owner kept each read's thread, and the clipboard open in it,
    // for every press (performance review 2026-11-02, live path finding 13).
    static READING: AtomicBool = AtomicBool::new(false);
    if READING.swap(true, Ordering::SeqCst) {
        tracing::warn!("the clipboard's last read has not ended");
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("clipboard read".to_owned())
        .spawn(move || {
            let text = read_clipboard_text(max_units);
            READING.store(false, Ordering::SeqCst);
            let _ = tx.send(text);
        });
    if spawned.is_err() {
        READING.store(false, Ordering::SeqCst);
        return None;
    }
    match rx.recv_timeout(CLIPBOARD_WAIT) {
        Ok(text) => text,
        Err(_) => {
            tracing::warn!("the clipboard did not answer in time");
            None
        }
    }
}

/// Verify ordinary application-owned copy feedback without rewriting the
/// clipboard, retrying the native action or inferring a C0 typed receipt.
/// A delayed render, missing owner, different process, concurrent clipboard
/// mutation or unavailable read is not a successful observation.
fn observed_clipboard_copy(before: u64, expected: &str) -> bool {
    use windows::Win32::System::DataExchange::{GetClipboardOwner, GetClipboardSequenceNumber};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    const MAX_UNITS: usize = 262_144;
    if expected.is_empty() || expected.encode_utf16().count() >= MAX_UNITS {
        return false;
    }
    let pid = |window| {
        let mut pid = 0u32;
        // SAFETY: metadata only; invalid windows return no process identity.
        let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        (thread != 0 && pid != 0).then_some(pid)
    };
    // SAFETY: read-only native foreground and clipboard metadata.
    let (front, focus, sequence, owner) = unsafe {
        (
            GetForegroundWindow(),
            crate::event_capture::keyboard_focus_window(),
            GetClipboardSequenceNumber(),
            GetClipboardOwner().ok(),
        )
    };
    if sequence == 0 || u64::from(sequence) <= before || front.is_invalid() || focus.is_invalid() {
        return false;
    }
    let Some(owner) = owner else {
        return false;
    };
    let Some(process) = pid(front) else {
        return false;
    };
    if pid(owner) != Some(process) || pid(focus) != Some(process) {
        return false;
    }
    let matched =
        clipboard_text_with_limit(Some(MAX_UNITS)).is_some_and(|actual| actual == expected);
    // SAFETY: confirm the same foreground, focus and clipboard owner/sequence
    // after bounded acquisition; do not infer a new generation from equality.
    matched
        && unsafe {
            GetForegroundWindow() == front
                && crate::event_capture::keyboard_focus_window() == focus
                && GetClipboardSequenceNumber() == sequence
                && GetClipboardOwner().ok() == Some(owner)
        }
}

/// The clipboard's Unicode text, read on the calling thread.
fn read_clipboard_text(max_units: Option<usize>) -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: the clipboard is opened and closed here; the data is only read while locked,
    // within the block's size, up to its terminating zero.
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|data| {
            let block = HGLOBAL(data.0);
            let units = GlobalSize(block) / 2;
            if max_units.is_some_and(|limit| units > limit) {
                return None;
            }
            let ptr = GlobalLock(block).cast::<u16>();
            if ptr.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(ptr, units);
            let len = all.iter().position(|&unit| unit == 0).unwrap_or(units);
            let text = String::from_utf16_lossy(all.get(..len).unwrap_or_default());
            let _ = GlobalUnlock(block);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Serialized mouse requests. Ordinary delayed actions never cross to a
/// different foreground application. The reader's own closing dialog is the
/// existing exception for tray actions; there is no further unbounded wait.
enum MouseRequest {
    Click {
        x: i32,
        y: i32,
        click: okur_core::actions::MouseClick,
        front: isize,
        own_dialog: bool,
    },
    Drag {
        from: (i32, i32),
        to: (i32, i32),
        front: isize,
    },
}

#[derive(Default)]
struct MouseButtons {
    left: bool,
    right: bool,
}

impl MouseButtons {
    fn transition(&mut self, right: bool, down: bool) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, VK_LBUTTON,
            VK_RBUTTON,
        };
        let held = if right {
            &mut self.right
        } else {
            &mut self.left
        };
        if *held == down {
            return true;
        }
        // Never release a button we did not press, or claim a physically held button.
        let key = if right { VK_RBUTTON } else { VK_LBUTTON };
        // SAFETY: read-only async key state.
        if down && unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0 {
            return false;
        }
        let flags = match (right, down) {
            (false, true) => MOUSEEVENTF_LEFTDOWN,
            (false, false) => MOUSEEVENTF_LEFTUP,
            (true, true) => MOUSEEVENTF_RIGHTDOWN,
            (true, false) => MOUSEEVENTF_RIGHTUP,
        };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        // SAFETY: one initialized mouse transition, so there is no ambiguous partial prefix.
        let sent = unsafe {
            SendInput(
                &[input],
                i32::try_from(std::mem::size_of::<INPUT>()).unwrap_or(0),
            )
        };
        if sent == 1 {
            *held = down;
            true
        } else {
            false
        }
    }

    fn release_all(&mut self) {
        // Best effort at shutdown. Never issue blanket releases of physical keys.
        for _ in 0..3 {
            let left = self.transition(false, false);
            let right = self.transition(true, false);
            if left && right {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if self.left || self.right {
            tracing::error!("synthetic mouse release failed");
        }
    }
}

impl Drop for MouseButtons {
    fn drop(&mut self) {
        self.release_all();
    }
}

fn drag_coordinate(start: i32, end: i32, step: i64) -> i32 {
    let start = i64::from(start);
    let end = i64::from(end);
    i32::try_from(start + (end - start) * step.clamp(0, 8) / 8).unwrap_or_default()
}

fn serve_mouse(
    rx: std::sync::mpsc::Receiver<MouseRequest>,
    events: Option<&okur_runtime::EventSink>,
    stop: &std::sync::atomic::AtomicBool,
) {
    use okur_core::actions::MouseClick;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetCursorPos};
    let closed = || {
        stop.load(std::sync::atomic::Ordering::Acquire)
            || events.is_some_and(okur_runtime::EventSink::is_closed)
    };
    // SAFETY: read-only foreground identity.
    let front = || unsafe { GetForegroundWindow() }.0 as isize;
    // SAFETY: ordinary pointer movement.
    let move_to = |x, y| unsafe { SetCursorPos(x, y) }.is_ok();
    let mut buttons = MouseButtons::default();
    while !closed() {
        let request = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(request) => request,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if closed() {
            break;
        }
        let ok = match request {
            MouseRequest::Click {
                x,
                y,
                click,
                front: origin,
                own_dialog,
            } => {
                // Release an owned button regardless of stale coordinates or foreground.
                if matches!(click, MouseClick::LeftUp | MouseClick::RightUp) {
                    buttons.transition(click == MouseClick::RightUp, false)
                } else {
                    if own_dialog {
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    if closed()
                        || (!own_dialog && (origin == 0 || front() != origin))
                        || (own_dialog && front() == origin)
                    {
                        continue;
                    }
                    if !move_to(x, y) {
                        false
                    } else {
                        let right =
                            matches!(click, MouseClick::RightSingle | MouseClick::RightDown);
                        let down_only =
                            matches!(click, MouseClick::LeftDown | MouseClick::RightDown);
                        if !down_only && if right { buttons.right } else { buttons.left } {
                            continue;
                        }
                        let count = if click == MouseClick::LeftDouble {
                            2
                        } else {
                            1
                        };
                        let mut ok = true;
                        for _ in 0..count {
                            if !buttons.transition(right, true) {
                                ok = false;
                                break;
                            }
                            if !down_only && !buttons.transition(right, false) {
                                ok = false;
                                break;
                            }
                        }
                        ok
                    }
                }
            }
            MouseRequest::Drag {
                from,
                to,
                front: origin,
            } => {
                if origin == 0 || front() != origin || buttons.left {
                    continue;
                }
                if !move_to(from.0, from.1) || !buttons.transition(false, true) {
                    false
                } else {
                    let mut ok = true;
                    for step in 1..=8 {
                        if closed()
                            || !move_to(
                                drag_coordinate(from.0, to.0, step),
                                drag_coordinate(from.1, to.1, step),
                            )
                        {
                            ok = false;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    // Release even if moving the pointer failed or shutdown started.
                    buttons.transition(false, false) && ok
                }
            }
        };
        if !ok {
            buttons.release_all();
            if let Some(events) = events {
                events.fault("Windows mouse action incomplete");
            }
            break;
        }
    }
}

#[cfg(test)]
mod mouse_safety_tests {
    use super::drag_coordinate;
    #[test]
    fn drag_interpolation_handles_full_coordinate_range() {
        assert_eq!(drag_coordinate(i32::MIN, i32::MAX, 0), i32::MIN);
        assert_eq!(drag_coordinate(i32::MIN, i32::MAX, 8), i32::MAX);
        assert_eq!(drag_coordinate(i32::MAX, i32::MIN, 8), i32::MIN);
        assert_eq!(drag_coordinate(-100, 100, 4), 0);
    }
}

/// Puts `text` on the clipboard as Unicode text (CF_UNICODETEXT).
pub fn set_clipboard_text(text: &str) -> Result<(), String> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: the clipboard is opened and closed here; the global block is sized for the
    // text and, once set, owned by the clipboard; not set, it is freed here.
    unsafe {
        OpenClipboard(None).map_err(|e| format!("OpenClipboard: {e}"))?;
        let result = (|| {
            EmptyClipboard().map_err(|e| format!("EmptyClipboard: {e}"))?;
            let block = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)
                .map_err(|e| format!("GlobalAlloc: {e}"))?;
            let target = GlobalLock(block).cast::<u16>();
            if target.is_null() {
                let _ = GlobalFree(Some(block));
                return Err("GlobalLock failed".to_owned());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
            let _ = GlobalUnlock(block);
            if let Err(e) = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(block.0))) {
                let _ = GlobalFree(Some(block));
                return Err(format!("SetClipboardData: {e}"));
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    }
}

/// Captures the foreground page through UIA alone, with one cached round trip: a page ready
/// to read in a fraction of the time the IA2 capture takes (GitHub's repository page, 1,182
/// objects: 160 ms against 3 s), without IA2's rendered line breaks and formatting runs.
/// The live screen reader reads this first and replaces it with
/// [`capture_foreground_page`]'s when that is done.
pub fn capture_foreground_page_quick() -> Result<okur_core::AomNode, crate::PlatformError> {
    // SAFETY: plain Win32 foreground query.
    let window = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    capture_window_page_quick(window)
}

pub(crate) fn capture_window_page_quick(
    window: windows::Win32::Foundation::HWND,
) -> Result<okur_core::AomNode, crate::PlatformError> {
    let snapshot = crate::uia_capture::capture_window_document_quick(window)?;
    Ok(okur_windows_model::uia_snapshot::to_aom(&snapshot.root))
}

#[cfg(test)]
mod tests {
    use super::same_place;

    fn read(caret: usize, alignment: Option<&str>) -> Option<okur_core::TextContext> {
        Some(okur_core::TextContext {
            text: "Second line".to_owned(),
            caret,
            selection: None,
            font: Some(okur_core::FontInfo {
                family: "Arial".to_owned(),
                alignment: alignment.map(str::to_owned),
                ..Default::default()
            }),
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        })
    }

    /// A poll without the paragraph's alignment is the same place as the read with it: a
    /// key has not acted until the text, caret or selection change.
    #[test]
    fn a_reads_place_leaves_the_font_out() {
        assert!(same_place(&read(3, Some("left")), &read(3, None)));
        assert!(!same_place(&read(3, Some("left")), &read(4, Some("left"))));
        assert!(!same_place(&read(3, None), &None));
    }
}
