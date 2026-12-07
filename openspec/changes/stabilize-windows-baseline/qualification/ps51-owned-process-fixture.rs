// Benign hosted process fixture for exact PS5.1 runner compatibility, not Okur.
fn main() {
    let mode = std::env::var("ALLALOUD_PS51_FIXTURE_MODE").unwrap_or_default();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let expected = if mode == "interruption" {
        vec!["qualify-native-reading", "--render-endpoint", "--edge", "--interrupt-after-start"]
    } else {
        vec!["qualify-native-reading", "--render-endpoint", "--edge"]
    };
    assert!(args.iter().map(String::as_str).eq(expected));
    assert_eq!(std::env::temp_dir(), std::env::current_dir().unwrap().join("fixture-temp"));
    println!("benign process fixture stdout");
    eprintln!("benign process fixture stderr");
    match mode.as_str() {
        "completion" | "interruption" => {}
        "failure" => std::process::exit(23),
        "residual" => std::fs::write(std::env::temp_dir().join("owned-marker"), b"fixture").unwrap(),
        "deadline" => std::thread::sleep(std::time::Duration::from_secs(120)),
        _ => std::process::exit(24),
    }
}
