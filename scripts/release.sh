#!/usr/bin/env bash
# The v0.x.y milestone rules of .github/workflows/release.yml (#76):
#   scripts/release.sh check TAG   refuse TAG unless HEAD is on origin/main, the crate version matches and it has notes
#   scripts/release.sh notes TAG   print TAG's section of CHANGELOG.md
#   scripts/release.sh latest      mark the newest v0.x.y release Latest, or the newest build-<sha7> while there is none
#                                  (needs REPO and GH_TOKEN)
set -euo pipefail

number='(0|[1-9][0-9]*)'
milestone="v0\.$number\.$number"

fail() {
    echo "release.sh: $*" >&2
    exit 1
}

notes() {
    local section
    section=$(awk -v head="## [${1#v}]" '
        /^## / { inside = index($0, head) == 1; next }
        inside && (started || NF) { started = 1; print }
    ' CHANGELOG.md)
    [[ -n "$section" ]] || fail "CHANGELOG.md has no notes under '## [${1#v}]'"
    printf '%s\n' "$section"
}

check() {
    local tag="$1" crate
    [[ "$tag" =~ ^$milestone(-[0-9A-Za-z.-]+)?$ ]] || fail "$tag is not a v0.x.y tag"
    git merge-base --is-ancestor HEAD refs/remotes/origin/main || fail "$tag: $(git rev-parse HEAD) is not on main"
    crate=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
    [[ "v$crate" == "$tag" ]] || fail "$tag: the crate version is $crate"
    notes "$tag" >/dev/null
}

latest() {
    local published newest
    published=$(gh api --paginate "repos/$REPO/releases?per_page=100" \
        --jq '.[] | select((.draft or .prerelease) | not) | "\(.created_at) \(.tag_name)"')
    newest=$(awk '{ print $2 }' <<<"$published" | { grep -Ex "$milestone" || true; } | sort -V | tail -n 1)
    if [[ -z "$newest" ]]; then
        newest=$(sort <<<"$published" | awk '$2 ~ /^build-[0-9a-f]+$/ { print $2 }' | tail -n 1)
    fi
    [[ -n "$newest" ]] || fail "$REPO has no stable release to mark Latest"
    gh release edit "$newest" -R "$REPO" --latest
}

case "${1:-}" in
    check | notes) "$1" "${2:?usage: release.sh $1 TAG}" ;;
    latest) latest ;;
    *) fail "usage: release.sh check TAG | notes TAG | latest" ;;
esac
