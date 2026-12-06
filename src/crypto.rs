//! age encryption for a single store.
//!
//! A store has one key, made when it is created. Every file is encrypted to
//! that key's public half. The key itself is a file kept *outside* the store,
//! in the user's config directory, encrypted with their passphrase (age's
//! scrypt, the same as `age -p`). Opening the store takes both the key file
//! and the passphrase, so a copy of the store alone (a git remote, a stolen
//! backup) opens nothing. There are no recipient lists to manage.
//!
//! Decrypted text only ever lives in memory (`Zeroizing`, wiped on drop),
//! except while `kss edit` has it open in the editor.

use age::secrecy::{ExposeSecret, SecretString};
use age::{Identity, Recipient};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// The store's own bookkeeping directory.
pub const META_DIR: &str = ".kss";
/// The store's public key: all that is needed to add a file. It lives in the
/// store; the private key does not.
pub const RECIPIENT_FILE: &str = ".kss/recipient";

/// The shortest passphrase `kss init` and `kss passwd` accept: it is the
/// only thing protecting the store.
pub const MIN_PASSPHRASE: usize = 8;

/// Plaintext, wiped from memory when dropped.
pub type Plain = Zeroizing<Vec<u8>>;

/// `$XDG_CONFIG_HOME`, else `~/.config`.
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|c| !c.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// The key file: `KSS_IDENTITY`, else
/// `$XDG_CONFIG_HOME/keepsecretssafe/identity`. It need not exist yet.
pub fn identity_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("KSS_IDENTITY").filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    config_dir()
        .map(|c| c.join("keepsecretssafe").join("identity"))
        .ok_or_else(|| "cannot find your config directory: set KSS_IDENTITY".to_string())
}

/// Where a store's own key file is kept: `keys/` beside the old shared key
/// file, one file per store, named by the store's public key. A store's
/// `.kss/recipient` says which, so renaming or moving the store loses nothing.
pub fn keys_dir() -> Result<PathBuf, String> {
    config_dir()
        .map(|c| c.join("keepsecretssafe").join("keys"))
        .ok_or_else(|| "cannot find your config directory: set KSS_IDENTITY".to_string())
}

/// The key file that opens the store at `root`: `KSS_IDENTITY` if set, else
/// the store's own file in `keys/`, else the old shared key file that stores
/// made before each got its own still use.
pub fn store_key_path(root: &Path) -> Result<PathBuf, String> {
    if std::env::var_os("KSS_IDENTITY").is_some_and(|p| !p.is_empty()) {
        return identity_path();
    }
    Ok(pick_key_path(
        &keys_dir()?,
        &recipient(root)?.to_string(),
        identity_path()?,
    ))
}

/// What to tell the user about the key file of a store that is going away:
/// kss never deletes it. `None` when there is no key file to speak of.
pub fn key_file_note(root: &Path) -> Option<String> {
    let public = recipient(root).ok()?.to_string();
    let shared = config_dir()?.join("keepsecretssafe").join("identity");
    key_note(&keys_dir().ok()?, &public, &shared)
}

fn key_note(keys: &Path, public: &str, shared: &Path) -> Option<String> {
    let own = keys.join(public);
    if own.exists() {
        Some(format!(
            "its key file was left in place: {}. Delete it yourself once no copy of the store \
             is needed; kss never deletes a key file",
            own.display()
        ))
    } else if shared.exists() {
        Some(format!(
            "it used the shared key file {}, which was left in place: your other stores made \
             before each had its own key still use it",
            shared.display()
        ))
    } else {
        None
    }
}

/// The store's own key file in `keys` if it has one, else `shared`.
fn pick_key_path(keys: &Path, public: &str, shared: PathBuf) -> PathBuf {
    let own = keys.join(public);
    if own.exists() {
        own
    } else {
        shared
    }
}

// ---- the passphrase -------------------------------------------------------

/// Asks for a passphrase on the terminal. Never through a pinentry dialog:
/// kss is a terminal tool, and a GUI prompt that opens behind the terminal
/// looks like nothing happened.
pub fn ask_passphrase(prompt: &str) -> Result<SecretString, String> {
    let typed = Zeroizing::new(
        rpassword::prompt_password(format!("{prompt}: "))
            .map_err(|e| format!("cannot read the passphrase from the terminal: {e}"))?,
    );
    Ok(SecretString::from(typed.to_string()))
}

