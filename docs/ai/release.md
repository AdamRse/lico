# Release and distribution

## Versioning
- Single version in the workspace `Cargo.toml` (`[workspace.package] version`), inherited by all crates.
- `scripts/release.sh`:
  1. Prints the current version, asks for the new one (`X.Y.Z` or `X.Y` → `X.Y.0`), validates it is greater.
  2. Shows the points of `## À venir` in `CHANGELOG.md` and refuses to go on without any.
  3. Runs `scripts/check.sh`, builds release if needed, bumps the version, moves these points to a section `## X.Y.Z — date`, commits `chore(release): vX.Y.Z`.
  4. Creates branch `release/vX.Y.Z` and pushes it. The user then opens the PR to `master`.
  Also accepts the version as argument (`scripts/release.sh 0.2`).
- GitHub Actions (`release.yml`), **on merge** of `release/vX.Y.Z` → `master`, only if `scripts/check.sh` passes: build with `scripts/package-portable.sh` (`scripts/package.sh` in an Ubuntu 22.04 container, D069), then `gh release create vX.Y.Z` (creates the tag) with the `.deb` and `.tar.gz` attached. Its text is the section of the version (`scripts/release-notes.sh X.Y.Z`, D081). `0.x` versions are betas, published as GitHub pre-releases (`--prerelease`); `1.0.0` and later are normal releases.
- Before a release: complete the changelog (`docs/ai/changelog.md`) and review the README (`docs/ai/readme.md`).

## Packages
- `.deb` (cargo-deb): binary, app menu entry `packaging/lico.desktop` (desktop mode + "console mode" action), icon `packaging/lico.svg`, gamepad udev rule, Wayland session file, required system config. `packaging/debian/postinst` reloads udev, `postrm` removes a leftover `zz-lico.conf`, a tmpfiles rule removes it at boot. Installing over an existing version upgrades in place; never touches user data/config (SQLite migrations run at next start).
- `.tar.gz` (`lico`, `install.sh`, `lico.desktop`, `lico.svg`, udev rule, `session/`, README, LICENSE) + `packaging/install.sh` for other distros: installs/upgrades in place (atomic binary swap, menu entry with the full binary path), `--uninstall`, prefix `/usr/local` as root else `~/.local`, `--prefix DIR` to force. As root it also installs the udev rule (`/usr/lib/udev/rules.d`) and the dedicated session (`packaging/session/`: session file, `<prefix>/lib/lico/lico-session{,-helper}`, polkit policy, autostart cleanup, tmpfiles rule; paths rewritten for the prefix). `/usr` read-only (Bazzite, Silverblue): the same files go to `/usr/local/share` and `/etc`.
- `.deb` dependencies: `$auto` + `curl` (artwork); recommends `gamescope`, `pkexec | policykit-1` (dedicated session).
- Build both locally: `scripts/package.sh` (needs `cargo install cargo-deb`) → `dist/`, for this PC's system or newer; `scripts/package-portable.sh` (docker, ~5 min) for the packages of a release.
- `scripts/update-local.sh`: installs the local build over the installed `.deb` and restarts lico (documented in `DEVELOPMENT.md`).
- No Flatpak.
