#!/usr/bin/env python3
"""Package InterQuota release binaries into a portable archive with a checksum."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import tarfile


BINARY_NAMES = ("interquota", "interquota-mcp", "interquota-ui")


def binary_paths(build_dir: Path, suffix: str) -> list[Path]:
    return [build_dir / f"{name}{suffix}" for name in BINARY_NAMES]


def archive_name(target: str, version: str | None) -> str:
    if version:
        return f"interquota-v{version}-{target}.tar.gz"
    return f"interquota-{target}.tar.gz"


def main() -> None:
    target = os.environ["TARGET"]
    version = os.environ.get("VERSION", "").strip() or None
    suffix = ".exe" if "windows" in target else ""
    build_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / target / "release"
    files = binary_paths(build_dir, suffix)
    files.append(Path("LICENSE"))
    icon = Path("crates/interquota-ui/assets/brand/InterQuota.png")
    files.append(icon)

    for path in files:
        if not path.is_file():
            raise FileNotFoundError(path)

    dist = Path("dist")
    dist.mkdir(exist_ok=True)
    archive = dist / archive_name(target, version)
    with tarfile.open(archive, "w:gz") as output:
        for path in files:
            output.add(path, arcname=path.name)

    with archive.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    archive.with_name(f"{archive.name}.sha256").write_text(
        f"{digest}  {archive.name}\n", encoding="ascii"
    )


if __name__ == "__main__":
    main()