/// Asks for a new passphrase twice, and checks it is long enough.
pub fn ask_new_passphrase(prompt: &str) -> Result<SecretString, String> {
    let first = ask_passphrase(prompt)?;
    check_new_passphrase(&first)?;
    let again = ask_passphrase("Type it again")?;
    if first.expose_secret() != again.expose_secret() {
        return Err("the two passphrases are different".to_string());
    }
    Ok(first)
}

/// Whether `passphrase` is acceptable for a new store or a changed one.
pub fn check_new_passphrase(passphrase: &SecretString) -> Result<(), String> {
    if passphrase.expose_secret().chars().count() < MIN_PASSPHRASE {
        return Err(format!(
            "the passphrase must be at least {MIN_PASSPHRASE} characters: it is all that protects the store"
        ));
    }
    Ok(())
}

/// The scrypt cost the key file is sealed at: N = 2^18, about 256 MiB and a
/// fraction of a second. It is fixed on purpose. age's own default measures
/// this machine's speed each time and, on opening, refuses anything above
/// that fresh measurement plus 4. The two measurements differ run to run
/// (a process that has just started is slow at first), so the key file kss
/// had just made could be refused as "excessive" on the next run, or on a
/// slower machine.
const WORK_FACTOR: u8 = 18;
/// The most the key file may cost to open: N = 2^20, about 1 GiB. Well above
/// `WORK_FACTOR`, so a key file made with a bigger cost (by `age -p` on a fast
/// machine, say) still opens, and well below what would hurt a machine.
const MAX_WORK_FACTOR: u8 = 20;

/// Encrypts `plain` with a passphrase (scrypt), armored: the same format
/// as `age -p -a`.
pub fn encrypt_with_passphrase(plain: &[u8], passphrase: SecretString) -> Result<Vec<u8>, String> {
    use age::armor::{ArmoredWriter, Format};
    let mut recipient = age::scrypt::Recipient::new(passphrase);
    recipient.set_work_factor(WORK_FACTOR);
    let encryptor = age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn Recipient))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let armored =
        ArmoredWriter::wrap_output(&mut out, Format::AsciiArmor).map_err(|e| e.to_string())?;
    let mut writer = encryptor.wrap_output(armored).map_err(|e| e.to_string())?;
    writer.write_all(plain).map_err(|e| e.to_string())?;
    writer
        .finish()
        .and_then(|armor| armor.finish())
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Decrypts what `encrypt_with_passphrase` (or `age -p`) wrote.
pub fn decrypt_with_passphrase(
    ciphertext: &[u8],
    passphrase: SecretString,
) -> Result<Plain, String> {
    let mut identity = age::scrypt::Identity::new(passphrase);
    identity.set_max_work_factor(MAX_WORK_FACTOR);
    let reader = age::armor::ArmoredReader::new(ciphertext);
    let decryptor = age::Decryptor::new(reader).map_err(|e| e.to_string())?;
    let mut stream = decryptor
        .decrypt(std::iter::once(&identity as &dyn Identity))
        .map_err(|e| match e {
            age::DecryptError::DecryptionFailed | age::DecryptError::NoMatchingKeys => {
                "wrong passphrase".to_string()
            }
            e => e.to_string(),
        })?;
    let mut plain = Zeroizing::new(Vec::new());
    stream.read_to_end(&mut plain).map_err(|e| e.to_string())?;
    Ok(plain)
}

// ---- the store's key ------------------------------------------------------

/// A new store key, sealed with `passphrase`: (the `.kss/key` file's bytes,
/// the public key for `.kss/recipient`).
pub fn new_key(passphrase: SecretString) -> Result<(Vec<u8>, String), String> {
    let identity = age::x25519::Identity::generate();
    let public = identity.to_public().to_string();
    let secret = identity.to_string();
    let text = Zeroizing::new(format!("{}\n", secret.expose_secret()));
    Ok((
        encrypt_with_passphrase(text.as_bytes(), passphrase)?,
        public,
    ))
}

const ARMOR_BEGIN: &str = "-----BEGIN AGE ENCRYPTED FILE-----";
const ARMOR_END: &str = "-----END AGE ENCRYPTED FILE-----";

