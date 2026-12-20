#!/usr/bin/env bash
# The corresponding source of what the launcher's builds contain under the LGPL, the GPL or the MPL, as
# build/sources.txt lists it (THIRD-PARTY-NOTICES.txt explains it): the Ubuntu source packages of the libraries the
# AppImage bundles, at the build's snapshot; the AppImage runtime's source and the libfuse it links; the MPL-2.0
# crates. Every file is checked: the source packages by apt against the snapshot's signed indexes, the rest by the
# hash or commit build/sources.txt names. The release workflow publishes the result as the "sources-…" release.
#
#   build/sources.sh <out dir>        (needs Docker, git and curl; downloads about 400 MiB)
#   build/sources.sh --tag            the sources release's tag for this tree's build/sources.txt
#
# The result: <out dir>/<tag>.tar (every file, flat), and beside it sources.txt (the list) and SHA256SUMS (the tar's).
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
list=build/sources.txt
snapshot=$(sed -n 's/^snapshot \([0-9]\{8\}T[0-9]\{6\}Z\)$/\1/p' "$list")
[[ -n $snapshot ]] || { echo "sources: no snapshot in $list" >&2; exit 1; }
# Named after the list itself: another list (a new library, a new snapshot) is another release.
tag=sources-${snapshot%%T*}-$(sha256sum "$list" | cut -c1-12)
if [[ ${1:-} == --tag ]]; then
    echo "$tag"
    exit 0
fi
out=$(realpath -m "${1:?usage: build/sources.sh <out dir> | --tag}")
mkdir -p "$out"
files=$(mktemp -d)
trap 'rm -rf "$files"' EXIT

# The source packages, by apt inside the build image (its keyring, the snapshot's signed Sources indexes).
build/rebuild.sh --image HEAD
image=$(build/rebuild.sh --image-tag HEAD)
grep '^deb ' "$list" | cut -d' ' -f2,3 | docker run --rm -i -u 0 -v "$files:/out" "$image" bash -euc '
    printf "%s\n" "Types: deb-src" "URIs: https://snapshot.ubuntu.com/ubuntu/'"$snapshot"'/" \
        "Suites: noble noble-updates noble-security" "Components: main universe" \
        "Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg" > /etc/apt/sources.list.d/snapshot-src.sources
    apt-get update -qq
    cd /out
    while read -r pkg version; do
        apt-get source -qq -o APT::Sandbox::User=root --only-source --download-only "$pkg=$version" >/dev/null
    done
    chown -R '"$(id -u):$(id -g)"' /out'

while read -r kind a b c d; do
    case $kind in
        git) # git <name> <tag> <commit> <repository>
            git clone -q --bare --filter=blob:none "$d" "$files/$a.git"
            [[ $(git -C "$files/$a.git" rev-parse "refs/tags/$b^{commit}") == "$c" ]] ||
                { echo "sources: $a's tag $b isn't $c" >&2; exit 1; }
            git -C "$files/$a.git" archive --format=tar.gz --prefix="$a-$b/" -o "$files/$a-$b.tar.gz" "$c"
            rm -rf "$files/$a.git" ;;
        file) # file <name> <sha256> <address>
            curl -fsSL --retry 3 -o "$files/$a" "$c"
            echo "$b  $files/$a" | sha256sum -c --quiet - ;;
        crate) # crate <name> <version> <sha256>
            curl -fsSL --retry 3 -o "$files/$a-$b.crate" "https://static.crates.io/crates/$a/$a-$b.crate"
            echo "$c  $files/$a-$b.crate" | sha256sum -c --quiet - ;;
        deb|snapshot|'#'*|'') ;;
        *) echo "sources: $list: unknown line $kind" >&2; exit 1 ;;
    esac
done < "$list"

# Every source package's files (its .dsc names them) are there.
for dsc in "$files"/*.dsc; do
    (cd "$files" && dpkg_files=$(sed -n '/^Checksums-Sha256:/,/^[^ ]/{s/^ \([0-9a-f]\{64\}\) [0-9]* \(.*\)$/\1  \2/p}' "$dsc") &&
        sha256sum -c --quiet - <<< "$dpkg_files")
done
[[ $(ls "$files"/*.dsc | wc -l) == $(grep -c '^deb ' "$list") ]] || { echo "sources: not every source package came" >&2; exit 1; }

(cd "$files" && sha256sum -- * > SHA256SUMS.files)
tar -C "$files" --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -cf "$out/$tag.tar" .
cp "$list" "$out/sources.txt"
(cd "$out" && sha256sum -- "$tag.tar" sources.txt > SHA256SUMS)
echo "sources: $out/$tag.tar, $(du -h "$out/$tag.tar" | cut -f1)"
