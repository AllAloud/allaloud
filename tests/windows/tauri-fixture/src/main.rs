fn main() {
    let result = tauri::Builder::default()
        .setup(|app| {
            tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("AllAloud Tauri CI")
            .inner_size(720.0, 540.0)
            .on_document_title_changed(|window, title| {
                // The test marker originates only from the real DOM click handler.
                if title == "AllAloud Tauri CI updated" {
                    match window.set_title(&title) {
                        Ok(()) => eprintln!("fixture-dom-action-delivered"),
                        Err(error) => eprintln!("fixture-title-update-failed: {error}"),
                    }
                }
            })
            .build()?;
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("Tauri fixture failed: {error}");
        std::process::exit(1);
    }
}
