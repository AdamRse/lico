# Release and distribution

## Versioning
- Single version in the workspace `Cargo.toml` (`[workspace.package] version`), inherited by all crates.
- `scripts/release.sh`:
  1. Prints the current version, asks for the new one (`X.Y.Z` or `X.Y` → `X.Y.0`), validates it is greater.
  2. Runs `scripts/check.sh`, builds release if needed, bumps the version, commits `chore(release): vX.Y.Z`.
  3. Creates branch `release/vX.Y.Z` and pushes it. The user then opens the PR to `main`.
- GitHub Actions, **on merge** of `release/vX.Y.Z` → `main`, only if tests pass: create tag `vX.Y.Z`, build, create the GitHub release with the `.deb` and `.tar.gz` attached.

## Packages
- `.deb` (cargo-deb): binary, Wayland session file, required system config. Installing over an existing version upgrades in place; never touches user data/config (SQLite migrations run at next start).
- `.tar.gz` + `install.sh` for other distros; `install.sh` also handles upgrades the same way.
- No Flatpak.
