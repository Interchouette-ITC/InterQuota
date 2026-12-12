import hashlib
import os
from pathlib import Path
import tarfile


target = os.environ["TARGET"]
suffix = ".exe" if "windows" in target else ""
build_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / target / "release"
files = [
    build_dir / f"interquota-{name}{suffix}" for name in ("cli", "mcp", "ui")
]
files.append(Path("LICENSE"))

for path in files:
    if not path.is_file():
        raise FileNotFoundError(path)

dist = Path("dist")
dist.mkdir(exist_ok=True)
archive = dist / f"interquota-{target}.tar.gz"
with tarfile.open(archive, "w:gz") as output:
    for path in files:
        output.add(path, arcname=path.name)

with archive.open("rb") as source:
    digest = hashlib.file_digest(source, "sha256").hexdigest()
archive.with_name(f"{archive.name}.sha256").write_text(
    f"{digest}  {archive.name}\n", encoding="ascii"
)
