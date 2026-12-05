#!/usr/bin/env python3
"""Exercise the exported Egg against a bounded release fixture in real Debian containers."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
DEPLOY = ROOT / "deploy/hydrodactyl"
COMMIT = "1" * 40
URL = "https://github.com/kkaemok/Sculk/releases"


def container(home, image, command, *, env=None, mounts=(), user="0:0",
              at="/mnt/server", stdin=None, expected=0, tmpfs=None, wings_installer=False):
    args = [
        "docker", "run", "--rm", "--interactive", "--network", "none", "--log-driver=none",
        "--user", user, "--workdir", at, "--entrypoint", "/bin/bash",
    ]
    if wings_installer:
        args.extend(["--security-opt", "no-new-privileges", "--tmpfs", "/tmp:rw,exec,nosuid,size=100m"])
        for capability in ("setpcap", "mknod", "audit_write", "net_raw", "sys_chroot"):
            args.extend(["--cap-drop", capability])
    if tmpfs:
        args.extend(["--tmpfs", f"{at}:{tmpfs}"])
    else:
        args.extend(["--volume", f"{home}:{at}:rw"])
    for host, target in mounts:
        args.extend(["--volume", f"{host}:{target}:ro"])
    for key, value in (env or {}).items():
        args.extend(["--env", f"{key}={value}"])
    result = subprocess.run(
        [*args, image, "-euc", command], input=stdin, text=True,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60,
    )
    assert result.returncode == expected, result.stdout
    return result.stdout


def manifest(version, binary, arch, commit=COMMIT, build=1, attempt=1):
    asset = {"asset": f"sculk-linux-{arch}", "bytes": len(binary),
             "sha256": hashlib.sha256(binary).hexdigest()}
    return {"schema": 3, "version": version[1:], "tag": version, "stable": True,
            "commit": commit, "build_number": build, "run_attempt": attempt, arch: asset}


def release(assets, tag, binary, arch, *, corrupt=False, **identity):
    folder = assets / tag
    folder.mkdir()
    result = manifest(tag, binary, arch, **identity)
    if corrupt:
        result[arch]["sha256"] = "0" * 64
    (folder / f"sculk-linux-{arch}").write_bytes(binary)
    (folder / "distribution.json").write_text(json.dumps(result))
    return result


def installed(home):
    metadata = json.loads((home / "version.json").read_text())
    asset = metadata[platform.machine()]
    binary = (home / "sculk").read_bytes()
    assert len(binary) == asset["bytes"] and hashlib.sha256(binary).hexdigest() == asset["sha256"]
    return metadata["tag"]


def validate_egg(egg):
    assert egg["meta"]["version"] == "PTDL_v2" and egg["startup"] == "bash start.sh"
    assert set(egg["docker_images"]) == {"Debian"}
    # Pterodactyl and Hydrodactyl EggFormRequest validate name|image with this pattern.
    image = egg["docker_images"]["Debian"]
    assert re.fullmatch(r"[\w#.\/\- ]*\|?~?[\w.\/\-:@ ]*", f"Debian|{image}", re.ASCII)
    assert egg["scripts"]["installation"]["container"] == image
    assert egg["scripts"]["installation"]["entrypoint"] == "bash"
    assert {item["env_variable"] for item in egg["variables"]} == {
        "SCULK_AUTO_UPDATE", "SCULK_VERSION", "SCULK_MODE", "SCULK_PUBLIC_ORIGIN", "SCULK_TRUSTED_PROXY",
    }


def run(binary, runtime_image=None, wings=None):
    egg = json.loads((DEPLOY / "egg-sculk.json").read_text())
    validate_egg(egg)
    image = runtime_image or egg["docker_images"]["Debian"]
    script = egg["scripts"]["installation"]["script"]
    assert (DEPLOY / "start.sh").read_text() in script
    arch = platform.machine()
    account = f"{os.getuid()}:{os.getgid()}"
    with tempfile.TemporaryDirectory(prefix="sculk-release-egg-") as work:
        root = Path(work)
        source = root / "install.sh"
        source.write_text(script)
        assets = root / "releases"
        assets.mkdir()
        # Real native executables for version-transition and failure fixtures.
        # The stable candidate built by CI goes through the real Sculk identity probe.
        native_true = Path("/usr/bin/true").read_bytes()
        match = re.fullmatch(
            r"Sculk (v[0-9]+\.[0-9]+\.[0-9]+) \(linux/[^)]+\) build ([0-9]+)\.([0-9]+) commit ([0-9a-f]{40})\n",
            subprocess.check_output([binary, "version"], text=True),
        )
        if match:
            first, build, attempt, commit = match.groups()
            first_manifest = release(assets, first, binary.read_bytes(), arch,
                                     commit=commit, build=int(build), attempt=int(attempt))
        else:
            first = "v0.2.0"
            first_manifest = release(assets, first, native_true, arch)
        high = f"v{int(first[1:].split('.')[0]) + 1}.0.10"
        later = bytearray(native_true)
        later[9] ^= 1  # Distinct fixture bytes in unused ELF identification padding.
        high_manifest = release(assets, high, later, arch)
        release(assets, high.removesuffix("10") + "9", native_true, arch)
        release(assets, "v0.0.1", native_true, arch)
        release(assets, "v500.0.1", native_true, arch, corrupt=True)
        wrong = bytearray(native_true)
        wrong[18] = 183 if arch == "x86_64" else 62
        release(assets, "v500.0.2", wrong, arch)
        release(assets, "v500.0.3", Path("/usr/bin/false").read_bytes(), arch)
        release(assets, "v500.0.4", native_true + bytes(2 * 1024 * 1024), arch)

        if wings:
            release(assets, "v500.0.5", wings.read_bytes(), arch)

        fake = root / "curl"
        fake.write_text('''#!/bin/bash
set -euo pipefail
while [[ "$1" != --output ]]; do shift; done
out=$2
url=$3
printf '%s\\n' "$url" >> .requests
[[ ${FIXTURE_FAILURE:-} != unavailable ]] || exit 22
base=https://github.com/kkaemok/Sculk/releases
if [[ "$url" == "$base/latest/download/distribution.json" ]]; then
    src=/releases/$FIXTURE_LATEST/distribution.json
elif [[ "$url" == "$base/download/"* ]]; then
    src=/releases/${url#"$base/download/"}
else
    exit 99
fi
if [[ ${FIXTURE_FAILURE:-} == interrupted && "$src" != */distribution.json ]]; then
    head -c 128 "$src" > "$out"
    exit 18
fi
cat "$src" > "$out"
''')
        fake.chmod(0o755)
        mounts = [(source, "/mnt/install/install.sh"), (assets, "/releases"), (fake, "/fixture/curl")]

        if wings:
            mounts.append((wings, "/fixture/wings-permissions"))

        def invoke(home, command, latest=first, **kwargs):
            flags = {"PATH": "/fixture:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                     "FIXTURE_LATEST": latest, "SCULK_MODE": "offline",
                     "SCULK_REPOSITORY": "ignored", "SCULK_BRANCH": "ignored",
                     "SCULK_UPDATE_CHANNEL": "ignored", "SCULK_COMMIT": "ignored"}
            flags.update(kwargs.pop("env", {}))
            return container(home, image, command, env=flags, mounts=mounts, **kwargs)

        hook = "exec bash /mnt/install/install.sh"
        start = egg["startup"]
        fresh = root / "fresh"
        fresh.mkdir()
        output = invoke(fresh, hook)
        assert "Installation complete" in output and installed(fresh) == first
        assert (fresh / "start.sh").read_text() == (DEPLOY / "start.sh").read_text()
        assert (fresh / "start.sh").stat().st_uid == os.getuid()
        assert not (fresh / ".sculk").exists()
        assert (fresh / ".requests").read_text().splitlines() == [
            f"{URL}/latest/download/distribution.json", f"{URL}/download/{first}/sculk-linux-{arch}",
        ]
        (fresh / ".requests").write_text("")
        if not match:
            (fresh / "sculk.toml").write_text('[storage]\nenabled = false\n')
        output = invoke(fresh, start, user=account, at="/home/container", stdin="!ping\n:quit\n")
        if match:
            assert "Pong!" in output, output
        assert (fresh / ".requests").read_text().splitlines() == [f"{URL}/latest/download/distribution.json"]
        print(f"{arch}: fresh Egg installation, current startup, runtime ownership, and immutable binary URL passed", flush=True)

        legacy = root / "migration"
        (legacy / ".sculk/releases/partial").mkdir(parents=True)
        protected = ["sculk.toml", "scripts/chat.sc", "data/sculk.db",
                     "data/checkpoint/room", "private/web-admin.json",
                     "private/device.json", "private/device.json.recovery.json"]
        for file in protected:
            ptr = legacy / file
            ptr.parent.mkdir(exist_ok=True, parents=True)
            ptr.write_text('[storage]\nenabled = false\n' if file == "sculk.toml" else "")
        before = {key: (legacy / key).read_bytes() for key in protected}
        invoke(legacy, hook)
        assert installed(legacy) == first and not (legacy / ".sculk/launcher").exists()
        assert (legacy / ".sculk/releases/partial").is_dir()
        for latest, failure in [("v500.0.1", ""), ("v500.0.2", ""), ("v500.0.3", ""),
                                (high, "unavailable"), (high, "interrupted")]:
            output = invoke(legacy, start, latest, env={"FIXTURE_FAILURE": failure},
                            user=account, at="/home/container", stdin=":quit\n")
            assert "Keeping verified Sculk" in output, output
            assert installed(legacy) == first

        if match:
            output = invoke(legacy, "./sculk update check; ./sculk update apply", high, user=account)
            assert f"Verified update available: {high}" in output and f"Verified {high} staged" in output
        else:
            output = invoke(legacy, "bash start.sh --check; bash start.sh --apply", high, user=account)
            assert f'"available":"{high}"' in output and '"staged":true' in output
        assert installed(legacy) == first
        invoke(legacy, start, "v0.0.1", user=account, stdin=":quit\n")
        assert installed(legacy) == high
        invoke(legacy, start, high.removesuffix("10") + "9", user=account, stdin=":quit\n")
        assert installed(legacy) == high

        (legacy / "version.json").write_text(json.dumps(first_manifest))
        (legacy / ".sculk-update/journal.json").write_text(json.dumps(high_manifest))
        invoke(legacy, start, high, env={"SCULK_AUTO_UPDATE": "false"},
               user=account, stdin=":quit\n")
        assert installed(legacy) == high
        invoke(legacy, "bash start.sh --rollback", user=account)
        invoke(legacy, start, high, user=account, stdin=":quit\n")
        assert installed(legacy) == first
        assert (legacy / "sculk.previous").read_bytes() == later
        assert before == {key: (legacy / key).read_bytes() for key in protected}
        print(f"{arch}: migration, network failures, bad digest/ELF/probe, staging, SemVer, journal, and rollback passed", flush=True)

        pin = root / "pin"
        pin.mkdir()
        invoke(pin, hook, first, env={"SCULK_VERSION": high})
        assert installed(pin) == high
        (pin / "sculk.toml").write_text('[storage]\nenabled = false\n')
        request_log = (pin / ".requests").read_text()
        assert "/latest/" not in request_log
        invoke(pin, start, "v500.0.1", env={"SCULK_VERSION": high}, user=account)
        assert (pin / ".requests").read_text() == request_log

        failed = root / "failed"
        failed.mkdir()
        output = invoke(failed, hook, env={"FIXTURE_FAILURE": "unavailable"}, expected=1)
        assert "No verified executable is installed" in output and not (failed / "start.sh").exists()
        output = invoke(None, hook, "v500.0.4", expected=1,
                        tmpfs=f"rw,size=1m,uid={os.getuid()},gid={os.getgid()}")
        assert "No space left on device" in output, output
        print(f"{arch}: exact pin, failed initial install, and actual ENOSPC passed", flush=True)

        if wings:
            # Wings binds an existing volume as-is into the root installer.
            # On pre-boot it calls Filesystem.Chown("/") using its configured IDs.
            # The helper links the actual Wings implementation, rather than emulating
            # it with a privileged chmod/chown in the Egg or in the startup process.
            runtime_uid, runtime_gid = 12347, 12349
            probe = root / "root-native-probe"
            probe.mkdir(mode=0o700)
            invoke(probe, "chown 0:0 .")
            try:
                invoke(probe, hook, "v500.0.5", wings_installer=True)
            finally:
                invoke(probe, f"/fixture/wings-permissions /mnt/server {account.replace(':', ' ')}")
            for name in ("root-fresh", "root-migration"):
                rooted = root / name
                rooted.mkdir(mode=0o700)
                migrated = name == "root-migration"
                if migrated:
                    invoke(rooted, """mkdir -p .sculk/releases/partial private data/checkpoint scripts
