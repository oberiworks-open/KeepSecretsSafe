# KeepSecretsSafe

## v0.13.0

Released 2026-12-05.

### BREAKING CHANGES

- `kss edit` now asks before it replaces a secret you changed. A script with no
  terminal that changes an existing secret this way stops with an error, and
  changes nothing, until it passes `--yes` (or `-y`).

### Features

- kss edit asks before replacing a secret you changed
