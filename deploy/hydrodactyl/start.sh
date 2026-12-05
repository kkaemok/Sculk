#!/bin/bash
# One updater for installation, startup, and the Sculk administration commands.
set -euo pipefail
umask 077
export LC_ALL=C

error() { printf 'Sculk: %s\n' "$*" >&2; }
die() { error "$*"; exit 1; }

action=${1:-start}
case "$action:$#" in
    start:0|--install:1|--check:1|--apply:1|--rollback:1|--resume:1) ;;
    *) die 'Use bash start.sh [--install|--check|--apply|--rollback|--resume].' ;;
esac
[[ $action == --install ]] || (( EUID != 0 )) || die 'Run Sculk using the non-root UID that owns the server volume.'
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
root=$PWD
state=.sculk-update
downloads=https://github.com/kkaemok/Sculk/releases
auto=${SCULK_AUTO_UPDATE:-true}
pin=${SCULK_VERSION:-}
[[ "$auto" == true || "$auto" == false ]] || die 'SCULK_AUTO_UPDATE must be true or false.'
version_pattern='(0|[1-9][0-9]{0,19})\.(0|[1-9][0-9]{0,19})\.(0|[1-9][0-9]{0,19})'
if [[ -n "$pin" ]]; then
    pin=${pin#v}
    [[ "$pin" =~ ^$version_pattern$ ]] || die 'SCULK_VERSION must be a stable version such as v0.2.0.'
    pin="v$pin"
fi
arch=$(uname -m)
case "$arch" in
    x86_64) machine=3e00 ;;
    aarch64) machine=b700 ;;
    *) die "No official Sculk release is available for $arch." ;;
esac
for tool in curl perl sha256sum flock timeout stat od sync; do
    command -v "$tool" >/dev/null || die "Missing $tool. Select the Debian image provided by the Egg."
done
perl -MJSON::PP -e 1 || die 'Missing Perl JSON::PP. Select the Debian image provided by the Egg.'
if [[ ! -e "$state" && ! -L "$state" ]]; then
    mkdir -- "$state" || [[ -d "$state" ]]
fi
[[ -d "$state" && ! -L "$state" ]] || die 'Unsafe update directory.'
for lock in "$state/run.lock" "$state/update.lock"; do
    [[ ! -L "$lock" && ( ! -e "$lock" || -f "$lock" ) ]] || die 'Unsafe deployment lock.'
done
if [[ "$action" == start || "$action" == --install ]]; then
    exec 8>>"$state/run.lock"
    flock -n 8 || die 'Sculk is already running. Stop it before reinstalling.'
fi
exec 9>>"$state/update.lock"
flock -w 5 9 || die 'Another release operation is in progress.'

scratch="$state/work"
[[ ! -L "$scratch" && ( ! -e "$scratch" || -d "$scratch" ) ]] || die 'Unsafe update staging directory.'
rm -rf -- "$scratch"
mkdir -- "$scratch"
trap 'rm -rf -- "$scratch"' EXIT

