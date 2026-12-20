# The launcher's build environment: the same for CI and anyone rebuilding a release.
# - Ubuntu 24.04 pinned by digest; its packages from Ubuntu's snapshot service at one moment, checked against
#   build/packages.lock;
# - Rust as rust-toolchain.toml pins it, its manifest by hash; the Tauri CLI at one version, from its own
#   Cargo.lock;
# - every other file by its hash (build/fetch.sh), Microsoft's CRT/SDK from a saved channel file.
# Never published: it carries Microsoft's CRT/SDK files, so whoever builds with it builds the image themselves.
#
#   docker build -f build/Dockerfile -t mf-launcher-build .
#
# The context is the repository; .dockerignore lets in only build/ and rust-toolchain.toml.

# Moving these forward (before a release: WebKitGTK's fixes come with the snapshot) means a new packages.lock.
ARG BASE=ubuntu:noble-20261024.1@sha256:fe81560990fae86dc4743202b2cb4d3df98d0bcf949173cecef15ce1127ef852
ARG SNAPSHOT=20261028T000000Z

FROM ${BASE} AS base
ARG SNAPSHOT
ENV DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8 TZ=UTC

# apt reads only the snapshot. Its https needs CA certificates, which the base image lacks: they come from the
# snapshot first without checking the certificate (the signed InRelease still checks every package), then
# everything with it. Without them `apt-get update` would fail over to nothing and still exit 0, so the lists
# are checked to come from the snapshot only. Last, everything the install wrote under /usr gets the snapshot's
# time instead of the image build's: the AppImage copies some of those folders with their dates (the GTK plugin),
# and an image built another day must give the same bytes.
RUN set -eu; \
    rm -f /etc/apt/sources.list /etc/apt/sources.list.d/*; \
    printf '%s\n' 'Types: deb' "URIs: https://snapshot.ubuntu.com/ubuntu/${SNAPSHOT}/" \
        'Suites: noble noble-updates noble-security' 'Components: main universe' \
        'Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg' > /etc/apt/sources.list.d/snapshot.sources; \
    apt-get -o Acquire::https::Verify-Peer=false update; \
    apt-get -o Acquire::https::Verify-Peer=false install -y --no-install-recommends ca-certificates; \
    rm -rf /var/lib/apt/lists/*; \
    apt-get update; \
    if ls /var/lib/apt/lists | grep -v -e '^snapshot\.ubuntu\.com_' -e '^lock$' -e '^partial$' -e '^auxfiles$'; then \
        echo 'apt lists from somewhere other than the snapshot' >&2; exit 1; \
    fi; \
    apt-get install -y --no-install-recommends \
        libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libsoup-3.0-dev \
        dpkg-dev gcc libc6-dev pkgconf file curl \
        clang-tools-18 llvm-18 squashfs-tools 7zip; \
    rm -rf /var/lib/apt/lists/*; \
    # What the AppImage's GTK plugin would bundle but the launcher never uses, and whose licenses would ask more of
    # us (see the third-party notices): the TIFF image loader (it pulls in libtiff and the GPL-only
    # libjbig), the CUPS print backend (libcups, avahi, colord; the launcher doesn't print) and the GObject
    # introspection typelibs (nothing uses them). The plugin bundles what's there and writes its loaders.cache itself.
    rm /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/libpixbufloader-tiff.so \
        /usr/lib/x86_64-linux-gnu/gtk-3.0/3.0.0/printbackends/libprintbackend-cups.so \
        /usr/lib/x86_64-linux-gnu/girepository-1.0/*.typelib; \
    at=$(echo "${SNAPSHOT}" | sed -E 's/^(....)(..)(..)T(..)(..)(..)Z$/\1-\2-\3T\4:\5:\6Z/'); \
    find /usr -xdev -newermt "$at" -exec touch -h -d "$at" {} +

COPY build/fetch.sh /usr/local/bin/mf-fetch
# clang-cl, llvm-lib and llvm-rc for the Windows build's C parts and resources (noble has clang-cl only here).
ENV PATH=/opt/cargo/bin:/usr/lib/llvm-18/bin:$PATH \
    RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo

# Rust: rustup-init by its hash, then the toolchain rust-toolchain.toml names (both targets), nothing installed
# later on demand. rustup checks every component against the release's manifest, and the manifest only against a
# hash from the same server: the manifest is pinned here (checked before the install, and rustup's own record of
# the one it used after). A new `channel` in rust-toolchain.toml means a new RUST_MANIFEST_SHA256.
ARG RUSTUP_VERSION=1.29.2
ARG RUSTUP_SHA256=5be191e8c70a5007074254cb74d78dbfdd25cd5a61c27de7b8e5410122ec24f4
ARG RUST_MANIFEST_SHA256=fb152be80975c194aa5fc684b2aec3a6e14e2b855efe2faa4e5f8ae6e590f463
COPY rust-toolchain.toml /opt/toolchain/rust-toolchain.toml
RUN set -eu; \
    cd /tmp; \
    mf-fetch rustup-init "${RUSTUP_SHA256}" \
        "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init"; \
    channel=$(sed -n 's/^channel = "\(.*\)"$/\1/p' /opt/toolchain/rust-toolchain.toml); \
    mf-fetch "channel-rust-${channel}.toml" "${RUST_MANIFEST_SHA256}" \
        "https://static.rust-lang.org/dist/channel-rust-${channel}.toml"; \
    chmod +x rustup-init; \
    ./rustup-init -y --no-modify-path --profile minimal --default-toolchain none; \
    rm rustup-init "channel-rust-${channel}.toml"; \
    cd /opt/toolchain && rustup toolchain install && rustc -vV; \
    if [ "$(cat /opt/rustup/update-hashes/*)" != "$(printf %.20s "${RUST_MANIFEST_SHA256}")" ]; then \
        echo "the Rust toolchain isn't the pinned one" >&2; exit 1; \
    fi

# The Tauri CLI at the version the project uses; its Cargo.lock pins tauri-bundler (which decides the AppImage
# and NSIS tools the later stages place). The crates it was built from aren't kept.
ARG TAURI_CLI_VERSION=2.12.4
RUN set -eu; \
    cd /opt/toolchain && cargo install --locked tauri-cli --version "${TAURI_CLI_VERSION}"; \
    rm -rf /opt/cargo/registry /opt/cargo/git; \
    cargo tauri --version

ENV RUSTUP_AUTO_INSTALL=0

# ---------- The AppImage tools: what tauri-bundler 2.10.4 would download (unpinned), pinned by hash ----------
# Found there by name (linuxdeploy.rs: prepare_tools), so nothing is downloaded at build time. The plugin's
# `continuous` release changes every month: its tagged one instead (with SOURCE_DATE_EPOCH and LDAI_RUNTIME_FILE).
FROM base AS appimage-tools
RUN set -eu; \
    mkdir -p /opt/tauri-tools /opt/appimage-runtime; \
    cd /opt/tauri-tools; \
    mf-fetch AppRun-x86_64 f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f \
        https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64; \
    mf-fetch linuxdeploy-07333c6-x86_64.AppImage 36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62 \
        https://github.com/tauri-apps/binary-releases/releases/download/linuxdeploy-07333c6/linuxdeploy-x86_64.AppImage; \
    # The bundler zeroes these 3 bytes on every run (its AppImage's magic): done here, so the file never changes.
    dd if=/dev/zero bs=1 count=3 seek=8 conv=notrunc of=linuxdeploy-07333c6-x86_64.AppImage 2>/dev/null; \
    echo "bd9521cd5ff3ca351fecb78cd9b236a4e37b3621014ac05cac0c2d767ffa0474  linuxdeploy-07333c6-x86_64.AppImage" \
        | sha256sum -c -; \
    mf-fetch linuxdeploy-plugin-appimage.AppImage 992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3 \
        https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/1-alpha-20250213-1/linuxdeploy-plugin-appimage-x86_64.AppImage; \
    chmod 0755 *; \
    cd /opt/appimage-runtime; \
    mf-fetch runtime-x86_64 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
        https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64; \
    chmod 0755 runtime-x86_64; \
    cd /opt && sha256sum tauri-tools/* appimage-runtime/* > /opt/appimage-tools.sha256

# ---------- Microsoft's CRT and SDK for the Windows build, through xwin ----------
# Microsoft's terms (accepted with --accept-license) forbid passing these files on: this image is built wherever
# it's used and never published. xwin reads the Visual Studio channel file saved in build/ (17.14.44), not
# the live one, whose servicing updates replace the packages under the same names; the splatted tree is checked
# by its hash (files and links). A new channel file means a new XWIN_TREE.
FROM base AS xwin
ARG XWIN_VERSION=0.10.0
ARG XWIN_SHA256=d870eb4b2f390878af6da1ccd3cf321d22fcb72720984853b4be732ae597fc88
ARG VS_CHANNEL=vs-channel-17.14.44.json
ARG VS_CHANNEL_SHA256=b300b5af6b2056b64861c3bb0329fe3356e24cd2c4b45e9d78a9a7ec123b1ed6
ARG XWIN_TREE=1e8f801ad510ec0d466915c3895101d19bc0557f6992d6744ddbc9d8d9b3a384
COPY build/${VS_CHANNEL} /tmp/xwin/channel.json
RUN set -eu; \
    cd /tmp/xwin; \
    echo "${VS_CHANNEL_SHA256}  channel.json" | sha256sum -c -; \
    mf-fetch xwin.tar.gz "${XWIN_SHA256}" \
        "https://github.com/Jake-Shadle/xwin/releases/download/${XWIN_VERSION}/xwin-${XWIN_VERSION}-x86_64-unknown-linux-musl.tar.gz"; \
    tar -xzf xwin.tar.gz --strip-components=1; \
    ./xwin --accept-license --manifest channel.json --crt-version 14.44.17.14 --sdk-version 10.0.26100 \
        splat --output /opt/xwin; \
    cd /opt/xwin; \
    { find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum; find . -type l -printf '%p -> %l\n' | LC_ALL=C sort; } \
        | sha256sum | cut -d' ' -f1 > /opt/xwin.tree; \
    echo "xwin tree $(cat /opt/xwin.tree)"; \
    if [ "$(cat /opt/xwin.tree)" != "${XWIN_TREE}" ]; then \
        echo "the CRT/SDK files aren't the pinned ones" >&2; exit 1; \
    fi; \
    rm -rf /tmp/xwin

# ---------- NSIS for the Windows installer ----------
# tauri-bundler 2.10.4 on Linux runs `makensis` from PATH and checks its tools' NSIS folder for the official
# 3.13 zip (by NSIS.exe) and Tauri's plugin: makensis built here from the 3.13 source, into that folder (its
# stubs, plugins and includes from the zip), so nothing is downloaded at build time. VERSION is set, else it's
# the build's date.
FROM base AS nsis
RUN set -eu; \
    apt-get update; \
    apt-get install -y --no-install-recommends scons g++ zlib1g-dev bzip2; \
    mkdir /tmp/nsis && cd /tmp/nsis; \
    mf-fetch nsis-3.13.zip ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8 \
        https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip \
        "https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip"; \
    mf-fetch nsis-3.13-src.tar.bz2 a8ffe024602d46b6d766f9e1ce30c324ad2a24daeacd3efc2642d436a0c157ac \
        "https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13-src.tar.bz2"; \
    mf-fetch nsis_tauri_utils.dll 5ba143b5db4a87d32d6e7802e033330aae56cbceabe0d1e3ba41948385ad4709 \
        https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.5.3/nsis_tauri_utils.dll; \
    7z x -y nsis-3.13.zip >/dev/null; \
    mkdir -p /opt/tauri-tools; \
    mv nsis-3.13 /opt/tauri-tools/NSIS; \
    install -D -m 0644 nsis_tauri_utils.dll /opt/tauri-tools/NSIS/Plugins/x86-unicode/additional/nsis_tauri_utils.dll; \
    tar -xjf nsis-3.13-src.tar.bz2; \
    cd nsis-3.13-src; \
    scons SKIPSTUBS=all SKIPPLUGINS=all SKIPUTILS=all SKIPMISC=all NSIS_CONFIG_CONST_DATA_PATH=no \
        VERSION=3.13 VER_MAJOR=3 VER_MINOR=13 VER_REVISION=0 VER_BUILD=0 \
        PREFIX=/opt/tauri-tools/NSIS install-compiler; \
    # Where the zip has its Windows one: makensis finds its stubs, plugins and includes one folder up.
    mv /opt/tauri-tools/NSIS/makensis /opt/tauri-tools/NSIS/Bin/makensis; \
    /opt/tauri-tools/NSIS/Bin/makensis -VERSION; \
    rm -rf /tmp/nsis /var/lib/apt/lists/*

# ---------- The image builds run in ----------
FROM base
COPY --from=appimage-tools /opt/tauri-tools /opt/tauri-tools
COPY --from=appimage-tools /opt/appimage-runtime /opt/appimage-runtime
COPY --from=appimage-tools /opt/appimage-tools.sha256 /opt/build/tools.sha256
COPY --from=xwin /opt/xwin /opt/xwin
COPY --from=xwin /opt/xwin.tree /opt/build/xwin.tree
COPY --from=nsis /opt/tauri-tools/NSIS /opt/tauri-tools/NSIS
# Each stage's fetched files (build/fetch.sh); the stages started from base, so base's own are in each.
COPY --from=appimage-tools /opt/build/fetched.txt /opt/build/fetched-appimage-tools.txt
COPY --from=xwin /opt/build/fetched.txt /opt/build/fetched-xwin.txt
COPY --from=nsis /opt/build/fetched.txt /opt/build/fetched-nsis.txt
ENV PATH=/opt/tauri-tools/NSIS/Bin:$PATH

# What the image holds, for the record next to every build (build-inputs.txt, attached to each release): every
# input with its version or hash, the downloads with their addresses. Its packages must be exactly the locked ones
# (CHECK_LOCK=0 only to write a new packages.lock: build/packages.lock's first line says how).
ARG CHECK_LOCK=1
ARG BASE
ARG SNAPSHOT
ARG RUST_MANIFEST_SHA256
COPY build/packages.lock /opt/build/packages.lock
RUN set -eu; \
    dpkg-query -W -f '${Package}=${Version}\n' | LC_ALL=C sort > /opt/build/packages.now; \
    if [ "${CHECK_LOCK}" = 1 ]; then grep -v '^#' /opt/build/packages.lock | diff -u - /opt/build/packages.now; fi; \
    { \
        echo '# What this build was made with (build/Dockerfile at its commit pins all of it). The Rust crates are'; \
        echo "# Cargo.lock's, in the source. fetch: file, SHA-256, the addresses it's pinned to."; \
        echo "base ${BASE}"; \
        echo "snapshot ${SNAPSHOT}"; \
        cd /opt/toolchain && rustc -vV | sed 's/^/rustc /'; \
        echo "rust manifest ${RUST_MANIFEST_SHA256}"; \
        echo "cargo $(cargo -V)"; \
        echo "tauri-cli $(cargo tauri --version)"; \
        sed 's/^/tool /' /opt/build/tools.sha256; \
        echo "xwin 0.10.0 vs-channel 17.14.44 crt 14.44.17.14 sdk 10.0.26100 tree $(cat /opt/build/xwin.tree)"; \
        echo "makensis $(makensis -VERSION)"; \
        cat /opt/build/fetched*.txt | LC_ALL=C sort -u | sed 's/^/fetch /'; \
        sed 's/^/package /' /opt/build/packages.now; \
    } > /etc/mf-build-inputs

COPY build/build.sh /opt/build/build.sh

# Builds run as an ordinary user, in /work (a fresh volume each time: build/rebuild.sh).
RUN useradd --create-home --uid 10001 --shell /bin/bash build && install -d -o build -g build /work
USER build
WORKDIR /work