/// The key file with its armor laid out the way age wants it: the BEGIN line,
/// the base64 in lines of 64, the END line, each on its own line.
///
/// A key file kept in a password manager often comes back with its line breaks
/// turned into spaces (a single-line field, a paste, a clipboard tool), or with
/// Windows line endings or stray indentation. The bytes are all still there and
/// only the layout is lost, so this puts it back. A file that is already laid
/// out correctly comes back byte for byte the same, and anything that is not
/// age armor (or whose middle is not base64) is returned untouched, so age's
/// own error is what the user sees.
fn tidy_armor(key_file: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(key_file) else {
        return key_file.to_vec();
    };
    let trimmed = text.trim();
    let Some(middle) = trimmed
        .strip_prefix(ARMOR_BEGIN)
        .and_then(|rest| rest.strip_suffix(ARMOR_END))
    else {
        return key_file.to_vec();
    };
    let body: String = middle.split_whitespace().collect();
    if body.is_empty()
        || !body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
    {
        return key_file.to_vec();
    }
    let mut out = format!("{ARMOR_BEGIN}\n");
    for line in body.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
        out.push('\n');
    }
    out.push_str(ARMOR_END);
    out.push('\n');
    out.into_bytes()
}

/// The key's text (`AGE-SECRET-KEY-1…`) from the bytes of a key file.
pub fn open_key(key_file: &[u8], passphrase: SecretString) -> Result<Zeroizing<String>, String> {
    let plain = decrypt_with_passphrase(&tidy_armor(key_file), passphrase)?;
    String::from_utf8(plain.to_vec())
        .map(Zeroizing::new)
        .map_err(|_| "the store's key is damaged".to_string())
}

/// The store's key, from the key file, asking for the passphrase on the
/// terminal.
pub fn ask_and_open_key(root: &Path) -> Result<Zeroizing<String>, String> {
    open_key_file(root, ask_passphrase("Passphrase")?)
}

/// The store's key, from the key file, opened with `passphrase`. For a front
/// end that has its own way to ask, such as `kssui`.
pub fn open_key_file(root: &Path, passphrase: SecretString) -> Result<Zeroizing<String>, String> {
    let file = store_key_path(root)?;
    let bytes = std::fs::read(&file).map_err(|e| {
        format!(
            "no key at {} ({e}). Copy your key file there from your backup, or point \
             KSS_IDENTITY at it. A new key cannot open an existing store",
            file.display()
        )
    })?;
    open_key(&bytes, passphrase).map_err(|e| format!("{}: {e}", file.display()))
}

/// Parses the key text into identities.
pub fn parse_key(text: &str) -> Result<Vec<age::x25519::Identity>, String> {
    let keys: Vec<age::x25519::Identity> = text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("AGE-SECRET-KEY-"))
        .map(|l| l.parse().map_err(|e| format!("the store's key: {e}")))
        .collect::<Result<_, String>>()?;
    if keys.is_empty() {
        return Err("the store's key is damaged: no AGE-SECRET-KEY in it".to_string());
    }
    Ok(keys)
}

