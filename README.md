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
cargo run -p app -- --windowed --mode console --demo   # mode console avec de faux jeux
```

Avant chaque commit, `scripts/check.sh` vérifie le formatage, l'analyse `clippy` et les tests (la même vérification tourne sur GitHub à chaque push). Pour la lancer automatiquement à chaque commit : `scripts/install-hooks.sh`.

Options de `lico` :

| Option | Rôle |
|---|---|
| `--windowed` | Ouvre lico dans une fenêtre normale au lieu du plein écran (développement). |
| `--mode console\|desktop` | Mode de démarrage (par défaut : celui choisi dans les réglages). |
| `--demo` | Utilise une bibliothèque temporaire remplie de faux jeux (rien n'est enregistré). |
| `--log-level <filtre>` | Niveau de détail des journaux : `info`, `debug`, `trace`… (par défaut : `$RUST_LOG`, sinon `info`). |
| `--action exit-console\|show\|menu` | Envoie un ordre à lico déjà lancé (quitter le mode console, afficher la fenêtre, ouvrir le menu) puis s'arrête. |

lico ne tourne qu'en un seul exemplaire : le relancer ramène simplement la fenêtre existante au premier plan.

**Raccourci de secours KDE** : dans *Configuration du système → Raccourcis → Ajouter une commande*, utiliser la commande `lico --action exit-console` pour quitter le mode console depuis n'importe où.

## Manette

- Manette Xbox en priorité (les autres manettes reconnues par SDL fonctionnent aussi). Le clavier marche toujours.
- **Sortie d'urgence** : `Ctrl+Alt+Échap` au clavier, ou maintenir **View + Menu** (Select + Start) 3 secondes à la manette. Réglable dans `config.toml` (`[input]`).
- Le bouton **Guide** (logo Xbox) est lu directement sur le matériel pour fonctionner même pendant un jeu. Si les journaux indiquent « no permission to read gamepads », installer la règle fournie :
  `sudo cp packaging/70-lico-gamepads.rules /etc/udev/rules.d/ && sudo udevadm control --reload && sudo udevadm trigger` puis rebrancher la manette.
- Tester la manette : `cargo run -p input --example pad_monitor` affiche chaque action reçue (maintenir View + Menu 3 s pour quitter).

## Interface

**Mode console** (`lico --mode console`) : bibliothèque en grille (6 jeux par ligne) avec les filtres par source en haut et une rangée « Récemment joués » ; Ⓐ ouvre la page du jeu ; le bouton Xbox (ou Start) ouvre le menu (Bibliothèque, Paramètres, Quitter le jeu, Revenir au bureau, Veille/Redémarrer/Éteindre avec confirmation) ; LB/RB changent de filtre, Ⓨ va sur les filtres. Au clavier : flèches, Entrée, Échap, Tab (menu), Page préc./suiv. (filtres), F (filtres). Tester dans gamescope : `gamescope -W 1600 -H 900 -- target/debug/lico --mode console --demo`. Une manette virtuelle peut parcourir l'interface toute seule : `cargo run -p input --example fake_pad -- console`.

**Fenêtre bureau** (`lico --mode desktop`, ou « lico » dans le menu des applications une fois installé) : barre latérale Bibliothèque, Émulateurs, Sauvegardes, NAS, Paramètres. Dans *Bibliothèque*, *Ajouter un jeu sans boutique* permet d'ajouter un jeu installé à la main : exécutable, arguments, et pour un jeu Windows le Wine ou Proton à utiliser (ceux installés sont détectés tout seuls). Dans *Paramètres*, on choisit les boutons de la sortie d'urgence à la manette et la durée d'appui (les commentaires de `config.toml` sont conservés).

**Lancer un jeu** : en mode console, Ⓐ sur un jeu puis *Jouer*. *Quitter le jeu* (menu du bouton Xbox) demande au jeu de se fermer, puis le force au bout de 10 s (`quit_game_timeout_s` dans `config.toml`). Ce que le jeu affiche dans le terminal est écrit dans `~/.cache/lico/last-game.log`.

Galerie des composants graphiques (charte « Nocturne ») : `cargo run -p ui-kit --example gallery`. Flèches pour se déplacer, Entrée pour activer, `D` pour voir les tailles du mode bureau ; ajouter `-- en` pour l'anglais.

## Publier une version

`scripts/release.sh` demande le nouveau numéro, vérifie tout, puis pousse une branche `release/vX.Y.Z`. Il suffit ensuite d'ouvrir la *pull request* de cette branche sur GitHub et de la fusionner : la version (paquet `.deb` et archive `.tar.gz` avec `install.sh`) est publiée automatiquement dans *Releases*.

## Configuration

Au premier lancement, lico crée `~/.config/lico/config.toml` (réglages commentés, modifiables à la main) et le dossier `~/.config/lico/emulators/` avec un exemple d'émulateur désactivé. Si une section du fichier contient une erreur, seule cette section revient aux valeurs par défaut et le problème est indiqué dans les journaux.

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE.md) : le code peut être lu, modifié et réutilisé librement, **sauf à des fins commerciales**.
