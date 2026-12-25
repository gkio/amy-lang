#!/bin/sh
# Installs AmyBrew into ~/.local/bin, or into the folder that AMYBREW_BIN names:
#
#   curl -fsSL https://raw.githubusercontent.com/gkio/amy-lang/main/apps/amybrew/install.sh | sh
#
# It needs no password, and changes neither Homebrew nor the settings of your shell. Run it again for a newer version.
set -eu

VERSION=0.1.1
# Of the file in the release. It stands here, in the repository, so that nobody can exchange only the file.
SHA256=e24de314d8c83d74a81da2c8054a15085c727126e5401c2bedc9049199e4792d

fail() {
  echo "amybrew: $1. Nothing was installed." >&2
  exit 1
}

# All of it is in a function that is called in the last line, so that half a download of this file does nothing.
main() {
  [ "$(uname -s)" = Darwin ] || fail "this works only on macOS"
  [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] || fail "this needs a Mac with Apple silicon"
  [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 15 ] || fail "this needs macOS 15 or later"

  folder=${AMYBREW_BIN:-$HOME/.local/bin}
  temporary=$(mktemp -d)
  trap 'rm -rf "$temporary"' EXIT
  curl -fsSL --retry 3 -o "$temporary/amybrew.tar.gz" \
    "https://github.com/gkio/amy-lang/releases/download/amybrew-v$VERSION/amybrew-macos-arm64.tar.gz" || fail "the download failed"
  echo "$SHA256  $temporary/amybrew.tar.gz" | shasum -a 256 -c - >/dev/null 2>&1 || fail "the download is not the file it should be"
  tar -xzf "$temporary/amybrew.tar.gz" -C "$temporary" amybrew || fail "the download could not be unpacked"
  mkdir -p "$folder" && mv -f "$temporary/amybrew" "$folder/amybrew" || fail "nothing can be written to $folder"

  echo "AmyBrew $VERSION is in $folder"
  if [ ! -x /opt/homebrew/bin/brew ]; then
    echo "It works together with Homebrew, which is not here yet: https://brew.sh"
  fi
  case ":$PATH:" in
    *":$folder:"*) echo "Try: amybrew search sqlite" ;;
    *) echo "Your shell does not look there yet. Add this line to ~/.zshrc, and open a new terminal:"
       echo "  export PATH=\"$folder:\$PATH\"" ;;
  esac
}

main
