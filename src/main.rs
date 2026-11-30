//! kss (KeepSecretsSafe): secrets, codes and notes kept age-encrypted in one
//! local store, opened with a passphrase and locked again after a while.

mod agent;
mod crypto;
mod edit;
mod git;
mod import;
mod lockwatch;
mod store;

use clap::{Parser, Subcommand};
use crypto::{encrypt, recipient, Opener, RECIPIENT_FILE};
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use store::{default_root, read, write_atomic, Store};
use zeroize::Zeroizing;

#[derive(Parser, Debug)]
#[command(name = "kss", version = env!("KSS_BUILD_VERSION"), about = "KeepSecretsSafe: secrets kept in one encrypted store, opened with a passphrase")]
struct Cli {
    /// The store directory [default: $XDG_DATA_HOME/keepsecretssafe, else ~/.local/share/keepsecretssafe]
    #[arg(long, global = true, env = "KSS_STORE")]
    store: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create the store. Asks you to choose a passphrase: you need it to
    /// open the store, and there is no way to recover it if you forget it
    Init {
        /// Back the store with git: every change becomes a commit
        #[arg(long)]
        git: bool,
    },
    /// List the encrypted files
    Ls,
    /// Print a file decrypted to stdout (nothing is written to disk)
    Show { name: PathBuf },
    /// Edit a file in $VISUAL / $EDITOR, creating it if new; encrypted on save
    Edit {
        name: PathBuf,
        /// Allow the decrypted copy in the system temp directory when
        /// XDG_RUNTIME_DIR is not set
        #[arg(long)]
        tmp_ok: bool,
    },
    /// Encrypt a plaintext file (or `-` for stdin) into the store
    Add {
        source: PathBuf,
        /// Name in the store [default: the source's file name]
        name: Option<PathBuf>,
        /// Delete the plaintext source once it is encrypted
        #[arg(long)]
        remove: bool,
        /// Replace a file already in the store
        #[arg(long)]
        force: bool,
    },
    /// Delete a file from the store
    Rm { name: PathBuf },
    /// Rename or move a file, or a whole folder, inside the store. Needs no
    /// passphrase, and never overwrites: if the new name is taken it stops
    #[command(visible_alias = "rename")]
    Mv { from: PathBuf, to: PathBuf },
    /// Import a KeePass database (GNOME Secrets, KeePassXC): one encrypted
    /// file per entry. Needs keepassxc-cli; prompts for the database password
    Import {
        /// The .kdbx file
        database: PathBuf,
        /// Where in the store the entries go
        #[arg(long, default_value = "gnome-secrets")]
        prefix: PathBuf,
        /// The database's key file, if it has one
        #[arg(long)]
        key_file: Option<PathBuf>,
        /// The database has no password (key file only)
        #[arg(long)]
        no_password: bool,
        /// Replace entries already in the store
        #[arg(long)]
        force: bool,
    },
    /// Fail if git tracks anything in the store that is not age-encrypted
    /// (for a pre-commit hook)
    Check,
    /// Unlock: ask for the passphrase once and keep the store open in a
    /// background agent. It locks again after 15 minutes (counted from now,
    /// not from last use), when the screen locks, and on sleep or shutdown
    Unlock {
        /// How long until it locks: 90s, 15m, 1h [default: KSS_LOCK_AFTER,
        /// else lock_after in ~/.config/keepsecretssafe/config.toml, else 15m]
        #[arg(long)]
        timeout: Option<String>,
    },
    /// Lock now: the agent forgets the key and exits
    Lock,
    /// Locked, or how long until it locks
    Status,
    #[command(name = "__agent", hide = true)]
    Agent {
        #[arg(long)]
        lock_at: u64,
    },
    /// Change the store's passphrase
    Passwd,
    /// Run git in the store: `kss git push`, `kss git log`
    #[command(disable_help_flag = true)]
    Git {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let root = match default_root(cli.store.as_deref()) {
        Ok(root) => root,
        Err(e) => return fail(e),
    };
    let result = match cli.command {
        Commands::Init { git } => init(&root, git),
        Commands::Passwd => passwd(),
        Commands::Unlock { timeout } => agent::unlock(timeout.as_deref()),
        Commands::Lock => agent::lock(),
        Commands::Status => agent::status(),
        Commands::Agent { lock_at } => return agent::serve(lock_at),
        command => match Store::open(&root) {
            Err(e) => Err(e),
            Ok(store) => match command {
                Commands::Ls => ls(&store),
                Commands::Show { name } => show(&store, &name),
                Commands::Edit { name, tmp_ok } => {
                    // Ctrl-C reaches the editor; kss stays alive to clean up.
                    let _ = ctrlc::set_handler(|| {});
                    edit(&store, &name, tmp_ok)
                }
                Commands::Add {
                    source,
                    name,
                    remove,
                    force,
                } => add(&store, &source, name.as_deref(), remove, force),
                Commands::Rm { name } => rm(&store, &name),
                Commands::Mv { from, to } => mv(&store, &from, &to),
                Commands::Import {
                    database,
                    prefix,
                    key_file,
                    no_password,
                    force,
                } => import(
                    &store,
                    &import::ImportArgs {
                        database: &database,
                        prefix: &prefix,
                        key_file: key_file.as_deref(),
                        no_password,
                        force,
                    },
                ),
                Commands::Check => check(&store),
                Commands::Git { args } => return git::passthrough(&store.root, &args),
                Commands::Init { .. }
                | Commands::Passwd
                | Commands::Unlock { .. }
                | Commands::Lock
                | Commands::Status
                | Commands::Agent { .. } => unreachable!(),
            },
        },
    };
    match result {
        Ok(lines) => {
            for line in lines {
                eprintln!("kss: {line}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn fail(message: String) -> ExitCode {
    eprintln!("kss: {message}");
    ExitCode::FAILURE
}

/// What happened, for stderr.
type Done = Result<Vec<String>, String>;

/// Commits if git-backed, adding git's note to `lines`.
fn committed(store: &Store, paths: &[&Path], message: &str, mut lines: Vec<String>) -> Done {
    match git::commit(&store.root, paths, message) {
        Ok(note) => lines.extend(note),
        Err(e) => lines.push(format!("warning: saved, but not committed: {e}")),
    }
    Ok(lines)
}

fn init(root: &Path, with_git: bool) -> Done {
    use std::os::unix::fs::DirBuilderExt;
    let mut lines = Vec::new();
    let key_path = crypto::identity_path()?;
    // Nothing new goes into a folder that already holds other things: a store
    // made in the wrong place would mix with them.
    if !root.join(RECIPIENT_FILE).exists() && non_empty_dir(root) {
        return Err(format!(
            "{} is not empty and is not a kss store. Use a new name or an empty folder",
            root.display()
        ));
    }
    if root.join(RECIPIENT_FILE).exists() {
        // An existing store: the only thing left to add is git. Its key and
        // files are not touched, and no passphrase is needed.
        let store = Store::open(root)?;
        if !with_git {
            return Err(format!(
                "{} is already a kss store; nothing to do (`kss init --git` puts it under git)",
                root.display()
            ));
        }
        if git::is_repo(&store.root) {
            return Err(format!(
                "{} is already a kss store inside a git repository; nothing to do",
                root.display()
            ));
        }
        lines.push(format!(
            "{} is already a kss store: its key and files are untouched",
            store.root.display()
        ));
        return put_under_git(&store, lines);
    }
    // Ask first, so a mistyped passphrase leaves nothing behind. A key you
    // already have is reused, so every store opens with the same key file and
    // passphrase (and one `kss unlock` opens them all); only the first store
    // makes a key.
    let reused = key_path.exists();
    let (new_key_file, public) = if reused {
        eprintln!(
            "kss: using your existing key {}: type its passphrase (nothing new is made)",
            key_path.display()
        );
        let text = crypto::ask_and_open_key()?;
        let public = crypto::parse_key(&text)?[0].to_public().to_string();
        (None, public)
    } else {
        eprintln!(
            "kss: choose a passphrase. You need it, and the key file kss makes, to open the \
             store. There is no way to recover a forgotten passphrase."
        );
        let (key, public) = crypto::new_key(crypto::ask_new_passphrase("Passphrase")?)?;
        (Some(key), public)
    };
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root.join(crypto::META_DIR))
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let store = Store::open(root)?;
    if let Some(key) = &new_key_file {
        if let Some(dir) = key_path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        write_atomic(&key_path, key, 0o600)?;
    }
    write_atomic(
        &store.root.join(RECIPIENT_FILE),
        format!("{public}\n").as_bytes(),
        0o644,
    )?;
    lines.push(format!("store ready at {}", store.root.display()));
    lines.push(format!("key file: {}", key_path.display()));
    if reused {
        lines.push(
            "this store opens with the same key file and passphrase as your others".to_string(),
        );
    } else {
        lines.push(
            "back up the key file now (a password manager is a good place): without it the \
             store cannot be opened, even with the passphrase. A copy of the key file is safe \
             to keep: it is locked with your passphrase"
                .to_string(),
        );
    }
    if with_git && !git::is_repo(&store.root) {
        return put_under_git(&store, lines);
    }
    lines.push("next: `kss unlock`, then `kss add`, `kss edit` or `kss import`".to_string());
    Ok(lines)
}

/// Whether `dir` exists and has anything in it.
fn non_empty_dir(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

/// Makes the store a git repository: `git init`, the `.gitignore` that lets
/// only encrypted files through, the pre-commit check, and a first commit of
/// the store as it is now.
fn put_under_git(store: &Store, mut lines: Vec<String>) -> Done {
    git::init(&store.root)?;
    let ignore = store.root.join(".gitignore");
    if !ignore.exists() {
        write_atomic(&ignore, git::GITIGNORE.as_bytes(), 0o644)?;
    }
    git::install_hook(&store.root)?;
    lines.push(
        "git repository created (its pre-commit hook runs `kss check`). The key file is \
         not in it, so the repository alone opens nothing"
            .to_string(),
    );
    let files = store.encrypted()?;
    let mut paths: Vec<&Path> = vec![Path::new(".gitignore"), Path::new(RECIPIENT_FILE)];
    paths.extend(files.iter().map(PathBuf::as_path));
    committed(store, &paths, "add: kss store", lines)
}

fn ls(store: &Store) -> Done {
    let mut out = std::io::stdout().lock();
    for file in store.encrypted()? {
        writeln!(out, "{}", store.name(&file)).map_err(|e| e.to_string())?;
    }
    Ok(vec![])
}

fn show(store: &Store, name: &Path) -> Done {
    let path = store.existing(name)?;
    let plain = Opener::load()?
        .decrypt(&read(&path)?)
        .map_err(|e| format!("{}: cannot decrypt: {e}", store.name(&path)))?;
    let mut out = std::io::stdout().lock();
    out.write_all(&plain)
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())?;
    Ok(vec![])
}

fn edit(store: &Store, name: &Path, tmp_ok: bool) -> Done {
    match edit::edit(store, name, tmp_ok)? {
        None => Ok(vec![format!("{}: no changes", name.display())]),
        Some(edited) => {
            let verb = if edited.created { "add" } else { "update" };
            let message = format!("{verb}: {}", store.name(&edited.path));
            committed(
                store,
                &[edited.path.as_path()],
                &message,
                vec![edited.message],
            )
        }
    }
}

fn add(store: &Store, source: &Path, name: Option<&Path>, remove: bool, force: bool) -> Done {
    let stdin = source == Path::new("-");
    if store::is_age_name(source) {
        return Err(format!(
            "{} is already encrypted; copy it into {} instead",
            source.display(),
            store.root.display()
        ));
    }
    let plain: Zeroizing<Vec<u8>> = if stdin {
        if std::io::stdin().is_terminal() {
            eprintln!("kss: type or paste the secret, then Ctrl-D:");
        }
        let mut buffer = Zeroizing::new(Vec::new());
        std::io::stdin()
            .read_to_end(&mut buffer)
            .map_err(|e| format!("stdin: {e}"))?;
        buffer
    } else {
        Zeroizing::new(read(source)?)
    };
    let name: PathBuf = match (name, stdin) {
        (Some(name), _) => name.to_path_buf(),
        (None, true) => return Err("give a name for what is read from stdin".to_string()),
        (None, false) => {
            // Plain text already inside the store keeps its place there.
            let inside = source
                .canonicalize()
                .ok()
                .and_then(|s| s.strip_prefix(&store.root).ok().map(Path::to_path_buf));
            match inside {
                Some(rel) => rel,
                None => PathBuf::from(
                    source
                        .file_name()
                        .ok_or_else(|| format!("{}: no file name", source.display()))?,
                ),
            }
        }
    };
    let dest = store.target(&name)?;
    let existed = dest.exists();
    if existed && !force {
        return Err(format!(
            "{} is already in the store (use `kss edit`, or --force to replace it)",
            store.name(&dest)
        ));
    }
    write_atomic(&dest, &encrypt(&plain, &recipient(&store.root)?)?, 0o644)?;
    let mut lines = vec![format!(
        "encrypted {} -> {}",
        if stdin {
            "stdin".to_string()
        } else {
            source.display().to_string()
        },
        store.name(&dest)
    )];
    if remove && !stdin {
        std::fs::remove_file(source).map_err(|e| format!("{}: {e}", source.display()))?;
        lines.push(format!("removed {}", source.display()));
    }
    let verb = if existed { "update" } else { "add" };
    let message = format!("{verb}: {}", store.name(&dest));
    committed(store, &[dest.as_path()], &message, lines)
}

fn rm(store: &Store, name: &Path) -> Done {
    let path = store.existing(name)?;
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let shown = store.name(&path);
    committed(
        store,
        &[path.as_path()],
        &format!("delete: {shown}"),
        vec![format!("deleted {shown}")],
    )
}

fn mv(store: &Store, from: &Path, to: &Path) -> Done {
    let plan = store.plan_move(from, to)?;
    let count = if plan.is_dir {
        store
            .encrypted()?
            .iter()
            .filter(|p| p.starts_with(&plan.from))
            .count()
    } else {
        1
    };
    store.do_move(&plan)?;
    let (old, new) = (store.name(&plan.from), store.name(&plan.to));
    let what = if plan.is_dir {
        let s = if count == 1 { "" } else { "s" };
        format!("moved {old} -> {new} ({count} file{s})")
    } else {
        format!("renamed {old} -> {new}")
    };
    committed(
        store,
        &[plan.from.as_path(), plan.to.as_path()],
        &format!("update: rename {old} to {new}"),
        vec![what],
    )
}

fn import(store: &Store, args: &import::ImportArgs) -> Done {
    let imported = import::import(store, args)?;
    let mut lines: Vec<String> = imported
        .skipped
        .iter()
        .map(|s| format!("skipped {s}"))
        .collect();
    let count = imported.written.len();
    let s = if count == 1 { "y" } else { "ies" };
    lines.push(format!(
        "imported {count} entr{s} into {} (attachments are not exported; check the database for any)",
        args.prefix.display()
    ));
    if count == 0 {
        return Ok(lines);
    }
    let paths: Vec<&Path> = imported.written.iter().map(PathBuf::as_path).collect();
    let source = args
        .database
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    committed(
        store,
        &paths,
        &format!("add: import {count} entr{s} from {source}"),
        lines,
    )
}

fn check(store: &Store) -> Done {
    if !git::is_repo(&store.root) {
        return Err(format!(
            "{} is not in a git repository",
            store.root.display()
        ));
    }
    let mut bad = Vec::new();
    let mut good = 0;
    for name in git::tracked(&store.root)? {
        let file = Path::new(&name);
        let base = file.file_name().map(|n| n.to_string_lossy().into_owned());
        if matches!(base.as_deref(), Some(".gitkeep" | ".gitignore")) || name == RECIPIENT_FILE {
            continue;
        }
        if !store::is_age_name(file) {
            bad.push(format!("{name}: not a .age file"));
        } else if !crypto::is_age(&git::staged(&store.root, &name)?) {
            bad.push(format!("{name}: named .age but not age-encrypted"));
        } else {
            good += 1;
        }
    }
    for leftover in store.plaintext()? {
        eprintln!(
            "kss: warning: {} is plain text in the store (git ignores it): `kss add --remove` it, or delete it",
            leftover.display()
        );
    }
    if bad.is_empty() {
        Ok(vec![format!("{good} tracked file(s), all age-encrypted")])
    } else {
        Err(format!("refusing: {}", bad.join("; ")))
    }
}

fn passwd() -> Done {
    let file = crypto::identity_path()?;
    let bytes = Zeroizing::new(read(&file)?);
    let text = crypto::open_key(&bytes, crypto::ask_passphrase("Current passphrase")?)?;
    let new = crypto::ask_new_passphrase("New passphrase")?;
    write_atomic(
        &file,
        &crypto::encrypt_with_passphrase(text.as_bytes(), new)?,
        0o600,
    )?;
    Ok(vec![
        format!("changed the passphrase on {}", file.display()),
        "back up the key file again: copies made before now still open with the old passphrase"
            .to_string(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finished store with one secret, as `kss init` and `kss add` leave it.
    fn existing_store() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let (_, public) = crypto::new_key(age::secrecy::SecretString::from(
            "correct horse".to_string(),
        ))
        .unwrap();
        write_atomic(
            &dir.path().join(RECIPIENT_FILE),
            format!("{public}\n").as_bytes(),
            0o644,
        )
        .unwrap();
        let recipient = recipient(dir.path()).unwrap();
        write_atomic(
            &dir.path().join("logins/github.age"),
            &encrypt(b"pw: one\n", &recipient).unwrap(),
            0o644,
        )
        .unwrap();
        dir
    }

    #[test]
    fn init_refuses_a_folder_that_has_other_things_in_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("holiday-photos.txt"), b"x").unwrap();
        let err = init(dir.path(), false).unwrap_err();
        assert!(err.contains("not empty"), "{err}");
        assert!(!dir.path().join(".kss").exists(), "nothing was added to it");
    }

    #[test]
    fn init_git_puts_an_existing_store_under_git_without_touching_it() {
        // One test, because it sets process-wide environment variables: git
        // must not read this machine's config (signing keys, hooks).
        for (k, v) in [
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_SYSTEM", "/dev/null"),
            ("GIT_AUTHOR_NAME", "test"),
            ("GIT_AUTHOR_EMAIL", "test@example.com"),
            ("GIT_COMMITTER_NAME", "test"),
            ("GIT_COMMITTER_EMAIL", "test@example.com"),
        ] {
            std::env::set_var(k, v);
        }
        std::env::remove_var("KSS_NO_COMMIT");
        let dir = existing_store();
        let before = std::fs::read(dir.path().join("logins/github.age")).unwrap();

        // Without --git there is nothing to do.
        assert!(init(dir.path(), false)
            .unwrap_err()
            .contains("already a kss store"));
        assert!(!dir.path().join(".git").exists());

        let lines = init(dir.path(), true).unwrap();
        assert!(lines.iter().any(|l| l.contains("untouched")), "{lines:?}");
        let tracked = git::tracked(dir.path()).unwrap();
        assert_eq!(
            tracked,
            vec![".gitignore", ".kss/recipient", "logins/github.age"]
        );
        assert!(dir.path().join(".git/hooks/pre-commit").is_file());
        assert_eq!(
            std::fs::read(dir.path().join("logins/github.age")).unwrap(),
            before
        );

        // And once it is under git, doing it again is refused.
        let again = init(dir.path(), true).unwrap_err();
        assert!(again.contains("inside a git repository"), "{again}");
    }
}
