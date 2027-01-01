#!/bin/bash
# Installs the Linux builds on another Linux system, inside Docker, opens
# DroidDock there with a pretend phone, and checks that the phone's screen
# shows up.
#
# Usage: packaging/try-on.sh <image> <folder with the builds> <folder for the picture>
set -euo pipefail
image=$1 builds=$(realpath "$2") out=$3
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
out=$(realpath "$out")
docker run --rm --shm-size 1g --cap-add SYS_PTRACE -e WHY="${WHY:-}" -v "$here:/packaging:ro" -v "$builds:/builds:ro" -v "$out:/out" "$image" \
  bash /packaging/inside.sh

# The pretend phone's screen is plain green. Count how much of it is there.
bad=0
for picture in "$out"/*.png; do
  green=$(convert "$picture" -fuzz 8% -fill black +opaque '#0B9464' -fill white -opaque '#0B9464' \
    -format '%[fx:round(mean*w*h)]' info:)
  echo "$(basename "$picture"): $green green points"
  if test "$green" -lt 50000; then
    bad=1
    echo "What the picture says instead:"
    tesseract "$picture" - 2> /dev/null | grep -v '^ *$'
  fi
done
exit $bad
