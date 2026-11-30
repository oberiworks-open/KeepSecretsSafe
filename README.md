# KeepSecretsSafe

`kss` keeps secrets, codes and notes age-encrypted in a local store: a
plain directory of `.age` files. It can optionally be backed by git, in
which case every change is a commit you can push to a private remote.

Encryption uses the Rust [`age`](https://crates.io/crates/age) crate
directly, the same way [pathrc](https://github.com/path-rc/pathrc) does.
There is no `age` binary to install and no keys in environment variables.
The files are standard age files, so `age -d` can always read them too.

## Install

```bash
cargo install --path .
```

## Keys

**Identity (your private key):** this is used to decrypt. kss uses
`KSS_IDENTITY` if it's set, otherwise `~/.config/keepsecretssafe/identity`.
Create the identity with a passphrase:

```bash
kss keygen --passphrase ~/.config/keepsecretssafe/identity
```

With a passphrase, opening the store needs both the key file (something
you have) and the passphrase (something you know). A stolen laptop or a
leaked backup copy of the key is no use on its own. The file is a standard
passphrase-encrypted age file, so `age -d` can read it too.

`kss passwd` adds or changes the passphrase on an existing key, and
`kss passwd --remove` takes it off.

Use a key that belongs to kss alone. kss never falls back to
`~/.ssh/id_ed25519`, because if you rotate your SSH key without running
`kss rekey` first, you lose access to the store. You can still choose to use
an SSH key by pointing `KSS_IDENTITY` at it.

Keep a copy of the identity file somewhere safe, such as a secure note in
Bitwarden. Then test that the copy restores before you rely on it.

**Recipients (who files are encrypted to):** these are listed in `.kss-recipients`
at the root of the store, one age or SSH public key per line. A `.kss-recipients`
in a subdirectory overrides the root one for that subdirectory.

One key is enough: keep a copy of it somewhere safe, as above. A second
backup recipient is not recommended, because every extra key is another
thing that can leak. You can still list one on purpose, for example to share
a subdirectory with someone else.

## Unlock and auto-lock

With a passphrase-protected key, every command asks for the passphrase.
To be asked once instead, unlock:

```bash
kss unlock                 # asks for the passphrase; locks after 15 minutes
kss unlock --timeout 1h
kss status                 # "unlocked; locks in 12m 03s", or "locked"
kss lock                   # lock now
```

`kss unlock` starts a background agent, like ssh-agent, that holds the
unlocked key. The agent never hands the key out. Other `kss` commands send
it an encrypted file and get the plaintext back, over a socket in
`$XDG_RUNTIME_DIR/kss/` that only you can open. It locks at a fixed time
after unlocking: using the store does not extend it. When it locks, it
forgets the key and exits.

To change the 15-minute default, set `KSS_LOCK_AFTER=30m` or add this to
`~/.config/keepsecretssafe/config.toml`:

```toml
lock_after = "30m"
```

`--timeout` takes priority over both. Durations are written like `90s`,
`15m`, `1h`, or as a plain number of minutes.

While the agent is running, any process running as you can ask it to
decrypt files. That's the same trade-off ssh-agent makes, and the timeout
is what limits it. The agent can't be inspected with ptrace and doesn't
write core dumps, and it locks its memory so the key never goes to swap
(this is skipped if the system's memory-lock limit is too low).

## Start a store

```bash
kss init --git
```

This creates `~/.local/share/keepsecretssafe/` with mode 0700. It also writes a
`.kss-recipients` listing your own public key, plus any keys you pass with `--recipient`. With
`--git` it runs `git init`, adds a `.gitignore` that only lets `*.age` and
`.kss-recipients` through, and makes a first commit.

To use another directory, pass `--store DIR` or set `KSS_STORE=DIR`. Keep
the store out of this repo: it holds only the tool's source. If you want an
off-machine copy, push the store to its own private remote:

```bash
kss git remote add origin git@github.com:mrdoodles/<private-store-repo>.git
kss git push -u origin main
```

## Import from GNOME Secrets or KeePassXC

GNOME Secrets stores its data as a KeePass `.kdbx` database. `kss import`
reads it with `keepassxc-cli`, which prompts for the database password, and
writes each entry as its own encrypted file. The export stays in memory and
is never written to disk.

```bash
kss import ~/Passwords.kdbx                      # into gnome-secrets/<group>/<title>
kss import ~/Passwords.kdbx --prefix old/keepass --key-file ~/db.keyx
```

Each file holds `title:`, `username:`, `password:`, `url:` and `totp:` lines
(only the ones that are set), followed by `notes:`. Entries already in the
store are skipped unless you pass `--force`. A git-backed store gets a single
`add: import N entries from <db>` commit. Attachments aren't exported, so
copy any across with `kss add`.

## Use

```bash
kss ls                            # list files
kss show aws/root-mfa             # print decrypted to stdout (nothing written to disk)
kss edit notes/servers.md         # edit in $VISUAL/$EDITOR (creates the file if new)
kss add ~/Downloads/codes.txt backup-codes/github --remove   # encrypt a file, delete the original
kss import ~/Passwords.kdbx       # bring in a GNOME Secrets / KeePass database
echo -n "$TOKEN" | kss add - tokens/github                   # encrypt stdin
kss rm tokens/old                 # delete a file
kss rekey                         # re-encrypt everything after changing .kss-recipients
kss git push                      # any git command, run in the store
```

Names are paths inside the store, and the `.age` extension is optional. A
bare file name works when it matches only one file.

`kss edit` decrypts to a file with mode 0600 under `$XDG_RUNTIME_DIR`,
which is RAM-backed. It removes that file however the editor exits,
including Ctrl-C. If `XDG_RUNTIME_DIR` isn't set, it refuses unless you pass
`--tmp-ok`.

## Git backing

When the store is inside a git work tree, `add`, `edit`, `rm` and `rekey`
each commit just the files they changed. Messages use the simple style
`add: <name>`, `update: <name>` and `delete: <name>`. Set `KSS_NO_COMMIT=1`
to turn this off. Nothing is pushed automatically; run `kss git push` when
you want to.

`kss check` fails if git tracks anything in the store that isn't
age-encrypted. That includes a plain file that has been renamed to `.age`.
It also warns about stray plaintext. `kss init --git` installs it as the
store's pre-commit hook.

## This repository

- `src/`: the `kss` source. No secrets live here.
- `Notes/`: plain notes, not encrypted.
- Pushes from `main` are blocked by the pre-push hook (`scripts/block-main-push.sh`).

Set up the hooks with:

```bash
pre-commit install --hook-type pre-commit --hook-type pre-push
```
