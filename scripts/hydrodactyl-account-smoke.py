#!/usr/bin/env python3
"""Exercise the Egg's real startup command and non-TTY stdin on a private fixture."""
import argparse
import hashlib
import json
import os
import pathlib
import platform
import queue
import shutil
import subprocess
import tempfile
import threading
import time
import uuid


def fixture(home, binary, deploy):
    private = home / "private"
    private.mkdir(mode=0o700)
    (home / "scripts").mkdir()
    (home / "sculk.toml").write_text(
        '[web]\nenabled = true\nbind = "127.0.0.1"\nport = 18080\n',
        encoding="utf-8",
    )
    profile = private / "auth.json"
    profile.write_text(
        json.dumps(
            {
                "email": "offline-fixture@example.invalid",
                "device_file": "/home/container/private/device",
                "server_key_file": "/home/container/private/key.der",
                "server_key_sha256": "0" * 64,
                "app_version": "25.9.2",
                "os_version": "13",
                "api_level": "33",
                "device_name": "Fixture",
            }
        ),
        encoding="utf-8",
    )
    profile.chmod(0o600)
    now = int(time.time())
    record = private / "device.recovery.json"
    record.write_text(
        json.dumps(
            {
                "passwords": [now - 20],
                "connections": [now - 15],
                "intervention": "rejected",
                "origin": {
                    "stage": "loginlist",
                    "recorded_at": now - 10,
                    "budget": None,
                    "server_status": -329,
                    "http_status": None,
                },
            }
        ),
        encoding="utf-8",
    )
    record.chmod(0o600)
    shutil.copyfile(binary, home / "sculk").chmod(0o755)
    shutil.copyfile(deploy / "start.sh", home / "start.sh").chmod(0o755)
    arch = platform.machine()
    version = subprocess.check_output([binary, "version"], text=True).split()[1].split("+")[0]
    (home / "version.json").write_text(json.dumps({
        "schema": 3, "tag": version, "version": version[1:], "stable": True,
        "commit": "1" * 40, "build_number": 1, "run_attempt": 1,
        arch: {"asset": f"sculk-linux-{arch}", "bytes": binary.stat().st_size,
               "sha256": hashlib.sha256(binary.read_bytes()).hexdigest()},
    }))
    return record


def wait_for(lines, predicate):
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        try:
            line = lines.get(timeout=max(0, deadline - time.monotonic()))
        except queue.Empty as error:
            raise RuntimeError("expected Egg output did not arrive") from error
        if line is None:
            raise RuntimeError("Egg exited before the expected output")
        if predicate(line):
            return line
    raise RuntimeError("expected Egg output did not arrive")


def run(binary, image_override):
    deploy = pathlib.Path(__file__).resolve().parents[1] / "deploy/hydrodactyl"
    egg = json.loads((deploy / "egg-sculk.json").read_text(encoding="utf-8"))
    image = image_override or next(iter(egg["docker_images"].values()))
    name = "sculk-account-smoke-" + uuid.uuid4().hex[:12]
    with tempfile.TemporaryDirectory(prefix="sculk-egg-account-") as directory:
        home = pathlib.Path(directory)
        record = fixture(home, binary, deploy)
        original = record.read_bytes()
        process = subprocess.Popen(
            [
                "docker", "run", "--rm", "--interactive", "--network=none",
                "--log-driver=none", "--pull=never", "--name", name,
                "--user", f"{os.getuid()}:{os.getgid()}",
                "--volume", f"{home}:/home/container:rw",
                "--workdir", "/home/container",
                "--env", "SCULK_MODE=web", "--env", "SCULK_AUTO_UPDATE=false",
                "--entrypoint", "/bin/bash", image, "-c", egg["startup"],
            ],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True, encoding="utf-8",
        )
        lines = queue.Queue()

        def read_output():
            for line in process.stdout:
                lines.put(line.rstrip("\n"))
            lines.put(None)

        reader = threading.Thread(target=read_output, daemon=True)
        reader.start()
        try:
            wait_for(lines, lambda line: line.startswith("Sculk Web listening"))
            process.stdin.write("sculk version\n")
            process.stdin.flush()
            wait_for(lines, lambda line: line.startswith("Sculk v"))
            process.stdin.write("sculk account status\nsculk account recovery status\n")
            process.stdin.flush()
            account, recovery = [
                json.loads(wait_for(lines, lambda line: line.startswith("{")))
                for _ in range(2)
            ]
            assert account["operation"] is None
            assert account["recovery"] == recovery
            assert recovery["state"] == "available"
            assert recovery["intervention"] == "rejected"
            assert recovery["origin"]["stage"] == "loginlist"
            assert recovery["origin"]["server_status"] == -329
            assert recovery["passwords"]["within_window"] == 1
            assert recovery["connections"]["within_window"] == 1
            assert not recovery["official_account_verification_required"]
            assert not recovery["operator_intervention_required"]
            assert record.read_bytes() == original
            assert not (home / "private/device").exists()
            assert not (home / "private/device.session.lock").exists()
            process.stdin.close()
            subprocess.run(
                ["docker", "exec", name, "curl", "-fsS", "--max-time", "3",
                 "http://127.0.0.1:18080/api/bootstrap"],
                stdout=subprocess.DEVNULL, check=True, timeout=10,
            )
            subprocess.run(
                ["docker", "stop", "--time", "5", name],
                stdout=subprocess.DEVNULL, check=True, timeout=10,
            )
            wait_for(lines, lambda line: line == "Sculk Web stopped.")
            assert process.wait(timeout=5) == 0
        finally:
            if process.poll() is None:
                subprocess.run(
                    ["docker", "rm", "--force", name], stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL, timeout=10,
                )
                process.kill()
                process.wait(timeout=5)
            reader.join(timeout=5)
        assert record.read_bytes() == original
    print("Both account status commands passed through Egg stdin; recovery bytes were preserved.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=pathlib.Path)
    parser.add_argument("--image", help="Use an already installed Debian Egg image")
    args = parser.parse_args()
    run(args.binary.resolve(strict=True), args.image)
