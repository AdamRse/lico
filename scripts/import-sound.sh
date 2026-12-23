#!/usr/bin/env bash
# Converts a sound to the format of crates/audio/sounds: Ogg Vorbis, 48 kHz stereo, no picture or tags,
# loudest moment set to a given level. Silence is cut at both ends (a late sound feels like lag),
# except with --loop: a loop keeps its exact length.
# Usage: scripts/import-sound.sh [--loop] <source file> <name> <level in LUFS, e.g. -22>
set -euo pipefail

cd "$(dirname "$0")/.."

trim="silenceremove=start_periods=1:start_threshold=-60dB,areverse,silenceremove=start_periods=1:start_threshold=-60dB,afade=t=in:d=0.02,areverse"
if [[ "${1:-}" == "--loop" ]]; then
    trim="anull"
    shift
fi
[[ $# -eq 3 ]] || { sed -n '2,6s/^# //p' "$0" >&2; exit 1; }
source="$1" out="crates/audio/sounds/$2.ogg" level="$3"

# Loudest 400 ms and highest peak; padded, because the meter needs 400 ms to say anything.
measure="$(ffmpeg -hide_banner -nostats -i "$source" -map 0:a \
    -af "$trim,adelay=400:all=1,apad=pad_dur=0.5,ebur128=peak=sample" -f null - 2>&1)"
loudest="$(grep -oP ' M:\s*\K-?[0-9.]+' <<<"$measure" | sort -g | tail -1)"
peak="$(grep -oP 'Peak:\s*\K-?[0-9.]+' <<<"$measure" | tail -1)"
# Never above -1 dB, where it would clip.
gain="$(awk -v l="$loudest" -v p="$peak" -v t="$level" 'BEGIN { g = t - l; m = -1 - p; print (g < m ? g : m) }')"

ffmpeg -v error -y -i "$source" -map 0:a -map_metadata -1 -fflags +bitexact \
    -af "$trim,volume=${gain}dB,aresample=48000" -ac 2 -c:a libvorbis -q:a 5 "$out"
echo "$out: gain ${gain} dB, $(stat -c %s "$out") bytes"
