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

# What a public build must never hold: the build's own paths; a date other than the source's (SOURCE_DATE_EPOCH); xattrs (squashfs); a glibc newer than the
# players' (Ubuntu 24.04's; SteamOS's is newer).
check_appimage() {
    local appimage=$1 offset tree newest dated lost
    offset=$(squashfs_offset "$appimage")
    tree=$(mktemp -d)
    unsquashfs -q -n -o "$offset" -d "$tree/root" "$appimage" >/dev/null
    dated=$(find "$tree/root" \( -newermt "@$SOURCE_DATE_EPOCH" -o ! -newermt "@$((SOURCE_DATE_EPOCH - 1))" \) | head -20)
    if [[ -n $dated ]]; then
        echo "$dated" >&2
        fail "dates in the AppImage other than the source's"
    fi
    local paths
    paths=$(strings -n 6 "$tree/root/usr/bin/mellow-fellows-launcher" |
        grep -F -e "$WORK/" -e /opt/rustup -e /opt/cargo -e /opt/build -e /opt/xwin -e /home/build || true)
    if [[ -n $paths ]]; then
        sort -u <<< "$paths" | head -40 >&2
        fail "build paths in the launcher's binary"
    fi
    unsquashfs -s -o "$offset" "$appimage" | grep -q '^Xattrs are not stored$' || fail "xattrs in the AppImage"
    newest=$(find "$tree/root" -type f -exec sh -c 'file -b "$1" | grep -q "^ELF" && objdump -T "$1"' _ {} \; 2>/dev/null |
        grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)
    # Nothing it needs beyond what's in it and what every desktop has.
    lost=$(find "$tree/root" -type f -exec objdump -p {} \; 2>/dev/null | awk '$1 == "NEEDED" { print $2 }' | sort -u |
        grep -v -x -e 'lib[cm]\.so\.6' -e 'ld-linux-x86-64\.so\.2' -e 'libgcc_s\.so\.1' -e 'libxcb\.so\.1' |
        while read -r lib; do [[ -e $tree/root/usr/lib/$lib ]] || echo "$lib"; done)
    [[ -z $lost ]] || fail "the AppImage needs libraries it doesn't carry: $lost"
    [[ $(printf '%s\n' "$newest" GLIBC_2.39 | sort -V | tail -1) == GLIBC_2.39 ]] || fail "needs $newest, more than 2.39"
    echo "build.sh: newest glibc needed: $newest"
    rm -rf "$tree"
}

# The AppImage: the runtime, then a squashfs with the launcher, its desktop entry and icons, the notices, and the
# libraries a desktop may lack (the rest every one has: libc, libgcc_s, libxcb; the graphics drivers' are the player's).
# The launcher finds them beside itself (src-tauri/build.rs), so it's started directly, no script before it.
pack_appimage() {
    local binary=$1 out=$2 dir=$WORK/appdir id=eu.mellow-fellows.launcher size lib icons=$WORK/src/src-tauri/icons
    rm -rf "$dir"
    install -D -m 0755 "$binary" "$dir/usr/bin/mellow-fellows-launcher"
    for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
        install -D -m 0644 "/usr/lib/x86_64-linux-gnu/$lib" "$dir/usr/lib/$lib"
    done
    install -D -m 0644 "$WORK/src/THIRD-PARTY-NOTICES.txt" "$dir/usr/share/doc/mellow-fellows-launcher/THIRD-PARTY-NOTICES.txt"
    for size in 32x32 128x128; do
        install -D -m 0644 "$icons/$size.png" "$dir/usr/share/icons/hicolor/$size/apps/$id.png"
    done
    install -D -m 0644 "$icons/128x128@2x.png" "$dir/usr/share/icons/hicolor/256x256/apps/$id.png"
    mkdir -p "$dir/usr/share/applications"
    cat > "$dir/usr/share/applications/$id.desktop" << EOF
[Desktop Entry]
Type=Application
Name=Mellow Fellows Launcher
Comment=Installs, updates and repairs the Mellow Fellows' mods
Exec=mellow-fellows-launcher
Icon=$id
Terminal=false
Categories=Game;Utility;
StartupWMClass=$id
EOF
    ln -s "usr/share/applications/$id.desktop" "$dir/$id.desktop"
    ln -s "usr/share/icons/hicolor/256x256/apps/$id.png" "$dir/$id.png"
    ln -s "$id.png" "$dir/.DirIcon"
    ln -s usr/bin/mellow-fellows-launcher "$dir/AppRun"
    find "$dir" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
    mksquashfs "$dir" "$WORK/appimage.squashfs" -noappend -root-owned -no-xattrs -comp zstd -Xcompression-level 19 \
        -b 256K -no-progress -quiet
    cat /opt/appimage-runtime/runtime-x86_64 "$WORK/appimage.squashfs" > "$out"
    chmod 0755 "$out"
}

