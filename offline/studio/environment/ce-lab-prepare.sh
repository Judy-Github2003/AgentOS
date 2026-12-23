#!/bin/bash
# Embedded by Studio. Windows supplies its lab directory and calls prepare_ce_lab.
# Only stock Debian libraries and fonts are downloaded. No CE code or installation.
set -euo pipefail
export PATH=/usr/bin:/bin LC_ALL=C
umask 077
[[ ${WSL_DISTRO_NAME:-} == AgentOS-Research-025 && $# == 0 && $EUID == 65534 ]] || exit 64
readonly deps_name=ce-debian-1.3.1-amd64.tar
readonly deps_sha=0a193ec3a7213d868ea672505ed8eb89747a9f24e2ddc6d136bbeef1e9d6339b

finish() {
    printf 'ce-deps\t%s\t%s\n' "$1" "$2"
    exit 0
}

prepare_ce_lab() {
    [[ $# == 0 && -n ${lab_windows:-} ]] || exit 64
    local lab dest
    lab=$(wslpath -u "$lab_windows") || finish probe_unavailable '无法转换本机研究目录'
    [[ "$lab" == /mnt/*/AgentOS-Discovery-Lab && -d "$lab" ]] ||
        finish probe_unavailable '请先准备 AgentOS 研究目录'
    dest="$lab/ce-027/assets"
    [[ ! -L "$lab/ce-027" && ! -L "$dest" && ! -L "$dest/$deps_name" ]] ||
        finish check_failed '依赖目录或文件是符号链接，已停止'
    if [[ -e "$dest/$deps_name" ]]; then
        if [[ -f "$dest/$deps_name" ]] && printf '%s  %s\n' "$deps_sha" "$dest/$deps_name" | sha256sum -c --status -; then
            finish ready '本地 37 个 Debian 依赖包已通过校验，无需下载'
        fi
        finish check_failed '现有依赖文件校验失败，已保留原文件'
    fi
    for cmd in curl sha256sum tar timeout xargs; do
        command -v "$cmd" >/dev/null || finish probe_unavailable "缺少 $cmd，无法下载依赖"
    done
    mkdir -p -- "$dest" || finish permission_required '无法创建本机依赖目录'
    stage=''
    scratch=$(mktemp -d /tmp/agentos-ce-deps.XXXXXXXX) || finish check_failed '无法创建临时目录'
    trap '[[ -z ${stage:-} ]] || rm -f -- "$stage"; rm -rf -- "$scratch"' EXIT
    cd -- "$scratch"
    # Locked using Debian's archive keyring, trixie main and bookworm main (libcapstone4).
    # The versioned pool objects and the resulting deterministic tar are both pinned.
    cat > lock <<'CE_DEPS'
86635b3d25b3655fc11cb3ecc3af59f0bf19643b02b94f2de48bd10253cdba12 pool/main/f/fonts-dejavu/fonts-dejavu-core_2.37-8_all.deb
66bc1be2bffaa14efd2633d357ebb8672096aab63bcd38fc12e7b37183d956c9 pool/main/libb/libb2/libb2-1_0.98.1-1.1+b2_amd64.deb
41277f0388184f6e3b9fc02eda3184afbc999314b25b77ed75e8049428bdfe5e pool/main/c/capstone/libcapstone4_4.0.2-5_amd64.deb
9475c591b338b81859ee6d06bf2a9fbb01b52f184c235afa7f6e7f1652136e55 pool/main/c/curl/libcurl3t64-gnutls_8.14.1-2+deb13u7_amd64.deb
bbcb711daff7e104b5f80f9b05475b6142674bfe65518a36a56e96a91068a3f5 pool/main/d/dbus/libdbus-1-3_1.16.2-2_amd64.deb
bd43b8c185a78d108548b30da6a695aabb6644ce0dd266892da2d10cfe471067 pool/main/d/double-conversion/libdouble-conversion3_3.3.1-1_amd64.deb
2d92606f49cf79e23fb4ea67ab7702d52e016a671d32edc51482c4f1e3bade7c pool/main/d/duktape/libduktape207_2.7.0-2+b2_amd64.deb
6b41d3895b40eff429dd8013f0c13b6e26371a26491f414dbf66ba86c4c2c3f1 pool/main/e/elfutils/libdw1t64_0.192-4_amd64.deb
62e7bc8ccd47a60e55aad17f83d8d474310d782eb8589bbce2ab714c31712406 pool/main/libg/libglvnd/libegl1_1.7.0-1+b2_amd64.deb
94497b7e17b6f574a0605b380d454e20d3f01a9c63b70c2a2263f679d30053e1 pool/main/e/elfutils/libelf1t64_0.192-4_amd64.deb
feff874772cae904ae4d24e917b35664952bec4b4ae9100a4edda5a7fa746832 pool/main/e/expat/libexpat1_2.9.0-1~deb13u1_amd64.deb
7ae91ec59857cc8e375eb2bdd371a4a69daea38f7787d06d474a847867d852b1 pool/main/f/fontconfig/libfontconfig1_2.15.0-2.3_amd64.deb
b57a449c874f2cc126a48149daa27b8d1a8935fbf1609ccfe28ca1610d00ee29 pool/main/f/freetype/libfreetype6_2.13.3+dfsg-1+deb13u2_amd64.deb
e2baf92c57d1db1753e5781a61450d9a01e7833c7bd2dfe87776a6811c11ecc2 pool/main/g/glib2.0/libglib2.0-0t64_2.84.4-3~deb13u5_amd64.deb
887f74008166549ce9e100c906aa937e95d6e5ce1c8d86efe8c95fd953359b9c pool/main/libg/libglvnd/libglvnd0_1.7.0-1+b2_amd64.deb
2721fdca0fe3bd963cb39482eabc253af52b88f4a7f6dbb69e475549daf5af3b pool/main/libg/libglvnd/libglx0_1.7.0-1+b2_amd64.deb
1769ba3ed3c1fc75b7fbe02678e32aa24391205813eceef4e1e3500015d12ee3 pool/main/g/graphite2/libgraphite2-3_1.3.14-2+deb13u1_amd64.deb
932165b933e5eb633293afe984a983ebe89cb27c923ce7208626f1da6c0c7941 pool/main/h/harfbuzz/libharfbuzz0b_10.2.0-1+deb13u1_amd64.deb
c1bf762996de9ecba9b9d871e4928a8090f023a3e9e7fa3240b3d90f892a01dc pool/main/i/icu/libicu76_76.1-4_amd64.deb
0bd88d7ce2bda0626836267c02beb1ddf89e99eae26bd5c717ce5601faa075a9 pool/main/m/md4c/libmd4c0_0.5.2-2+b1_amd64.deb
627eec81ebbd48c4e6091f5cd9dc5070b792b7075000eed60ab08c7daa961caf pool/main/n/ngtcp2/libngtcp2-16_1.11.0-1+deb13u1_amd64.deb
2a7f109c0c4db6a800e4661c5e5e34e1f1f83c8162482276183d1ada9da7c96c pool/main/n/ngtcp2/libngtcp2-crypto-gnutls8_1.11.0-1+deb13u1_amd64.deb
50ea65a1141cbf6b02e41492963656ad0ba71d257cc4066ee9756bca7a6c1ac3 pool/main/libg/libglvnd/libopengl0_1.7.0-1+b2_amd64.deb
e25b12fcd1f62185962a81499388fb9c25a7614b9513b6017489275bc7011a51 pool/main/p/pcre2/libpcre2-16-0_10.46-1~deb13u3_amd64.deb
0f8034d1c2547760430c81e8d87e5d6acd533a3493c80cf76dbecd0343b6773c pool/main/libp/libpng1.6/libpng16-16t64_1.6.48-1+deb13u6_amd64.deb
794a8526989464cb17f1dec9dab921f0e5afb82bcc665e938fac925be47698eb pool/main/libp/libproxy/libproxy1v5_0.5.9-1_amd64.deb
c7691937813e6cdf712aa98013bcac9d414f6fdeaea041ff53de5f8ae9b58e10 pool/main/q/qt6-base/libqt6core6t64_6.8.2+dfsg-9+deb13u2_amd64.deb
ea2b6563e4e3f6c8c2838453cb2e0e70933e5e08fde6b8dc5ca7cefad9c80764 pool/main/q/qt6-base/libqt6dbus6_6.8.2+dfsg-9+deb13u2_amd64.deb
a39717b874f7b71c69f27199299dc09d5f47b809af3064cf067e5e443b5d011b pool/main/q/qt6-base/libqt6gui6_6.8.2+dfsg-9+deb13u2_amd64.deb
394b3645254a9c2a4a24957d5cf32e3e6aab66c15a6f2cc9aa2298622bbd2f61 pool/main/q/qt6-base/libqt6network6_6.8.2+dfsg-9+deb13u2_amd64.deb
f61ccd0c809a665a6061c6a28d265965e8712e616599a81e50699ff8394afeea pool/main/q/qt6-base/libqt6widgets6_6.8.2+dfsg-9+deb13u2_amd64.deb
b5a3fd3bf8c8fd0364bfb9bea00dcba7fc301229bd02dded084632d31f5b0fb3 pool/main/libx/libx11/libx11-6_1.8.12-1_amd64.deb
689a9f0e0ba3e2c65431f864871e303ee904de69dd28abfc462663fae030227f pool/main/libx/libxau/libxau6_1.0.11-1_amd64.deb
5c222a72d11b866447da31693254f738430726e3e065a384e82687b2fd2f978b pool/main/libx/libxcb/libxcb1_1.17.0-2+b1_amd64.deb
0740dc760916b2008b45417a42a8fd7dd5de370fb57d31373f15034cda8acf0b pool/main/libx/libxdmcp/libxdmcp6_1.1.5-1_amd64.deb
f75ee544f55acc6a271debfab3ea4ae0458afc89d81cfe1a71137e07d4895b86 pool/main/libx/libxkbcommon/libxkbcommon0_1.7.0-2_amd64.deb
889a9ad2ab513fe26b317ac22959b1c372e090e79d165858fba4b036b6278f5e pool/main/q/qt6-base/qt6-qpa-plugins_6.8.2+dfsg-9+deb13u2_amd64.deb
CE_DEPS
    if ! timeout -k 2s 145s xargs -n2 -P4 bash --noprofile --norc -c '
        set -eu
        file=${2##*/}
        curl -q --proto =https --fail --silent --connect-timeout 10 --max-time 55 --retry 1 \
            --max-filesize 15000000 "https://deb.debian.org/debian/$2" -o "$file"
        printf "%s  %s\n" "$1" "$file" | sha256sum -c --status -
    ' - < lock; then
        finish check_failed 'Debian 依赖下载或单包校验失败，请检查网络和固定版本可用性'
    fi
    tar --format=gnu --mtime=@0 --owner=0 --group=0 --mode=0644 --numeric-owner -cf bundle.tar -- *.deb &&
        printf '%s  bundle.tar\n' "$deps_sha" | sha256sum -c --status - ||
        finish check_failed '依赖包归档校验失败，未保存'
    stage=$(mktemp "$dest/.ce-deps.XXXXXXXX") || finish permission_required '无法暂存依赖'
    # A hard link on the same volume publishes only a fully verified file, never overwriting a prior one.
    cp -- bundle.tar "$stage" &&
        printf '%s  %s\n' "$deps_sha" "$stage" | sha256sum -c --status - &&
        ln -T -- "$stage" "$dest/$deps_name" ||
        finish check_failed '无法安全保存依赖，已有同名文件会保留'
    finish ready '已下载并校验 37 个 Debian 依赖包，未改动系统安装'
}
