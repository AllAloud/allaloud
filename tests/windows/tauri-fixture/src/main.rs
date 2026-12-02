fn main() {
    if let Err(error) = tauri::Builder::default().run(tauri::generate_context!()) {
        eprintln!("Tauri fixture failed: {error}");
        std::process::exit(1);
    }
}
