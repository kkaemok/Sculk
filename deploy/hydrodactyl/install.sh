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
    (( uid != 0 )) || { echo 'Sculk: The server volume must belong to the non-root runtime user.' >&2; exit 1; }
    runner=(setpriv --reuid "$uid" --regid "$gid" --clear-groups --no-new-privs)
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
    test -x start.sh && test -x sculk && test -s version.json
    echo "Sculk: Verified start.sh, sculk, and version.json."
' bash "$installer/start.sh"
