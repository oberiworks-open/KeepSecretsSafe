//! Optional git backing. A store that is (inside) a git work tree gets a
//! commit for every change, in the simple `add:` / `update:` / `delete:`
//! style. `KSS_NO_COMMIT=1` turns that off.

use std::path::Path;
use std::process::{Command, ExitCode};

/// What the gitignore of a new git-backed store says: track only the
/// encrypted files and the store's public key.
pub const GITIGNORE: &str = "\
# kss store: only encrypted files and the store's public key are tracked.
*
!*/
!*.age
!.gitignore
!.kss/
!.kss/recipient
";

fn git(store: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(store);
    command
}

fn run(mut command: Command, what: &str) -> Result<Vec<u8>, String> {
    let output = command
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "git {what} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Whether the store is in a git work tree.
pub fn is_repo(store: &Path) -> bool {
    git(store)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout.starts_with(b"true"))
}

fn commits_wanted(store: &Path) -> bool {
    let off = std::env::var("KSS_NO_COMMIT").is_ok_and(|v| !v.is_empty() && v != "0");
    !off && is_repo(store)
}

/// Commits `paths` (added, changed or removed) with `message`, if the
/// store is git-backed. Returns a note for the user, if any.
pub fn commit(store: &Path, paths: &[&Path], message: &str) -> Result<Option<String>, String> {
    if !commits_wanted(store) {
        return Ok(None);
    }
    let mut add = git(store);
    add.args(["add", "-A", "--"]).args(paths);
    run(add, "add")?;
    // Nothing staged for these paths: no empty commits.
    let mut staged = git(store);
    staged
        .args(["diff", "--cached", "--quiet", "--"])
        .args(paths);
    if staged.status().is_ok_and(|s| s.success()) {
        return Ok(None);
    }
    let mut commit = git(store);
    commit
        .args(["commit", "-q", "-m", message, "--"])
        .args(paths);
    run(commit, "commit")?;
    Ok(Some(format!("committed: {message}")))
}

/// `git init` in the store and a first commit of its bookkeeping files.
pub fn init(store: &Path) -> Result<(), String> {
    let mut init = git(store);
    init.args(["init", "-q"]);
    run(init, "init")?;
    Ok(())
}

/// A pre-commit hook in a new store's repository that runs `kss check`.
pub fn install_hook(store: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let hook = store.join(".git/hooks/pre-commit");
    if hook.exists() {
        return Ok(());
    }
    let fail = |e: std::io::Error| format!("{}: {e}", hook.display());
    if let Some(dir) = hook.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(
        &hook,
        "#!/bin/sh\n# kss: refuse to commit anything that is not age-encrypted.\nexec kss --store \"$(git rev-parse --show-toplevel)\" check\n",
    )
    .map_err(fail)?;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).map_err(fail)?;
    Ok(())
}

/// Files git tracks (the index, so staged files count) under the store,
/// relative to it.
pub fn tracked(store: &Path) -> Result<Vec<String>, String> {
    let mut list = git(store);
    list.args(["ls-files", "-z", "--", "."]);
    let out = run(list, "ls-files")?;
    Ok(out
        .split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .collect())
}

/// The staged contents of `path` (relative to the store).
pub fn staged(store: &Path, path: &str) -> Result<Vec<u8>, String> {
    let mut show = git(store);
    show.arg("show").arg(format!(":./{path}"));
    run(show, &format!("show {path}"))
}

/// `kss git ARGS`: git, run in the store.
pub fn passthrough(store: &Path, args: &[String]) -> ExitCode {
    match git(store).args(args).status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => ExitCode::from(status.code().unwrap_or(1).clamp(1, 255) as u8),
        Err(e) => {
            eprintln!("kss: cannot run git: {e}");
            ExitCode::FAILURE
        }
    }
}
