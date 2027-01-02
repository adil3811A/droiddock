#!/bin/bash
# Builds set-location.jar, which is kept next to it so that building DroidDock
# needs no Android SDK. On Debian and Ubuntu:
#   sudo apt install default-jdk-headless dalvik-exchange libandroid-23-java
set -euo pipefail
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
javac -nowarn -Xlint:-options --release 8 -classpath /usr/lib/android-sdk/platforms/android-23/android.jar -d "$work" SetLocation.java
dalvik-exchange --dex --output="$work/classes.dex" "$work"
touch -d 2027-01-01T00:00Z "$work/classes.dex"
rm -f set-location.jar
(cd "$work" && zip -qX out.jar classes.dex)
mv "$work/out.jar" set-location.jar
