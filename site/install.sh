#!/bin/sh
# Connects the game server on this machine to OpenTrack.
#
#   curl -fsSL https://opentrack.online/install.sh | sh -s CODE
#
# https://panel.opentrack.online/add shows the command with a code. The page then
# follows the installation. Without a code, the installer prints a link.
#
# It downloads the installer of Crustline and tells it three things: to ask
# nothing, which panel may manage the server, and whose signatures to trust.
# The installer finds the game server, changes its settings and keeps a copy of
# the earlier ones. https://opentrack.online/owners.html says what it changes.
set -eu

INSTALLER=https://github.com/crustline-org/crustline-core/releases/latest/download/install.sh
PANEL=https://panel.opentrack.online
REPO_ID=e109ad2c1dea4df4142750d69423249c35cca875e29f6d9a7e8d9af9932107e4

# A function, so that nothing runs if the download of this script breaks off.
main() {
    case ${1-} in
    '' | -*) ;;
    *)
        code=$1
        shift
        set -- --code "$code" "$@"
        ;;
    esac
    script=$(mktemp)
    trap 'rm -f "$script"' EXIT
    trap 'exit 1' HUP INT TERM
    if command -v curl >/dev/null 2>&1; then
        curl --fail --silent --show-error --location --connect-timeout 10 --output "$script" "$INSTALLER"
    elif command -v wget >/dev/null 2>&1; then
        wget --quiet --timeout=15 --output-document="$script" "$INSTALLER"
    else
        echo "error: curl or wget is needed" >&2
        exit 1
    fi
    sh "$script" install --auto --remote-panel "$PANEL" --repo-id "$REPO_ID" "$@"
}

main "$@"
