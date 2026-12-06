//! Native UIA client creation and per-call startup measurement.
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation};

/// Creates the client on the caller's initialized COM apartment.
/// The observer receives only call names, duration and success flags.
/// Timeout configuration remains best effort as in the compatibility path.
pub fn create_measured(
    connection_ms: u32,
    transaction_ms: u32,
    mut measured: impl FnMut(&'static str, u128, bool),
) -> windows::core::Result<IUIAutomation> {
    use windows::core::Interface;
    use windows::Win32::UI::Accessibility::IUIAutomation2;
    let started = std::time::Instant::now();
    // SAFETY: standard in-process COM activation.
    let result: windows::core::Result<IUIAutomation> =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) };
    measured(
        "UIA COM activation",
        started.elapsed().as_micros(),
        result.is_ok(),
    );
    let uia = result?;
    let started = std::time::Instant::now();
    let uia2 = uia.cast::<IUIAutomation2>();
    measured(
        "UIA timeout interface",
        started.elapsed().as_micros(),
        uia2.is_ok(),
    );
    if let Ok(uia2) = uia2 {
        // SAFETY: plain setters on the same valid client.
        let started = std::time::Instant::now();
        let connection = unsafe { uia2.SetConnectionTimeout(connection_ms) };
        measured(
            "UIA connection timeout",
            started.elapsed().as_micros(),
            connection.is_ok(),
        );
        let started = std::time::Instant::now();
        let transaction = unsafe { uia2.SetTransactionTimeout(transaction_ms) };
        measured(
            "UIA transaction timeout",
            started.elapsed().as_micros(),
            transaction.is_ok(),
        );
    }
    Ok(uia)
}
