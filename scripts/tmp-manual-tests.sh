#!/usr/bin/env bash
# TEMPORARY manual test protocol (steps 09, 10, 11, 12). Deleted after use.
# Everything is written to ./outputs/ (results.md + one log per test).
set -uo pipefail
cd "$(dirname "$0")/.."

OUT="$PWD/outputs"
mkdir -p "$OUT"
RESULTS="$OUT/results.md"
# Temporary lico folders: your real library and settings are not touched.
export XDG_CONFIG_HOME=/tmp/lico-test/cfg XDG_DATA_HOME=/tmp/lico-test/data XDG_CACHE_HOME=/tmp/lico-test/cache
LICO="$PWD/target/debug/lico"

bold() { printf '\n\033[1;36m%s\033[0m\n' "$*"; }
say() { printf '%s\n' "$*"; }
pause() { read -r -p "  → Entrée pour ouvrir l'étape suivante..." _; }

# ask <id> <title>: records OK / problem / skipped + comment.
ask() {
    local id="$1" title="$2" r c
    while true; do
        read -r -p "  Résultat de $id : [o] OK  [n] problème  [p] passé : " r
        case "$r" in o|n|p) break ;; esac
    done
    read -r -p "  Commentaire (facultatif, Entrée pour aucun) : " c
    case "$r" in o) r=OK ;; n) r=PROBLÈME ;; p) r=PASSÉ ;; esac
    printf -- '- **%s** %s : %s%s\n' "$id" "$title" "$r" "${c:+ — $c}" >> "$RESULTS"
}

# want <id>: lets the user skip a whole test before it starts.
want() {
    local r
    read -r -p "  [Entrée] lancer le test (lico s'ouvre)   [p] passer : " r
    if [[ "$r" == p ]]; then
        printf -- '- **%s** : PASSÉ\n' "$1" >> "$RESULTS"
        return 1
    fi
}

run() { # run <id> <args...>: runs lico in the foreground, log in outputs/<id>.log
    local id="$1"; shift
    say "  (lico tourne ; fermez-le pour continuer. Journal : outputs/$id.log)"
    "$LICO" "$@" > "$OUT/$id.log" 2>&1
}

bold "Préparation (compilation)…"
cargo build -q -p app || { say "La compilation a échoué."; exit 1; }
rm -rf /tmp/lico-test
printf '# Résultats des tests manuels (%s)\n\n' "$(date '+%F %R')" > "$RESULTS"
say "Les tests utilisent des dossiers lico temporaires (/tmp/lico-test) : votre vraie bibliothèque n'est pas touchée."
say "Vous pouvez passer n'importe quel test."

# ---------------------------------------------------------------- Step 09
bold "T1 — Manette Xbox réelle, fenêtre (mode console, jeux de démo)"
say "  Vérifiez : croix/stick déplacent le focus (répétition si maintenu), Ⓐ ouvre la page du jeu,"
say "  Ⓑ revient, LB/RB changent le filtre de source, Ⓨ va aux filtres, Start ET le bouton Xbox"
say "  ouvrent/ferment le menu de gauche. Pour finir : maintenez View + Menu 3 s → lico se ferme."
if want T1; then run T1 --windowed --mode console --demo; ask T1 "Manette, fenêtre"; fi

bold "T2 — Manette dans gamescope imbriqué"
say "  Fermez d'abord Steam s'il est ouvert (il réagit aussi au bouton Xbox), ou vérifiez que lico"
say "  reçoit quand même le bouton. Mêmes vérifications que T1. Sortie : View + Menu 3 s."
if want T2; then say "  (Journal : outputs/T2.log)"; gamescope -W 1920 -H 1080 -- "$LICO" --mode console --demo > "$OUT/T2.log" 2>&1; ask T2 "Manette, gamescope"; fi

bold "T3 — Plein écran sur la TV/l'écran"
say "  Vérifiez : remplit l'écran, textes lisibles depuis le canapé, halo du focus visible."
say "  Sortie : Ctrl+Alt+Échap (si KDE l'intercepte : View + Menu 3 s)."
if want T3; then run T3 --mode console --demo; ask T3 "Plein écran"; fi

bold "T4 — Entrées d'alimentation (menu Xbox)"
say "  1) « Veille » : le PC se met en veille, puis se réveille normalement (appuyez sur une touche)."
say "  2) « Redémarrer » puis « Éteindre » : vérifiez SEULEMENT que la fenêtre de confirmation"
say "     s'ouvre avec « Annuler » sélectionné, et ANNULEZ (ne redémarrez pas pendant ce test)."
if want T4; then run T4 --windowed --mode console --demo; ask T4 "Veille + confirmation"; fi

bold "T5 — Avis sur l'apparence de la console"
say "  Regardez la grille, la rangée « récents » qui défile, la page de jeu, le menu."
say "  Notez dans le commentaire ce que vous voudriez changer."
if want T5; then run T5 --windowed --mode console --demo; ask T5 "Apparence console"; fi

# ---------------------------------------------------------------- Step 10
bold "T6 — Fenêtre bureau à la souris"
say "  Cliquez chaque entrée de la barre de gauche, redimensionnez la fenêtre, faites défiler la"
say "  bibliothèque. Donnez votre avis sur l'apparence."
if want T6; then run T6 --mode desktop --demo; ask T6 "Bureau, souris"; fi

bold "T7 — Sortie d'urgence réglée dans les paramètres"
say "  1) Fenêtre bureau : « Paramètres », choisissez LB + RB, 2 s, « Enregistrer », fermez."
if want T7; then
    run T7-desktop --mode desktop
    say "  2) Mode console : maintenez LB + RB 2 s avec la manette → lico doit se fermer."
    pause; run T7-console --windowed --mode console --demo
    ask T7 "Sortie d'urgence LB+RB"
