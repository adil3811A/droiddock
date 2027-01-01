#!/bin/bash
# Every download has to stay under 30 MB.
set -euo pipefail
for file in "$1"/*; do
  size=$(wc -c < "$file")
  printf '%5d KB  %s\n' $((size / 1024)) "$(basename "$file")"
  test "$size" -lt 30000000 || { echo "Too large"; exit 1; }
done
