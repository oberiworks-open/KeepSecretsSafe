//! The commands the window can call. Each returns `Result<_, String>` so a
//! failure reaches the window as plain text.

use keepsecretssafe::crypto::Opener;
use keepsecretssafe::store::{Store, default_root};
use keepsecretssafe::{SecretString, agent, ops};
use kssui_model::{Shown, Status};
use std::path::Path;

fn current() -> Status {
    Status {
        locks_in_secs: agent::remaining().map(|left| left.as_secs()),
    }
}

/// The store `kss` would use: `KSS_STORE`, else the default.
fn store() -> Result<Store, String> {
    Store::open(&default_root(None)?)
}

#[tauri::command]
pub fn status() -> Status {
    current()
}

/// Opens the store's key with `passphrase` and starts the agent, the same one
/// `kss unlock` starts, so the command line is unlocked too.
#[tauri::command]
pub fn unlock(passphrase: String) -> Result<Status, String> {
    agent::unlock_with(SecretString::from(passphrase), None)?;
    Ok(current())
}

#[tauri::command]
pub fn lock() -> Result<Status, String> {
    agent::lock()?;
    Ok(current())
}

#[tauri::command]
pub fn list() -> Result<Vec<String>, String> {
    ops::list(&store()?)
}

/// A secret's contents. Only while the agent is unlocked: the window never
/// asks for a passphrase on a terminal it does not have.
#[tauri::command]
pub fn show(name: String) -> Result<Shown, String> {
    if !agent::is_running() {
        return Err("the store is locked".to_string());
    }
    let plain = ops::show(&store()?, Path::new(&name), &Opener::Agent)?;
    Ok(Shown::from_bytes(&plain))
}