# Read the published JSON without sourcing it as shell input. All fields used
# for paths, comparisons, and probes have restricted formats.
read_manifest() {
    local fields
    [[ -f "$1" && ! -L "$1" && $(stat -c %s -- "$1") -le 16384 ]] || return 1
    fields=$(perl -MJSON::PP - "$arch" "$1" <<'PERL'
use strict;
use warnings;
my ($arch, $path) = @ARGV;
open my $file, '<:raw', $path or exit 1;
local $/;
my $json = eval { decode_json(<$file>) };
exit 1 unless ref($json) eq 'HASH' && ($json->{schema} // '') eq '3'
    && JSON::PP::is_bool($json->{stable}) && $json->{stable};
my $version = $json->{version} // '';
my $tag = $json->{tag} // '';
my $commit = $json->{commit} // '';
my $build = $json->{build_number} // '';
my $attempt = $json->{run_attempt} // '';
my $core = qr/(0|[1-9][0-9]{0,19})/;
exit 1 unless $version =~ /\A$core\.$core\.$core\z/ && $tag eq "v$version"
    && $commit =~ /\A[0-9a-f]{40}\z/ && $build =~ /\A[1-9][0-9]{0,15}\z/
    && $attempt =~ /\A[1-9][0-9]{0,15}\z/;
my $asset = $json->{$arch};
exit 1 unless ref($asset) eq 'HASH' && ($asset->{asset} // '') eq "sculk-linux-$arch";
my $bytes = $asset->{bytes} // '';
my $sha = $asset->{sha256} // '';
exit 1 unless $bytes =~ /\A[1-9][0-9]{0,7}\z/ && $bytes >= 64 && $bytes <= 67108864
    && $sha =~ /\A[0-9a-f]{64}\z/;
print join("\n", $tag, $commit, $build, $attempt, $asset->{asset}, $bytes, $sha), "\n";
PERL
    ) || return 1
    mapfile -t release <<<"$fields"
}

fetch() {
    local limit=$1 destination=$2 url=$3
    (
        ulimit -f "$(((limit + 1023) / 1024))"
        curl --disable --fail --silent --show-error --location --max-redirs 3 \
            --proto '=https' --proto-redir '=https' --connect-timeout 5 --max-time 30 \
            --max-filesize "$limit" --output "$destination" "$url"
    )
}

newer() {
    local -a left right
    local i
    IFS=. read -r -a left <<<"${1#v}"
    IFS=. read -r -a right <<<"${2#v}"
    for i in 0 1 2; do
        if (( ${#left[i]} != ${#right[i]} )); then
            (( ${#left[i]} > ${#right[i]} ))
            return
        fi
        if [[ "${left[i]}" != "${right[i]}" ]]; then
            [[ "${left[i]}" > "${right[i]}" ]]
            return
        fi
    done
    return 1
}

verified() {
    local file=$1 header
    [[ -f "$file" && ! -L "$file" && -x "$file" && $(stat -c %s -- "$file") == "${release[5]}" ]] || return 1
    header=$(od -An -v -tx1 -N20 -- "$file" | tr -d ' \n') || return 1
    [[ "${header:0:14}" == 7f454c46020101 && "${header:36:4}" == "$machine" ]] || return 1
    printf '%s  %s\n' "${release[6]}" "$file" | sha256sum --check --status
}

probe() (
    local binary=$1 temporary
    local -a runner=()
    # A Wings installer can start on a root-only volume before Wings assigns
    # ownership. Verify the executable from an isolated accessible location
    # under Debian's unprivileged account. Never execute it as installer root.
    if (( EUID == 0 )); then
        temporary=$(mktemp -d /tmp/sculk-probe.XXXXXX) || return 1
        trap 'rm -rf -- "$temporary"' EXIT
        chmod 0711 "$temporary" || return 1
        install -m 0555 -- "$binary" "$temporary/sculk" || return 1
        binary="$temporary/sculk"
        verified "$binary" || return 1
        cd -- "$temporary" || return 1
        runner=(setpriv --reuid nobody --regid "$(id -g nobody)" --clear-groups
            --no-new-privs env -i PATH=/usr/bin:/bin)
    fi
    timeout --kill-after=1s 5s "${runner[@]}" "$binary" panel-release probe \
        "${release[1]}" "${release[0]}" "${release[2]}" "${release[3]}" </dev/null >&2
)

# Keep a verified manifest on disk before switching the binary. If a process
# dies between the two renames, recover metadata against the installed bytes.
switch_release() {
    local binary=$1 manifest=$2
    if [[ -n "$installed" ]]; then
        ln -- ./sculk "$scratch/previous" || return 1
        cp -- version.json "$scratch/previous.json" || return 1
        mv -Tf -- "$scratch/previous" sculk.previous || return 1
        mv -Tf -- "$scratch/previous.json" "$state/previous.json" || return 1
    fi
    cp -- "$manifest" "$scratch/journal.json" || return 1
    mv -Tf -- "$scratch/journal.json" "$state/journal.json" || return 1
    sync -f -- "$root" || return 1
    mv -Tf -- "$binary" sculk || return 1
    # Sync the executable pointer before committing its paired metadata.
    sync -f -- "$root" || return 1
    mv -Tf -- "$state/journal.json" version.json || return 1
    sync -f -- "$root" || return 1
    installed=${release[0]}
    error "Installed verified Sculk $installed for $arch."
}

installed=
if read_manifest version.json && verified ./sculk; then
    installed=${release[0]}
elif read_manifest "$state/journal.json" && verified ./sculk && probe ./sculk; then
    mv -Tf -- "$state/journal.json" version.json
    sync -f -- "$root"
    installed=${release[0]}
    error "Recovered installed metadata for Sculk $installed."
fi
rm -f -- "$state/journal.json"

available=
staged=false
update() {
    local locator
    if [[ -n "$pin" && "$pin" == "$installed" ]]; then return 0; fi
    locator=${pin:-latest}
    if [[ "$locator" == latest ]]; then
        locator=https://github.com/kkaemok/Sculk/releases/latest/download
    else
        locator="$downloads/download/$locator"
    fi
    error "Checking the ${pin:-latest stable} GitHub release."
    fetch 16384 "$scratch/manifest.json" "$locator/distribution.json" ||
        { error 'Release download failed. Check GitHub access and rate limits.'; return 1; }
    read_manifest "$scratch/manifest.json" ||
        { error 'The release manifest is invalid or does not support this updater.'; return 1; }
    [[ -z "$pin" || "${release[0]}" == "$pin" ]] ||
        { error 'The release does not match SCULK_VERSION.'; return 1; }
    if [[ -n "$installed" && -z "$pin" ]] && ! newer "${release[0]}" "$installed"; then
        return 0
    fi
    available=${release[0]}
    [[ "$action" != --check ]] || return 0
    error "Downloading Sculk $available for $arch."
    fetch "${release[5]}" "$scratch/sculk" "$downloads/download/$available/${release[4]}" ||
        { error 'Binary download failed. Check network access and free space.'; return 1; }
    chmod 0700 "$scratch/sculk" || return 1
    verified "$scratch/sculk" && probe "$scratch/sculk" ||
        { error 'The binary failed integrity, architecture, or native execution checks.'; return 1; }
    if [[ "$action" == --apply ]]; then
        mv -Tf -- "$scratch/sculk" "$state/staged" || return 1
        mv -Tf -- "$scratch/manifest.json" "$state/staged.json" || return 1
        staged=true
    else
        switch_release "$scratch/sculk" "$scratch/manifest.json"
    fi
}

case "$action" in
    --check|--apply)
        [[ -n "$installed" ]] || die 'Install a verified release before checking for updates.'
        [[ "$action" != --apply || ! -e "$state/hold" ]] ||
            die 'Updates are paused after rollback. Run sculk update resume first.'
        update || exit 1
        if [[ -n "$available" ]]; then available="\"$available\""; else available=null; fi
        printf '{"installed":"%s","available":%s,"staged":%s}\n' "$installed" "$available" "$staged"
        ;;
    --rollback)
        read_manifest "$state/previous.json" && verified ./sculk.previous && probe ./sculk.previous ||
            die 'No verified previous release is available.'
        ln -- ./sculk.previous "$scratch/rollback"
        cp -- "$state/previous.json" "$scratch/rollback.json"
        : >"$scratch/hold"
        mv -Tf -- "$scratch/hold" "$state/hold"
        rm -f -- "$state/staged" "$state/staged.json"
        switch_release "$scratch/rollback" "$scratch/rollback.json" ||
            die 'Rollback could not be committed. Restart to recover the last verified version.'
        echo "Selected $installed. Automatic updates are paused. Restart to run it."
        ;;
    --resume)
        rm -f -- "$state/hold"
        echo 'Automatic updates resumed. Startup settings still apply.'
        ;;
    start|--install)
        activated=false
        if [[ ! -e "$state/hold" ]] && read_manifest "$state/staged.json" &&
            { if [[ -n "$pin" ]]; then
                [[ "${release[0]}" == "$pin" && "$installed" != "$pin" ]]
              else
                [[ -z "$installed" ]] || newer "${release[0]}" "$installed"
              fi; } &&
            verified "$state/staged" && probe "$state/staged"; then
            switch_release "$state/staged" "$state/staged.json" ||
                die 'Could not activate the staged release. Restart to recover the installed version.'
            rm -f -- "$state/staged.json"
            activated=true
        fi
        if [[ -z "$installed" || ( ! -e "$state/hold" && "$activated" == false &&
            ( ( -n "$pin" && "$pin" != "$installed" ) || ( -z "$pin" && "$auto" == true ) ) ) ]]; then
            if ! update; then
                [[ -n "$installed" ]] ||
                    die 'No verified executable is installed. Check GitHub access and disk space, then reinstall.'
                read_manifest version.json && verified ./sculk ||
                    die 'Executable metadata could not be committed. Restart to recover it.'
                error "Keeping verified Sculk $installed."
                [[ "$action" != --install ]] || exit 1
            fi
        fi
        [[ -n "$installed" ]] || die 'The installation did not produce a verified executable.'
        if [[ "$action" == --install ]]; then
            read_manifest version.json && verified ./sculk && probe ./sculk ||
                die 'The installed executable failed its final compatibility check.'
            echo "Installation complete for Sculk $installed."
        fi
        ;;
esac
[[ "$action" == start ]] || exit 0
rm -rf -- "$scratch"
trap - EXIT
exec 9>&-
error "Starting Sculk $installed."
binary=./sculk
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
    directory="$(mktemp -d .sculk-update/.bootstrap.XXXXXX)"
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
