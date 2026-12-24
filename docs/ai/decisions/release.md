# Decisions — Licence, packaging, release pipeline

## D004 — License PolyForm Noncommercial 1.0.0 (2026-12-20, step 01)
Chosen by the user: code freely reusable except for commercial purposes. Not OSI open source, so Slint's GPL option is unusable: lico relies on the Slint Royalty-free license, which requires showing the "Made with Slint" attribution in the UI (task added to step 07). `LICENSE.md` keeps the `Required Notice:` line.

## D015 — Release pipeline (2026-12-20, step 06)
`scripts/package.sh` builds both packages (used by CI and locally); `release.yml` runs on a merged PR from `release/v*`, re-runs the quality gate and creates tag + release in one `gh release create`. GitHub's default branch is `master` while the local branch is `main` (it tracks `origin/master`), so both workflows accept `[main, master]` instead of renaming the remote branch. `.deb` dependencies are computed by cargo-deb (`$auto`). `install.sh` prefix: root → `/usr/local`, user → `~/.local` (user choice). Workspace lint `unsafe_code` is now `deny`, not `forbid`: Slint-generated code needs a local `allow`; our own code still cannot use `unsafe`.

## D044 — Packaging: icon, udev rule, app id (2026-12-22, step 24)
One scalable SVG icon (gamepad in the Nocturne gradient, no PNG sizes: KDE and GNOME render SVG). Both UIs set the Wayland app id `lico` (`ui_kit::set_app_id`) so the task bar finds `lico.desktop`. The udev rule goes to `/usr/lib/udev/rules.d` with both installers; it must sort before `73-seat-late.rules`, which applies `uaccess`. Maintainer scripts only reload udev and remove lico's own SDDM drop-in; menu and icon caches are left to dpkg triggers. The manual crash test kills lico from a system timer (`systemd-run`), and the failed-start test uses an invalid `GAMESCOPE_ARGS`: hiding gamescope would only select the fallback.

## D062 — Local update script (2026-12-23, I07)
`scripts/update-local.sh` installs with `apt-get install --reinstall ./x.deb` (same version accepted, new dependencies installed; `dpkg -i` would not fetch them). lico is stopped only once the new version is installed, so a failed build or install changes nothing. A game = a child process of the installed console (`systemd-run --scope` becomes the game) or a Steam `reaper`; checked before the build, before the install and before the restart. The helper is stopped by a signal: `--replace` only waits for the old one, it does not stop it.

## D069 — Packages built on Ubuntu 22.04 (2026-12-23, I03)
A program needs a C library at least as recent as the one it was built with: built on `ubuntu-latest` (glibc 2.39) lico would not start on Debian 12 or Mint 21. `scripts/package-portable.sh` builds in an `ubuntu:22.04` container: glibc 2.35. Started (`--version`) on Debian 12 and 13, Ubuntu 22.04 and 24.04, Mint 22, Fedora 44, Arch, openSUSE Tumbleweed. A container rather than the `ubuntu-22.04` runner: GitHub removes old runners, and it works locally too. Not covered: systems without glibc (Alpine, Void musl) and NixOS. Rejected: Flatpak (its sandbox prevents session switching), static musl build (Skia and the graphics drivers need glibc).

## D081 — Release notes written by hand in `CHANGELOG.md` (2026-12-24, user request)
GitHub's generated notes only listed the release pull request. Agents add short points for users under `## À venir` with each change; `release.sh` dates the section, `release.yml` publishes it (`--notes-file`). The empty section is refused before the build, not found out after it. Rejected: notes made from commit titles (English, technical, too many), one file per change (more to manage for one developer).
