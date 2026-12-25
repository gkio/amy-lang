#!/bin/sh
# Installs AmyBrew into ~/.local/bin, or into the folder that AMYBREW_BIN names:
#
#   curl -fsSL https://raw.githubusercontent.com/gkio/amy-lang/main/apps/amybrew/install.sh | sh
#
# It changes neither Homebrew nor the settings of your shell. Run it again for a newer version. Only on a Mac without Homebrew it needs
# your password, once, for the folder /opt/homebrew.
set -eu

VERSION=0.1.2
# Of the file in the release. It stands here, in the repository, so that nobody can exchange only the file.
SHA256=5c99226b4fe13b93f08f4497c06f5f54b68c8b7084b0fd15dd99e26ccfaeb3bc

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
  # Homebrew does not need to be here, but its folder does: the packages only work there.
  if [ ! -e /opt/homebrew ]; then
    echo "The packages go into /opt/homebrew, as those of Homebrew do. To make this folder, macOS asks for your password:"
    echo "  sudo install -d -o $(id -un) -g admin /opt/homebrew"
    sudo install -d -o "$(id -un)" -g admin /opt/homebrew || echo "It was not made. Run this line yourself before you install a package."
  fi
  # Scripts that call `brew` find AmyBrew, unless there is a Homebrew.
  if [ -w /opt/homebrew ] && [ ! -e /opt/homebrew/bin/brew ]; then
    mkdir -p /opt/homebrew/bin && ln -sf "$folder/amybrew" /opt/homebrew/bin/brew
    echo "The packages are not in your PATH yet. Add this line to ~/.zprofile, and open a new terminal:"
    echo "  eval \"\$($folder/amybrew shellenv)\""
  fi
  case ":$PATH:" in
    *":$folder:"*) echo "Try: amybrew search sqlite" ;;
    *) echo "Your shell does not look there yet. Add this line to ~/.zshrc, and open a new terminal:"
       echo "  export PATH=\"$folder:\$PATH\"" ;;
  esac
}

main
