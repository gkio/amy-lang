// Only the window. The page has no script. It is shown once it is loaded, as the others do it.
use tauri::webview::PageLoadEvent;
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{TitleBarStyle, WebviewUrl, WebviewWindowBuilder};

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Tears of Steel")
                .inner_size(1624.0, 942.0)
                .visible(false)
                .transparent(true)
                .title_bar_style(TitleBarStyle::Overlay)
                .hidden_title(true)
                .effects(EffectsBuilder::new().effect(Effect::UnderWindowBackground).state(EffectState::Active).build())
                .on_page_load(|window, load| {
                    if load.event() == PageLoadEvent::Finished {
                        window.show().unwrap();
                    }
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the window opens");
}
