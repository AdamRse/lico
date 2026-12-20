Je vais faire un logiciel/application pour gérer le lancement de jeux vidéo sur linux, dans l'optique de basculer l'ordinateur en mode console et en mode desktop normal. L'objectif est de pouvoir lancer une session de avec la manette XBOX, en basculant en mode console (pilaotage manette uniquement).
Et ne pouvoir revenir en mode desktop quand la session de jeu est finie.
Tu vas pouvoir me faire des suggestions, je ne suis pas développeur logiciel, tu es l'expert.
Le lociciel sera développé par des agents IA.
Le nom de l'applciation est : lico

## Objectifs et fonctionnalités
- Basculer en mode console (pilotable entièrement à la manette via une interface), et en mode normal (bureau, comme au démarrage du PC.)
- En mode portable, tout doit être pilotable avec la manette, mais aussi le clavier pour sortir en cas de fausse manip.
- L'application sera capable de lancer des jeux steam, ou Heroic games launcher, ou des émulateurs avec leurs jeux, ou des jeux sans stores et sans émulateurs.
- Un système de gestion de sauvegarde
- Gestion des émulateurs et roms, et autres jeux
- Un backup avec un serveur nas pour les sauvegardes ou les jeux sans store, ou les émulateurs et les roms.
- Ouvrir le minimum de processus externe. PAr exemple les jeux heroic games launcher peuvent se lancer sans ouvrir heroic games launcher. Sur steam c'est impossible, mais il faudra lancer les jeux sans ouvrir le store.
- L'interface du mode console est intelligente et interractive, et doit trier les jeux avec des labels (support, type, etc...), et proposer le ou les jeux en cours (derniers lancés).
- Une petite interface desktop, qui n'est pas faite pour lancer des jeux, doit pouvoir gérer des labels, les émulateurs, les sauvegardes, et d'autres options de paramétrage.
- La compatibilité avec les futures versions de KDE Plasma (et de Linux) est très importante : s'appuyer sur des standards (freedesktop, systemd/logind), isoler tout ce qui dépend de KDE/SDDM derrière une abstraction, toujours garder un mode de repli.