/// The store's public key, for encrypting. Needs no passphrase.
pub fn recipient(root: &Path) -> Result<age::x25519::Recipient, String> {
    let file = root.join(RECIPIENT_FILE);
    let text = std::fs::read_to_string(&file).map_err(|e| {
        format!(
            "{}: {e} (is {} a kss store? make one with `kss init`)",
            file.display(),
            root.display()
        )
    })?;
    text.trim()
        .parse()
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// Encrypts `plain` to `recipient` as a binary age file, readable by the
/// `age` CLI too (with the store's key).
pub fn encrypt(plain: &[u8], recipient: &age::x25519::Recipient) -> Result<Vec<u8>, String> {
    let encryptor = age::Encryptor::with_recipients(std::iter::once(recipient as &dyn Recipient))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut writer = encryptor.wrap_output(&mut out).map_err(|e| e.to_string())?;
    writer.write_all(plain).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// Whether `bytes` look like an age file (binary or armored).
pub fn is_age(bytes: &[u8]) -> bool {
    bytes.starts_with(b"age-encryption.org/v1\n")
        || bytes.starts_with(b"-----BEGIN AGE ENCRYPTED FILE-----")
}

// ---- opening files --------------------------------------------------------

/// Where decryption happens: the unlocked agent if one is running
/// (`kss unlock`), else this process, with the key opened by passphrase.
pub enum Opener {
    Local(Vec<age::x25519::Identity>),
    Agent,
}

impl Opener {
    /// For the store at `root`: the agent if it holds that store's key, else
    /// this process, asking for the passphrase.
    pub fn load(root: &Path) -> Result<Opener, String> {
        if crate::agent::is_running() {
            if crate::agent::holds(&recipient(root)?.to_string()) {
                return Ok(Opener::Agent);
            }
            eprintln!("kss: the unlocked key is for another store; this one has its own");
        } else {
            eprintln!("kss: locked; `kss unlock` keeps it open so you are not asked each time");
        }
        Ok(Opener::Local(parse_key(&ask_and_open_key(root)?)?))
    }

    /// Decrypts an age file held in memory.
    pub fn decrypt(&self, ciphertext: &[u8]) -> Result<Plain, String> {
        match self {
            Opener::Local(ids) => decrypt_with(ids.iter().map(|i| i as &dyn Identity), ciphertext),
            Opener::Agent => crate::agent::decrypt(ciphertext),
        }
    }
}

/// Decrypts an age file with `identities`.
pub fn decrypt_with<'a>(
    identities: impl Iterator<Item = &'a dyn Identity>,
    ciphertext: &[u8],
) -> Result<Plain, String> {
    let reader = age::armor::ArmoredReader::new(ciphertext);
    let decryptor = age::Decryptor::new(reader).map_err(|e| e.to_string())?;
    let mut stream = decryptor.decrypt(identities).map_err(|e| e.to_string())?;
    let mut plain = Zeroizing::new(Vec::new());
    stream.read_to_end(&mut plain).map_err(|e| e.to_string())?;
    Ok(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(s: &str) -> SecretString {
        SecretString::from(s.to_string())
    }

    #[test]
    fn a_new_key_opens_with_its_passphrase_and_matches_its_public_key() {
        let (file, public) = new_key(secret("correct horse")).unwrap();
        assert!(file.starts_with(b"-----BEGIN AGE ENCRYPTED FILE-----"));
        let text = open_key(&file, secret("correct horse")).unwrap();
        let ids = parse_key(&text).unwrap();
        assert_eq!(ids.len(), 1);
        assert_eq!(ids[0].to_public().to_string(), public);
    }

    #[test]
    fn the_key_file_is_sealed_at_a_fixed_cost_not_a_measured_one() {
        // age's default times this machine, which varies from run to run; the
        // age header of the file says what was picked: `-> scrypt SALT LOG_N`.
        let (file, _) = new_key(secret("correct horse")).unwrap();
        let mut binary = Vec::new();
        age::armor::ArmoredReader::new(&file[..])
            .read_to_end(&mut binary)
            .unwrap();
        let header = String::from_utf8_lossy(&binary[..binary.len().min(200)]).into_owned();
        let cost: u8 = header
            .lines()
            .find(|l| l.starts_with("-> scrypt "))
            .and_then(|l| l.split_whitespace().last())
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("no scrypt stanza in {header:?}"));
        assert_eq!(cost, WORK_FACTOR);
    }

    #[test]
    fn a_key_file_sealed_at_a_higher_cost_still_opens() {
        // A key file made by an older kss (age picked 19 on one machine), or by
        // `age -p` on a faster one, must still open: up to MAX_WORK_FACTOR.
        let mut recipient = age::scrypt::Recipient::new(secret("correct horse"));
        recipient.set_work_factor(19);
        let encryptor =
            age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn Recipient)).unwrap();
        let mut sealed = Vec::new();
        let armored =
            age::armor::ArmoredWriter::wrap_output(&mut sealed, age::armor::Format::AsciiArmor)
                .unwrap();
        let mut writer = encryptor.wrap_output(armored).unwrap();
        writer.write_all(b"AGE-SECRET-KEY-1TEST\n").unwrap();
        writer.finish().and_then(|a| a.finish()).unwrap();
        let opened = open_key(&sealed, secret("correct horse")).unwrap();
        assert_eq!(opened.as_str(), "AGE-SECRET-KEY-1TEST\n");
    }

    /// A key file as `new_key` writes it, and the text of its middle.
    fn sealed() -> Vec<u8> {
        new_key(secret("correct horse")).unwrap().0
    }

    #[test]
    fn a_well_formed_key_file_is_left_exactly_as_it_is() {
        let file = sealed();
        assert_eq!(tidy_armor(&file), file);
    }

    #[test]
    fn a_key_file_with_its_line_breaks_lost_still_opens() {
        // What a single-line password-manager field does: every newline
        // becomes a space, so the BEGIN line, the body and the END line run
        // together. The file is the same size, and kss reads it all the same.
        let file = sealed();
        let flat = String::from_utf8(file.clone())
            .unwrap()
            .trim()
            .replace('\n', " ");
        assert_eq!(flat.lines().count(), 1);
        assert_eq!(tidy_armor(flat.as_bytes()), file, "laid out as it began");
        let text = open_key(flat.as_bytes(), secret("correct horse")).unwrap();
        assert!(text.starts_with("AGE-SECRET-KEY-"));
    }

    #[test]
    fn other_damage_to_the_layout_is_mended_too() {
        let file = sealed();
        let original = String::from_utf8(file.clone()).unwrap();
        let variants = [
            original.replace('\n', "\r\n"), // Windows line endings
            format!("\n\n  {}  \n\n", original.replace('\n', "\n  ")), // indented, padded
            original.replace('\n', "\n\n"), // blank lines between
            original.replace('\n', "\t"),   // tabs
        ];
        for variant in variants {
            assert_eq!(tidy_armor(variant.as_bytes()), file, "{variant:?}");
        }
    }

    #[test]
    fn what_is_not_age_armor_is_left_for_age_to_reject() {
        for junk in [
            &b"not a key at all"[..],
            b"",
            b"-----BEGIN AGE ENCRYPTED FILE----- !!! -----END AGE ENCRYPTED FILE-----",
            b"\xff\xfe",
        ] {
            assert_eq!(tidy_armor(junk), junk);
        }
        assert!(open_key(b"not a key at all", secret("correct horse")).is_err());
    }

    #[test]
    fn a_store_uses_its_own_key_file_else_the_shared_one() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("identity");
        assert_eq!(pick_key_path(dir.path(), "age1abc", shared.clone()), shared);
        std::fs::write(dir.path().join("age1abc"), b"x").unwrap();
        assert_eq!(
            pick_key_path(dir.path(), "age1abc", shared.clone()),
            dir.path().join("age1abc")
        );
        // Another store's key does not stand in for this one's.
        assert_eq!(pick_key_path(dir.path(), "age1xyz", shared.clone()), shared);
    }

    #[test]
    fn a_deleted_stores_key_file_is_named_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("identity");
        assert_eq!(key_note(dir.path(), "age1abc", &shared), None);
        std::fs::write(dir.path().join("age1abc"), b"x").unwrap();
        let own = key_note(dir.path(), "age1abc", &shared).unwrap();
        assert!(
            own.contains("age1abc") && own.contains("left in place"),
            "{own}"
        );
        assert!(own.contains("never deletes"), "{own}");
        assert!(dir.path().join("age1abc").exists());
        // A store on the old shared key says other stores may still use it.
        std::fs::write(&shared, b"x").unwrap();
        let old = key_note(dir.path(), "age1xyz", &shared).unwrap();
        assert!(
            old.contains("shared key file") && old.contains("other stores"),
            "{old}"
        );
    }

    #[test]
    fn the_wrong_passphrase_is_an_error() {
        let (file, _) = new_key(secret("correct horse")).unwrap();
        let err = open_key(&file, secret("wrong horse")).unwrap_err();
        assert_eq!(err, "wrong passphrase");
    }

    #[test]
    fn the_key_file_is_in_the_config_dir_unless_told_otherwise() {
        // One test, because it sets process-wide environment variables.
        std::env::set_var("KSS_IDENTITY", "/somewhere/else/id");
        assert_eq!(
            identity_path().unwrap(),
            PathBuf::from("/somewhere/else/id")
        );
        std::env::remove_var("KSS_IDENTITY");
        std::env::set_var("XDG_CONFIG_HOME", "/cfg");
        assert_eq!(
            identity_path().unwrap(),
            PathBuf::from("/cfg/keepsecretssafe/identity")
        );
    }

    #[test]
    fn files_round_trip_through_the_store_key() {
        let (file, public) = new_key(secret("correct horse")).unwrap();
        let ids = parse_key(&open_key(&file, secret("correct horse")).unwrap()).unwrap();
        let recipient: age::x25519::Recipient = public.parse().unwrap();
        let sealed = encrypt(b"s3cret", &recipient).unwrap();
        assert!(is_age(&sealed));
        let opener = Opener::Local(ids);
        assert_eq!(&opener.decrypt(&sealed).unwrap()[..], b"s3cret");
    }

    #[test]
    fn another_key_cannot_open_the_file() {
        let (_, public) = new_key(secret("correct horse")).unwrap();
        let recipient: age::x25519::Recipient = public.parse().unwrap();
        let sealed = encrypt(b"x", &recipient).unwrap();
        let other = Opener::Local(vec![age::x25519::Identity::generate()]);
        assert!(other.decrypt(&sealed).is_err());
        assert!(other.decrypt(b"not age at all").is_err());
    }

    #[test]
    fn short_passphrases_are_refused() {
        assert!(check_new_passphrase(&secret("short")).is_err());
        assert!(check_new_passphrase(&secret("long enough")).is_ok());
    }

    #[test]
    fn plain_text_is_not_age() {
        assert!(!is_age(b"hello\n"));
        assert!(!is_age(b""));
    }
}
