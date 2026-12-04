#!/bin/bash
set -euo pipefail
umask 022
case "$(uname -m)" in
    x86_64|aarch64) ;;
    *) echo "Sculk requires native x86-64 or AArch64 Linux." >&2; exit 1 ;;
esac
root=/mnt/server
repository=${SCULK_REPOSITORY:-https://github.com/kkaemok/Sculk}
branch=${SCULK_BRANCH:-main}
pin=${SCULK_COMMIT:-}
if [[ ! "$repository" =~ ^https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]]; then
    echo "Configure a public HTTPS GitHub repository." >&2
    exit 1
fi
if [[ ! "$branch" =~ ^[A-Za-z0-9][A-Za-z0-9._/-]*$ ]] || ! git check-ref-format "refs/heads/$branch"; then
    echo "Invalid Sculk branch." >&2
    exit 1
fi
if [[ -n "$pin" && ! "$pin" =~ ^[a-f0-9]{40}$ ]]; then
    echo "SCULK_COMMIT must be a full lowercase Git commit SHA." >&2
    exit 1
fi
work="$(mktemp -d /tmp/sculk-install.XXXXXX)"
trap 'rm -rf -- "$work"' EXIT
git init --quiet "$work/src"
git -C "$work/src" remote add origin "$repository"
target="refs/heads/$branch"
if [[ -n "$pin" ]]; then
    target="$pin"
fi
git -C "$work/src" -c protocol.file.allow=never fetch --no-tags --depth=1 origin "$target"
git -C "$work/src" checkout --quiet --detach FETCH_HEAD
revision="$(git -C "$work/src" rev-parse HEAD)"
if [[ -n "$pin" && "$revision" != "$pin" ]]; then
    echo "Fetched commit does not match the configured pin." >&2
    exit 1
fi
export CARGO_TARGET_DIR="$work/build"
(
    cd "$work/src"
    cargo +1.100.0 build -p sculk --features web --release --locked -j 2
)
install_dir="$root/.sculk"
if [[ -L "$install_dir" || -L "$install_dir/releases" ]]; then
    echo "Unsafe Sculk release directory." >&2
    exit 1
fi
mkdir -p "$install_dir/releases"
# Use the same flock as the panel launcher. Panel installers can run as root
# while startup and updates use the UID that owns the mounted server volume.
lock="$install_dir/startup.lock"
if [[ -L "$lock" || ( -e "$lock" && ! -f "$lock" ) ]]; then
    echo "Unsafe Sculk startup lock." >&2
    exit 1
fi
exec 9<>"$lock"
if ! flock -n 9; then
    echo "Stop Sculk before installing a release." >&2
    exit 1
fi
chmod 0600 "$lock"
if [[ "$EUID" == 0 ]]; then
    chown --reference="$root" "$install_dir" "$install_dir/releases" "$lock"
fi
release="$install_dir/releases/$revision"
if [[ ! -e "$release" && ! -L "$release" ]]; then
    staged="$(mktemp -d "$install_dir/releases/.staged.XXXXXX")"
    chmod 0755 "$staged"
    install -m 0755 "$work/build/release/sculk" "$staged/sculk"
    install -m 0755 "$work/src/deploy/hydrodactyl/start.sh" "$staged/start"
    mv -T -- "$staged" "$release"
fi
if [[ -L "$release" || -L "$release/sculk" || -L "$release/start" ||
      ! -f "$release/sculk" || ! -x "$release/sculk" ||
      ! -f "$release/start" || ! -x "$release/start" ]]; then
    echo "Installed release is incomplete or unsafe." >&2
    exit 1
fi
if [[ -L "$install_dir/current" ]]; then
    previous="$(readlink -- "$install_dir/current")"
    if [[ "$previous" =~ ^releases/[a-f0-9]{40}$ && "$previous" != "releases/$revision" ]]; then
        ln -s -- "$previous" "$install_dir/.previous-$$"
        mv -Tf -- "$install_dir/.previous-$$" "$install_dir/previous"
    fi
fi
if "$release/sculk" panel-release probe >/dev/null 2>&1; then
    # The launcher remains usable when current is pinned or rolled back to
    # a release that predates the startup updater.
    ln -- "$release/sculk" "$install_dir/.launcher-$$"
    mv -Tf -- "$install_dir/.launcher-$$" "$install_dir/launcher"
fi
ln -s -- "releases/$revision" "$install_dir/.current-$$"
mv -Tf -- "$install_dir/.current-$$" "$install_dir/current"
printf 'Installed Sculk %s for %s. Existing configuration and bot data were preserved.\n' "$revision" "$(uname -m)"
