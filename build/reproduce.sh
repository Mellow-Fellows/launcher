#!/usr/bin/env bash
# Rebuilds a released version of the Mellow Fellows Launcher from its public source and compares the files with the
# release's. Anyone can run it: a match means the release holds exactly what its source does.
#
#   build/reproduce.sh v<version> [--repo <owner>/<repo>] [--keep <dir>]
#
# Needs git, curl and Docker on x86_64 Linux, about 15 GB of disk and an internet connection. It clones the tag, runs
# build/rebuild.sh in that clone (it builds the build image from the clone's build/ files: this accepts Microsoft's
# license terms for the C/C++ runtime and Windows SDK the image downloads, see build/Dockerfile), downloads the release's
# SHA256SUMS and compares the AppImage and the Windows installer. The .sig files and latest.json are made after the build
# and aren't compared. The build's files are kept in --keep's folder (default: a new temporary one, removed on success).
#
# Each release's files also carry GitHub's build attestation:
#   gh attestation verify mellow-fellows-launcher_<version>_amd64.AppImage --repo <owner>/<repo>
set -euo pipefail

die() { echo "reproduce.sh: $*" >&2; exit 1; }
[[ $# -ge 1 ]] || die "usage: build/reproduce.sh v<version> [--repo <owner>/<repo>] [--keep <dir>]"
tag=$1
shift
repo=Mellow-Fellows/launcher
keep=
while [[ $# -gt 0 ]]; do
    case $1 in
        --repo) repo=${2:?--repo needs <owner>/<repo>}; shift 2 ;;
        --keep) keep=${2:?--keep needs a folder}; shift 2 ;;
        *) die "unknown argument $1" ;;
    esac
done
[[ $tag =~ ^v[0-9] ]] || die "not a version tag: $tag"
version=${tag#v}
for tool in git curl docker; do
    command -v "$tool" >/dev/null || die "$tool not found"
done

work=${keep:-$(mktemp -d)}
mkdir -p "$work"
work=$(realpath "$work")
echo "reproduce.sh: $repo $tag in $work"

rm -rf "$work/src" "$work/out"
git clone --quiet --branch "$tag" --depth 1 "https://github.com/$repo.git" "$work/src"
(cd "$work/src" && build/rebuild.sh HEAD "$work/out")

curl --proto '=https' -fsSL -o "$work/SHA256SUMS.release" "https://github.com/$repo/releases/download/$tag/SHA256SUMS"
fail=0
for f in "mellow-fellows-launcher_${version}_amd64.AppImage" "mellow-fellows-launcher_${version}_x64-setup.exe"; do
    want=$(awk -v f="$f" '$2 == f { print $1 }' "$work/SHA256SUMS.release")
    got=$(awk -v f="$f" '$2 == f { print $1 }' "$work/out/SHA256SUMS")
    if [[ -n $want && $want == "$got" ]]; then
        echo "same      $f  $got"
    else
        echo "DIFFERENT $f  release ${want:-missing}, rebuild ${got:-missing}"
        fail=1
    fi
done
[[ $fail == 0 ]] || die "the rebuild differs from the release (files kept in $work)"
echo "reproduce.sh: $tag rebuilt byte-identical"
[[ -n $keep ]] || rm -rf "$work"
