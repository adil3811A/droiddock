#!/bin/bash
# Builds the sample app with an Android SDK and Java, without Gradle.
# Usage: build.sh <android sdk folder> <file.apk>
set -euo pipefail
sdk=$1 out=$2
here=$(cd "$(dirname "$0")" && pwd)
tools=$(ls -d "$sdk"/build-tools/*/ | sort -V | tail -1)
platform=$(ls -d "$sdk"/platforms/android-*/ | grep -E 'android-[0-9]+/$' | sort -V | tail -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/classes"
javac -nowarn --release 11 -classpath "$platform/android.jar" -d "$work/classes" "$here"/src/*.java
"$tools/d8" --min-api 30 --lib "$platform/android.jar" --output "$work" $(find "$work/classes" -name '*.class')
"$tools/aapt2" link --manifest "$here/AndroidManifest.xml" -I "$platform/android.jar" -o "$work/app.apk"
(cd "$work" && zip -q app.apk classes.dex)
"$tools/zipalign" -f 4 "$work/app.apk" "$work/aligned.apk"
keytool -genkeypair -keystore "$work/key" -storepass testing -alias key -keyalg RSA -validity 9999 -dname CN=Test 2> /dev/null
"$tools/apksigner" sign --ks "$work/key" --ks-pass pass:testing --out "$out" "$work/aligned.apk"
echo "$out"
