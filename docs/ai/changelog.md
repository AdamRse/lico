# Changelog protocol

`CHANGELOG.md` (root, French) tells users what changed. `scripts/release.sh` turns its `## À venir` section into the section of the version, and `release.yml` publishes that section as the text of the GitHub release.

## When
In the same commit as the change, add a point under `## À venir` if **a user would notice it**: new feature, changed behaviour, fixed bug they could have met, something to do after updating.
Nothing for: refactoring, tests, CI, docs, tools, a bug that was never in a published version, a detail of a feature already listed there (improve its point instead).

## How
- Sub-sections, in this order, only those needed: `### Nouveautés`, `### Corrections`, `### À savoir` (an action to take, data moved, something removed).
- One point = one line starting with `- `, **120 characters at most**, in simple French (« tu »), the result for the user and not how it works. No file, crate, decision or commit name.
- Feature: its name in bold first, then what it allows. Fix: what works now (« La manette marche dans les jeux Proton »).
- Most important first. About 10 points per version: when there are more, merge the related ones and drop the minor ones.
- Never edit the section of a published version, except to correct an error.

```
## À venir

### Nouveautés
- **Écrans et son** : choisis la TV et la sortie son du mode console.

### Corrections
- Le retour au bureau ne reste plus bloqué.
```

## Before a release
Read the section as a user would (`scripts/release-notes.sh next`), compare it with `git log <last tag>..` and complete it. `release.sh` refuses an empty section; a version with internal changes only says « Améliorations internes. ». Then see `docs/ai/readme.md`: is the README still right?
