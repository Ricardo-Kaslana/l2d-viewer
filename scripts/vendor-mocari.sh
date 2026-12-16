#!/usr/bin/env bash
# Rebuild the vendored Mocari tree from the pinned upstream crate plus the patch
# series, or verify that the committed tree still matches.
#
# The tree is a build product: third_party/mocari/VENDOR.lock pins the baseline
# crate and third_party/mocari/patches/series lists the local patches. See
# docs/VENDORING.md.
#
# Usage:
#   scripts/vendor-mocari.sh            # rebuild third_party/mocari in place
#   scripts/vendor-mocari.sh --verify   # rebuild in a temp dir and compare
#   scripts/vendor-mocari.sh --crate path/to/mocari-<version>.crate
#   scripts/vendor-mocari.sh --keep     # keep the temp reconstruction
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
vendor="$repo_root/third_party/mocari"
lock="$vendor/VENDOR.lock"
series="$vendor/patches/series"

managed=(src tests examples Cargo.toml Cargo.lock README.md LICENSE)
text_exts=(-name '*.rs' -o -name '*.toml' -o -name '*.wgsl' -o -name '*.md' -o -name '*.json' -o -name '*.lock')

verify=0
keep=0
crate=""

usage() {
  sed -n '3,15p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --verify) verify=1 ;;
    --keep) keep=1 ;;
    --crate)
      shift
      crate="${1:-}"
      [ -n "$crate" ] || { echo "--crate needs a path" >&2; exit 2; }
      ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

[ -f "$lock" ] || { echo "missing $lock" >&2; exit 1; }
[ -f "$series" ] || { echo "missing $series" >&2; exit 1; }

lock_value() {
  sed -n "s/^# *$1 *= *\"\\(.*\\)\"$/\\1/p" "$lock" | head -n 1
}

version="$(lock_value baseline-version)"
expected_checksum="$(lock_value crate-sha256)"
[ -n "$version" ] || { echo "VENDOR.lock has no baseline-version" >&2; exit 1; }

if [ -z "$crate" ] && [ -f "$vendor/upstream/mocari-$version.crate" ]; then
  crate="$vendor/upstream/mocari-$version.crate"
fi

work="$(mktemp -d)"
cleanup() { [ "$keep" -eq 1 ] || rm -rf "$work"; }
trap cleanup EXIT

if [ -z "$crate" ]; then
  crate="$work/mocari-$version.crate"
  echo "downloading mocari $version from crates.io"
  curl -fsSL -o "$crate" "https://static.crates.io/crates/mocari/mocari-$version.crate"
fi

if command -v sha256sum >/dev/null 2>&1; then
  actual_checksum="$(sha256sum "$crate" | cut -d' ' -f1)"
else
  actual_checksum="$(shasum -a 256 "$crate" | cut -d' ' -f1)"
fi

if [ -n "$expected_checksum" ] && [ "$actual_checksum" != "$expected_checksum" ]; then
  echo "crate checksum mismatch: VENDOR.lock says $expected_checksum, archive is $actual_checksum" >&2
  exit 1
fi

tar -xzf "$crate" -C "$work"
root="$work/mocari-$version"
[ -d "$root" ] || { echo "archive did not contain mocari-$version" >&2; exit 1; }

# Upstream ships a few CRLF files; the repository stores LF (see .gitattributes),
# so normalize before patching or patch contexts will not match.
find "$root" -type f \( "${text_exts[@]}" \) -exec sed -i 's/\r$//' {} +

git -C "$root" init -q
# `|| [ -n "$name" ]` keeps the last entry when series has no trailing newline;
# plain `read` returns non-zero at EOF and would silently skip that patch.
while IFS= read -r name || [ -n "$name" ]; do
  name="$(printf '%s' "$name" | tr -d '\r' | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
  case "$name" in ''|'#'*) continue ;; esac
  patch="$vendor/patches/$name"
  [ -f "$patch" ] || { echo "missing patch listed in series: $name" >&2; exit 1; }
  git -c core.autocrlf=false -C "$root" apply --whitespace=nowarn "$patch" \
    || { echo "patch failed: $name" >&2; exit 1; }
done < "$series"

if [ "$verify" -eq 1 ]; then
  problems=0
  for item in "${managed[@]}"; do
    committed="$vendor/$item"
    rebuilt="$root/$item"
    [ -e "$committed" ] || continue
    if [ -d "$committed" ]; then
      while IFS= read -r -d '' file; do
        rel="${file#"$vendor"/}"
        if [ ! -f "$root/$rel" ]; then
          echo "  missing from rebuild: $rel" >&2
          problems=1
        elif ! cmp -s "$file" "$root/$rel"; then
          echo "  differs from rebuild: $rel" >&2
          problems=1
        fi
      done < <(find "$committed" -type f -print0)
    elif ! cmp -s "$committed" "$rebuilt"; then
      echo "  differs from rebuild: $item" >&2
      problems=1
    fi
  done

  for item in "${managed[@]}"; do
    [ -d "$root/$item" ] || continue
    while IFS= read -r -d '' file; do
      rel="${file#"$root"/}"
      if [ ! -f "$vendor/$rel" ]; then
        echo "  unexpected in rebuild: $rel" >&2
        problems=1
      fi
    done < <(find "$root/$item" -type f -print0)
  done

  if [ "$problems" -ne 0 ]; then
    echo "third_party/mocari does not match baseline $version plus patches/series" >&2
    exit 1
  fi
  patch_count="$(grep -cvE '^[[:space:]]*(#|$)' "$series")"
  echo "third_party/mocari matches mocari $version plus $patch_count patches"
  exit 0
fi

for item in "${managed[@]}"; do
  [ -e "$root/$item" ] || continue
  rm -rf "${vendor:?}/$item"
  cp -a "$root/$item" "$vendor/$item"
done

echo "rebuilt third_party/mocari from mocari $version plus patches/series"
echo "next: UPDATE_VENDOR_MANIFEST=1 cargo test -p mocari_host --test vendor_manifest_test"