# The Windows build's tools: Rust's own lld as the linker, Microsoft's CRT and SDK as the image placed them
# (xwin), clang-cl, llvm-lib and llvm-rc for the C parts and the resources (cc and embed-resource read these).
windows_env() {
    local xwin=/opt/xwin
    export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld
    export LIB="$xwin/crt/lib/x86_64;$xwin/sdk/lib/um/x86_64;$xwin/sdk/lib/ucrt/x86_64"
    export INCLUDE="$xwin/crt/include;$xwin/sdk/include/ucrt;$xwin/sdk/include/um;$xwin/sdk/include/shared"
    export CC_x86_64_pc_windows_msvc=clang-cl CXX_x86_64_pc_windows_msvc=clang-cl
    export AR_x86_64_pc_windows_msvc=llvm-lib RC_x86_64_pc_windows_msvc=llvm-rc
    export CFLAGS_x86_64_pc_windows_msvc="/imsvc $xwin/crt/include /imsvc $xwin/sdk/include/ucrt /imsvc $xwin/sdk/include/um /imsvc $xwin/sdk/include/shared"
    export CXXFLAGS_x86_64_pc_windows_msvc=$CFLAGS_x86_64_pc_windows_msvc
}

# The installer's launcher exe (7-Zip takes NSIS installers apart): no build paths, no PDB, the source's date.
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
    # The PE header's date: 8 bytes after the header, whose place is at 0x3c.
    local header date
    header=$(od -An -tu4 -j60 -N4 "$exe")
    date=$(od -An -tu4 -j$((header + 8)) -N4 "$exe")
    ((date == SOURCE_DATE_EPOCH)) || fail "the Windows exe is dated $((date)), not $SOURCE_DATE_EPOCH"
    rm -rf "$tree"
}

build() {
    [[ ${SOURCE_DATE_EPOCH:-} =~ ^[0-9]+$ ]] || fail "SOURCE_DATE_EPOCH: the source's time, in seconds"
    [[ ${MF_BUILD:-} =~ ^[0-9a-f]{40}$ ]] || fail "MF_BUILD: the source tree's git id"
    export SOURCE_DATE_EPOCH MF_BUILD CARGO_NET_OFFLINE=true
    # The track: the public one as the source says; an internal one with its own version, the repository it
    # updates from and that repository's updater key, all baked in (the same for every rebuild of the commit).
    local version numbers hlsl
    version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$WORK/src/src-tauri/Cargo.toml" | head -1)
    [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || fail "no version in Cargo.toml"
    numbers=${version%%-*}.0
    case ${MF_TRACK:=public} in
        public) unset MF_INTERNAL_REPO MF_INTERNAL_PUBKEY ;;
        internal)
            [[ ${MF_INTERNAL_REPO:-} =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || fail "MF_INTERNAL_REPO: owner/name"
            [[ ${MF_INTERNAL_PUBKEY:-} =~ ^[A-Za-z0-9+/]{40,}={0,2}$ ]] ||
                fail "MF_INTERNAL_PUBKEY: the internal updater key's public half (base64)"
            # Never the public track's key: an internal build must not update public launchers.
            grep -qF "$MF_INTERNAL_PUBKEY" "$WORK/src/src-tauri/updater-key.pub" &&
                fail "MF_INTERNAL_PUBKEY is the public track's key"
            version=$version-dev.$SOURCE_DATE_EPOCH
            export MF_INTERNAL_REPO MF_INTERNAL_PUBKEY ;;
        *) fail "MF_TRACK: public or internal" ;;
    esac
    export MF_TRACK MF_VERSION=$version
    echo "build.sh: $MF_TRACK track, version $version"
    RUSTFLAGS=$(remap)
    export RUSTFLAGS
    # One crate (const-random, for hash tables' keys) makes up a random number per build unless it's given a seed.
    export CONST_RANDOM_SEED=mellow-fellows
    # GPUI's Windows shaders, compiled by Microsoft's compiler (build/shaders/README.md): from this very source.
    export GPUI_SHADERS_DIR=$WORK/src/build/shaders
    hlsl=$(cat "$CARGO_HOME"/registry/src/*/gpui_renderer_d3d11-*/src/shaders.hlsl | sha256sum | cut -d' ' -f1)
    [[ $hlsl == "$(cat "$GPUI_SHADERS_DIR/shaders.hlsl.sha256")" ]] || fail "build/shaders is from another shaders.hlsl"

    cd "$WORK/src/src-tauri"
    # FreeType, part of GPUI's font crate, wants a C++ compiler: clang's, which the Windows build uses too.
    CXX_x86_64_unknown_linux_gnu=clang++ cargo build --release --frozen --target x86_64-unknown-linux-gnu
    (windows_env && cargo build --release --frozen --target x86_64-pc-windows-msvc)

    local out=$WORK/out
    rm -rf "$out"
    mkdir -p "$out"
    pack_appimage target/x86_64-unknown-linux-gnu/release/mellow-fellows-launcher \
        "$out/mellow-fellows-launcher_${version}_amd64.AppImage"
    makensis -V2 -WX -INPUTCHARSET UTF8 -DVERSION="$version" -DVERSION4="$numbers" \
        -DEXE="$PWD/target/x86_64-pc-windows-msvc/release/mellow-fellows-launcher.exe" \
        -DNOTICES="$WORK/src/THIRD-PARTY-NOTICES.txt" -DICON="$PWD/icons/icon.ico" \
        -DOUTFILE="$out/mellow-fellows-launcher_${version}_x64-setup.exe" "$WORK/src/build/installer.nsi"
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
