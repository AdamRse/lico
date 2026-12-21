#!/usr/bin/env sh
# lico installer for distributions without .deb support (shipped in the release .tar.gz).
# Installs or upgrades lico in place; never touches user data (~/.config/lico, ~/.local/share/lico).
# Usage: ./install.sh [--prefix DIR] [--uninstall]
#   Default prefix: /usr/local when run as root (sudo), ~/.local otherwise.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
prefix=""
action="install"

usage() {
    sed -n '2,6p' "$0" | sed 's/^# \{0,1\}//'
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

if [ "$action" = "uninstall" ]; then
    rm -f "$bin" "$launcher"
    rm -rf "$doc"
    echo "lico removed from $prefix (your settings and library are kept)."
    exit 0
fi

[ -f "$here/lico" ] || { echo "error: the lico binary is missing next to install.sh" >&2; exit 1; }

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

installed="$("$bin" --version 2>/dev/null || echo lico)"
if [ -n "$previous" ]; then
    echo "Upgraded: $previous -> $installed ($bin)"
else
    echo "Installed: $installed ($bin)"
fi

case ":${PATH:-}:" in
    *":$prefix/bin:"*) ;;
    *) echo "Note: $prefix/bin is not in your PATH; add it to run 'lico' directly." ;;
esac
