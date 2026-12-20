#!/usr/bin/env bash
# Builds the launcher inside the build image (build/Dockerfile), the same everywhere. build/rebuild.sh
# runs it; by hand only for debugging the build itself.
#
#   build.sh fetch < source.tar   the source (`git archive` of one commit) and its crates, into $WORK
#   build.sh build                the AppImage and the Windows installer into $WORK/out, offline (`docker run
#                                 --network none`); needs SOURCE_DATE_EPOCH (the source's time) and MF_BUILD
#                                 (the source tree's git id); MF_TRACK=internal with MF_INTERNAL_REPO (owner/name) and
#                                 MF_INTERNAL_PUBKEY (its updater key's public half) builds the internal track (testers'
#                                 builds), versioned <version>-dev.<SOURCE_DATE_EPOCH>
#
# Nothing from the host gets in: the source comes as a tar, the environment is this script's.
set -euo pipefail
umask 0022
export LC_ALL=C.UTF-8 TZ=UTC

WORK=${WORK:-/work}
export HOME=$WORK/home CARGO_HOME=$WORK/cargo
mkdir -p "$HOME" "$CARGO_HOME"

fail() {
    echo "build.sh: $*" >&2
    exit 1
}

fetch() {
    [[ ! -e $WORK/src ]] || fail "$WORK/src exists: a fresh volume each time"
    mkdir -p "$WORK/src"
    tar -x -C "$WORK/src" --no-same-owner
    cd "$WORK/src/src-tauri"
    cargo fetch --locked
}

