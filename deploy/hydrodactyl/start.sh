#!/bin/bash
set -euo pipefail
umask 077
if [[ "$EUID" == 0 ]]; then
    echo "Configure the panel runtime to use a non-root UID and GID." >&2
    exit 1
fi
cd /home/container
binary="./.sculk/current/sculk"
mode=${SCULK_MODE:-web}
port=${SERVER_PORT:-8080}
origin=${SCULK_PUBLIC_ORIGIN:-}
proxy=${SCULK_TRUSTED_PROXY:-}
if [[ "$mode" != web && "$mode" != offline ]]; then
    echo "SCULK_MODE must be web or offline." >&2
    exit 1
fi
if [[ ! -e sculk.toml && ! -L sculk.toml ]]; then
    if [[ "$mode" == web ]]; then
        if [[ ! "$port" =~ ^[0-9]{1,5}$ || ! "$origin" =~ ^https://[A-Za-z0-9.-]+(:[0-9]{1,5})?$ || ! "$proxy" =~ ^[A-Fa-f0-9:.]+$ ]]; then
            echo "Set the allocation port, HTTPS origin and exact reverse-proxy IP before the first web start." >&2
            exit 1
        fi
    fi
    directory="$(mktemp -d .sculk/.bootstrap.XXXXXX)"
    trap 'rm -rf -- "$directory"' EXIT
    "$binary" --config "$directory/starter.toml" init
    mkdir -p scripts data private
    if [[ ! -e scripts/chat.sculk && ! -L scripts/chat.sculk ]]; then
        install -m 0600 "$directory/scripts/chat.sculk" scripts/chat.sculk
    fi
    cat > "$directory/sculk.toml" <<'CONFIG'
[bot]
scripts = "scripts"
default_prefixes = ["!", "/"]

[limits]
handler_ms = 7000

[storage]
enabled = true
path = "data/sculk.db"

[live]
checkpoint_dir = "data/checkpoint"
enable_write = false
CONFIG
    if [[ -n "$origin" && "$mode" == web ]]; then
        printf '\n[web]\nenabled = true\nbind = "0.0.0.0"\nport = %s\npublic_origin = "%s"\ntrusted_proxy = "%s"\n' "$port" "$origin" "$proxy" >> "$directory/sculk.toml"
    fi
    ln "$directory/sculk.toml" sculk.toml
    rm -rf -- "$directory"
    trap - EXIT
fi
if [[ "$mode" == offline ]]; then
    echo "Starting Sculk offline console."
    exec "$binary" --config sculk.toml run --offline
fi
exec "$binary" --config sculk.toml web
