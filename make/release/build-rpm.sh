#!/usr/bin/env bash
# Build a Linux RPM with CLI, MCP, and desktop UI under /usr/bin.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "${root}"

version="${VERSION:-$("${MAKE:-make}" -s version)}"
target="${TARGET:-}"
if [ -z "${target}" ]; then
  host="$(rustc -vV)"
  target="$(printf '%s\n' "${host}" | sed -n 's/^host: //p')"
fi
case "${target}" in
  x86_64-unknown-linux-*) arch="x86_64" ;;
  aarch64-unknown-linux-*) arch="aarch64" ;;
  *)
    echo "RPM packaging supports Linux x86_64/aarch64 targets, got ${target}" >&2
    exit 1
    ;;
esac

cargo="${CARGO:-cargo}"
${cargo} build --release --workspace --locked --target "${target}"

build_dir="${CARGO_TARGET_DIR:-target}/${target}/release"
for name in interquota interquota-mcp interquota-ui; do
  test -f "${build_dir}/${name}" || {
    echo "missing ${build_dir}/${name}" >&2
    exit 1
  }
done

# Stage where cargo-generate-rpm resolves target/release for this package.
stage_dir="crates/interquota-ui/target/release"
mkdir -p "${stage_dir}"
install -m 0755 "${build_dir}/interquota" "${stage_dir}/interquota"
install -m 0755 "${build_dir}/interquota-mcp" "${stage_dir}/interquota-mcp"
install -m 0755 "${build_dir}/interquota-ui" "${stage_dir}/interquota-ui"

if ! command -v cargo-generate-rpm >/dev/null 2>&1; then
  ${cargo} install cargo-generate-rpm --locked --version 0.21.1
fi

mkdir -p dist/installers
out="dist/installers/interquota-${version}-linux-${arch}.rpm"
cargo generate-rpm --package interquota-ui --arch "${arch}" --output "${out}"
(
  cd dist/installers
  sha256sum "interquota-${version}-linux-${arch}.rpm" >"interquota-${version}-linux-${arch}.rpm.sha256"
)
echo "Created ${out}"
