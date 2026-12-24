# README protocol

`README.md` is for beginners who are not developers: what lico does, how to install it, what it can do. French, « tu », short sentences, no jargon. Technical matters go to `DEVELOPMENT.md`.

## When
- **With the change**, same commit: a big feature is added or removed, an instruction becomes wrong (install, button, menu name, path), a screen shown in a picture visibly changes.
- **Before a release**, or when the user asks: the full review below.

Small features and fixes only go to `CHANGELOG.md` (`docs/ai/changelog.md`).

## What deserves a place
- **Big feature** (a user could choose lico for it): its own `###` under *Fonctionnalités*, 2 to 5 lines, with a picture if it has a screen of its own.
- **Useful but smaller**: one line in *Et aussi*. **Known problem**: one line in *Dépannage*.
- Keep the order: most attractive first. Adding a text means looking for one to shorten: the README must not grow with each version.
- Say only what you checked in the code or the app, with the exact names shown on screen (`i18n/fr/LC_MESSAGES/*.po`).

## Full review
1. `git log --oneline <last tag>..`, `## À venir` of `CHANGELOG.md`: which big features are missing, which texts are now wrong?
2. Take all the pictures again (below), compare them with `docs/images/`, replace those that changed.
3. Read the README from top to bottom as a newcomer; check commands, links, the version of the beta notice.

## Pictures
`scripts/screenshots.sh all` (about 30 s) shows the real app with an invented library, in a sandbox: the user's desktop, games and NAS are never touched.
1. `scripts/screenshots.sh <name>...` writes `outputs/screenshots/*.webp`. **Look at each one**: right screen, no error message, images loaded.
2. `scripts/screenshots.sh --install <name>...` takes them and copies them into `docs/images/`.
3. In the README: `<img src="docs/images/<name>.webp" width="750" alt="what it shows">`.

- **New picture**: an entry in `scripts/screenshots/shots.py` (steps to reach the screen), named `console-…` or `bureau-…` in French. New games, files or settings to show: `scripts/screenshots/library.py`.
- **Wrong screen after a UI change**: correct the steps (clicks are pixels of the picture). No picture at all: read `outputs/screenshots/<name>.log`.
- About 10 pictures at most: replace one rather than pile up. Delete the unused files (`scripts/check-structure.sh` refuses them).
- Only invented games and names, never the user's library, nor a character or artwork of a real game.
