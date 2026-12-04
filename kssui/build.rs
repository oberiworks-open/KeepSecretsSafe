//! Lists the commands the window may call, so each needs a permission in
//! `capabilities/` rather than every command being open by default.

const COMMANDS: &[&str] = &[
    "status",
    "unlock",
    "lock",
    "stores",
    "list",
    "show",
    "add",
    "update",
    "remove",
    "rename",
    "is_panel",
    "hide_panel",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("the Tauri build step failed");
}
