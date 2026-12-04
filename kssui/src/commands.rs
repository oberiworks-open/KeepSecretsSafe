//! The commands the window can call. Each returns `Result<_, String>` so a
//! failure reaches the window as plain text.

use crate::PanelMode;
use keepsecretssafe::crypto::Opener;
use keepsecretssafe::store::{Store, default_root};
use keepsecretssafe::{SecretString, agent, ops};
use kssui_model::{Shown, Status};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tauri::State;

fn current() -> Status {
    Status {
        locks_in_secs: agent::remaining().map(|left| left.as_secs()),
    }
}

/// The store `kss` would use: `KSS_STORE`, else the default.
fn store() -> Result<Store, String> {
    Store::open(&store_root(std::env::var_os("KSS_STORE"))?)
}

/// Where that store is, given what `KSS_STORE` holds: a store name or a full
/// path. Set but empty is an error, as it is to `kss`, rather than a quiet
/// move to the default store.
fn store_root(set: Option<OsString>) -> Result<PathBuf, String> {
    if set.as_ref().is_some_and(|s| s.is_empty()) {
        return Err(
            "KSS_STORE is empty: unset it, or give a store name or a full path".to_string(),
        );
    }
    default_root(set.as_deref().map(Path::new))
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

/// Every command that reads or changes a secret needs the store unlocked, so
/// a locked window can do nothing but ask for the passphrase.
fn unlocked() -> Result<(), String> {
    if agent::is_running() {
        Ok(())
    } else {
        Err("the store is locked".to_string())
    }
}

/// A secret's name as the store wants it: not empty, no stray spaces.
fn clean(name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("give the secret a name".to_string());
    }
    Ok(PathBuf::from(name))
}

/// A secret's contents. The window never asks for a passphrase on a terminal
/// it does not have.
#[tauri::command]
pub fn show(name: String) -> Result<Shown, String> {
    unlocked()?;
    let plain = ops::show(&store()?, Path::new(&name), &Opener::Agent)?;
    Ok(Shown::from_bytes(&plain))
}

/// A new secret. A name already in the store is an error, not a replacement.
#[tauri::command]
pub fn add(name: String, text: String) -> Result<Vec<String>, String> {
    unlocked()?;
    let (_, lines) = ops::put(&store()?, &clean(&name)?, text.as_bytes(), false)?;
    Ok(lines)
}

/// New contents for a secret that is already there.
#[tauri::command]
pub fn update(name: String, text: String) -> Result<Vec<String>, String> {
    unlocked()?;
    let (store, name) = (store()?, clean(&name)?);
    if !ops::exists(&store, &name)? {
        return Err(format!("{}: not in the store", name.display()));
    }
    let (_, lines) = ops::put(&store, &name, text.as_bytes(), true)?;
    Ok(lines)
}

/// Deletes a secret. The window asks "are you sure?" before it calls this.
#[tauri::command]
pub fn remove(name: String) -> Result<Vec<String>, String> {
    unlocked()?;
    ops::delete(&store()?, &clean(&name)?)
}

#[tauri::command]
pub fn rename(from: String, to: String) -> Result<Vec<String>, String> {
    unlocked()?;
    ops::rename(&store()?, &clean(&from)?, &clean(&to)?)
}

/// Whether kssui was started with `--panel`.
#[tauri::command]
pub fn is_panel(mode: State<PanelMode>) -> bool {
    mode.0
}

/// Hides the panel (Esc, in the window). It does not lock: the agent's own
/// timer does that.
#[tauri::command]
pub fn hide_panel(window: tauri::WebviewWindow, mode: State<PanelMode>) {
    if mode.0 {
        let _ = window.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kss_store_chooses_the_store() {
        let root = |set: &str| store_root(Some(set.into()));
        let default = store_root(None).unwrap();
        assert!(default.ends_with("keepsecretssafe"));
        assert_eq!(
            root("/mnt/usb/secrets").unwrap(),
            Path::new("/mnt/usb/secrets")
        );
        assert!(
            root("OberiWorks")
                .unwrap()
                .ends_with("keepsecretssafe-stores/OberiWorks")
        );
        assert!(root("").is_err());
        assert!(root("./here").is_err());
    }

    #[test]
    fn a_secret_needs_a_name() {
        assert!(clean("").is_err());
        assert!(clean("   ").is_err());
        assert_eq!(clean(" notes/a ").unwrap(), PathBuf::from("notes/a"));
    }
}
