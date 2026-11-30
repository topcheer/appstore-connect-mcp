#!/usr/bin/env bash
# record-device.sh — record a CONNECTED PHYSICAL iPhone screen on macOS (App Review evidence).
#
# Requires the phone to be USB-connected and TRUSTED ("信任此电脑"): macOS then exposes the
# device screen as an AVFoundation capture source. No DDI / developer mode needed, which is why
# this works for the iPhone X on iOS 16 even though this host's Xcode cannot deploy to it.
#
#   ./record-device.sh                 -> /tmp/asc-hub-device.mov, stops on Ctrl-C
#   ./record-device.sh out.mov         -> custom path
#   ASC_DEVICE_NAME=TestX ./record-device.sh   -> pick a specific phone by name
#
# Flow: start this script, then perform the walkthrough on the phone; Ctrl-C here to finalize.
set -uo pipefail

OUT="${1:-/tmp/asc-hub-device.mov}"
WANT="${ASC_DEVICE_NAME:-}"

list_sources() { ffmpeg -hide_banner -f avfoundation -list_devices true -i "" 2>&1; }

# Video sources print as "[AVFoundation indev @ 0x...] [3] TestX"; the greedy sed keeps the
# LAST bracket pair, i.e. the device index and name (portable: no gawk-only match() array).
video_sources() {
  list_sources | awk '/AVFoundation video devices:/{f=1;next} /AVFoundation audio devices:/{f=0} f' \
    | sed -n 's/^.*\[\([0-9][0-9]*\)\] \(.*\)$/\1\t\2/p'
}

matches() { # matches <name>
  if [ -n "$WANT" ]; then
    case "$1" in *"$WANT"*) return 0 ;; esac
  else
    case "$1" in *iPhone*|*iPad*|*TestX*|*屏幕*) return 0 ;; esac
  fi
  return 1
}

find_index() {
  video_sources | while IFS=$'\t' read -r idx name; do
    if matches "$name"; then printf '%s\n' "$idx"; break; fi
  done
}

echo "== waiting for a trusted iPhone capture source (up to 60s) =="
IDX=""
for _ in $(seq 1 60); do
  IDX="$(find_index)"
  [ -n "$IDX" ] && break
  sleep 1
done

if [ -z "$IDX" ]; then
  echo "no iPhone capture source found." >&2
  echo "On the phone: unlock it, keep it on USB, tap 信任 (Trust This Computer), enter the passcode." >&2
  echo "Current AVFoundation video sources:" >&2
  video_sources | sed 's/^/  /' >&2
  exit 1
fi

echo "== recording video device [$IDX] -> $OUT (Ctrl-C to stop) =="
rm -f "$OUT"
ffmpeg -hide_banner -loglevel warning -f avfoundation -framerate 30 -i "$IDX:none" \
  -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p -movflags +faststart "$OUT"

echo "== done =="
ffprobe -v error -show_entries format=duration,size:stream=codec_name,width,height,avg_frame_rate \
  -of default=nw=1 "$OUT" 2>&1 | head -10