fi

bold "T8 — Entrée dans le menu des applications"
say "  J'installe lico dans ~/.local (sans mot de passe). Puis, dans le menu KDE (Jeux) :"
say "  « lico » ouvre la fenêtre bureau ; clic droit → « Lancer le mode console » ouvre la console."
say "  (Compilation optimisée : environ 1 à 2 minutes.)"
if want T8; then
    cargo build -q --release -p app && stage=$(mktemp -d) &&
        cp target/release/lico packaging/install.sh packaging/lico.desktop "$stage/" &&
        (cd "$stage" && ./install.sh --prefix "$HOME/.local") > "$OUT/T8.log" 2>&1
    say "  Installé (journal : outputs/T8.log). Testez dans le menu KDE, puis revenez ici."
    say "  Attention : ici lico utilise votre vraie bibliothèque (pas le dossier temporaire)."
    read -r -p "  → Entrée quand c'est fait..." _
    ask T8 "Menu des applications"
    read -r -p "  Garder lico installé dans ~/.local ? [o/n] : " keep
    if [[ "$keep" == n ]]; then (cd "$stage" && ./install.sh --prefix "$HOME/.local" --uninstall) >> "$OUT/T8.log" 2>&1; fi
fi

# ---------------------------------------------------------------- Step 11
bold "T9 — Vrai jeu Linux (sans boutique)"
say "  1) Fenêtre bureau : « Ajouter un jeu sans boutique », choisissez l'exécutable d'un jeu"
say "     Linux avec « Parcourir… » (la fenêtre de fichiers KDE s'ouvre), « Lancer avec » = Linux,"
say "     enregistrez, fermez."
say "  2) Console : le jeu est dans la grille ; Ⓐ → « Jouer » le lance ; quittez le jeu depuis le"
say "     jeu : lico revient et la page du jeu affiche le temps de jeu. Fermez lico (View+Menu 3 s)."
if want T9; then
    run T9-desktop --mode desktop
    pause; run T9-console --windowed --mode console
    cp /tmp/lico-test/cache/lico/last-game.log "$OUT/T9-game.log" 2>/dev/null
    ask T9 "Jeu Linux"
fi

bold "T10 — Jeu Windows avec Proton"
say "  1) Bureau : ajoutez un .exe avec « Lancer avec » = GE-Proton10-34, enregistrez."
say "     Ajoutez aussi un 2e jeu avec « Autre Proton » et un dossier faux (ex. /tmp/rien)."
say "  2) Console : le 1er jeu démarre (le 1er lancement crée le préfixe, peut être long) ;"
say "     le 2e affiche un message d'erreur (pas de plantage)."
if want T10; then
    run T10-desktop --mode desktop
    pause; run T10-console --windowed --mode console
    ls /tmp/lico-test/data/lico/prefixes > "$OUT/T10-prefixes.txt" 2>&1
    cp /tmp/lico-test/cache/lico/last-game.log "$OUT/T10-game.log" 2>/dev/null
    ask T10 "Proton + erreur"
fi

bold "T11 — Quitter un jeu avec le bouton Xbox dans gamescope"
say "  Lancez le jeu de T9 (ou T10). Quand le jeu a le focus : bouton Xbox → le menu de lico"
say "  s'affiche par-dessus le jeu → « Quitter le jeu » → confirmez : le jeu se ferme"
say "  (forcé après 10 s s'il ne répond pas). Sortie : View + Menu 3 s."
if want T11; then say "  (Journal : outputs/T11.log)"; gamescope -W 1920 -H 1080 -- "$LICO" --mode console > "$OUT/T11.log" 2>&1; ask T11 "Quitter via Xbox"; fi

bold "T12 — Avis sur l'éditeur de jeu sans boutique"
say "  Ouvrez l'éditeur (souris et clavier), relisez les choix de « Lancer avec »."
if want T12; then run T12 --mode desktop; ask T12 "Apparence éditeur"; fi

# ---------------------------------------------------------------- Step 12
bold "T13 — Jeu Steam (Steam déjà ouvert)"
say "  Steam doit être ouvert (fenêtre ou icône). Console : vos jeux Steam sont dans la grille."
say "  Lancez un petit jeu (ex. Spelunky ou Bitburner) : le jeu démarre SANS que la fenêtre du"
say "  magasin Steam apparaisse. Quittez-le depuis le jeu : lico revient, temps de jeu affiché."
if want T13; then run T13 --windowed --mode console; ask T13 "Steam ouvert"; fi

bold "T14 — Quitter un jeu Steam depuis lico"
say "  Lancez un jeu Steam, puis bouton Xbox → « Quitter le jeu » → confirmez : il se ferme"
say "  (en 10 s au plus)."
if want T14; then run T14 --windowed --mode console; ask T14 "Quitter jeu Steam"; fi

bold "T15 — Jeu Steam quand Steam est fermé"
say "  Je ferme Steam maintenant. Puis lancez un jeu Steam depuis lico : Steam démarre en"
say "  silence (au plus une icône), puis le jeu (jusqu'à 2 minutes). Le magasin ne doit pas"
say "  s'afficher. Quittez le jeu, puis lico."
if want T15; then
    steam -shutdown > /dev/null 2>&1
    say "  Attente de la fermeture de Steam…"
    for _ in $(seq 60); do pgrep -x steam > /dev/null || break; sleep 1; done
    pgrep -a steam > "$OUT/T15-before.txt"
    pause; run T15 --windowed --mode console
    pgrep -a steam > "$OUT/T15-after.txt"
    ask T15 "Steam fermé"
fi

bold "Terminé. Merci ! Revenez dans Claude et dites « fini »."
