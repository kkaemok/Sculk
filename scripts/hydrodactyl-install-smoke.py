#!/usr/bin/env python3
"""Run the exported Egg's installer and startup commands in native Debian containers."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


PIN = "e29eac8c39173384b41d3cf78c5fbe1318945ed1"


def docker(home, image, command, *, env=None, mounts=(), user="0:0",
           workdir="/mnt/server", offline=False, stdin=None, check=True):
    args = [
        "docker", "run", "--rm", "--interactive", "--log-driver=none",
        "--user", user, "--workdir", workdir, "--volume", f"{home}:{workdir}:rw",
        "--entrypoint", "/bin/bash",
    ]
    if offline:
        args.extend(["--network", "none"])
    for host, target in mounts:
        args.extend(["--volume", f"{host}:{target}:ro"])
    for name, value in (env or {}).items():
        args.extend(["--env", f"{name}={value}"])
    return subprocess.run(
        [*args, image, "-euc", command], input=stdin, text=True,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=260, check=check,
    )


def selected(home, link="current"):
    target = home / ".sculk" / link
    relative = target.readlink()
    assert relative.parent == Path("releases") and len(relative.name) == 40
    release = target.resolve(strict=True)
    for name in ("sculk", "start"):
        assert (release / name).is_file()
        assert os.access(release / name, os.X_OK)
    return relative.name


def preserved_files(home):
    return {
        path: (home / path).read_bytes()
        for path in (
            "sculk.toml", "scripts/chat.sculk", "private/web-admin.json",
            "private/device.json", "private/device.json.recovery.json",
            "data/sculk.db", "data/checkpoint/fixture",
        )
    }


def run(runtime_image=None):
    deploy = Path(__file__).resolve().parents[1] / "deploy/hydrodactyl"
    egg = json.loads((deploy / "egg-sculk.json").read_text(encoding="utf-8"))
    installation = egg["scripts"]["installation"]
    assert installation["script"] == (deploy / "install.sh").read_text(encoding="utf-8")
    runtime_image = runtime_image or next(iter(egg["docker_images"].values()))
    with tempfile.TemporaryDirectory(prefix="sculk-egg-install-") as folder:
        root = Path(folder)
        installer = root / "egg-install.sh"
        installer.write_text(installation["script"], encoding="utf-8")
        mount = [(installer, "/mnt/install/install.sh")]
        run_uid = f"{os.getuid()}:{os.getgid()}"
        start = {"SCULK_MODE": "offline", "SCULK_AUTO_UPDATE": "false"}

        fresh = root / "fresh"
        fresh.mkdir()
        docker(fresh, installation["container"], "exec bash /mnt/install/install.sh",
               mounts=mount)
        commit = selected(fresh)
        assert (fresh / ".sculk/launcher").samefile(fresh / ".sculk/current/sculk")
        assert not (fresh / "sculk.toml").exists()
        result = docker(
            fresh, runtime_image, egg["startup"], env=start, user=run_uid,
            workdir="/home/container", offline=True, stdin="!ping\n:quit\n",
        )
        assert "Pong!" in result.stdout
        assert selected(fresh) == commit
        print("Fresh Egg install and offline startup passed.", flush=True)

        legacy = root / "legacy"
        version = legacy / ".sculk/releases" / PIN
        version.mkdir(parents=True)
        version.chmod(0o755)
        (legacy / ".sculk/current").symlink_to(f"releases/{PIN}")
        (version / "sculk").write_bytes(b"old locally built Sculk")
        (version / "sculk").chmod(0o755)
        # An interrupted source install left this release without a start file.
        for directory in ("scripts", "private", "data/checkpoint"):
            (legacy / directory).mkdir(parents=True)
        (legacy / "sculk.toml").write_text('[storage]\nenabled = false\n', encoding="utf-8")
        (legacy / "scripts/chat.sculk").write_text(
            'command ping:\n    trigger:\n        reply "Pong!"\n', encoding="utf-8"
        )
        for path in (
            "private/web-admin.json", "private/device.json",
            "private/device.json.recovery.json", "data/sculk.db",
            "data/checkpoint/fixture",
        ):
            (legacy / path).write_bytes(path.encode())
            (legacy / path).chmod(0o600)
        untouched = preserved_files(legacy)
        try:
            docker(
                legacy, installation["container"],
                f"chown -R 0:0 .sculk/releases/{PIN} && exec bash /mnt/install/install.sh",
                mounts=mount, env={"SCULK_COMMIT": PIN},
            )
        finally:
            docker(
                legacy, installation["container"],
                f"for path in .sculk/releases/{{,.legacy-}}{PIN}; do "
                f'if [[ -d "$path" ]]; then chown -R {run_uid} -- "$path"; fi; done',
                offline=True,
            )
        assert selected(legacy) == PIN
        assert (legacy / ".sculk/launcher").samefile(legacy / ".sculk/current/sculk")
        assert (legacy / f".sculk/releases/.legacy-{PIN}/sculk").read_bytes() == (
            b"old locally built Sculk"
        )
        assert preserved_files(legacy) == untouched
        docker(legacy, runtime_image, f"./.sculk/current/sculk panel-release probe {PIN}",
               user=run_uid, workdir="/home/container", offline=True)
        print("Pinned Egg migration preserved data and the source-built copy.", flush=True)

        # Interrupt the bootstrap download in the actual Egg before any binary runs.
        curl = root / "curl"
        curl.write_text(
            "#!/bin/bash\nwhile [[ \"$1\" != --output ]]; do shift; done\n"
            'printf partial > "$2"\nexit 18\n', encoding="utf-8"
        )
        curl.chmod(0o755)
        result = docker(
            legacy, runtime_image, "exec bash /mnt/install/install.sh",
            env={"PATH": "/fixture:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"},
            mounts=[*mount, (curl, "/fixture/curl")], offline=True, check=False,
        )
        assert result.returncode == 18, result.stdout
        assert selected(legacy) == PIN and preserved_files(legacy) == untouched
        print("Interrupted Egg download left the active release intact.", flush=True)

        start["SCULK_AUTO_UPDATE"] = "true"
        docker(legacy, runtime_image, egg["startup"], env=start, user=run_uid,
               workdir="/home/container", stdin=":quit\n")
        assert selected(legacy) != PIN
        assert selected(legacy, "previous") == PIN
        assert preserved_files(legacy) == untouched
        docker(legacy, runtime_image, "./.sculk/launcher panel-release rollback",
               user=run_uid, workdir="/home/container", offline=True)
        assert selected(legacy) == PIN and preserved_files(legacy) == untouched
        print("The migrated Egg updated on startup and rolled back without changing state.", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-image", help="Use a specific Debian panel runtime image")
    args = parser.parse_args()
    try:
        run(args.runtime_image)
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.stdout) from error
