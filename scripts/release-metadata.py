#!/usr/bin/env python3
"""Derive release metadata and release notes from Cargo and Git."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib


ROOT = Path(__file__).resolve().parents[1]
CORE = r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"


def git(*args):
    return subprocess.check_output(["git", "-C", ROOT, *args], text=True).strip()


def semantic(value):
    match = re.fullmatch(CORE, value)
    if match is None or any(int(part) >= 2**64 for part in match.groups()):
        raise SystemExit("Workspace releases require a canonical major.minor.patch version")
    return tuple(map(int, match.groups()))


def workspace():
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text())
    workspace = cargo["workspace"]
    version = workspace["package"]["version"]
    semantic(version)
    for name, dep in workspace["dependencies"].items():
        if name.startswith("sculk-") and dep["version"] != version:
            raise SystemExit(f"Workspace dependency {name} must use {version}")
    for member in workspace["members"]:
        for manifest in ROOT.glob(f"{member}/Cargo.toml"):
            package = tomllib.loads(manifest.read_text())["package"]
            if package["version"] != {"workspace": True}:
                raise SystemExit(f"{manifest} must inherit the workspace version")
    return version


def sync():
    manifest = ROOT / "Cargo.toml"
    original = manifest.read_text()
    cargo = tomllib.loads(original)
    version = cargo["workspace"]["package"]["version"]
    semantic(version)
    dependencies = cargo["workspace"]["dependencies"]
    for name, dependency in dependencies.items():
        if name.startswith("sculk-") and dependency["version"] != version:
            original, changed = re.subn(
                rf'(?m)^(\s*{re.escape(name)}\s*=\s*\{{\s*version\s*=\s*")[^"]+("[^\n]*\}})$',
                lambda match: match[1] + version + match[2], original,
            )
            if changed != 1:
                raise SystemExit(f"Could not synchronize workspace dependency {name}")
    manifest.write_text(original)
    workspace()
    for directory in (ROOT, ROOT / "fuzz"):
        subprocess.run(["cargo", "update", "--workspace", "--offline"], cwd=directory, check=True)


def labels():
    version = workspace()
    tags = git("tag", "--merged", "HEAD").splitlines()
    stable_tags = [tag for tag in tags if re.fullmatch(r"v" + CORE, tag)]
    if any(semantic(tag[1:]) > semantic(version) for tag in stable_tags):
        raise SystemExit("Workspace version is older than a published ancestor")
    stable = f"v{version}" not in stable_tags
    build = int(os.environ["GITHUB_RUN_NUMBER"])
    attempt = int(os.environ["GITHUB_RUN_ATTEMPT"])
    if not (0 < build < 2**64 and 0 < attempt < 2**64):
        raise SystemExit("Invalid GitHub build identity")
    label = f"v{version}" if stable else f"v{version}+dev.{build}.{attempt}"
    return version, stable, build, attempt, label


def plan():
    version, stable, build, attempt, label = labels()
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        print(f"version={version}", file=output)
        print(f"kind={'stable' if stable else 'development'}", file=output)
        print(f"label={label}", file=output)
        print(f"build={build}", file=output)
        print(f"attempt={attempt}", file=output)


def publish_metadata():
    # Consume the plan used to build both binaries, even if more tags now exist.
    version = workspace()
    if os.environ["SCULK_VERSION_BASE"] != version:
        raise SystemExit("Distribution plan and workspace version differ")
    build = int(os.environ["GITHUB_RUN_NUMBER"])
    attempt = int(os.environ["GITHUB_RUN_ATTEMPT"])
    stable = os.environ["SCULK_RELEASE_KIND"] == "stable"
    label = os.environ["SCULK_RELEASE_LABEL"]
    commit = os.environ["GITHUB_SHA"]
    run_id = int(os.environ["GITHUB_RUN_ID"])
    if git("rev-parse", "HEAD") != commit or label != (
        f"v{version}" if stable else f"v{version}+dev.{build}.{attempt}"
    ):
        raise SystemExit("Invalid distribution plan")

    output = ROOT / "dist"
    output.mkdir(exist_ok=True)
    legacy = {"schema": 1, "commit": commit, "run_id": run_id, "run_attempt": attempt}
    for arch in ("x86_64", "aarch64"):
        path = output / f"sculk-linux-{arch}"
        size = path.stat().st_size
        if not 64 <= size <= 64 * 1024 * 1024:
            raise SystemExit(f"Invalid binary size for {arch}")
        with path.open("rb") as binary:
            digest = hashlib.file_digest(binary, "sha256").hexdigest()
        legacy[arch] = {"sha256": digest, "bytes": size}
    (output / "legacy-tag.json").write_text(json.dumps(legacy, indent=2) + "\n")
    manifest = dict(legacy, schema=2, version=version, build_number=build, stable=stable)
    (output / "distribution.json").write_text(json.dumps(manifest, indent=2) + "\n")

    parents = git("tag", "--merged", "HEAD^").splitlines() if git("rev-list", "--count", "HEAD") != "1" else []
    stable_parents = [tag for tag in parents if re.fullmatch(r"v" + CORE, tag)]
    if stable and stable_parents:
        parent = max(stable_parents, key=lambda tag: semantic(tag[1:]))
    elif any(tag.startswith("sculk-main-") for tag in parents):
        parent = git("describe", "--tags", "--match", "sculk-main-*", "--abbrev=0", "HEAD^")
    else:
        parent = ""
    log_range = f"{parent}..HEAD" if parent else "HEAD"
    subjects = git("log", "--no-merges", "-n", "100", "--format=%s (%h)", log_range).splitlines()
    base = f"{os.environ['GITHUB_SERVER_URL']}/{os.environ['GITHUB_REPOSITORY']}"
    lines = [f"# Sculk {label}", "", f"Build {build}.{attempt} · [source commit]({base}/commit/{commit}) · [verification]({base}/actions/runs/{run_id})", ""]
    lines.extend(f"- {subject.replace('@', '&#64;')}" for subject in subjects)
    if parent:
        lines += ["", f"[Full changelog]({base}/compare/{parent}...{commit})"]
    (output / "CHANGELOG.md").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    {"check": workspace, "sync": sync, "plan": plan, "publish": publish_metadata}[sys.argv[1]]()
