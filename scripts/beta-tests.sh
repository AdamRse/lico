#!/usr/bin/env bash
# Temporary (deleted in roadmap step 25): guided manual tests before the 0.9 beta, for the user.
# Some tests close the session: run the script again afterwards, it resumes where it stopped.
# Answers and logs go to outputs/beta-tests/ (git-ignored), read there by the agent.
# Usage: scripts/beta-tests.sh [--list | --from N]
set -uo pipefail
cd "$(dirname "$0")/.."
out="$PWD/outputs/beta-tests"
mkdir -p "$out"
state="$out/state"        # next test number, or "N asked" while a test waits for its answer
report="$out/report.txt"
env_file="${XDG_CONFIG_HOME:-$HOME/.config}/lico/session.env"
titles=(""
    "Installer, désinstaller, réinstaller le paquet"
    "Bouton Guide par-dessus un vrai jeu (sur le bureau)"
    "Mode console qui ne démarre pas"
    "Plantage de lico en mode console"
    "Aller-retour bureau / console, avec un jeu"
    "Redémarrage du PC")
guide="Guide (bouton rond lumineux avec le logo Xbox, au centre en haut)"
last=$((${#titles[@]} - 1))

say() { printf '%s\n' "$@"; }
pause() { read -rp "${1:-Appuie sur Entrée pour continuer…} " _ || exit 1; }

collect() { # logs after test $1
    {
        echo "== $(date) desktop=${XDG_CURRENT_DESKTOP:-} session=${DESKTOP_SESSION:-}"
        ls -l /etc/sddm.conf.d/ 2>&1
        cat /etc/sddm.conf.d/zz-lico.conf 2>&1
        echo "-- session.log"
        cat "${XDG_STATE_HOME:-$HOME/.local/state}/lico/session.log" 2>&1
        echo "-- console.log"
        cat "${XDG_STATE_HOME:-$HOME/.local/state}/lico/console.log" 2>&1
        cat "${XDG_DATA_HOME:-$HOME/.local/share}/lico/console-screen" 2>&1
        echo "-- journal"
        journalctl --since "$(cat "$out/started" 2>/dev/null || echo '-15min')" --no-pager 2>&1 |
            grep -iE 'sddm|lico|gamescope|pkexec|polkit|logind' | tail -n 400
    } >"$out/test$1.log"
}

ask() { # answer for test $1, then go to the next one
    local a note
    collect "$1"
    [[ "$1" == 3 && -e "$env_file.lico-test" ]] && rm -f "$env_file" "$env_file.lico-test"
    say "" "Test $1 : ${titles[$1]}"
    while true; do
        read -rp "Tout s'est passé comme prévu ? [o]ui / [n]on / [r]efaire : " a || exit 1
        case "$a" in
            o | O | n | N) break ;;
            r | R) echo "$1" >"$state"; return ;;
        esac
    done
    read -rp "Remarque (facultatif) : " note || note=""
    echo "test $1 | $a | $note" >>"$report"
    echo "$(($1 + 1))" >"$state"
}

begin() { # marks test $1 as running, so that a new run asks for its result
    date '+%Y-%m-%d %H:%M:%S' >"$out/started"
    echo "$1 asked" >"$state"
}

# Tests already passed in an earlier round.
passed=" 2 6 "

use_dedicated() { # the dedicated session must be the chosen switch method
    local cfg="${XDG_CONFIG_HOME:-$HOME/.config}/lico/config.toml"
    sed -i 's/^switch_mode = .*/switch_mode = "dedicated-session"/' "$cfg"
    grep -q '^switch_mode = "dedicated-session"' "$cfg" ||
        { say "Choisis « Session dédiée » dans lico, Paramètres > Mode console, puis relance."; exit 1; }
    pkill -x lico && sleep 1 # a lico still open keeps the old setting
    return 0
}

close_warning() {
    say "" "ATTENTION : ta session va se fermer. Enregistre ton travail et ferme tout." \
        "Une fois revenu sur le bureau, relance : $PWD/scripts/beta-tests.sh"
}

test1() {
    local deb
    deb="$(ls "$PWD"/dist/lico_*.deb 2>/dev/null | tail -n1)"
    [[ -n "$deb" ]] || { say "Paquet absent : demande à l'agent de lancer scripts/package.sh"; exit 1; }
    say "Le script installe lico, le retire, puis le réinstalle (mot de passe demandé)."
    pause
    begin 1
    cp "$deb" /tmp/lico-test.deb && chmod 644 /tmp/lico-test.deb
    {
        sudo apt-get install -y --reinstall /tmp/lico-test.deb && lico --version &&
            sudo apt-get remove -y lico && ! test -e /usr/bin/lico && echo "REMOVED OK" &&
            sudo apt-get install -y --reinstall /tmp/lico-test.deb && echo "INSTALLED OK"
    } 2>&1 | tee "$out/install.log"
    rm -f /tmp/lico-test.deb
    grep -q "INSTALLED OK" "$out/install.log" || { say "ÉCHEC de l'installation : préviens l'agent."; exit 1; }
    # Real environment detection, on temporary data.
    local tmp
    tmp="$(mktemp -d)"
    XDG_CONFIG_HOME="$tmp/c" XDG_DATA_HOME="$tmp/d" XDG_CACHE_HOME="$tmp/k" \
        timeout 5 lico --mode desktop --log-level debug >"$out/backend.log" 2>&1
    rm -rf "$tmp"
    if grep -q 'sddm' <(grep 'mode switching ready' "$out/backend.log"); then
        say "OK : la session dédiée est disponible."
    else
        say "ÉCHEC : session dédiée indisponible. Arrête-toi là et préviens l'agent."
        exit 1
    fi
    say "Regarde : « lico » est dans le menu des applications, avec son icône de manette bleue."
}

test2() {
    say "Prépare : manette Xbox branchée, Steam ouvert." \
        "Dans Steam > Paramètres > Manette, désactive « Le bouton Guide met Steam au premier plan »." "" \
        "1. Ouvre lico, Paramètres > Mode console : choisis « Par-dessus le bureau »." \
        "2. Clique « Passer en mode console », puis « Basculer »." \
        "   -> la console s'ouvre en plein écran, tes applications restent ouvertes." \
        "3. Lance un jeu Steam ou Heroic, attends d'être dans le jeu, appuie sur $guide." \
        "   -> le menu de lico apparaît par-dessus le jeu en 1 seconde environ." \
        "4. Appuie sur B.  -> le jeu revient et répond." \
        "5. Guide > Quitter le jeu > Quitter.  -> le jeu se ferme, lico réapparaît." \
        "6. Guide > Revenir au bureau." \
        "7. Dans lico, Paramètres > Mode console : remets « Session dédiée »."
    begin 2
    pause "Entrée quand tu as fini."
}

test3() {
    if [[ -e "$env_file" ]]; then
        say "$env_file existe déjà : test sauté, préviens l'agent."
        echo "test 3 | skipped | session.env exists" >>"$report"
        echo 4 >"$state"
        return
    fi
    say "Le script provoque un échec de démarrage de la console (réglage retiré ensuite)." \
        "Ne touche à rien.  -> Plasma se ferme puis revient tout seul, sans boucle."
    close_warning
    pause "Entrée pour lancer."
    use_dedicated
    begin 3
    mkdir -p "$(dirname "$env_file")"
    : >"$env_file.lico-test"
    echo 'GAMESCOPE_ARGS="--lico-invalid-option"' >"$env_file"
    lico --mode console
    exit 0
}

test4() {
    say "Le script ouvre la console, puis fait planter lico tout seul au bout de 60 s." \
        "Ne touche à rien.  -> la console apparaît sur l'écran LG, puis Plasma revient tout seul."
    close_warning
    pause "Entrée pour lancer (mot de passe demandé)."
    use_dedicated
    begin 4
    # Proof of what the console shows, taken inside gamescope.
    systemd-run --user --collect --quiet --on-active=35 \
        --setenv=GAMESCOPE_WAYLAND_DISPLAY=gamescope-0 gamescopectl screenshot "$out/console.png"
    # A system timer: survives the end of the session. -x: only the process named exactly lico.
    sudo systemd-run --collect --on-active=60 /usr/bin/pkill -9 -x lico || exit 1
    lico --mode console
    exit 0
}

test5() {
    say "1. Ouvre lico, « Passer en mode console »." \
        "   -> le message prévient que les applications vont se fermer. Clique « Basculer »." \
        "   -> Plasma se ferme, la console apparaît sur l'écran LG en 15 s environ." \
        "      Si une application demande d'enregistrer, réponds-lui." \
        "2. Lance un jeu, $guide -> menu par-dessus le jeu, B -> retour au jeu." \
        "3. Guide > Quitter le jeu > Quitter." \
        "4. Guide > Revenir au bureau.  -> Plasma revient seul en 15 s environ." "" \
        "Si tu es bloqué : maintiens View + Menu 3 s, ou Ctrl+Alt+Échap."
    close_warning
    use_dedicated
    begin 5
    pause "Entrée, puis fais les étapes ci-dessus."
    exit 0
}

test6() {
    say "Redémarre le PC normalement.  -> il arrive sur Plasma comme avant lico." \
        "Puis relance : $PWD/scripts/beta-tests.sh"
    begin 6
    exit 0
}

case "${1:-}" in
    --list)
        for i in $(seq 1 "$last"); do say "$i. ${titles[$i]}"; done
        exit 0
        ;;
    --from) echo "${2:?numéro manquant}" >"$state" ;;
esac

while true; do
    n=1 asked=""
    [[ -s "$state" ]] && read -r n asked <"$state"
    [[ "$n" =~ ^[0-9]+$ ]] && ((n >= 1)) || { say "Numéro de test invalide."; exit 1; }
    if ((n > last)); then
        say "" "Tests terminés, merci ! Dis à l'agent : « les tests sont faits »." "" "Résultats :"
        cat "$report"
        exit 0
    fi
    if [[ -z "$asked" && "$passed" == *" $n "* ]]; then
        echo "$((n + 1))" >"$state"
        continue
    fi
    if [[ -z "$asked" ]]; then
        say "" "=== Test $n/$last : ${titles[$n]} ==="
        "test$n"
    fi
    ask "$n"
done
