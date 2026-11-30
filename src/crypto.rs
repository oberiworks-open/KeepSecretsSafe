//! age encryption: identities, recipients, and the two directions.
//! Adapted from pathrc's `crypto.rs`.
//!
//! Decrypted text only ever lives in memory (`Zeroizing`, wiped on drop),
//! except while `kss edit` has it open in the editor.

use age::cli_common::{read_identities, read_recipients, StdinGuard};
use age::secrecy::SecretString;
use age::{Identity, Recipient};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// The recipients file looked for from a file's directory up to the repo
/// root when encrypting.
pub const RECIPIENTS: &str = ".kss-recipients";

/// Plaintext, wiped from memory when dropped.
pub type Plain = Zeroizing<Vec<u8>>;

/// `$XDG_CONFIG_HOME`, else `~/.config`.
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|c| !c.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// The identity file: `KSS_IDENTITY`, else
/// `$XDG_CONFIG_HOME/keepsecretssafe/identity`.
///
/// There is deliberately no fallback to `~/.ssh/id_ed25519`: an SSH key gets
/// rotated for its own reasons, and rotating it would lock you out of the
/// store. Someone who really wants their SSH key can set `KSS_IDENTITY` to
/// it.
pub fn identity_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("KSS_IDENTITY").filter(|p| !p.is_empty()) {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!("KSS_IDENTITY {}: no such file", path.display()))
        };
    }
    config_dir()
        .map(|c| c.join("keepsecretssafe").join("identity"))
        .filter(|path| path.is_file())
        .ok_or_else(|| {
            "no kss identity: create one with `kss keygen ~/.config/keepsecretssafe/identity`, \
             or set KSS_IDENTITY to an existing age or SSH key"
                .to_string()
        })
}

/// The user's identities, read once per run: the unlocked agent if one
/// is running (`kss unlock`), else the identity file. Passphrase-protected
/// ones prompt on the terminal.
pub enum Identities {
    Local(Vec<Box<dyn Identity>>),
    Agent,
}

impl Identities {
    pub fn load() -> Result<Identities, String> {
        if crate::agent::is_running() {
            return Ok(Identities::Agent);
        }
        let path = identity_path()?;
        let name = path.to_string_lossy().into_owned();
        read_identities(vec![name.clone()], None, &mut StdinGuard::new(false))
            .map(Identities::Local)
            .map_err(|error| format!("identity {name}: {error}"))
    }

    /// Decrypts an armored or binary age file held in memory.
    pub fn decrypt(&self, ciphertext: &[u8]) -> Result<Plain, String> {
        match self {
            Identities::Local(ids) => {
                decrypt_with(ids.iter().map(|i| i.as_ref() as &dyn Identity), ciphertext)
            }
            Identities::Agent => crate::agent::decrypt(ciphertext),
        }
    }
}

/// Decrypts an armored or binary age file with `identities`.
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

/// Asks for a passphrase on the terminal (or through pinentry). With
/// `confirm`, asks twice and insists they match.
pub fn ask_passphrase(description: &str, confirm: bool) -> Result<SecretString, String> {
    use age::secrecy::ExposeSecret;
    let passphrase = age::cli_common::read_secret(
        description,
        "Passphrase",
        confirm.then_some("Confirm passphrase"),
    )
    .map_err(|e| format!("passphrase: {e}"))?;
    if passphrase.expose_secret().is_empty() {
        return Err("an empty passphrase protects nothing".to_string());
    }
    Ok(passphrase)
}

/// Encrypts `plain` with a passphrase (scrypt), armored: the same format
/// as `age -p -a`, which is what age reads as an encrypted identity file.
pub fn encrypt_with_passphrase(plain: &[u8], passphrase: SecretString) -> Result<Vec<u8>, String> {
    use age::armor::{ArmoredWriter, Format};
    let encryptor = age::Encryptor::with_user_passphrase(passphrase);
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
    let identity = age::scrypt::Identity::new(passphrase);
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

/// The identity file's text, asking for its passphrase if it has one.
pub fn read_identity_text(path: &Path) -> Result<Zeroizing<String>, String> {
    let bytes =
        Zeroizing::new(std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?);
    let plain = if is_age(&bytes) {
        let passphrase = ask_passphrase(&format!("Passphrase for {}", path.display()), false)?;
        decrypt_with_passphrase(&bytes, passphrase)
            .map_err(|e| format!("{}: {e}", path.display()))?
    } else {
        Zeroizing::new(bytes.to_vec())
    };
    String::from_utf8(plain.to_vec())
        .map(Zeroizing::new)
        .map_err(|_| format!("{}: not a text identity file", path.display()))
}

/// Whether identity text is an age (X25519) key, as `kss keygen` writes.
pub fn is_age_identity(text: &str) -> bool {
    text.lines()
        .any(|l| l.trim().starts_with("AGE-SECRET-KEY-"))
}

/// Who a file in `dir` is encrypted to.
pub struct Recipients {
    pub list: Vec<Box<dyn Recipient + Send>>,
    /// Where they came from, for messages.
    pub source: String,
    /// No `.kss-recipients` was found: only the user's own identity.
    pub fallback: bool,
}

impl Recipients {
    /// One key is one lost laptop away from losing everything: say so.
    pub fn warn_if_fallback(&self) {
        if self.fallback {
            eprintln!(
                "kss: warning: no {RECIPIENTS} in the store, so this is encrypted to {} only. \
                 Lose it and the file is gone, so keep a copy of the identity file somewhere safe.",
                self.source
            );
        }
    }
}

/// The public key of the user's own identity, as a line for
/// `.kss-recipients`: the `age1…` of an age identity file, or the
/// `<identity>.pub` of an SSH key.
pub fn own_public_key() -> Result<String, String> {
    let path = identity_path()?;
    let text = read_identity_text(&path)?;
    if let Some(line) = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("AGE-SECRET-KEY-"))
    {
        let identity: age::x25519::Identity = line
            .parse()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        return Ok(identity.to_public().to_string());
    }
    let mut public = path.clone().into_os_string();
    public.push(".pub");
    let public = PathBuf::from(public);
    let line = std::fs::read_to_string(&public).map_err(|e| {
        format!(
            "cannot work out the public key of {} ({}: {e}); pass --recipient",
            path.display(),
            public.display()
        )
    })?;
    Ok(line.trim().to_string())
}

