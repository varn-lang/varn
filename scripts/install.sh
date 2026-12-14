#!/bin/sh
# Installs a prebuilt Varn release (Linux x86_64 / aarch64).
#   curl -fsSL https://raw.githubusercontent.com/varn-lang/varn/main/scripts/install.sh | sh
#   curl -fsSL .../install.sh | sh -s -- v0.2.0
set -eu

repo="varn-lang/varn"
version="${1:-}"
dest="${VN_HOME:-$HOME/.vn}/bin"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)          target="x86_64-unknown-linux-gnu" ;;
  Linux-aarch64|Linux-arm64) target="aarch64-unknown-linux-gnu" ;;
  *) echo "install.sh: unsupported platform $(uname -s)-$(uname -m)" >&2; exit 1 ;;
esac

api="https://api.github.com/repos/$repo/releases"
if [ -n "$version" ]; then url="$api/tags/$version"; else url="$api?per_page=1"; fi
json="$(curl -fsSL "$url")"
tag="$(printf '%s' "$json" | grep -m1 '"tag_name"' | sed 's/.*"tag_name": *"\([^"]*\)".*/\1/')"
[ -n "$tag" ] || { echo "install.sh: could not resolve a release" >&2; exit 1; }

name="vn-$tag-$target.tar.gz"
base="https://github.com/$repo/releases/download/$tag"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

curl -fsSL "$base/$name" -o "$work/$name"
curl -fsSL "$base/SHA256SUMS.txt" -o "$work/SHA256SUMS.txt" \
  || { echo "install.sh: release $tag has no SHA256SUMS.txt; refusing to install" >&2; exit 1; }
expected="$(grep " \*\?$name\$" "$work/SHA256SUMS.txt" | awk '{print $1}')"
[ -n "$expected" ] || { echo "install.sh: $name not listed in SHA256SUMS.txt" >&2; exit 1; }
actual="$(sha256sum "$work/$name" | awk '{print $1}')"
[ "$expected" = "$actual" ] || { echo "install.sh: checksum mismatch for $name" >&2; exit 1; }

mkdir -p "$work/x" "$dest"
tar -xzf "$work/$name" -C "$work/x"
find "$work/x" -type f -name 'vn*' ! -name '*.md' ! -name '*.exe' | while read -r f; do
  install -m 755 "$f" "$dest/$(basename "$f")"
done
echo "Installed Varn $tag to $dest"
case ":$PATH:" in *":$dest:"*) ;; *) echo "Add it to your PATH:  export PATH=\"$dest:\$PATH\"" ;; esac
