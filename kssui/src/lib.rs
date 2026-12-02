//! kssui's backend: a few Tauri commands, each a thin wrapper over the `kss`
//! library. The window is untrusted, so what it sends is a request: names are
//! resolved by the store (which refuses anything outside it), and the key and
//! the passphrase never leave this side except the one passphrase typed in.

mod commands;

pub fn run() {
    tauri::Builder::default()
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running kssui");
}
