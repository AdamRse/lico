#!/usr/bin/env sh
# lico installer for distributions without .deb support (shipped in the release .tar.gz).
# Installs or upgrades lico in place; never touches user data (~/.config/lico, ~/.local/share/lico).
# Usage: ./install.sh [--prefix DIR] [--uninstall]
#   Default prefix: /usr/local when run as root (sudo), ~/.local otherwise.
#   As root it also installs the dedicated console session (needs gamescope) and the gamepad udev rule.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
prefix=""
action="install"

usage() {
    sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix)
            [ $# -ge 2 ] || { echo "error: --prefix needs a folder" >&2; exit 1; }
            prefix="$2"
            shift 2
            ;;
        --prefix=*)
            prefix="${1#--prefix=}"
            shift
            ;;
        --uninstall)
            action="uninstall"
            shift
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option $1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

if [ -z "$prefix" ]; then
    if [ "$(id -u)" -eq 0 ]; then
        prefix="/usr/local"
    else
        prefix="${HOME:?HOME is not set}/.local"
    fi
fi

bin="$prefix/bin/lico"
doc="$prefix/share/doc/lico"
launcher="$prefix/share/applications/lico.desktop"
icon="$prefix/share/icons/hicolor/scalable/apps/lico.svg"
libdir="$prefix/lib/lico"
# System files: fixed paths, the display manager, polkit, systemd and udev only look there. Where
# /usr is read-only (Bazzite, Fedora Silverblue...), their other folders.
system_paths() {
    share="$1" etc_or_lib="$2"
    session_file="$share/wayland-sessions/lico.desktop"
    policy="$share/polkit-1/actions/org.lico.session.policy"
    udev_rule="$etc_or_lib/udev/rules.d/70-lico-gamepads.rules"
    tmpfiles="$etc_or_lib/tmpfiles.d/lico.conf"
}
autostart="/etc/xdg/autostart/lico-session-restore.desktop"

reload_udev() {
    if [ -d /run/udev ] && command -v udevadm >/dev/null 2>&1; then
        udevadm control --reload || true
        udevadm trigger --subsystem-match=input --action=change || true
    fi
}

# Refreshes the menu and icon caches where the desktop uses them (missing tools are fine).
refresh_caches() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$prefix/share/applications" 2>/dev/null || true
    fi
    if [ -f "$prefix/share/icons/hicolor/icon-theme.cache" ] &&
        command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t -f "$prefix/share/icons/hicolor" 2>/dev/null || true
    fi
}

if [ "$action" = "uninstall" ]; then
    rm -f "$bin" "$launcher" "$icon"
    rm -rf "$doc"
    if [ "$(id -u)" -eq 0 ]; then
        rm -rf "$libdir"
        rm -f "$autostart"
        for where in "/usr/local/share /etc" "/usr/share /usr/lib"; do
            # shellcheck disable=SC2086
            system_paths $where
            for f in "$session_file" "$policy" "$udev_rule" "$tmpfiles"; do
                [ ! -e "$f" ] || rm -f "$f"
            done
        done
        for dir in sddm.conf.d plasmalogin.conf.d lightdm/lightdm.conf.d; do
            rm -f "/etc/$dir/zz-lico.conf" "/etc/$dir/zz-lico.conf.tmp"
        done
        reload_udev
    fi
    refresh_caches
    echo "lico removed from $prefix (your settings and library are kept)."
    exit 0
fi

[ -f "$here/lico" ] || { echo "error: the lico binary is missing next to install.sh" >&2; exit 1; }

# root may write anywhere, unless the disk is mounted read-only.
if [ -w /usr/share ]; then
    system_paths /usr/share /usr/lib
else
    system_paths /usr/local/share /etc
fi

previous=""
if [ -x "$bin" ]; then
    previous="$("$bin" --version 2>/dev/null || true)"
fi

mkdir -p "$prefix/bin" "$doc"
# Copy then rename: replacing the file atomically works even while lico is running.
cp "$here/lico" "$bin.new"
chmod 755 "$bin.new"
mv -f "$bin.new" "$bin"
for f in README.md LICENSE.md; do
    if [ -f "$here/$f" ]; then
        cp "$here/$f" "$doc/$f"
    fi
done

# Application menu entry (Exec uses the full path: ~/.local/bin may not be in the menu's PATH).
if [ -f "$here/lico.desktop" ]; then
    mkdir -p "$(dirname "$launcher")"
    sed "s|^Exec=lico |Exec=$bin |" "$here/lico.desktop" > "$launcher"
    chmod 644 "$launcher"
fi

if [ -f "$here/lico.svg" ]; then
    mkdir -p "$(dirname "$icon")"
    cp "$here/lico.svg" "$icon"
    chmod 644 "$icon"
fi
refresh_caches

# Gamepad access rule (root only).
if [ "$(id -u)" -eq 0 ] && [ -f "$here/70-lico-gamepads.rules" ]; then
    mkdir -p "$(dirname "$udev_rule")"
    cp "$here/70-lico-gamepads.rules" "$udev_rule"
    chmod 644 "$udev_rule"
    reload_udev
fi

# Dedicated console session (root only); paths inside the files follow the prefix.
if [ -d "$here/session" ]; then
    if [ "$(id -u)" -eq 0 ]; then
        mkdir -p "$libdir" "$(dirname "$session_file")" "$(dirname "$policy")" \
            "$(dirname "$autostart")" "$(dirname "$tmpfiles")"
        for f in lico-session lico-session-helper; do
            cp "$here/session/$f" "$libdir/$f.new"
            chmod 755 "$libdir/$f.new"
            mv -f "$libdir/$f.new" "$libdir/$f"
        done
        sed "s|/usr/lib/lico/|$libdir/|g" "$here/session/lico.desktop" > "$session_file"
        sed "s|/usr/lib/lico/|$libdir/|g" "$here/session/org.lico.session.policy" > "$policy"
        sed "s|/usr/lib/lico/|$libdir/|g" "$here/session/lico-session-restore.desktop" > "$autostart"
        cp "$here/session/lico-tmpfiles.conf" "$tmpfiles"
        chmod 644 "$session_file" "$policy" "$autostart" "$tmpfiles"
        # sudo may leave /usr/games (Debian, Ubuntu) out of the PATH.
        command -v gamescope >/dev/null 2>&1 || [ -x /usr/games/gamescope ] ||
            echo "Note: install gamescope to use the dedicated console session (else lico runs fullscreen on the desktop)."
        # A package of its own on some distributions (openSUSE, Debian).
        command -v pkexec >/dev/null 2>&1 ||
            echo "Note: install pkexec to use the dedicated console session."
    else
        echo "Note: run as root (sudo) to also install the dedicated console session."
    fi
fi

installed="$("$bin" --version 2>/dev/null || echo lico)"
# Too old a system, or a missing library: say it now.
"$bin" --version >/dev/null 2>&1 || {
    echo "Warning: lico does not start on this system:" >&2
    "$bin" --version 2>&1 | head -n 3 >&2 || true
}
if [ -n "$previous" ]; then
    echo "Upgraded: $previous -> $installed ($bin)"
else
    echo "Installed: $installed ($bin)"
fi

case ":${PATH:-}:" in
    *":$prefix/bin:"*) ;;
    *) echo "Note: $prefix/bin is not in your PATH; add it to run 'lico' directly." ;;
esac