## Stack technique (décidé)
- **Langage** : Rust (stable, édition la plus récente). Workspace Cargo découpé en crates (core métier sans UI, launchers, saves, storage, sync, ui-console, ui-desktop, session). Pas de runtime async lourd par défaut (threads simples), n'ajouter tokio que si nécessaire et justifié.
- **UI** : Slint (renderer Skia si possible), pour le mode console comme pour la petite interface desktop, avec des composants partagés. Effets utilisés : animations, transitions d'états, halos (ombres colorées floues), dégradés, rotation/échelle. Pas de shaders, pas de particules, pas de flou d'arrière-plan.
- **Entrées** : gilrs pour la manette (mappings SDL, manette Xbox prioritaire). Navigation clavier toujours disponible (flèches, Entrée, Échap, raccourci de sortie d'urgence). Un listener evdev pour le bouton Guide (menu global / quitter le jeu).
- **Stockage** : SQLite (rusqlite) pour la bibliothèque, les labels et les index de tri. TOML pour la configuration modifiable à la main (émulateurs, NAS, raccourcis, sources). Chemins XDG (`~/.config/lico`, `~/.local/share/lico`, `~/.cache/lico`). Migrations de schéma versionnées.
- **Bascule console/bureau**, deux modes sélectionnables dans les réglages :
  - Par défaut : une session Wayland dédiée « lico » (gamescope + lico) via le gestionnaire de connexion. On ferme Plasma, on ouvre la session lico, et quitter ramène sur Plasma. À savoir : les applications du bureau sont fermées à la bascule, et le retour au bureau prend environ 5 à 15 s.
  - Repli : lico en plein écran sur Plasma (si une mise à jour casse la bascule).
  - Trait `SessionBackend` avec une implémentation par gestionnaire de connexion (SDDM d'abord, Plasma Login Manager/GDM plus tard). Utiliser `loginctl` et les fichiers de session freedesktop plutôt que des API spécifiques à KDE.
  - Dev/tests : mode fenêtré (`--windowed`) et gamescope imbriqué (`gamescope -- lico`). Seule la vraie bascule de session se teste manuellement.
- **Lanceurs** : trait `Launcher`, une implémentation par source :
  - Steam : `steam -silent steam://rungameid/<id>`, sans afficher le store.
  - Heroic : lancement direct via legendary / gogdl / nile, sans ouvrir Heroic.
  - Émulateurs : profils TOML avec commande templatée (`{rom}`, `{core}`…), aucun émulateur codé en dur.
  - Jeux natifs ou sans store : commande + environnement (Wine/Proton optionnel).
- **Sauvegardes** : deux systèmes coexistent. Localisation automatique via la base de données Ludusavi (manifest), plus des chemins manuels définis ou corrigés par l'utilisateur (le manuel prioritaire sur l'automatique). Émulateurs : chemins dans leurs profils. Sauvegardes versionnées.
- **NAS** : trait `RemoteStorage`, premier backend rsync sur SSH (transferts différentiels). SMB/rclone pourront être ajoutés comme backends. Sert aux sauvegardes, aux jeux sans store, aux émulateurs et aux ROMs.
- **Visuels et métadonnées** : trait `MetadataSource`, chaîne de sources par priorité : images locales (cache Steam/Heroic, puis override utilisateur, toujours prioritaire), SteamGridDB, et IGDB si SteamGridDB échoue. Cache local, remplacement manuel possible dans l'interface desktop. Clés API dans la config utilisateur, jamais dans le repo.
- **Langue** : code, commits et fichiers IA en anglais. Interface en français pour l'instant, avec tous les textes passant par le système de traduction Slint (`@tr`, gettext), aucun texte en dur. L'anglais pourra être ajouté plus tard.
- **Qualité** : `cargo fmt`, `cargo clippy -D warnings`, `cargo test` obligatoires avant chaque commit, et vérifiés en CI GitHub Actions. Logs via `tracing`. Les dépendances externes (Steam, rsync, gamescope…) sont abstraites pour être mockées dans les tests.

## Arcitecture du logiciel et code
- code factorisé, tout doit être codé pour facilité l'ajout d'options plus tard, ne pas coder en dur
- architecture propre et logique : l'agent IA doit lire le minimum de code pour faire des modifications et des ajouts de fonctionnalité.
- Bonnes pratiques de développement, designs patterns à respecter
- Le code doit être optimisé pour un agent IA
- Le code est lié à un repo github.
- Toujours tester avant de commit, ne pas commiter avec un test échoué.
- Ne lire que les informations nécéssaires dans les tests pour ne pas polluer la fenêtre de contexte.

## Gestion des versions de lico
- Un script doit gérer le versionning
  - Donne la version courante, et demmande la nouvelle version (X.Y.Z ou X.Y)
  - Compile la nouvelle version si besoin.
  - Crée une branche release/vX.Y.Z et push le code sur cette branche distante
  - Au moment où je fais une PR, github devra ajouter la release.
- Version unique dans `Cargo.toml` (workspace), script `scripts/release.sh`.
- Release créée par GitHub Actions **à la fusion** de la PR `release/vX.Y.Z` → `main`, seulement si les tests passent : création du tag `vX.Y.Z`, puis de la release GitHub avec le `.deb` et l'archive `.tar.gz` en pièces jointes.
- Distribution :
  - Paquet `.deb` (cargo-deb) qui installe le binaire, le fichier de session Wayland et la config système nécessaire. Si lico est déjà installé, le `.deb` fait une mise à jour en place, sans toucher aux données ni à la config utilisateur (migrations SQLite automatiques).
  - Archive `.tar.gz` + script `install.sh` pour les autres distributions, qui gère aussi la mise à jour.
  - Pas de Flatpak : son sandbox ne permet pas la bascule de session.

## Directives pour le projet
- Toujours optimiser, doit impérativement consommer très peu de ressource.
- Économie de token : les fichiers de l'agent IA (roadmap, AGENTS.md, etc...) doivent être concis.
- Les agents IA n'ont pas accès aux autres discussions, chaque agent doit expliquer ses choix techniques de façon concise pour les prochaines agents.
- Le code est en anglais, l'interface sera multilingue mais dévelopée en Français. Tu dois faire touts tes retours utilisateur en français.

## Workflow de l'agent IA
Tout peux être codé sur la branche principale main ou master (sauf la release). Un agent IA doit coder une étape définie, en suivant le workflow suivant :
- Analyser les fichiers du projet en rapport avec la tâche (applciation, fichiers IA), pas plus, l'agent doit se limiter aux infos dont il a besoin.
- Une session de question sous forme de formualire, avec des recommendations. Expliquer les conséquences à chaque choix proposé.
- A partir des analyses et des réponses, créer un plan d'action, comme une mini roadmap détaillée pour la tâche donnée.
- Définir les points d'arrêt en fonction de la taille de la tâche donnée. Préférer tout faire d'une traite sans s'arrêter, mais si la tâche est trop longue faire un point d'arrêt.
  - Si un point d'arrêt est défini avant la fin de la tâche, dans le cadre d'une tâche trop longue, écrire précisément dans la roadmap les points à terminer, en donnant les informations nécéssaires à l'agent suivant qui finira la tâche. La suite sera réalisée par un autre agent qui n'a pas accès à la discussion.
- Commencer à coder en suivant le plan d'action.
- Chaque fonctionnalité doit être testée et commitée.
- A la fin, faire le commit et le push final
- Écrise un résumée de ce qui a été fait, et comment le voir sur l'interface graphique s'il y a un changement sur l'interface.

## A faire pour le moment
✅ FAIT (voir « Stack technique »). Choix des technologies, tu me demmanderas via un formulaire des choix à faire, avec tes recommendations. Tu ajouteras dans `starting.md` les points décidés. Tu ajouteras les décision prises comme des instructions dans `starting.md`, dans les bonnes section, si aucune section ne convien, tu en rajoutte une.
- Charte graphique, tu me proposera au moins 10 versions.
- Création des fichiers pour les agents IA, en reformulant au mieux
