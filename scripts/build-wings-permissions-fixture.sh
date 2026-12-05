#!/bin/bash
# Development/CI only. No code from Wings ships in the Sculk installer.
set -euo pipefail
output=$(realpath -m -- "${1:?Supply an output path}")
source_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
wings=$(mktemp -d)
trap 'rm -rf -- "$wings"' EXIT
revision=eb65e27ae077a63e38518c490768486af1cd86a9 # Wings v1.12.3
git -C "$wings" init --quiet
git -C "$wings" fetch --quiet --depth=1 https://github.com/pterodactyl/wings.git "$revision"
git -C "$wings" checkout --quiet --detach "$revision"
cp -- "$source_dir/wings-permissions.go" "$wings/sculk_permissions.go"
cd -- "$wings"
CGO_ENABLED=0 go build -mod=readonly -trimpath -o "$output" sculk_permissions.go
