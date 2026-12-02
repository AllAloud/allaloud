//! COM on the calling thread.

/// Joins the calling thread to COM's multithreaded apartment, which UI Automation, MSAA, the
/// shell and the synthesizers are called from on Okur's threads. A thread already in COM,
/// in this apartment or another, stays as it is.
pub fn init_mta() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    // SAFETY: no reserved pointer is passed; S_FALSE (already joined) and RPC_E_CHANGED_MODE
    // (in another apartment) leave the thread usable as it was, so the result is not needed.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// Thread-affine COM apartment guard for newly created runtime workers.
/// A successful CoInitializeEx (including S_FALSE) must be balanced on this
/// same thread. RPC_E_CHANGED_MODE is a failure, not proof of an MTA.
pub(crate) struct Mta(std::marker::PhantomData<std::rc::Rc<()>>);

impl Mta {
    pub(crate) fn enter() -> windows::core::Result<Self> {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        // SAFETY: no reserved pointer, initialized and uninitialized on this thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self(std::marker::PhantomData))
    }
}

impl Drop for Mta {
    fn drop(&mut self) {
        // SAFETY: enter succeeded on this thread; the guard cannot be sent or shared.
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}
