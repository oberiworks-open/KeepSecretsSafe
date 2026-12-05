# KeepSecretsSafe

All notable changes to this project are documented in this file,
grouped by push and referenced by short commit SHA.

## 2026-12-05 (e8f72a1)

### Breaking Changes

- `kss edit` asks before replacing a secret you changed, so a script with no terminal that changes one now needs `--yes` or `-y` (a9dd1ec)

### Features

- kss edit asks before replacing a secret you changed (a9dd1ec)

### Other Changes

- remove MrDClaudeBot from code owners (38421c6)
- add oberijoe as a code owner (83584c0)

## 2026-12-04 (429de60)

### Features

- kssui picks the store from a drop-down at unlock, and is called Keep Secrets Safe (d24b5f5)

## 2026-12-04 (df119fd)

### Features

- choose a store in kssui, before or after unlocking (8e0e4ca)

### Bug Fixes

- kssui opens the store KSS_STORE names (42e9fe2)

## 2026-12-04 (bb95ccd)

### Bug Fixes

- kssui's theme choice is readable: buttons in place of the dropdown (1541d19)
- kssui's start page matches the header and sidebar (7102bab)

## 2026-12-04 (0920aad)

### Bug Fixes

- kssui's boxes have labels, its confirmation is a real dialog, and messages are announced (f50b501)
- kssui's Light theme uses a darker sky blue, with WCAG contrast (4272347)

## 2026-12-04 (92349c7)

### Features

- kssui has colour themes: Light, Dark, High contrast and Follow system (04d2b64)

## 2026-12-04 (cec79d9)

### Bug Fixes

- install.sh refreshes the icon cache, so kssui's padlock shows in the dock (a8b8270)

## 2026-12-03 (df9de3a)

### Features

- release archives are named with their version (17e4366)

## 2026-12-03 (e182857)

### Features

- install.sh gives kssui a launcher entry and a padlock icon in the dock (7f93319)
- kssui remembers its window's size and position (27daddd)

### Bug Fixes

- the selected secret in kssui stays readable in dark mode (b851354)

## 2026-12-03 (90bc5a4)

### Features

- one release archive with kss, kssui, the release notes and an uninstall script (84fc574)

### Bug Fixes

- kssui's Edit button works without Reveal, and Save and Cancel stay in sight (e27e03d)

## 2026-12-02 (19ca197)

### Bug Fixes

- kssui no longer rebuilds its screen every second, which emptied the passphrase box (7e9e1de)

### Other Changes

- name the release notes branch release/X-Y-Z, not with dots (962c350)

## 2026-12-02 (c5c6186)

### Features

- kssui --version and --help, the same version as kss (ed3e875)

### Other Changes

- contributing guide, conventional commits and how a release is made (747d964)
- release from a committed RELEASE_NOTES.md, all builds or nothing (f80c51a)
- build, test and release kssui in CI (ticket 006) (c0efd5e)
- kssui --panel, a tray icon and a small panel, and one kssui at a time (ticket 006) (569f643)
- add, edit, rename and delete secrets in kssui, with confirmation (ticket 006) (12e0acb)
- kssui, a desktop window that unlocks the store and lists its secrets (ticket 006) (9440cf4)
- unlock with a passphrase the caller already has, for kssui (ticket 006) (6bfc00a)
- move add, delete and rename into a shared ops module (ticket 006) (495eb9c)
- split kss into a library and the CLI so kssui can share it (ticket 006) (06e3b71)

