//! Managing the stores themselves: list, add, rename, delete.
//!
//! A store is a folder holding zero or more secrets. There is one *default*
//! store, and any number of *named* stores kept side by side under
//! `keepsecretssafe-stores`. Only named stores are managed here: the default
//! store can't be renamed or deleted, and a store at some other full path is
//! used with `--store /path` but not listed, renamed or deleted by kss.

use crate::crypto::RECIPIENT_FILE;
use crate::store::{data_dir, Store, NAMED_STORES};
use std::path::{Path, PathBuf};

/// What the default store is called in `kss store list`. Not available as the
/// name of a named store.
pub const DEFAULT: &str = "default";

/// Where named stores live.
pub fn stores_dir() -> Result<PathBuf, String> {
    Ok(data_dir()?.join(NAMED_STORES))
}

/// One line of `kss store list`.
pub struct Info {
    pub name: String,
    pub path: PathBuf,
    /// `None` when the folder isn't a store (yet): the default store before
    /// `kss init`.
    pub secrets: Option<usize>,
    pub git: bool,
}

/// Whether `name` can name a store.
pub fn check_name(name: &str) -> Result<(), String> {
    if name == DEFAULT {
        return Err(format!(
            "'{DEFAULT}' is the name of the default store: pick another name"
        ));
    }
    if name.trim().is_empty()
        || name.contains(['/', '\\'])
        || name.starts_with('.')
        || name.chars().any(char::is_control)
    {
        return Err(format!(
            "'{name}' is not a usable store name: use letters, digits, spaces, dashes or \
             underscores, with no slashes, and not starting with a dot"
        ));
    }
    Ok(())
}

/// Where the named store `name` is, or would be, under `dir`.
pub fn named_root(dir: &Path, name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    Ok(dir.join(name))
}

fn is_store(path: &Path) -> bool {
    path.join(RECIPIENT_FILE).is_file()
}

fn info(name: &str, path: &Path) -> Info {
    let secrets = is_store(path)
        .then(|| Store::open(path).ok().and_then(|s| s.encrypted().ok()))
        .flatten()
        .map(|files| files.len());
    Info {
        name: name.to_string(),
        path: path.to_path_buf(),
        secrets,
        git: path.join(".git").exists(),
    }
}

/// The default store, then each named store under `dir`, by name.
pub fn list(default_root: &Path, dir: &Path) -> Result<Vec<Info>, String> {
    let mut stores = vec![info(DEFAULT, default_root)];
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(stores);
    };
    let mut named = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() && is_store(&path) {
            named.push(info(&entry.file_name().to_string_lossy(), &path));
        }
    }
    named.sort_by_key(|s| s.name.to_lowercase());
    stores.extend(named);
    Ok(stores)
}

/// The named store `name` under `dir`, which must exist.
fn existing(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if name == DEFAULT {
        return Err("the default store cannot be renamed or deleted".to_string());
    }
    let path = named_root(dir, name)?;
    if is_store(&path) {
        Ok(path)
    } else {
        Err(format!("no store called '{name}' (see `kss store list`)"))
    }
}

