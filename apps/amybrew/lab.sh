#!/bin/bash
# Makes a Homebrew that is only for tests, and `brew-lab`, which runs brew or AmyBrew in it so that they see nothing of the real one.
#
#   lab.sh /private/tmp/lab                  a new Homebrew in /private/tmp/lab/prefix
#   lab.sh /private/tmp/lab /opt/homebrew    the one that is there: only on a computer that is thrown away afterwards
set -euo pipefail
L=$1 P=${2:-$1/prefix}
[[ $L == /private/tmp/* ]] || { echo "the lab has to be in /private/tmp" >&2; exit 1; }
[[ $P == "$L"/* || ${GITHUB_ACTIONS:-} == true ]] || { echo "this is a real Homebrew" >&2; exit 1; }
mkdir -p "$L"/{cache,home,logs,tmp,apps}
[ -d "$P/.git" ] || git clone --quiet https://github.com/Homebrew/brew "$P"
cat > "$L/brew-lab" <<END
#!/bin/bash
L=$L
P="\${LAB_PREFIX:-${P/#$L/\$L}}"
exec /usr/bin/env -i HOME="\$L/home" USER="\$USER" PATH="\$P/bin:/usr/bin:/bin:/usr/sbin:/sbin" TERM=dumb SUDO_ASKPASS=/usr/bin/false HOMEBREW_BROWSER=/bin/echo HOMEBREW_EDITOR=/bin/echo LANG=en_US.UTF-8 \\
  HOMEBREW_CACHE="\$L/cache" HOMEBREW_LOGS="\$L/logs" HOMEBREW_TEMP="\$L/tmp" \\
  HOMEBREW_NO_ANALYTICS=1 HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_ENV_HINTS=1 HOMEBREW_NO_INSTALL_CLEANUP=1 HOMEBREW_CASK_OPTS="--appdir=\$L/apps --no-quarantine" \$LAB_ENV \\
  "\${LAB_BIN:-\$P/bin/brew}" "\$@"
END
chmod +x "$L/brew-lab"
# Brew loads the packages, and lists their names for the first search.
"$L/brew-lab" update --force --quiet
# What AmyBrew says is compared with this version. A newer one may have other words.
git -C "$P" checkout --quiet --force 56fb96c899
"$L/brew-lab" search jq
