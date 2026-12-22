# lico

lico transforme un PC Linux (KDE Plasma en priorité) en console de jeu à la demande :

- **Mode console** : plein écran, entièrement piloté à la manette (clavier toujours possible). On y retrouve les jeux de sa bibliothèque jouables à la manette (les autres sont masqués, réglable jeu par jeu) et on les lance.
- **Mode bureau** : le bureau Plasma normal, avec une petite fenêtre lico pour gérer les étiquettes, émulateurs, sauvegardes, NAS et réglages.

Jeux pris en charge : Steam, Heroic (Epic/GOG/Amazon), émulateurs et leurs ROM, jeux sans boutique (natifs ou Wine). lico gère aussi les sauvegardes de jeux et leur copie sur un NAS.

> **Version bêta (0.9)** : tout fonctionne en principe, mais des bugs sont probables. Garde une copie de tes sauvegardes importantes et signale les problèmes dans les [Issues](https://github.com/AdamRse/lico/issues).

## Installer

Télécharge la dernière version dans [Releases](https://github.com/AdamRse/lico/releases) (PC 64 bits, Ubuntu/Kubuntu 24.04 ou plus récent, ou distribution équivalente).

**Ubuntu, Kubuntu, Debian** : le paquet `.deb`.

```sh
sudo apt install ./lico_*_amd64.deb
```

**Autres distributions** : l'archive `.tar.gz`.

```sh
tar xzf lico-*-linux.tar.gz
cd lico-*-linux
sudo ./install.sh
```

Sans `sudo`, `./install.sh` installe lico pour toi seul (`~/.local`), mais sans la session console dédiée ni la règle d'accès aux manettes.

Pour la session console dédiée, il faut aussi **gamescope** (`sudo apt install gamescope` si ton système le propose) le bureau **KDE Plasma** et l'écran de connexion **SDDM**. Sans eux, lico s'ouvre en plein écran par-dessus le bureau.

**Mettre à jour** : installe la nouvelle version de la même façon, par-dessus l'ancienne. Bibliothèque, réglages et sauvegardes sont conservés.

**Désinstaller** : `sudo apt remove lico`, ou `sudo ./install.sh --uninstall`. Tes données restent dans `~/.config/lico` et `~/.local/share/lico` ; supprime ces dossiers si tu n'en veux plus.

## Utiliser

1. Ouvre **lico** depuis le menu des applications. Les jeux Steam et Heroic installés apparaissent tout seuls dans *Bibliothèque*.
2. Ajoute ce qui manque : *Ajouter un jeu sans boutique*, *Émulateurs*, *NAS*.
3. Clique *Passer en mode console*. Avec la session dédiée, **les applications ouvertes se ferment** (certaines demandent d'abord d'enregistrer).
4. Pour jouer sur la TV : *Écrans et son* choisit les écrans allumés, l'écran principal, la sortie son et le volume du mode console (KDE Plasma). *Tester 10 secondes* montre le résultat ; ton bureau revient comme avant quand tu quittes la console.
5. *Paramètres → Démarrage* (facultatif) : une icône lico à côté de l'horloge dès l'ouverture de ta session (jamais de fenêtre), et une combinaison de boutons de la manette qui lance le mode console même quand lico est fermé (**View + Menu** 2 secondes, modifiable). Elle est ignorée quand l'écran est verrouillé.
6. Pour revenir : bouton **Guide** (le bouton rond avec le logo Xbox, au centre de la manette) puis *Revenir au bureau*.

| Manette | Clavier | Action |
|---|---|---|
| Croix / stick | Flèches | Se déplacer |
| Ⓐ | Entrée | Ouvrir, valider |
| Ⓑ | Échap | Retour |
| Ⓧ | O | Options (versions des sauvegardes sur la page d'un jeu) |
| Ⓨ | F | Trier et filtrer |
| LB / RB | Page préc. / suiv. | Changer de filtre |
| Guide ou Start | Tab | Menu |

Pendant un jeu, **Guide** ouvre le menu par-dessus le jeu ; *Quitter le jeu* demande au jeu de se fermer, puis le force au bout de 10 s.

lico garde une version des sauvegardes avant et après chaque partie. Pour en restaurer une : page du jeu, Ⓧ.

## Sortie d'urgence

Si tu es bloqué en mode console :

1. **Manette** : maintiens **View + Menu** (Select + Start) 3 secondes. **Clavier** : `Ctrl+Alt+Échap`.
2. Si rien ne se passe : `Ctrl+Alt+F3`, connecte-toi, tape `pkill -9 -x lico`. Le bureau revient ; sinon, `Ctrl+Alt+F1` ou `F2` permet de l'afficher.
3. En dernier recours, redémarre le PC : le mode console n'est jamais relancé automatiquement au démarrage.

## Dépannage

- **L'écran reste noir une trentaine de secondes en revenant au bureau** : c'est normal pour l'instant avec la session dédiée, attends sans rien toucher.
- **Le bouton Guide ouvre Steam** : dans Steam, *Paramètres → Manette*, désactive « Le bouton Guide met Steam au premier plan ».
- **Le bouton Guide ne fait rien** : débranche puis rebranche la manette.
- **La combinaison de la manette ne lance pas le mode console** : vérifie que l'écran n'est pas verrouillé, puis enregistre à nouveau *Paramètres → Démarrage*.
- **La console s'ouvre par-dessus le bureau au lieu de le remplacer** : gamescope manque, le bureau n'est pas KDE Plasma, l'écran de connexion n'est pas SDDM, `/etc/sddm.conf` contient une connexion automatique (section `[Autologin]`, qui passerait avant lico : déplace-la dans un fichier de `/etc/sddm.conf.d/`), ou *Paramètres → Mode console* est sur *Par-dessus le bureau*. Avec une carte NVIDIA, c'est aussi voulu quand l'écran choisi dans *Écrans et son* n'est pas l'écran principal du bureau : la session dédiée le laisserait noir. La raison est affichée par `lico --mode desktop` lancé dans un terminal.
- **Le bureau se ferme puis revient sans la console** : regarde `~/.local/state/lico/session.log`. En attendant, choisis *Par-dessus le bureau*.
- **La console s'affiche sur le mauvais écran** : choisis l'écran principal dans *Écrans et son*. Sans ce réglage, elle s'ouvre sur l'écran principal de Plasma.
- **Les écrans ou le son du bureau ne sont pas revenus** : ouvre lico, ou tape `lico --restore-setup` (Ctrl+Alt+T ouvre un terminal).
- **Un jeu ne démarre pas** : ce qu'il affiche est dans `~/.cache/lico/last-game.log`.
- **Signaler un bug** : joins ces fichiers (et `~/.local/state/lico/console.log`) après avoir vérifié qu'ils ne contiennent rien de privé, et indique la version (`lico --version`).

## Réglages avancés

Au premier lancement, lico crée `~/.config/lico/config.toml` (réglages commentés, modifiables à la main) et le dossier `~/.config/lico/emulators/`. Si une section contient une erreur, seule cette section revient aux valeurs par défaut.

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

## Développement

Prérequis : [Rust](https://rustup.rs) (la bonne version est installée grâce à `rust-toolchain.toml`).

```sh
cargo run -p app -- --windowed --mode console --demo   # mode console avec de faux jeux
cargo run -p input --example pad_monitor               # affiche chaque action de la manette
scripts/check.sh                                       # formatage, clippy et tests
scripts/package.sh                                     # paquets .deb et .tar.gz dans dist/
```

Galerie des composants graphiques (charte « Nocturne ») : `cargo run -p ui-kit --example gallery`. Flèches pour se déplacer, Entrée pour activer, `D` pour voir les tailles du mode bureau ; ajouter `-- en` pour l'anglais.

### Publier une version

`scripts/release.sh` demande le nouveau numéro, vérifie tout, puis pousse une branche `release/vX.Y.Z`. Il suffit ensuite d'ouvrir la *pull request* de cette branche sur GitHub et de la fusionner : la version (paquet `.deb` et archive `.tar.gz` avec `install.sh`) est publiée automatiquement dans *Releases*.

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE.md) : le code peut être lu, modifié et réutilisé librement, **sauf à des fins commerciales**.