printf 'offline-fixture' > private/web-admin.json
printf 'durable-bit' > data/checkpoint/room
printf '[storage]\nenabled = false\n' > sculk.toml
printf '# keep this script\n' > scripts/keep.sc
chmod 0600 private/web-admin.json data/checkpoint/room sculk.toml scripts/keep.sc
sha256sum private/web-admin.json data/checkpoint/room sculk.toml scripts/keep.sc > .fixture-checksums""")
                invoke(rooted, 'chown 0:0 . && chmod 0700 .')
                try:
                    output = invoke(rooted, hook, wings_installer=True)
                    assert "root-owned volume" in output and "Installation complete" in output
                    invoke(rooted, '''test "$(stat -c %u:%a .)" = 0:700
test "$(stat -c %u:%a start.sh)" = 0:700
test "$(stat -c %u:%a sculk)" = 0:700
test "$(stat -c %u:%a version.json)" = 0:600''')
                    assert "non-root" in invoke(rooted, start, expected=1, at="/home/container")
                    if migrated:
                        invoke(rooted, "sha256sum -c .fixture-checksums && test -d .sculk/releases/partial")
                    invoke(rooted, f"/fixture/wings-permissions /mnt/server {runtime_uid} {runtime_gid}")
                    invoke(rooted, f'test "$(stat -c %u:%g .)" = {runtime_uid}:{runtime_gid}')
                    output = invoke(rooted, start, at="/home/container",
                                    user=f"{runtime_uid}:{runtime_gid}", stdin="!ping\n:quit\n")
                    if match and not migrated:
                        assert "Pong!" in output, output
                    if migrated:
                        invoke(rooted, "sha256sum -c .fixture-checksums && test -d .sculk/releases/partial",
                               user=f"{runtime_uid}:{runtime_gid}")
                finally:
                    # Return the disposable fixture to its creator for local cleanup.
                    invoke(rooted, f"/fixture/wings-permissions /mnt/server {account.replace(':', ' ')}")
            print(f"{arch}: root-owned volumes, non-root probes, the Wings pre-boot ownership handoff, and non-root startup passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--runtime-image", help="Run using the exact image specified in CI")
    parser.add_argument("--wings-permissions", type=Path, help="Native test helper linked to the upstream Wings filesystem")
    args = parser.parse_args()
    wings = args.wings_permissions.resolve(strict=True) if args.wings_permissions else None
    run(args.binary.resolve(strict=True), args.runtime_image, wings)
