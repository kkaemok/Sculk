#!/bin/bash
set -euo pipefail
umask 077
volume=/mnt/server
[[ -d "$volume" && ! -L "$volume" ]] || { echo 'Sculk: Mount the server volume at /mnt/server.' >&2; exit 1; }
installer=$(mktemp -d /tmp/sculk-install.XXXXXX)
trap 'rm -rf -- "$installer"' EXIT
cat >"$installer/start.sh" <<'SCULK_START_SCRIPT'
# The Egg exporter substitutes the shared start.sh here.
SCULK_START_SCRIPT
chmod 0711 "$installer"
chmod 0444 "$installer/start.sh"
runner=()
if (( EUID == 0 )); then
    read -r uid gid < <(stat -c '%u %g' -- "$volume")
    if (( uid == 0 )); then
        echo 'Sculk: Deferring ownership to Wings. Installing into the root-owned volume.'
    else
        runner=(setpriv --reuid "$uid" --regid "$gid" --clear-groups --no-new-privs)
    fi
fi
cd "$volume"
"${runner[@]}" bash -euc '
    temp=$(mktemp ./.sculk-start.XXXXXX)
    trap "rm -f -- \"\$temp\"" EXIT
    echo "Sculk: Installing the shared startup script and verified release."
    cp -- "$1" "$temp"
    chmod 0700 "$temp"
    bash "$temp" --install
    mv -Tf -- "$temp" start.sh
    if [[ ! -x start.sh || ! -x sculk || ! -s version.json ]]; then
        echo "Sculk: Required deployment files are missing after installation." >&2
        exit 1
    fi
    echo "Sculk: Verified start.sh, sculk, and version.json."
' bash "$installer/start.sh"
