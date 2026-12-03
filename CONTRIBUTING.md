# Contributing to KeepSecretsSafe

Thanks for helping. Changes come in as pull requests against `main`.

## Commits

Every commit is a [conventional commit](https://www.conventionalcommits.org/):
`type: what changed`, or `type(scope): what changed`.

| type | for |
| --- | --- |
| `feat` | something new a user can do |
| `fix` | a bug fixed |
| `perf`, `refactor` | faster, or restructured with no change in behaviour |
| `docs`, `style`, `test` | words, formatting, tests |
| `build`, `ci`, `chore` | the build, the workflows, upkeep |
| `revert` | undoing an earlier commit |

Add `!` after the type (`feat!: …`) or a `BREAKING CHANGE:` line in the body for
a change that breaks existing use.

This is not tidiness: the release notes are written from these messages, and
only `feat`, `fix` and breaking changes appear in them. A change with the wrong
type is a change nobody hears about. A pull request check rejects commits that
are not conventional.

## Branches

A branch you raise in this repository is named `feature/…`, `bugfix/…`,
`hotfix/…`, `release/…` or `chore/…`, with lowercase letters, digits and hyphens
only (no dots: `release/0-7-0`). If you contribute from a fork, name your
branch as you like.

Pull requests are merged with a merge commit, not squashed, so each commit's
message is what the release notes read.

## Checks

```bash
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

`kssui` (the desktop window) is built in its own CI job because it needs
Tauri's system libraries and [Trunk](https://trunkrs.dev); see the README.

## Releases

A release is made by committing `RELEASE_NOTES.md` to `main`:

1. Run the **Release notes** workflow (Actions tab, "Run workflow"). It prints
   the notes and the changelog in the run's summary and commits nothing.
2. Put those into `RELEASE_NOTES.md` and `CHANGELOG.md` (edit the words if they
   need it), commit as `docs: release notes for X.Y.Z` on a branch named
   `release/X-Y-Z` (branch names cannot contain dots), open a pull request and
   merge it.
3. The **Release** workflow starts. It refuses, and opens an issue, if the notes
   are missing, say nothing changed, or carry a version that is already
   released. Otherwise it builds `kss` and `kssui` for x86_64 and aarch64, one
   archive for each with both, the release notes, `install.sh` and `uninstall.sh`, and
   publishes the release only if every build works. If one fails, nothing is
   published, no tag is made, and an issue is opened: fix it and use "Run
   workflow" on Release to try again.
