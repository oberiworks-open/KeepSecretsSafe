//! kssui's backend: a few Tauri commands, each a thin wrapper over the `kss`
//! library. The window is untrusted, so what it sends is a request: names are
//! resolved by the store (which refuses anything outside it), and the key and
//! the passphrase never leave this side except the one passphrase typed in.
//!
//! `kssui` opens as an ordinary window. `kssui --panel` instead starts hidden
//! behind a tray icon and shows a small borderless panel from its menu.

mod commands;
mod panel;

use tauri::Manager;

/// Whether `--panel` was given. Managed as state so commands can read it.
pub struct PanelMode(pub bool);

pub fn run() {
    let panel = std::env::args().any(|a| a == "--panel");
    tauri::Builder::default()
        // A second `kssui` raises the one that is running instead of starting
        // another that would hold the same store open twice.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            panel::show(app);
        }))
        .manage(PanelMode(panel))
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::unlock,
            commands::lock,
            commands::list,
            commands::show,
            commands::add,
            commands::update,
            commands::remove,
            commands::rename,
            commands::is_panel,
            commands::hide_panel,
        ])
        .setup(move |app| {
            // The window starts hidden (tauri.conf.json), so a panel never
            // flashes up before it is hidden again.
            if panel && panel::set_up(app) {
                return Ok(());
            }
            if let Some(window) = app.get_webview_window("main") {
                window.show()?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let Some(mode) = window.app_handle().try_state::<PanelMode>() else {
                return;
            };
            if !mode.0 {
                return;
            }
            match event {
                // A panel goes away when you click elsewhere, or close it,
                // and keeps running behind its tray icon.
                tauri::WindowEvent::Focused(false) => {
                    let _ = window.hide();
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running kssui");
}
