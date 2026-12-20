#!/usr/bin/env bash
# Compares two builds of one commit (build/rebuild.sh's out dirs): the same files, byte for byte, from the same
# build environment. Exits 1 when they differ, after saying where: the AppImage's files listed and compared
# (taken apart in the build image, never run), the installer's likewise.
#
#   build/compare.sh <out a> <out b> [build image]
set -euo pipefail

a=${1:?usage: build/compare.sh <out a> <out b> [build image]}
b=${2:?usage: build/compare.sh <out a> <out b> [build image]}
image=${3:-}

status=0
if ! diff -u "$a/build-inputs.txt" "$b/build-inputs.txt"; then
    echo "compare: the build environments differ" >&2
    status=1
fi
if diff -u "$a/SHA256SUMS" "$b/SHA256SUMS"; then
    [[ $status == 0 ]] && echo "compare: identical" && cat "$a/SHA256SUMS"
    exit "$status"
fi
echo "compare: the builds differ" >&2
[[ -n $image ]] || { echo "compare: give the build image to see where" >&2; exit 1; }

# Each differing file taken apart in the build image: the AppImage's squashfs (after its runtime's ELF section
# headers), the installer with 7-Zip; then their listings and the files that differ.
while read -r _ name; do
    cmp -s "$a/$name" "$b/$name" && continue
    echo "compare: $name differs from byte $(cmp -l -- "$a/$name" "$b/$name" | head -n1 | awk '{print $1}')" >&2
    docker run --rm --network none -v "$(realpath "$a"):/a:ro" -v "$(realpath "$b"):/b:ro" "$image" bash -c '
        set -euo pipefail
        unpack() {
            case $1 in
                *.AppImage)
                    offset=$(readelf -h "$1" | awk -F: "/Start of section headers/ { s = \$2 + 0 }
                        /Size of section headers/ { z = \$2 + 0 } /Number of section headers/ { n = \$2 + 0 }
                        END { print s + z * n }")
                    unsquashfs -q -n -o "$offset" -d "$2" "$1" >/dev/null ;;
                *.exe) 7z x -y -o"$2" "$1" >/dev/null ;;
            esac
        }
        unpack "/a/$1" /tmp/a
        unpack "/b/$1" /tmp/b
        diff <(cd /tmp/a && find . -printf "%M %s %p\n" | sort -k3) <(cd /tmp/b && find . -printf "%M %s %p\n" | sort -k3) || true
        diff -rq /tmp/a /tmp/b || true
    ' _ "$name" >&2
done < "$a/SHA256SUMS"
exit 1
