# KeepSecretsSafe

## v0.13.0

Released 2026-12-05.

### Features

- kss edit asks before replacing a secret you changed

### Breaking changes

Scripts that use `kss edit` need `--yes`.

`kss edit` now asks before it replaces a secret you changed. A script with no
terminal that changes an existing secret this way will stop with an error, and
change nothing, until it passes `--yes` (or `-y`).
