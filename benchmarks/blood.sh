#!/bin/sh
# Builds one file in Blood: `benchmarks/blood.sh <file.blood> <out>`. It wants a package, and a cache that would go into the home folder.
set -eu
name=$(basename "$1" .blood)
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
cp "$1" "$folder"
echo "Package { name: \"$name\", src: \".\", entry: \"$name.main\" }" > "$folder/package.blood"
out=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
cd "$folder"
# `--lto thin` makes it faster.
HOME=$folder blood build --lto thin -o "$out" > /dev/null
