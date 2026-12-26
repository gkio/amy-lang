#!/bin/sh
# Installs amyrm into ~/.local/bin, or into the folder that AMYRM_BIN names:
#
#   curl -fsSL https://raw.githubusercontent.com/gkio/amy-lang/main/apps/rm/install.sh | sh
#
# It does not change `rm` or the settings of your shell. Run it again for a newer version.
set -eu

VERSION=0.1.0
# Of the file in the release. It stands here, in the repository, so that nobody can exchange only the file.
SHA256=7f202d672adba3ca81c84dcec38c6dd6a5682d5e13a9876b642ca27138c275a0

fail() {
  echo "amyrm: $1. Nothing was installed." >&2
  exit 1
}

# All of it is in a function that is called in the last line, so that half a download of this file does nothing.
main() {
  [ "$(uname -s)" = Darwin ] || fail "there is only a program for macOS so far. For Linux, build it: https://github.com/gkio/amy-lang/tree/main/apps/rm"
  [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] || fail "this needs a Mac with Apple silicon"
  [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 15 ] || fail "this needs macOS 15 or later"

  folder=${AMYRM_BIN:-$HOME/.local/bin}
  temporary=$(mktemp -d)
  trap 'rm -rf "$temporary"' EXIT
  curl -fsSL --retry 3 -o "$temporary/amyrm.tar.gz" \
    "https://github.com/gkio/amy-lang/releases/download/amyrm-v$VERSION/amyrm-macos-arm64.tar.gz" || fail "the download failed"
  echo "$SHA256  $temporary/amyrm.tar.gz" | shasum -a 256 -c - >/dev/null 2>&1 || fail "the download is not the file it should be"
  tar -xzf "$temporary/amyrm.tar.gz" -C "$temporary" amyrm || fail "the download could not be unpacked"
  mkdir -p "$folder" && mv -f "$temporary/amyrm" "$folder/amyrm" || fail "nothing can be written to $folder"

  echo "amyrm $VERSION is in $folder"
  case ":$PATH:" in
    *":$folder:"*) echo "Try: amyrm --help" ;;
    *) echo "Your shell does not look there yet. Add this line to ~/.zshrc, and open a new terminal:"
       echo "  export PATH=\"$folder:\$PATH\"" ;;
  esac
}

main
