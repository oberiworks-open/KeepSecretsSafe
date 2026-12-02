//! The Tauri commands, as typed functions. A command's `Err` arrives as an
//! `Err(String)` here, not a thrown exception.

use kssui_model::{Shown, Status};
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], catch)]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

async fn call<A: Serialize, R: DeserializeOwned>(cmd: &str, args: &A) -> Result<R, String> {
    let args = serde_wasm_bindgen::to_value(args).map_err(|e| e.to_string())?;
    let out = invoke(cmd, args)
        .await
        .map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))?;
    serde_wasm_bindgen::from_value(out).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct NoArgs;

#[derive(Serialize)]
struct Unlock<'a> {
    passphrase: &'a str,
}

#[derive(Serialize)]
struct Name<'a> {
    name: &'a str,
}

#[derive(Serialize)]
struct Put<'a> {
    name: &'a str,
    text: &'a str,
}

#[derive(Serialize)]
struct Rename<'a> {
    from: &'a str,
    to: &'a str,
}

pub async fn status() -> Result<Status, String> {
    call("status", &NoArgs).await
}

pub async fn unlock(passphrase: &str) -> Result<Status, String> {
    call("unlock", &Unlock { passphrase }).await
}

pub async fn lock() -> Result<Status, String> {
    call("lock", &NoArgs).await
}

pub async fn list() -> Result<Vec<String>, String> {
    call("list", &NoArgs).await
}

pub async fn show(name: &str) -> Result<Shown, String> {
    call("show", &Name { name }).await
}

/// Each of these returns what the store said happened (git's note, say).
pub async fn add(name: &str, text: &str) -> Result<Vec<String>, String> {
    call("add", &Put { name, text }).await
}

pub async fn update(name: &str, text: &str) -> Result<Vec<String>, String> {
    call("update", &Put { name, text }).await
}

pub async fn remove(name: &str) -> Result<Vec<String>, String> {
    call("remove", &Name { name }).await
}

pub async fn rename(from: &str, to: &str) -> Result<Vec<String>, String> {
    call("rename", &Rename { from, to }).await
}

/// Whether kssui was started with `--panel`.
pub async fn is_panel() -> Result<bool, String> {
    call("is_panel", &NoArgs).await
}

/// Hides the panel window. It does not lock the store.
pub async fn hide_panel() -> Result<(), String> {
    call("hide_panel", &NoArgs).await
}
