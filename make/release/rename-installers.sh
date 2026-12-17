#!/usr/bin/env bash
# Rename cargo-packager / RPM outputs to the locked release asset names.
set -euo pipefail

version="${1:?usage: rename-installers.sh VERSION [search-dir]}"
search="${2:-dist/installers}"
mkdir -p "${search}"

sha_one() {
  local file="$1"
  (
    cd "$(dirname "${file}")"
    sha256sum "$(basename "${file}")" >"$(basename "${file}").sha256"
  )
}

rename_one() {
  local src="$1"
  local dest_name="$2"
  local dest="${search}/${dest_name}"
  if [ "${src}" != "${dest}" ]; then
    cp "${src}" "${dest}"
  fi
  sha_one "${dest}"
  echo "${dest}"
}

found=0
while IFS= read -r path; do
  [ -n "${path}" ] || continue
  [ -f "${path}" ] || continue
  base="$(basename "${path}")"
  case "${base}" in
    *.deb)
      found=1
      case "${base}" in
        *arm64* | *aarch64*) rename_one "${path}" "interquota-${version}-linux-arm64.deb" ;;
        *amd64* | *x86_64*) rename_one "${path}" "interquota-${version}-linux-amd64.deb" ;;
        *)
          arch="$(dpkg-deb -f "${path}" Architecture 2>/dev/null || true)"
          case "${arch}" in
            arm64) rename_one "${path}" "interquota-${version}-linux-arm64.deb" ;;
            amd64) rename_one "${path}" "interquota-${version}-linux-amd64.deb" ;;
            *) echo "unrecognized deb arch for ${path}" >&2; exit 1 ;;
          esac
          ;;
      esac
      ;;
    *.AppImage)
      found=1
      case "${base}" in
        *aarch64* | *arm64*) rename_one "${path}" "interquota-${version}-linux-aarch64.AppImage" ;;
        *x86_64* | *amd64*) rename_one "${path}" "interquota-${version}-linux-x86_64.AppImage" ;;
        *)
          if file "${path}" | grep -qi 'aarch64\|ARM aarch64'; then
            rename_one "${path}" "interquota-${version}-linux-aarch64.AppImage"
          else
            rename_one "${path}" "interquota-${version}-linux-x86_64.AppImage"
          fi
          ;;
      esac
      ;;
    *.rpm)
      found=1
      case "${base}" in
        interquota-"${version}"-linux-*.rpm) rename_one "${path}" "${base}" ;;
        *aarch64*) rename_one "${path}" "interquota-${version}-linux-aarch64.rpm" ;;
        *x86_64*) rename_one "${path}" "interquota-${version}-linux-x86_64.rpm" ;;
        *) echo "unrecognized rpm name ${path}" >&2; exit 1 ;;
      esac
      ;;
    *.msi)
      found=1
      rename_one "${path}" "interquota-${version}-windows-x64.msi"
      ;;
    *.dmg)
      found=1
      case "${base}" in
        *aarch64*) rename_one "${path}" "interquota-${version}-aarch64-apple-darwin.dmg" ;;
        *x86_64*) rename_one "${path}" "interquota-${version}-x86_64-apple-darwin.dmg" ;;
        *)
          if file "${path}" | grep -qi 'arm64\|aarch64'; then
            rename_one "${path}" "interquota-${version}-aarch64-apple-darwin.dmg"
          else
            rename_one "${path}" "interquota-${version}-x86_64-apple-darwin.dmg"
          fi
          ;;
      esac
      ;;
    *.exe)
      case "${base}" in
        *setup* | *-setup.exe | *_x64*.exe | *_en-US.exe)
          found=1
          rename_one "${path}" "interquota-${version}-windows-x64-setup.exe"
          ;;
      esac
      ;;
  esac
done < <(
  find "${search}" \
    target/release/bundle \
    crates/interquota-ui/target \
    target/generate-rpm \
    crates/interquota-ui/target/generate-rpm \
    -type f \( \
      -name '*.deb' -o -name '*.rpm' -o -name '*.AppImage' -o \
      -name '*.msi' -o -name '*.dmg' -o -name '*.exe' \
    \) 2>/dev/null | sort -u
)

if [ "${found}" -eq 0 ]; then
  echo "no installer artifacts found under ${search}" >&2
  exit 1
fi
