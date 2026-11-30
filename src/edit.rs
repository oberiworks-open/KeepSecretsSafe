//! `kss edit`: change (or create) an encrypted file in your editor.
//! Adapted from pathrc's `edit.rs`.
//!
//! The file is decrypted to a temporary file, mode 0600 in a 0700
//! directory under `$XDG_RUNTIME_DIR` (a tmpfs on most systems); edited;
//! and encrypted back. The temporary file is removed on every way out:
//! success, an editor error, a panic (it is dropped), and Ctrl-C (kss
//! ignores SIGINT while the editor runs, so it lives to clean up).

use crate::crypto::{encrypt, recipients_for, Identities};
use crate::store::{read, write_atomic, Store};
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use zeroize::Zeroizing;

/// A private, RAM-backed directory for the decrypted copy.
fn temp_dir(tmp_ok: bool) -> Result<PathBuf, String> {
    use std::os::unix::fs::DirBuilderExt;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty());
    let base = match runtime {
        Some(dir) => PathBuf::from(dir),
        None if tmp_ok => std::env::temp_dir(),
        None => {
            return Err(
                "XDG_RUNTIME_DIR is not set, so there is no RAM-backed place for the \
                 decrypted text; pass --tmp-ok to use the system temp directory"
                    .to_string(),
            )
        }
    };
    let dir = base.join("kss");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// The editor command: `$VISUAL`, `$EDITOR`, else `vi`. Run through `sh`
/// so a value with arguments (`code --wait`) works.
fn run_editor(file: &Path) -> Result<(), String> {
    let editor = ["VISUAL", "EDITOR"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|e| !e.trim().is_empty()))
        .unwrap_or_else(|| "vi".to_string());
    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("{editor} \"$1\""))
        .arg("sh")
        .arg(file)
        .status()
        .map_err(|e| format!("cannot run the editor '{editor}': {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "the editor '{editor}' failed ({status}); nothing saved"
        ))
    }
}

/// The temporary file's suffix: the file's own extension, so the editor
/// highlights it (`notes.md.age` edits as `.md`).
fn suffix(path: &Path) -> String {
    path.file_stem()
        .map(Path::new)
        .and_then(|stem| stem.extension())
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default()
}

pub struct Edited {
    pub path: PathBuf,
    pub created: bool,
    pub message: String,
}

/// Returns `None` if nothing changed.
pub fn edit(store: &Store, name: &Path, tmp_ok: bool) -> Result<Option<Edited>, String> {
    let (path, original) = match store.resolve(name)? {
        Some(path) => {
            let plain = Identities::load()?
                .decrypt(&read(&path)?)
                .map_err(|e| format!("{}: cannot decrypt: {e}", store.name(&path)))?;
            (path, Some(plain))
        }
        None => (store.target(name)?, None),
    };

    let mut temp = tempfile::Builder::new()
        .prefix("kss-edit-")
        .suffix(&suffix(&path))
        .tempfile_in(temp_dir(tmp_ok)?)
        .map_err(|e| format!("cannot make a temporary file: {e}"))?;
    {
        let file = temp.as_file_mut();
        let shown: &[u8] = original.as_ref().map(|p| &p[..]).unwrap_or(b"");
        file.set_len(0)
            .and_then(|_| file.rewind())
            .and_then(|_| file.write_all(shown))
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("cannot write the temporary file: {e}"))?;
    }
    run_editor(temp.path())?;
    let edited = Zeroizing::new(
        std::fs::read(temp.path())
            .map_err(|e| format!("cannot read the temporary file back: {e}"))?,
    );
    drop(temp); // removes the decrypted copy

    match &original {
        Some(original) if original[..] == edited[..] => return Ok(None),
        None if edited.iter().all(u8::is_ascii_whitespace) => return Ok(None),
        _ => {}
    }

    let dir = path.parent().unwrap_or(&store.root);
    let recipients = recipients_for(dir, &store.root)?;
    recipients.warn_if_fallback();
    let bytes = encrypt(&edited, &recipients.list)?;
    write_atomic(&path, &bytes, 0o644)?;
    Ok(Some(Edited {
        created: original.is_none(),
        message: format!(
            "saved {} (encrypted for {})",
            store.name(&path),
            recipients.source
        ),
        path,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_temp_file_keeps_the_inner_extension() {
        assert_eq!(suffix(Path::new("/s/notes.md.age")), ".md");
        assert_eq!(suffix(Path::new("/s/token.age")), "");
    }
}
