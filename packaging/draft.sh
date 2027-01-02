#!/bin/bash
# Puts the builds and the release notes on a draft release, which only people
# who may change this repository can see. It never touches a public release.
#
# Usage: packaging/draft.sh <folder with the builds>
set -euo pipefail
version=$(node -p "require('./package.json').version")
tag=v$version
notes=$(mktemp)
node packaging/notes.mjs "$1" > "$notes"
state=$(gh release view "$tag" --json isDraft --jq .isDraft 2> /dev/null || echo none)
case $state in
  false) echo "$tag is public already. Give the next one a new version."; exit 1 ;;
  true) gh release delete "$tag" --yes ;;
esac
gh release create "$tag" --draft --target "$(git rev-parse HEAD)" --title "DroidDock $version" --notes-file "$notes" "$1"/*
