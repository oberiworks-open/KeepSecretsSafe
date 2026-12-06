# KeepSecretsSafe

## v0.14.0

Released 2026-12-06.

### Features

- Each new store now gets a key and passphrase of its own, so a leaked key file
  and passphrase opens one store and not all of them. `kss init` and
  `kss store add` ask for the store's passphrase (a new one, or one you already
  use), then print the locked key file and where it is, with a reminder to back
  it up. Stores you already have keep their shared key and open as before.
- `kss unlock` opens the store you choose, and `kss status` says which store is
  open. The unlocked key opens one store at a time: `kss lock` before unlocking a
  store with a different key. `kssui` opens the store picked on its locked screen.
- A key file is never overwritten. If `KSS_IDENTITY` points at a key file that
  already exists, `kss init` stops and asks you to unset it, so a script that runs
  `kss init` twice with `KSS_IDENTITY` set needs changing.
