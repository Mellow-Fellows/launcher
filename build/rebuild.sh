#!/usr/bin/env bash
# Builds one commit of the launcher the way its releases are built: the build image from that commit's
# build/ files, the source as `git archive`, the build offline in a fresh volume. Two runs of the same commit, on
# any x86_64 Linux machine with Docker, give the same files (build/compare.sh says where they don't).
#
#   build/rebuild.sh <commit> [out dir]        (out dir: ./out)
#   REBUILD_VARIANT=1 build/rebuild.sh …       another work path, user and job count (what a second builder's would be)
#   MF_TRACK=internal MF_INTERNAL_REPO=owner/name MF_INTERNAL_PUBKEY=<key> build/rebuild.sh …
#                                              the internal track (testers' builds; the key: build.yml's)
#   build/rebuild.sh --image-tag <commit>      the build image's tag only (a cache key)
#   build/rebuild.sh --image <commit>          only the build image, built unless it's there
set -euo pipefail

mode=build
[[ ${1:-} == --image-tag || ${1:-} == --image ]] && { mode=${1#--}; shift; }
ref=${1:?usage: build/rebuild.sh [--image-tag | --image] <commit> [out dir]}
out=${2:-out}
cd "$(git rev-parse --show-toplevel)"
sha=$(git rev-parse --verify "$ref^{commit}")
# What the build bakes in comes from the source tree alone, never from the commit, so two commits with one tree
# (an export and its public commit) build the same bytes: the tree's id names the build, and the time is
# build/source-date's when the tree has one (an export writes it), else the commit's.
tree=$(git rev-parse --verify "$sha^{tree}")
if git cat-file -e "$sha:build/source-date" 2>/dev/null; then
    epoch=$(git cat-file blob "$sha:build/source-date")
    [[ $epoch =~ ^[0-9]+$ ]] || { echo "rebuild: build/source-date isn't a time in seconds" >&2; exit 1; }
else
    epoch=$(git log -1 --format=%ct "$sha")
fi

# The image is named after exactly the files it's built from (their git ids), so commits that don't change them
# share it, and an image with this name (built here, or loaded from a cache) is used as it is. build/source-date
# isn't one of them (the Dockerfile copies its files one by one), and it changes with every export: left out, so
# exports of commits with the same build files share the image and its cache. Nor are the sources release's files
# (sources.sh, and sources.txt, which changes with the notices).
image=mf-launcher-build:$({ git ls-tree "$sha" build/ | grep -v -e $'\tbuild/source-date$' -e $'\tbuild/sources\\.sh$' -e $'\tbuild/sources\\.txt$'
    git rev-parse "$sha:rust-toolchain.toml" "$sha:.dockerignore"; } | sha256sum | cut -c1-12)
if [[ $mode == image-tag ]]; then
    echo "$image"
    exit 0
fi

if docker image inspect "$image" >/dev/null 2>&1; then
    echo "rebuild: the build image $image, already there"
else
    echo "rebuild: the build image $image, from ${sha:0:12}'s build/ files"
    log=$(mktemp)
    git archive "$sha" build rust-toolchain.toml .dockerignore |
        docker build --progress=plain -f build/Dockerfile -t "$image" - >"$log" 2>&1 || { tail -n 80 "$log" >&2; exit 1; }
    rm -f "$log"
fi
[[ $mode == image ]] && exit 0

# The variant's job count differs from the default's on any machine (CI's runners have 2 CPUs).
if [[ ${REBUILD_VARIANT:-0} == 1 ]]; then
    work=/srv/rebuild-b uid=20002 jobs=$(($(nproc) * 2 + 1))
else
    work=/work uid=10001 jobs=$(nproc)
fi

volume=mf-launcher-build-${sha:0:12}-$$
cleanup() { docker volume rm -f "$volume" >/dev/null; }
trap cleanup EXIT

docker volume create "$volume" >/dev/null
run() { docker run --rm -u "$uid" -e WORK="$work" -v "$volume:$work" "$@"; }
docker run --rm -u 0 -v "$volume:$work" "$image" chown "$uid:$uid" "$work"

echo "rebuild: the source and its crates"
git -c tar.umask=0022 archive "$sha" | run -i "$image" /opt/build/build.sh fetch

echo "rebuild: building ${sha:0:12} offline"
run --network none -e SOURCE_DATE_EPOCH="$epoch" -e MF_BUILD="$tree" -e CARGO_BUILD_JOBS="$jobs" \
    -e MF_TRACK="${MF_TRACK:-public}" -e MF_INTERNAL_REPO="${MF_INTERNAL_REPO:-}" \
    -e MF_INTERNAL_PUBKEY="${MF_INTERNAL_PUBKEY:-}" "$image" /opt/build/build.sh build

mkdir -p "$out"
run "$image" tar -C "$work/out" -cf - . | tar -C "$out" -xf -
echo "rebuild: in $out"
cat "$out/SHA256SUMS"
