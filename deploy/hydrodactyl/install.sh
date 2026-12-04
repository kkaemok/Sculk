#!/bin/bash
set -euo pipefail
umask 077

if [[ ${SCULK_REPOSITORY:-https://github.com/kkaemok/Sculk} != https://github.com/kkaemok/Sculk ||
      ${SCULK_UPDATE_CHANNEL:-main} != main ]]; then
    echo "This Egg installs the verified kkaemok/Sculk main distribution." >&2
    exit 1
fi
if [[ -n ${SCULK_COMMIT:-} && ! ${SCULK_COMMIT} =~ ^[0-9a-f]{40}$ ]]; then
    echo "SCULK_COMMIT must be a full lowercase Git commit SHA." >&2
    exit 1
fi
if [[ -n ${SCULK_VERSION:-} && -n ${SCULK_COMMIT:-} ]]; then
    echo "Set only one of SCULK_VERSION and SCULK_COMMIT." >&2
    exit 1
fi
if [[ -n ${SCULK_VERSION:-} && ! ${SCULK_VERSION} =~ ^v?[0-9]+\.[0-9]+\.[0-9]+(\+dev\.[0-9]+\.[0-9]+)?$ ]]; then
    echo "SCULK_VERSION must be an exact published version such as v0.2.0." >&2
    exit 1
fi

# Trust anchor for the shared Rust installer. Update only with a verified
# distribution that supports panel-release install.
commit=7da3c715dba8a6081aecf220da2bfaa0ef1b0b50
tag=sculk-main-7da3c715dba8a6081aecf220da2bfaa0ef1b0b50-47329379103-1
arch="$(uname -m)"
case "$arch" in
    x86_64) bytes=20098824; sha256=b36685c4707fbfb129af3780a4ad9087027a7f4ccb422ecf3e0270826183ea3e ;;
    aarch64) bytes=19136056; sha256=3a7ee28798ccc6783424356fbf21c3c627d8a5960af4f016cadb19ce6aba841e ;;
    *) echo "Sculk requires native x86-64 or AArch64 Linux." >&2; exit 1 ;;
esac

root=/mnt/server
if [[ -L "$root" || ! -d "$root" ]]; then
    echo "Mount the server volume at /mnt/server before installing Sculk." >&2
    exit 1
fi
run=()
if [[ "$EUID" == 0 ]]; then
    read -r uid gid < <(stat -c '%u %g' -- "$root")
    if [[ "$uid" == 0 ]]; then
        echo "The server volume must belong to the panel's non-root runtime user." >&2
        exit 1
    fi
    run=(setpriv --reuid "$uid" --regid "$gid" --clear-groups --no-new-privs)
fi

if ! command -v curl >/dev/null || [[ ! -s /etc/ssl/certs/ca-certificates.crt ]]; then
    if [[ "$EUID" != 0 ]]; then
        echo "The Debian installation container needs curl and ca-certificates." >&2
        exit 1
    fi
    export DEBIAN_FRONTEND=noninteractive
    timeout --kill-after=5s 90s apt-get -o Acquire::Retries=0 -o Acquire::http::Timeout=12 update
    timeout --kill-after=5s 90s apt-get -o Acquire::Retries=0 -o Acquire::http::Timeout=12 \
        install -y --no-install-recommends ca-certificates curl
fi

work="$(mktemp -d /tmp/sculk-bootstrap.XXXXXX)"
trap 'rm -rf -- "$work"' EXIT
binary="$work/sculk"
(
    ulimit -f "$(((bytes + 1023) / 1024))"
    curl --disable --fail --silent --show-error --location --max-redirs 2 \
        --proto '=https' --proto-redir '=https' --connect-timeout 5 --max-time 30 \
        --max-filesize "$bytes" --output "$binary" \
        "https://github.com/kkaemok/Sculk/releases/download/$tag/sculk-linux-$arch"
)
if [[ "$(stat -c %s -- "$binary")" != "$bytes" ]] ||
   ! printf '%s  %s\n' "$sha256" "$binary" | sha256sum --check --status; then
    echo "Sculk installer binary failed size or SHA-256 verification." >&2
    exit 1
fi

chmod 0711 "$work"
chmod 0555 "$binary"
cd "$root"
"${run[@]}" "$binary" panel-release probe "$commit"

# The original bootstrap verifies schema-1 tags. Resolve a current verifier on
# temporary storage before asking it to install into the real server volume.
bootstrap="$work/verified"
if [[ "$EUID" == 0 ]]; then
    install -d -m 0700 -o "$uid" -g "$gid" "$bootstrap"
else
    mkdir "$bootstrap"
fi
(
    cd "$bootstrap"
    "${run[@]}" env -u SCULK_COMMIT -u SCULK_VERSION "$binary" panel-release install
)
installer="$bootstrap/.sculk/current/sculk"
if "${run[@]}" "$installer" panel-release probe --versioned 2>/dev/null; then
    "${run[@]}" "$installer" panel-release install --versioned
elif [[ -n ${SCULK_VERSION:-} || ( -z ${SCULK_COMMIT:-} && ( -e .sculk/current || -L .sculk/current ) ) ]]; then
    echo "A published version-aware installer is required. Use an explicit published SCULK_COMMIT for a legacy installation." >&2
    exit 1
else
    "${run[@]}" "$binary" panel-release install
fi