/// Renames the named store `old` to `new`. Never overwrites, and never
/// touches the default store. Returns where it was and where it is now.
pub fn rename(dir: &Path, old: &str, new: &str) -> Result<(PathBuf, PathBuf), String> {
    let from = existing(dir, old)?;
    let to = named_root(dir, new)?;
    if old == new {
        return Err(format!("the store is already called '{new}'"));
    }
    if to.exists() {
        return Err(format!(
            "'{new}' already exists: kss never overwrites a store. Pick another name"
        ));
    }
    std::fs::rename(&from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    Ok((from, to))
}

/// Checks that the named store `name` may be deleted and returns where it
/// is. Only an empty named store may be: the default store never, and not one
/// that still holds secrets, or other files that deleting it would take too.
pub fn deletable(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = existing(dir, name)?;
    let store = Store::open(&path)?;
    let secrets = store.encrypted()?.len();
    if secrets > 0 {
        let s = if secrets == 1 { "" } else { "s" };
        return Err(format!(
            "'{name}' still has {secrets} secret{s}. A store can only be deleted when it is \
             empty: delete or move its secrets first (`kss secret list --store {name}`)"
        ));
    }
    let strays = store.plaintext()?;
    if let Some(first) = strays.first() {
        return Err(format!(
            "'{name}' has no secrets but holds other files, such as {}, that deleting it would \
             remove too: take them out yourself first",
            first.display()
        ));
    }
    Ok(path)
}

/// Deletes a store `deletable` approved, with its git history if it has one.
pub fn delete(path: &Path) -> Result<(), String> {
    std::fs::remove_dir_all(path).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A stores folder holding the named stores in `names`, each with
    /// `secrets` encrypted files, as `kss store add` and `kss secret add`
    /// leave them.
    fn stores(names: &[(&str, usize)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, secrets) in names {
            let root = dir.path().join(name);
            fs::create_dir_all(root.join(".kss")).unwrap();
            fs::write(root.join(RECIPIENT_FILE), b"age1x\n").unwrap();
            for n in 0..*secrets {
                fs::write(root.join(format!("secret-{n}.age")), b"x").unwrap();
            }
        }
        dir
    }

    #[test]
    fn names_are_plain_and_never_the_default() {
        for good in ["OberiWorks", "work 2", "a-b_c", "atest"] {
            assert!(check_name(good).is_ok(), "{good}");
        }
        for bad in [
            "default",
            "",
            "  ",
            ".hidden",
            "a/b",
            "..",
            "x\\y",
            "tab\there",
        ] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn list_shows_the_default_first_then_named_stores_with_counts() {
        let dir = stores(&[("zeta", 0), ("Alpha", 2)]);
        fs::create_dir(dir.path().join("not-a-store")).unwrap();
        let default = tempfile::tempdir().unwrap();
        fs::create_dir_all(default.path().join(".kss")).unwrap();
        fs::write(default.path().join(RECIPIENT_FILE), b"age1x\n").unwrap();
        fs::write(default.path().join("one.age"), b"x").unwrap();

        let all = list(default.path(), dir.path()).unwrap();
        let shown: Vec<(&str, Option<usize>)> =
            all.iter().map(|i| (i.name.as_str(), i.secrets)).collect();
        assert_eq!(
            shown,
            vec![("default", Some(1)), ("Alpha", Some(2)), ("zeta", Some(0))]
        );
    }

    #[test]
    fn a_default_store_that_is_not_made_yet_is_still_listed() {
        let dir = stores(&[]);
        let all = list(&dir.path().join("nowhere"), dir.path()).unwrap();
        assert_eq!(
            (all.len(), all[0].name.as_str(), all[0].secrets),
            (1, "default", None)
        );
    }

    #[test]
    fn rename_moves_a_store_and_never_overwrites_or_touches_the_default() {
        let dir = stores(&[("old", 1), ("taken", 0)]);
        let (from, to) = rename(dir.path(), "old", "new").unwrap();
        assert!(!from.exists() && to.join("secret-0.age").is_file());

        let err = rename(dir.path(), "new", "taken").unwrap_err();
        assert!(err.contains("never overwrites"), "{err}");
        assert!(dir.path().join("new").is_dir() && dir.path().join("taken").is_dir());

        assert!(rename(dir.path(), "default", "x")
            .unwrap_err()
            .contains("default store"));
        assert!(rename(dir.path(), "new", "default")
            .unwrap_err()
            .contains("default store"));
        assert!(rename(dir.path(), "missing", "x")
            .unwrap_err()
            .contains("no store"));
        assert!(rename(dir.path(), "new", "new").is_err());
        assert!(rename(dir.path(), "new", "a/b").is_err());
    }

    #[test]
    fn only_an_empty_named_store_can_be_deleted() {
        let dir = stores(&[("empty", 0), ("full", 3)]);
        assert!(deletable(dir.path(), "default")
            .unwrap_err()
            .contains("default store"));
        let err = deletable(dir.path(), "full").unwrap_err();
        assert!(
            err.contains("3 secrets") && err.contains("only be deleted when it is empty"),
            "{err}"
        );
        assert!(deletable(dir.path(), "missing")
            .unwrap_err()
            .contains("no store"));

        // A stray plain file would be deleted with it: refuse that too.
        fs::write(dir.path().join("empty/notes.txt"), b"plain").unwrap();
        assert!(deletable(dir.path(), "empty")
            .unwrap_err()
            .contains("other files"));
        fs::remove_file(dir.path().join("empty/notes.txt")).unwrap();

        let path = deletable(dir.path(), "empty").unwrap();
        delete(&path).unwrap();
        assert!(!path.exists());
        assert!(
            dir.path().join("full/secret-0.age").is_file(),
            "the full store is untouched"
        );
    }
}
