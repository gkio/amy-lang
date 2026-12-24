use tauri::{WebviewUrl, WebviewWindowBuilder};

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            // The first argument is how many tasks there are.
            let many = std::env::args().nth(1).unwrap_or_default();
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App(format!("index.html#{many}").into()))
                .title("Todo")
                // With the title bar, which macOS counts here.
                .inner_size(440.0, 692.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the window opens");
}
