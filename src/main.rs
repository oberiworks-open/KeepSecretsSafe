//! kss (KeepSecretsSafe): files kept age-encrypted in a local store, optionally
//! backed by git.

mod agent;
mod crypto;
mod edit;
mod git;
mod import;
mod store;

use clap::{Parser, Subcommand};
use crypto::{encrypt, recipients_for, Identities, RECIPIENTS};
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use store::{default_root, read, write_atomic, Store};
use zeroize::Zeroizing;

#[derive(Parser, Debug)]
#[command(name = "kss", version = env!("KSS_BUILD_VERSION"), about = "KeepSecretsSafe: files kept age-encrypted in a local store, optionally backed by git")]
struct Cli {
    /// The store directory [default: $XDG_DATA_HOME/keepsecretssafe, else ~/.local/share/keepsecretssafe]
    #[arg(long, global = true, env = "KSS_STORE")]
    store: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create a store, with a .kss-recipients listing your own public key
    /// and any --recipient you give (add an offline backup key here: make
    /// one with `kss keygen`)
    Init {
        /// Also encrypt to this public key (age1… or ssh-ed25519 …); repeatable
        #[arg(long = "recipient", short = 'r')]
        recipients: Vec<String>,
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
    /// Re-encrypt files to the current .kss-recipients (all when none named)
    Rekey { names: Vec<PathBuf> },
    /// Fail if git tracks anything in the store that is not age-encrypted
    /// (for a pre-commit hook)
    Check,
    /// Write a new age identity to OUTPUT and print its public key
    Keygen {
        output: PathBuf,
        /// Protect the key with a passphrase (asked for twice): opening the
        /// store then needs the key file and the passphrase
        #[arg(long)]
        passphrase: bool,
    },
    /// Unlock: ask for the passphrase once and keep the key in a background
    /// agent until it locks (a fixed time after unlocking, not after last use)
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
    /// Add, change or remove the passphrase on your identity file
    Passwd {
        /// Remove the passphrase instead
        #[arg(long)]
        remove: bool,
    },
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
        Commands::Init { recipients, git } => init(&root, &recipients, git),
        Commands::Keygen { output, passphrase } => keygen(&output, passphrase),
        Commands::Passwd { remove } => passwd(remove),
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
                Commands::Rekey { names } => rekey(&store, &names),
                Commands::Check => check(&store),
                Commands::Git { args } => return git::passthrough(&store.root, &args),
                Commands::Init { .. }
                | Commands::Keygen { .. }
                | Commands::Passwd { .. }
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

fn init(root: &Path, recipients: &[String], with_git: bool) -> Done {
    use std::os::unix::fs::DirBuilderExt;
    let mut lines = Vec::new();
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let store = Store::open(root)?;
    let file = store.root.join(RECIPIENTS);
    if file.exists() {
        if !recipients.is_empty() {
            return Err(format!(
                "{} already exists; add the keys to it, then run `kss rekey`",
                file.display()
            ));
        }
        lines.push(format!("{} already exists; left as it is", file.display()));
    } else {
        crypto::check_recipients(recipients)?;
        let mut text = String::from(
            "# Who files in this store are encrypted to: age or SSH public keys,\n\
             # one per line. A .kss-recipients in a subdirectory overrides this\n\
             # one for that subdirectory. After changing it, run `kss rekey`.\n",
        );
        text.push_str(&crypto::own_public_key()?);
        text.push('\n');
        for key in recipients {
            text.push_str(key.trim());
            text.push('\n');
        }
        write_atomic(&file, text.as_bytes(), 0o644)?;
        lines.push(format!("wrote {}", file.display()));
        if recipients.is_empty() {
            lines.push(
                "only your own key is listed: keep a copy of your identity file \
                 somewhere safe (e.g. Bitwarden), or also list a backup key"
                    .to_string(),
            );
        }
    }
    if with_git && !git::is_repo(&store.root) {
        git::init(&store.root)?;
        let ignore = store.root.join(".gitignore");
        if !ignore.exists() {
            write_atomic(&ignore, git::GITIGNORE.as_bytes(), 0o644)?;
        }
        git::install_hook(&store.root)?;
        lines.push(format!(
            "git repository created in {} (its pre-commit hook runs `kss check`)",
            store.root.display()
        ));
        return committed(
            &store,
            &[Path::new(".gitignore"), Path::new(RECIPIENTS)],
            "add: kss store",
            lines,
        );
    }
    lines.push(format!("store ready at {}", store.root.display()));
    Ok(lines)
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
    let plain = Identities::load()?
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
    let dir = dest.parent().unwrap_or(&store.root);
    let recipients = recipients_for(dir, &store.root)?;
    recipients.warn_if_fallback();
    write_atomic(&dest, &encrypt(&plain, &recipients.list)?, 0o644)?;
    let mut lines = vec![format!(
        "encrypted {} -> {} (for {})",
        if stdin {
            "stdin".to_string()
        } else {
            source.display().to_string()
        },
        store.name(&dest),
        recipients.source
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

fn rekey(store: &Store, names: &[PathBuf]) -> Done {
    let files = if names.is_empty() {
        store.encrypted()?
    } else {
        names
            .iter()
            .map(|n| store.existing(n))
            .collect::<Result<Vec<_>, _>>()?
    };
    if files.is_empty() {
        return Ok(vec!["nothing to rekey".to_string()]);
    }
    let identities = Identities::load()?;
    for path in &files {
        let plain = identities
            .decrypt(&read(path)?)
            .map_err(|e| format!("{}: cannot decrypt: {e}", store.name(path)))?;
        let dir = path.parent().unwrap_or(&store.root);
        let recipients = recipients_for(dir, &store.root)?;
        recipients.warn_if_fallback();
        write_atomic(path, &encrypt(&plain, &recipients.list)?, 0o644)?;
    }
    let count = files.len();
    let s = if count == 1 { "" } else { "s" };
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    committed(
        store,
        &paths,
        &format!("update: rekey {count} file{s}"),
        vec![format!("re-encrypted {count} file{s}")],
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
        if matches!(
            base.as_deref(),
            Some(".gitkeep" | ".gitignore" | RECIPIENTS)
        ) {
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

fn keygen(output: &Path, passphrase: bool) -> Done {
    use std::os::unix::fs::OpenOptionsExt;
    if output.exists() {
        return Err(format!("{}: already exists", output.display()));
    }
    let (text, public) = crypto::generate();
    let bytes: Zeroizing<Vec<u8>> = if passphrase {
        let pass = crypto::ask_passphrase(
            &format!("Choose a passphrase for {}", output.display()),
            true,
        )?;
        Zeroizing::new(crypto::encrypt_with_passphrase(text.as_bytes(), pass)?)
    } else {
        Zeroizing::new(text.as_bytes().to_vec())
    };
    if let Some(dir) = output.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(output)
        .map_err(|e| format!("{}: {e}", output.display()))?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("{}: {e}", output.display()))?;
    println!("{public}");
    let protected = if passphrase {
        ", passphrase-protected"
    } else {
        ""
    };
    Ok(vec![format!(
        "wrote {}{protected} (keep a copy somewhere safe; the line above is its public key)",
        output.display()
    )])
}

fn passwd(remove: bool) -> Done {
    let path = crypto::identity_path()?;
    let bytes = Zeroizing::new(read(&path)?);
    let protected = crypto::is_age(&bytes);
    if remove && !protected {
        return Ok(vec![format!("{} has no passphrase", path.display())]);
    }
    let text = crypto::read_identity_text(&path)?;
    if !crypto::is_age_identity(&text) {
        return Err(format!(
            "{} is not a kss/age key (for an SSH key use `ssh-keygen -p`)",
            path.display()
        ));
    }
    let new: Zeroizing<Vec<u8>> = if remove {
        Zeroizing::new(text.as_bytes().to_vec())
    } else {
        let pass = crypto::ask_passphrase(&format!("New passphrase for {}", path.display()), true)?;
        Zeroizing::new(crypto::encrypt_with_passphrase(text.as_bytes(), pass)?)
    };
    write_atomic(&path, &new, 0o600)?;
    Ok(vec![match (remove, protected) {
        (true, _) => format!("removed the passphrase from {}", path.display()),
        (false, true) => format!("changed the passphrase on {}", path.display()),
        (false, false) => format!("added a passphrase to {}", path.display()),
    }])
}
