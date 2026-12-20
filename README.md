# lico

lico transforme un PC Linux (KDE Plasma en priorité) en console de jeu à la demande :

- **Mode console** : plein écran, entièrement piloté à la manette (clavier toujours possible). On y retrouve toute sa bibliothèque et on lance ses jeux.
- **Mode bureau** : le bureau Plasma normal, avec une petite fenêtre lico pour gérer les étiquettes, émulateurs, sauvegardes, NAS et réglages.

Jeux pris en charge : Steam, Heroic (Epic/GOG/Amazon), émulateurs et leurs ROM, jeux sans boutique (natifs ou Wine). lico gère aussi les sauvegardes de jeux et leur copie sur un NAS.

> Projet en cours de développement : pour l'instant seule la base technique existe.

## Compiler et lancer

Prérequis : [Rust](https://rustup.rs) (la bonne version est installée automatiquement grâce à `rust-toolchain.toml`).

```sh
cargo build                                  # compiler
cargo test                                   # lancer les tests
cargo run -p app -- --help                   # afficher les options
cargo run -p app -- --windowed --mode console --log-level debug
```

Avant chaque commit, `scripts/check.sh` vérifie le formatage, l'analyse `clippy` et les tests (la même vérification tourne sur GitHub à chaque push). Pour la lancer automatiquement à chaque commit : `scripts/install-hooks.sh`.

Options de `lico` :

| Option | Rôle |
|---|---|
| `--windowed` | Ouvre lico dans une fenêtre normale au lieu du plein écran (développement). |
| `--mode console\|desktop` | Mode de démarrage (par défaut : celui choisi dans les réglages). |
| `--log-level <filtre>` | Niveau de détail des journaux : `info`, `debug`, `trace`… (par défaut : `$RUST_LOG`, sinon `info`). |

## Configuration

Au premier lancement, lico crée `~/.config/lico/config.toml` (réglages commentés, modifiables à la main) et le dossier `~/.config/lico/emulators/` avec un exemple d'émulateur désactivé. Si une section du fichier contient une erreur, seule cette section revient aux valeurs par défaut et le problème est indiqué dans les journaux.

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE.md) : le code peut être lu, modifié et réutilisé librement, **sauf à des fins commerciales**.