# Where the build's own paths go in the binaries: nowhere (the source as relative paths, the crates as
# `<crate>-<version>/…`), else `/cargo/…`. The last matching rule wins, so the most specific comes last.
remap() {
    local flags="--remap-path-prefix=$CARGO_HOME=/cargo"
    for index in "$CARGO_HOME"/registry/src/*/; do
        flags+=" --remap-path-prefix=$index="
    done
    echo "$flags --remap-path-prefix=$WORK/src/="
}

# The AppImage's squashfs starts after the runtime's ELF section headers.
squashfs_offset() {
    readelf -h "$1" | awk -F: '
        /Start of section headers/ { start = $2 + 0 }
        /Size of section headers/ { size = $2 + 0 }
        /Number of section headers/ { count = $2 + 0 }
        END { print start + size * count }'
}

# What a public build must never hold: the build's own paths; a date of its own (every file's is a package's, at
# the latest the snapshot's, or the source's: SOURCE_DATE_EPOCH); xattrs (squashfs); a glibc newer than the
# players' (Ubuntu 24.04's; SteamOS's is newer).
check_appimage() {
    local appimage=$1 offset tree newest snapshot dated
    offset=$(squashfs_offset "$appimage")
    tree=$(mktemp -d)
    unsquashfs -q -n -o "$offset" -d "$tree/root" "$appimage" >/dev/null
    snapshot=$(sed -n 's/^snapshot \(....\)\(..\)\(..\)T\(..\)\(..\)\(..\)Z$/\1-\2-\3T\4:\5:\6Z/p' /etc/mf-build-inputs)
    dated=$(find "$tree/root" \( -newermt "$snapshot" ! -newermt "@$((SOURCE_DATE_EPOCH - 1))" \) \
        -o -newermt "@$SOURCE_DATE_EPOCH" | head -20)
    if [[ -n $dated ]]; then
        echo "$dated" >&2
        fail "dates in the AppImage from neither the packages nor the source"
    fi
    local paths
    paths=$(strings -n 6 "$tree/root/usr/bin/mellow-fellows-launcher" |
        grep -F -e "$WORK/" -e /opt/rustup -e /opt/cargo -e /opt/build -e /opt/xwin -e /opt/tauri-tools -e /home/build || true)
    if [[ -n $paths ]]; then
        sort -u <<< "$paths" | head -40 >&2
        fail "build paths in the launcher's binary"
    fi
    unsquashfs -s -o "$offset" "$appimage" | grep -q '^Number of xattr ids 0$' || fail "xattrs in the AppImage"
    newest=$(find "$tree/root" -type f -exec sh -c 'file -b "$1" | grep -q "^ELF" && objdump -T "$1"' _ {} \; 2>/dev/null |
        grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)
    [[ $(printf '%s\n' "$newest" GLIBC_2.39 | sort -V | tail -1) == GLIBC_2.39 ]] || fail "needs $newest, more than 2.39"
    echo "build.sh: newest glibc needed: $newest"
    rm -rf "$tree"
}

# The Windows build's tools: Rust's own lld as the linker, Microsoft's CRT and SDK as the image placed them
# (xwin), clang-cl, llvm-lib and llvm-rc for the C parts and the resources (cc and embed-resource read these).
windows_env() {
    local xwin=/opt/xwin
    export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld
    export LIB="$xwin/crt/lib/x86_64;$xwin/sdk/lib/um/x86_64;$xwin/sdk/lib/ucrt/x86_64"
    export INCLUDE="$xwin/crt/include;$xwin/sdk/include/ucrt;$xwin/sdk/include/um;$xwin/sdk/include/shared"
    export CC_x86_64_pc_windows_msvc=clang-cl AR_x86_64_pc_windows_msvc=llvm-lib RC_x86_64_pc_windows_msvc=llvm-rc
    export CFLAGS_x86_64_pc_windows_msvc="/imsvc $xwin/crt/include /imsvc $xwin/sdk/include/ucrt /imsvc $xwin/sdk/include/um /imsvc $xwin/sdk/include/shared"
}

# The installer's launcher exe (7-Zip takes NSIS installers apart): no build paths, no PDB.
check_installer() {
    local installer=$1 tree exe paths
    tree=$(mktemp -d)
    7z x -y -o"$tree" "$installer" >/dev/null
    exe=$(find "$tree" -name mellow-fellows-launcher.exe | head -1)
    [[ -n $exe ]] || fail "no mellow-fellows-launcher.exe in the installer"
    paths=$(strings -n 6 "$exe" |
        grep -F -e "$WORK/" -e /opt/rustup -e /opt/cargo -e /opt/xwin -e /usr/lib/llvm -e .pdb || true)
    if [[ -n $paths ]]; then
        sort -u <<< "$paths" | head -40 >&2
        fail "build paths or a PDB in the Windows exe"
    fi
    rm -rf "$tree"
}

build() {
    [[ ${SOURCE_DATE_EPOCH:-} =~ ^[0-9]+$ ]] || fail "SOURCE_DATE_EPOCH: the source's time, in seconds"
    [[ ${MF_BUILD:-} =~ ^[0-9a-f]{40}$ ]] || fail "MF_BUILD: the source tree's git id"
    export SOURCE_DATE_EPOCH MF_BUILD CARGO_NET_OFFLINE=true
    # The track: the public one as the source says; an internal one with its own version, the repository it
    # updates from and that repository's updater key, all baked in (the same for every rebuild of the commit).
    local version config=()
    version=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' "$WORK/src/src-tauri/tauri.conf.json")
    [[ -n $version ]] || fail "no version in tauri.conf.json"
    case ${MF_TRACK:=public} in
        public) unset MF_INTERNAL_REPO MF_INTERNAL_PUBKEY ;;
        internal)
            [[ ${MF_INTERNAL_REPO:-} =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || fail "MF_INTERNAL_REPO: owner/name"
            [[ ${MF_INTERNAL_PUBKEY:-} =~ ^[A-Za-z0-9+/]{40,}={0,2}$ ]] ||
                fail "MF_INTERNAL_PUBKEY: the internal updater key's public half (base64)"
            # Never the public track's key (tauri.conf.json's): an internal build must not update public launchers.
            grep -qF "\"pubkey\": \"$MF_INTERNAL_PUBKEY\"" "$WORK/src/src-tauri/tauri.conf.json" &&
                fail "MF_INTERNAL_PUBKEY is the public track's key"
            version=$version-dev.$SOURCE_DATE_EPOCH
            config=(--config "{\"version\":\"$version\",\"plugins\":{\"updater\":{\"pubkey\":\"$MF_INTERNAL_PUBKEY\"}}}")
            export MF_INTERNAL_REPO ;;
        *) fail "MF_TRACK: public or internal" ;;
    esac
    export MF_TRACK
    echo "build.sh: $MF_TRACK track, version $version"
    RUSTFLAGS=$(remap)
    export RUSTFLAGS
    # The AppImage tools as the image placed them (pinned, checked), in a copy the bundler may write to (it
    # patches linuxdeploy and rewrites its scripts there); the AppImage runtime by its file, never a download.
    mkdir -p "$WORK/cache"
    cp -a /opt/tauri-tools "$WORK/cache/tauri"
    export XDG_CACHE_HOME=$WORK/cache LDAI_RUNTIME_FILE=/opt/appimage-runtime/runtime-x86_64

    cd "$WORK/src/src-tauri"
    cargo tauri build --no-sign "${config[@]}" --target x86_64-unknown-linux-gnu --bundles appimage -- --frozen
    (windows_env && cargo tauri build --no-sign "${config[@]}" --target x86_64-pc-windows-msvc --bundles nsis -- --frozen)

    local out=$WORK/out
    rm -rf "$out"
    mkdir -p "$out"
    # Under plain names (the bundler's carry the product name's spaces, which GitHub turns into dots), so a
    # release's files and SHA256SUMS name them as they are downloaded.
    cp target/x86_64-unknown-linux-gnu/release/bundle/appimage/*.AppImage \
        "$out/mellow-fellows-launcher_${version}_amd64.AppImage"
    cp target/x86_64-pc-windows-msvc/release/bundle/nsis/*-setup.exe "$out/mellow-fellows-launcher_${version}_x64-setup.exe"
    check_appimage "$out"/*.AppImage
    check_installer "$out"/*-setup.exe
    cp /etc/mf-build-inputs "$out/build-inputs.txt"
    echo "$version" > "$out/version.txt"
    (cd "$out" && sha256sum -- *.AppImage *-setup.exe > SHA256SUMS && cat SHA256SUMS)
}

case ${1:-} in
    fetch) fetch ;;
    build) build ;;
    *) fail "usage: build.sh fetch|build" ;;
esac
