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
docker run --rm --shm-size 1g -v "$here:/packaging:ro" -v "$builds:/builds:ro" -v "$out:/out" "$image" \
  bash /packaging/inside.sh

# The pretend phone's screen is plain green. Count how much of it is there.
green=$(convert "$out/screen.png" -fuzz 6% -fill white -opaque '#0B9464' -fill black +opaque white \
  -format '%[fx:round(mean*w*h)]' info:)
echo "Green points on the picture: $green"
test "$green" -gt 50000
