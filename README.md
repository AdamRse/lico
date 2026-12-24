<div align="center">

<img src="packaging/lico.svg" width="110" alt="">

# lico (LInux COnsole)

**Transforme ton PC Linux en console de jeu, puis retrouve ton bureau quand tu as fini.**

Lanceur de jeux plein écran piloté à la manette, pour Linux : Steam, Heroic (Epic, GOG, Amazon), émulateurs et jeux sans boutique dans une seule bibliothèque, avec sauvegardes versionnées et copie sur NAS.

[**Télécharger**](https://github.com/AdamRse/lico/releases) · [Installer](#installer) · [Fonctionnalités](#fonctionnalités) · [Nouveautés](CHANGELOG.md) · [Un problème ?](#un-problème-)

<img src="docs/images/console-bibliotheque.webp" width="850" alt="La bibliothèque de lico en mode console : les jeux récents, puis tous les jeux">

</div>

## À quoi ça sert ?

Tu as un PC sous Linux et tu aimerais jouer depuis le canapé, comme sur une console ? lico ajoute à ton PC un **mode console** :

1. Tu lances le mode console, d'un clic ou avec la manette.
2. Tes jeux s'affichent en plein écran. Tu choisis et tu joues, **sans clavier ni souris**.
3. Tu as fini : *Revenir au bureau*, et ton PC redevient un PC normal.

Tous tes jeux sont au même endroit, d'où qu'ils viennent.

> [!WARNING]
> **Version bêta (0.9)** : des bugs sont probables. Garde une copie de tes sauvegardes importantes et signale les problèmes dans les [Issues](https://github.com/AdamRse/lico/issues).

## Installer

**Il te faut** un PC 64 bits sous une distribution Linux de 2022 ou plus récente : Ubuntu 22.04, Debian 12, Linux Mint 21, Fedora, Arch, openSUSE Tumbleweed et leurs dérivées. NixOS et Alpine ne conviennent pas. Une manette Xbox est conseillée.

### Ubuntu, Kubuntu, Linux Mint, Debian

1. Télécharge le fichier qui finit par **`.deb`** dans la [dernière version](https://github.com/AdamRse/lico/releases).
2. Ouvre un terminal (`Ctrl+Alt+T`) et tape ces deux lignes (ton mot de passe est demandé) :

   ```sh
   cd ~/Téléchargements
   sudo apt install ./lico_*_amd64.deb
   ```

3. Ouvre **lico** depuis le menu des applications.

### Autres distributions

Télécharge le fichier qui finit par **`.tar.gz`**, puis, dans un terminal ouvert dans le dossier du téléchargement :

```sh
tar xzf lico-*-linux.tar.gz
cd lico-*-linux
sudo ./install.sh
```

Sans `sudo`, lico s'installe pour toi seul, mais sans la session dédiée (voir ci-dessous) ni la règle d'accès aux manettes.

### Conseillé : la session dédiée

lico peut **fermer le bureau** pendant que tu joues, pour laisser toute la puissance du PC au jeu. Il faut pour cela **gamescope** :

| Distribution | Commande |
|---|---|
| Ubuntu, Kubuntu 26.04 ou plus récent | `sudo apt install gamescope` |
| Fedora, Nobara | `sudo dnf install gamescope` |
| Arch, CachyOS, EndeavourOS, Manjaro | `sudo pacman -S gamescope` |
| openSUSE Tumbleweed | `sudo zypper install gamescope pkexec` |
| Ubuntu 24.04, Linux Mint 22, Debian 13 | gamescope n'y est pas proposé : lico s'affiche par-dessus le bureau |

La session dédiée connaît :

- **les bureaux** KDE Plasma, GNOME, Cinnamon, MATE, Xfce, LXQt, Budgie, COSMIC, Sway, Hyprland, niri et labwc ;
- **les écrans de connexion** SDDM, Plasma Login Manager, GDM, LightDM et greetd (dont celui de COSMIC).

S'il manque quelque chose, lico marche quand même : il s'affiche en plein écran par-dessus le bureau.

> [!NOTE]
> lico est utilisé tous les jours sur Kubuntu. Sur les autres distributions, le passage du bureau à la console a été vérifié en simulation, pas encore sur de vrais PC : dis-le dans les [Issues](https://github.com/AdamRse/lico/issues) si quelque chose ne va pas.

<details>
<summary><b>Mettre à jour ou désinstaller</b></summary>

- **Mettre à jour** : lis les [nouveautés](CHANGELOG.md), puis installe la nouvelle version de la même façon, par-dessus l'ancienne. Bibliothèque, réglages et sauvegardes sont conservés.
- **Désinstaller** : `sudo apt remove lico`, ou `sudo ./install.sh --uninstall` avec l'archive. Tes données restent dans `~/.config/lico` et `~/.local/share/lico` ; supprime ces dossiers si tu n'en veux plus.

</details>

## Premiers pas

1. Ouvre **lico** : tes jeux Steam et Heroic déjà installés sont dans *Bibliothèque*.
2. Ajoute ce qui manque : *Ajouter un jeu* pour un jeu sans boutique, ou *Émulateurs* pour tes jeux rétro.
3. Clique *Passer en mode console*. **Avec la session dédiée, les applications ouvertes se ferment** : enregistre ton travail avant.
4. Pour revenir : bouton **Guide** (le logo Xbox, au centre de la manette), puis *Revenir au bureau*.

| Manette | Clavier | Action |
|---|---|---|
| Croix / stick | Flèches | Se déplacer |
| Ⓐ | Entrée | Ouvrir, valider |
| Ⓑ | Échap | Retour |
| Ⓧ | O | Options (sauvegardes sur la page d'un jeu) |
| Ⓨ | F | Trier et filtrer (étiquettes sur la page d'un jeu) |
| LB / RB | Page préc. / suiv. | Changer de filtre |
| Guide ou Start | Tab | Menu |

## Sortie d'urgence

Si tu es bloqué en mode console :

1. **Manette** : maintiens **View + Menu** (Select + Start) 3 secondes. **Clavier** : `Ctrl+Alt+Échap`.
2. Si rien ne se passe : `Ctrl+Alt+F3`, connecte-toi, tape `pkill -9 -x lico`. Le bureau revient ; sinon, `Ctrl+Alt+F1` ou `F2` permet de l'afficher.
3. En dernier recours, redémarre le PC : le mode console n'est jamais relancé automatiquement au démarrage.

## Fonctionnalités

*Les jeux des captures sont inventés.*

### Tous tes jeux, une seule bibliothèque

Steam, Epic, GOG, Amazon (avec Heroic), jeux rétro et jeux sans boutique, Linux ou Windows (avec Wine ou Proton). Chaque jeu a sa page : temps de jeu, dernière partie, description.

<img src="docs/images/console-jeu.webp" width="750" alt="La page d'un jeu, avec son temps de jeu et le bouton Jouer">

### Ajouter un jeu sans boutique

*Bibliothèque* → *Ajouter un jeu*, puis choisis un fichier du jeu. lico voit tout seul quoi en faire :

- **un jeu prêt à jouer** (`.exe`, AppImage, programme Linux) est ajouté sans être déplacé ;
- **une archive** (`.zip`, `.7z`, `.tar`) ou **un installeur GOG** est installé sans rien te demander ;
- **un autre installeur Windows** s'ouvre dans sa fenêtre : réponds à ses questions, lico ajoute ensuite le jeu.

Les images, la description et les genres sont cherchés en ligne. lico te prévient si le jeu est déjà installé avec Steam ou Heroic. S'il est déjà dans lico, il propose de le **réinstaller** à neuf, en gardant tes sauvegardes (sauf si tu décoches la case) ; les mods, eux, sont perdus.

<img src="docs/images/bureau-ajouter-jeu.webp" width="750" alt="Le panneau Ajouter un jeu : lico a reconnu l'archive choisie">

**Pour un jeu GOG :**

1. Sur gog.com, télécharge les **installateurs hors ligne** pour Windows du jeu et de ses DLC (tous les fichiers `setup_…`, `.exe` et `.bin`) dans un même dossier.
2. Dans lico : *Bibliothèque* → *Ajouter un jeu*, choisis **n'importe quel fichier** du jeu, puis *Installer*. Si ce n'est pas le bon, lico trouve celui qui lance l'installation dans le même dossier.

Si tu as un NAS, lico y copie en même temps les fichiers téléchargés (décoche *Garder une copie sur le NAS* si tu n'en veux pas). Une version plus ancienne y est remplacée une fois le jeu bien installé, jamais une plus récente ; quand lico ne peut pas trancher, il te demande.

Il faut une version de **Proton** (dans Steam : *Bibliothèque* → *Outils*) ou Wine, et pendant l'installation environ deux fois la taille des fichiers téléchargés en place libre. Pour mettre un jeu à jour ou lui ajouter un DLC, recommence avec les nouveaux fichiers : lico le réinstalle.

### Pensé pour la manette

Tout se fait à la manette. Les jeux qui demandent un clavier sont masqués automatiquement, et tu peux changer ce choix jeu par jeu. Trie, filtre, et crée tes étiquettes et tes propres filtres, par exemple « Soirée entre amis ».

<img src="docs/images/console-filtres.webp" width="750" alt="Le panneau Trier et filtrer">

### Une ambiance de console

Une courte animation d'intro au démarrage (un bouton la passe), des sons discrets dans les menus, et un disque à l'image du jeu qui tourne pendant son lancement, sur un fond sonore différent à chaque fois. Volume et intro se règlent dans `~/.config/lico/config.toml`, section `[ambience]`.

<img src="docs/images/console-lancement.webp" width="750" alt="L'écran de lancement, avec le disque à l'image du jeu">

### Un menu toujours à portée de pouce

Le bouton **Guide** ouvre le menu, même pendant un jeu : quitter le jeu, revenir au bureau, mettre en veille ou éteindre le PC.

<img src="docs/images/console-menu.webp" width="750" alt="Le menu du mode console">

### Des sauvegardes protégées

lico garde une version de tes sauvegardes avant et après chaque partie, quand il sait où le jeu les range (tu peux lui indiquer le dossier). Une erreur ? Sur la page du jeu, Ⓧ permet de revenir en arrière. Si tu as un **NAS**, lico peut aussi les y copier (voir ci-dessous).

<img src="docs/images/console-sauvegardes.webp" width="750" alt="La liste des versions des sauvegardes d'un jeu">

### Ton NAS, pour sauvegarder et installer

Dans la section *NAS* de la fenêtre du bureau, lico se connecte à ton NAS en SFTP (ou rsync), avec un mot de passe (gardé chiffré sur ton PC) ou une clé SSH. Le mieux est de créer sur le NAS un utilisateur `lico`, non administrateur, qui n'a accès qu'à un dossier partagé `lico` : le bouton *Comment préparer le NAS* t'explique tout.

lico y range tout dans un seul dossier, que tu peux changer :

| Dossier | Contenu |
|---|---|
| `saves/` | les sauvegardes, envoyées après chaque partie |
| `games/` | tes jeux en `.zip`, `.7z` ou `.tar`, à installer d'un clic |
| `installers/` | les installateurs des jeux GOG que tu as installés, copiés par lico, à réinstaller d'un clic |
| `roms/<console>/` | tes ROMs, par exemple dans `roms/snes/` |
| `emulators/apps/` | tes émulateurs : un fichier AppImage, ou un dossier complet |
| `emulators/bios/`, `emulators/profiles/` | les BIOS et les réglages de tes émulateurs |

lico te signale ce qui est plus récent sur le NAS ou sur ton PC. Rien n'est remplacé sans ton accord, et jamais par un fichier plus ancien.

<img src="docs/images/bureau-nas.webp" width="750" alt="La section NAS : jeux à installer et ROM à récupérer">

### Proton toujours à jour

Pour les jeux Windows d'Heroic réglés sur *GE-Proton-latest*, lico télécharge les nouvelles versions de **GE-Proton** tout seul, en arrière-plan. Il ne le fait pas pendant une partie, sauf si tu coches *Télécharger aussi pendant une partie*. Il attend une semaine avant d'en adopter une, et met de côté une copie de l'environnement Windows du jeu avant de l'utiliser. Un jeu marche moins bien ? Dans sa fiche (*Bibliothèque*), *Revenir à la version précédente* le remet comme avant, avec tes dernières sauvegardes (certains réglages du jeu peuvent être à refaire). Pour t'en passer : *Paramètres* → *Proton (jeux Windows)*.

### Les jeux rétro

Choisis ta console dans la liste, indique le dossier de tes jeux (ROM) : ils rejoignent la bibliothèque. Des modèles sont fournis pour RetroArch, Dolphin, PCSX2, DuckStation, PPSSPP et melonDS. Les émulateurs et les jeux ne sont pas fournis.

<img src="docs/images/bureau-emulateurs.webp" width="750" alt="La section Émulateurs de la fenêtre du mode bureau">

### Une fenêtre simple pour tout régler

Sur le bureau, lico est une petite fenêtre pour gérer jeux, étiquettes, émulateurs, sauvegardes, NAS et réglages.

<img src="docs/images/bureau-bibliotheque.webp" width="750" alt="La fenêtre de lico en mode bureau">

### Et aussi

- **Jouer sur la TV** : *Écrans et son* choisit les écrans allumés, la sortie son et le volume du mode console (KDE Plasma). Tout revient comme avant quand tu quittes.
- **À pleine puissance** : le mode console active le mode performance du PC, puis remet le mode d'énergie d'avant quand tu le quittes. Pour t'en passer : *Paramètres → Mode console*.
- **Démarrer à la manette** : une fois l'option activée dans *Paramètres → Démarrage*, maintiens **View + Menu** 2 secondes pour lancer le mode console, même si lico est fermé. Sans effet quand l'écran est verrouillé, ni sur les bureaux où lico ne peut pas le savoir (Sway, Hyprland, niri, labwc, LXQt, Budgie).

## Un problème ?

Clique sur la ligne pour voir les solutions aux problèmes connus.

<details>
<summary><b>Dépannage</b></summary>

- **L'écran reste noir une trentaine de secondes en revenant au bureau** : c'est normal pour l'instant avec la session dédiée, attends sans rien toucher.
- **Le bouton Guide ouvre Steam** : dans Steam, *Paramètres → Manette*, désactive « Le bouton Guide met Steam au premier plan ».
- **Le bouton Guide ne fait rien** : débranche puis rebranche la manette.
- **La combinaison de la manette ne lance pas le mode console** : vérifie que l'écran n'est pas verrouillé et que ton bureau est pris en charge (KDE Plasma, GNOME, Cinnamon, MATE, COSMIC, Xfce avec son propre verrouillage), puis enregistre à nouveau *Paramètres → Démarrage*.
- **La console s'ouvre par-dessus le bureau au lieu de le remplacer** : gamescope manque, lico ne connaît pas le bureau ou l'écran de connexion, une connexion automatique est réglée dans `/etc/sddm.conf`, `/etc/plasmalogin.conf` ou `/etc/lightdm/lightdm.conf` (elle passerait avant lico : déplace-la dans un fichier du dossier du même nom terminé par `.d`), ton compte n'est pas dans le groupe `autologin` (Arch avec LightDM : `sudo groupadd -f autologin && sudo gpasswd -a $USER autologin`, puis reconnecte-toi), ou *Paramètres → Mode console* est sur *Par-dessus le bureau*. Avec une carte NVIDIA, c'est aussi voulu quand l'écran choisi dans *Écrans et son* n'est pas l'écran principal du bureau : la session dédiée le laisserait noir. La raison est affichée par `lico --mode desktop` lancé dans un terminal.
- **Le bureau se ferme puis revient sans la console** : regarde `~/.local/state/lico/session.log`. En attendant, choisis *Par-dessus le bureau*.
- **La console s'affiche sur le mauvais écran** : choisis l'écran principal dans *Écrans et son*. Sans ce réglage (KDE Plasma seulement), elle s'ouvre sur l'écran principal du bureau.
- **Les écrans ou le son du bureau ne sont pas revenus** : ouvre lico, ou tape `lico --restore-setup` (Ctrl+Alt+T ouvre un terminal).
- **Un jeu ne démarre pas** : ce qu'il affiche est dans `~/.cache/lico/last-game.log`.
- **Signaler un bug** : joins ces fichiers (et `~/.local/state/lico/console.log`) après avoir vérifié qu'ils ne contiennent rien de privé, et indique la version (`lico --version`).

</details>

Pour aller plus loin, les réglages se modifient aussi à la main dans `~/.config/lico/config.toml` (chaque réglage y est expliqué).

## Code source

lico est écrit en Rust. Compilation, options de la ligne de commande et publication : [DEVELOPMENT.md](DEVELOPMENT.md).

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE.md) : le code peut être lu, modifié et réutilisé librement, **sauf à des fins commerciales**.
