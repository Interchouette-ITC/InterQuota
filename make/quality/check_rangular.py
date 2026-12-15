"""Verify the reviewed Rangular generator and runtime before a locked build."""

from pathlib import Path
import tomllib


# Review changes to the generator and runtime together before updating this
# revision in the same PR as Cargo.lock. Cargo still tracks dev for beta work.
REVISION = "9f599dd7096e39ee70cf10e8ebd58e48f952a18c"
SOURCE = f"git+https://github.com/Interchouette-ITC/rangular?branch=dev#{REVISION}"

with Path("Cargo.lock").open("rb") as lock:
    packages = tomllib.load(lock)["package"]

required = {"rangular", "rangular-build"}
for package in packages:
    name = package["name"]
    if name == "rangular" or name.startswith("rangular-"):
        if package.get("source") != SOURCE:
            raise SystemExit(f"{name} must use the reviewed Rangular source {SOURCE}")
        required.discard(name)

if required:
    raise SystemExit(f"Missing locked Rangular packages: {sorted(required)}")