/// The nearest `.kss-recipients` from `dir` up to `root` (age or SSH public
/// keys, one per line, `#` comments), else the public key of the user's
/// own identity.
pub fn recipients_for(dir: &Path, root: &Path) -> Result<Recipients, String> {
    let mut guard = StdinGuard::new(false);
    let nearest = dir
        .ancestors()
        .take_while(|d| d.starts_with(root))
        .map(|d| d.join(RECIPIENTS))
        .find(|p| p.is_file());
    let fallback = nearest.is_none();
    let (files, identities, source) = match nearest {
        Some(file) => {
            let name = file.to_string_lossy().into_owned();
            (vec![name.clone()], vec![], name)
        }
        None => {
            let name = identity_path()?.to_string_lossy().into_owned();
            (vec![], vec![name.clone()], format!("your identity {name}"))
        }
    };
    let list = read_recipients(vec![], files, identities, None, &mut guard)
        .map_err(|error| format!("recipients from {source}: {error}"))?;
    if list.is_empty() {
        return Err(format!("no recipients in {source}"));
    }
    Ok(Recipients {
        list,
        source,
        fallback,
    })
}

/// Checks that each of `keys` is a recipient age can encrypt to.
pub fn check_recipients(keys: &[String]) -> Result<(), String> {
    for key in keys {
        read_recipients(
            vec![key.clone()],
            vec![],
            vec![],
            None,
            &mut StdinGuard::new(false),
        )
        .map_err(|e| format!("recipient {key}: {e}"))?;
    }
    Ok(())
}

/// Encrypts `plain` to `recipients` as a binary age file, readable by the
/// `age` CLI too.
pub fn encrypt(plain: &[u8], recipients: &[Box<dyn Recipient + Send>]) -> Result<Vec<u8>, String> {
    let encryptor =
        age::Encryptor::with_recipients(recipients.iter().map(|r| r.as_ref() as &dyn Recipient))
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

/// A new X25519 identity: (file contents, public key).
pub fn generate() -> (Zeroizing<String>, String) {
    use age::secrecy::ExposeSecret;
    let identity = age::x25519::Identity::generate();
    let public = identity.to_public().to_string();
    let secret = identity.to_string();
    let text = Zeroizing::new(format!(
        "# created by kss keygen\n# public key: {public}\n{}\n",
        secret.expose_secret()
    ));
    (text, public)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_with_an_x25519_identity() {
        let identity = age::x25519::Identity::generate();
        let recipients: Vec<Box<dyn Recipient + Send>> = vec![Box::new(identity.to_public())];
        let sealed = encrypt(b"s3cret", &recipients).unwrap();
        assert!(is_age(&sealed));

        let identities = Identities::Local(vec![Box::new(identity)]);
        assert_eq!(&identities.decrypt(&sealed).unwrap()[..], b"s3cret");
    }

    #[test]
    fn the_wrong_identity_is_an_error_not_a_panic() {
        let right = age::x25519::Identity::generate();
        let recipients: Vec<Box<dyn Recipient + Send>> = vec![Box::new(right.to_public())];
        let sealed = encrypt(b"x", &recipients).unwrap();
        let wrong = Identities::Local(vec![Box::new(age::x25519::Identity::generate())]);
        assert!(wrong.decrypt(&sealed).is_err());
        assert!(wrong.decrypt(b"not age at all").is_err());
    }

    #[test]
    fn plain_text_is_not_age() {
        assert!(!is_age(b"hello\n"));
        assert!(!is_age(b""));
    }

    #[test]
    fn passphrase_round_trip_and_wrong_passphrase() {
        let (text, _) = generate();
        let sealed = encrypt_with_passphrase(
            text.as_bytes(),
            SecretString::from("correct horse".to_string()),
        )
        .unwrap();
        assert!(sealed.starts_with(b"-----BEGIN AGE ENCRYPTED FILE-----"));
        assert!(is_age(&sealed));
        let opened =
            decrypt_with_passphrase(&sealed, SecretString::from("correct horse".to_string()))
                .unwrap();
        assert_eq!(&opened[..], text.as_bytes());
        assert!(decrypt_with_passphrase(&sealed, SecretString::from("wrong".to_string())).is_err());
    }

    #[test]
    fn generated_keys_parse_and_match() {
        let (text, public) = generate();
        let line = text
            .lines()
            .find(|l| l.starts_with("AGE-SECRET-KEY-"))
            .unwrap();
        let identity: age::x25519::Identity = line.parse().unwrap();
        assert_eq!(identity.to_public().to_string(), public);
    }
}
