# Développer lico

Ce document s'adresse aux développeurs. Pour installer et utiliser lico, voir le [README](README.md).

lico est écrit en Rust, avec [Slint](https://slint.dev) pour l'interface.

## Démarrer

Prérequis : [Rust](https://rustup.rs) (la bonne version est installée grâce à `rust-toolchain.toml`).

```sh
cargo run -p app -- --windowed --mode console --demo   # mode console avec de faux jeux
cargo run -p input --example pad_monitor               # affiche chaque action de la manette
scripts/check.sh                                       # formatage, clippy et tests
scripts/package.sh                                     # paquets .deb et .tar.gz dans dist/
scripts/package-portable.sh                            # les mêmes, compilés dans un vieil Ubuntu (docker)
scripts/update-local.sh                                # remplace le lico installé par cette version
```

`scripts/update-local.sh` compile, installe le paquet `.deb` par-dessus la version en place (même si le numéro n'a pas changé) et relance lico comme il tournait. Réglages, bibliothèque et sauvegardes ne sont pas touchés. Le mot de passe n'est demandé que pour l'installation. Le script refuse de continuer si un jeu est lancé. Il lui faut `cargo install cargo-deb` et un lico déjà installé par son paquet `.deb`.

Un programme ne démarre pas sur un système plus ancien que celui où il a été compilé. Les paquets publiés viennent donc de `scripts/package-portable.sh`, qui compile dans un conteneur Ubuntu 22.04.

## Interface

Galerie des composants graphiques (charte « Nocturne ») : `cargo run -p ui-kit --example gallery`. Flèches pour se déplacer, Entrée pour activer, `D` pour voir les tailles du mode bureau ; ajouter `-- en` pour l'anglais.

## Sons du mode console

Ils sont dans `crates/audio/sounds` et intégrés au programme. Pour en ajouter ou en remplacer un : `scripts/import-sound.sh <fichier> <nom> <niveau en LUFS>` (demande `ffmpeg`), qui convertit, coupe les silences et règle le niveau. Pour tous les écouter : `cargo run -p audio --example cues`.

## Publier une version

`scripts/release.sh` demande le nouveau numéro, vérifie tout, puis pousse une branche `release/vX.Y.Z`. Il suffit ensuite d'ouvrir la *pull request* de cette branche sur GitHub et de la fusionner : la version (paquet `.deb` et archive `.tar.gz` avec `install.sh`) est publiée automatiquement dans *Releases*.

## Organisation du code

Workspace Cargo, une crate par rôle dans `crates/` : `core` (modèle et traits, sans interface ni accès aux outils externes), une crate par domaine (`storage`, `launchers`, `metadata`, `saves`, `sync`, `session`, `input`, `audio`), les interfaces (`ui-kit`, `ui-console`, `ui-desktop`) et `app`, le binaire `lico` qui assemble le tout.

Documentation technique, en anglais, dans `docs/ai/` :

- [Architecture](docs/ai/stack.md)
- [Où trouver quoi dans le code](docs/ai/code-map.md) (et `scripts/map.sh`, qui liste les crates et leurs fichiers)
- [Conventions](docs/ai/conventions.md) : code, tests, commits, traductions
- [Charte graphique](docs/ai/design.md)
- [Décisions](docs/ai/decisions/README.md) : pourquoi les choses sont comme elles sont

Un agent IA commence par [AGENTS.md](AGENTS.md).

## Ligne de commande

Options de `lico` :

| Option | Rôle |
|---|---|
| `--windowed` | Ouvre lico dans une fenêtre normale au lieu du plein écran (développement). |
| `--mode console\|desktop` | Mode de démarrage (par défaut : celui choisi dans les réglages). |
| `--demo` | Utilise une bibliothèque temporaire remplie de faux jeux (rien n'est enregistré). |
| `--log-level <filtre>` | Niveau de détail des journaux : `info`, `debug`, `trace`… (par défaut : `$RUST_LOG`, sinon `info`). |
| `--action exit-console\|show\|menu` | Envoie un ordre à lico déjà lancé (quitter le mode console, afficher la fenêtre, ouvrir le menu) puis s'arrête. |
| `--background` | Sans fenêtre : l'icône et la combinaison de la manette choisies dans *Paramètres → Démarrage* (lancé tout seul à l'ouverture de la session). |

lico ne tourne qu'en un seul exemplaire : le relancer ramène la fenêtre existante au premier plan.

## Fichiers

| Chemin | Contenu |
|---|---|
| `~/.config/lico/config.toml` | Réglages commentés, créés au premier lancement. Une section qui contient une erreur revient seule aux valeurs par défaut. |
| `~/.config/lico/emulators/` | Un profil TOML par émulateur. |
| `~/.local/share/lico/` | Base SQLite et versions des sauvegardes. |
| `~/.cache/lico/` | Images, et `last-game.log` : ce qu'a affiché le dernier jeu. |
| `~/.local/state/lico/` | Journaux de la session dédiée (`session.log`, `console.log`). |

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE.md).
