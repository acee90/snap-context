# Release & Versioning Rules

Releases are cut by `release-please` from Conventional Commit messages on `main`.
Config: `release-please-config.json` (pre-1.0 rules are enabled).

## Commit type -> version bump (while the version is 0.x)

| Commit | Bump | Example |
|---|---|---|
| `fix:`, `feat:`, `perf:` | **patch** | 0.3.0 -> 0.3.1 |
| `feat!:` / `fix!:` or a `BREAKING CHANGE:` footer | **minor** | 0.3.1 -> 0.4.0 |
| `Release-As: 0.4.0` footer | exactly that version | choose when a minor bump is deserved |
| `Release-As: 1.0.0` footer | 1.0.0 | stable release |
| `docs:`, `refactor:`, `chore:`, `ci:`, `test:`, `style:` | no release | - |

Do **not** use `feat!:` or `BREAKING CHANGE:` unless a user-visible, incompatible change
(settings or data format, removed feature) really warrants a minor bump.
Add a `Release-As:` footer only when the user asks for a specific version.

## Rules for AI agents creating commits

1. Always use a Conventional Commit subject: `type(scope)?: summary` (imperative, lowercase, no period).
2. Pick the type by user impact, not effort: new/changed behavior -> `feat`, bug -> `fix`,
   internal-only -> `refactor`/`chore`/`ci`/`docs`.
3. One logical change per commit. Do not mix unrelated work.
4. Reference issues in the footer (`Refs #n` / `Closes #n`), as in AGENTS.md.
5. Never edit the version in `package.json`, `src-tauri/tauri.conf.json`, `Cargo.toml`,
   `Cargo.lock` or `CHANGELOG.md` by hand. release-please owns them.

## Test installers

Run the **Test build** workflow (`.github/workflows/test-build.yml`) from the Actions tab to get
a Windows installer without releasing. It is kept as a workflow artifact for 14 days.

## macOS

Releases contain Windows and Linux only. macOS is built only by hand, with the **Build macOS**
workflow (`.github/workflows/macos-build.yml`):

- `release_tag` set (e.g. `v0.3.2`): builds that tag and adds `Captr-macos-arm64.dmg` to the release.
- `release_tag` blank: test build of the selected branch, kept as a workflow artifact for 14 days.

## Microsoft Store

The Store version is derived from the app version: app `0.3.1` -> Store `1.3.1.0`
(`(major+1).minor.patch.0`). It is submitted automatically by the `store` job in
`.github/workflows/release.yml` after the release PR is merged.

If a build fails, the release stays a draft. Run **Release Captr** manually with `release_tag`
set to that tag to rebuild and publish it. A manual run submits to the Store only when
`submit_to_store` is checked.
