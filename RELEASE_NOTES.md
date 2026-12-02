# KeepSecretsSafe

## v0.6.0

### Features

- **kssui, a desktop window for the store.** Unlock with your passphrase, then list, read, add, edit, rename and delete secrets. Editing and deleting ask first. It shares `kss`'s unlock agent, so unlocking in one unlocks both, and `kss lock` locks the window.
- **`kssui --panel`** starts hidden behind a tray icon and shows a small panel from its menu. Without a tray it opens the ordinary window. Only one `kssui` runs at a time; starting a second raises the first.
- `kssui --version` and `--help`, reporting the same version as `kss --version`.

### Downloads

Linux, x86_64 and aarch64, each with a `.sha256`:

- `kss-<target>.tar.gz`: `kss` alone, static, runs on any distribution.
- `kssui-<target>.tar.gz`: `kssui` with its own `kss`, a desktop entry and an icon. It needs WebKitGTK (`libwebkit2gtk-4.1`) installed.
