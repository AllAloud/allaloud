// Benign native process for testing the sealed supervisor, never the reader.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Read;
    let mode = std::env::var("ALLALOUD_PS51_FIXTURE_MODE")?;
    let mut expected = vec!["qualify-native-reading", "--render-endpoint", "--edge", "--await-supervisor"];
    if mode == "selected" {
        expected.extend(["--selected-profile", "--profile-voice", r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2"]);
    }
    if mode == "interruption" {
        expected.push("--interrupt-after-start");
    }
    if !std::env::args().skip(1).eq(expected.into_iter().map(str::to_owned)) {
        return Err("unexpected benign child arguments".into());
    }
    if std::env::temp_dir() != std::env::current_dir()?.join("fixture-temp") {
        return Err("unexpected private child TEMP".into());
    }
    const READY: &[u8] = b"AllAloud-native-reading-supervised-v1\n";
    let mut received = Vec::new();
    std::io::stdin()
        .lock()
        .take((READY.len() + 4) as u64)
        .read_to_end(&mut received)?;
    let marker = received.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&received);
    if marker != READY {
        return Err(format!("benign gate refused exact bounded bytes: {received:02x?}").into());
    }
    println!("benign supervisor released original child");
    eprintln!("benign process fixture stderr");
    match mode.as_str() {
        "completion" | "interruption" | "selected" => {}
        "failure" => std::process::exit(23),
        "residual" => std::fs::write(std::env::temp_dir().join("owned-marker"), b"fixture")?,
        "deadline" => std::thread::sleep(std::time::Duration::from_secs(120)),
        _ => std::process::exit(24),
    }
    Ok(())
}
