#!/usr/bin/env bash
# Ecosystem "crater": checks and tests every package listed under "## Packages"
# in varn-lang/awesome-varn with the given compiler, so a compiler change that
# breaks a published package is seen before a release and not after.
#
#   scripts/crater.sh [path-to-vn] [path-to-awesome-readme]
#
# Exit status is the number of packages that failed (0 = all good).
set -u

vn="${1:-target/release/vn}"
readme="${2:-}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

case "$vn" in /*) ;; *) vn="$PWD/$vn" ;; esac
[ -x "$vn" ] || [ -x "$vn.exe" ] || { echo "no vn at $vn" >&2; exit 2; }

if [ -z "$readme" ]; then
    readme="$work/awesome.md"
    curl -fsSL https://raw.githubusercontent.com/varn-lang/awesome-varn/main/README.md -o "$readme" ||
        { echo "cannot fetch the package list" >&2; exit 2; }
fi

urls=$(awk '/^## /{in_packages = ($0 == "## Packages")} in_packages' "$readme" |
    sed -n 's/^- \[[^]]*\](\(https:\/\/github.com\/[^)]*\)).*/\1/p')
[ -n "$urls" ] || { echo "no packages listed" >&2; exit 2; }

failed=0
total=0
rows=""
for url in $urls; do
    total=$((total + 1))
    name="${url##*/}"
    dir="$work/$name"
    status="ok"
    detail=""
    if ! git clone -q --depth 1 "$url" "$dir" 2>"$work/err"; then
        status="FAIL"; detail="clone: $(head -1 "$work/err")"
    else
        main=$(sed -n 's/^main *= *"\(.*\)"/\1/p' "$dir/vn.toml" | head -1)
        if [ -z "$main" ]; then
            status="FAIL"; detail="vn.toml declares no main"
        elif ! (cd "$dir" && "$vn" check "$main") >"$work/out" 2>&1; then
            status="FAIL"; detail="check: $(grep -m1 -E '^(error|warning)' "$work/out")"
        elif [ -n "$(find "$dir" -name '*.test.vn' -print -quit)" ] &&
            ! (cd "$dir" && "$vn" test) >"$work/out" 2>&1; then
            status="FAIL"; detail="test: $(grep -m1 -E 'FAILED|error' "$work/out")"
        fi
    fi
    [ "$status" = "FAIL" ] && failed=$((failed + 1))
    echo "$status $name $detail"
    rows="$rows| $name | $status | ${detail:--} |"$'\n'
done

summary="### Ecosystem crater: $((total - failed))/$total packages pass

| package | result | detail |
| --- | --- | --- |
$rows"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    printf '%s\n' "$summary" >>"$GITHUB_STEP_SUMMARY"
fi
echo "$((total - failed))/$total packages pass"
exit "$failed"
