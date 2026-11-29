#!/bin/bash
# Turns a built `windup` into the Linux packages.
#
#   sh packaging/linux/package.sh <version> <arch> <bin-dir> <out-dir>
#
#   version   0.1.0
#   arch      amd64 | arm64      (Debian's spelling; the others are derived)
#   bin-dir   the directory holding the release `windup`, and the ffmpeg,
#             LICENSE.txt and FFMPEG-SOURCE.txt that
#             tools/fetch-ffmpeg.sh linux64 <bin-dir> puts there
#
# Writes into <out-dir>:
#
#   windup_<v>_<arch>.deb                    Debian, Ubuntu, Mint, Pop!_OS
#   windup-<v>-1.<rpm-arch>.rpm              Fedora, openSUSE, RHEL
#   windup-bin-<v>-1-<arch>.pkg.tar.zst      Arch, CachyOS, EndeavourOS, Manjaro
#   Windup-<v>-<arch>.AppImage               anything else
#
# Laid out by hand with dpkg-deb, rpmbuild and makepkg rather than cargo-deb
# and friends, after Muster's packaging/linux/build-packages.sh: the trees are
# readable here, and the libraries that matter are dlopened, so no automatic
# dependency scan would find them (see DEPENDS). The Arch package is built in
# an archlinux container when makepkg is not on the machine, which is how the
# Ubuntu release runner makes it. Runnable on any Debian-ish box with the
# tools installed, not only in CI.

# The workflow runs every packager as `sh package.sh`; on Ubuntu that is dash.
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"

set -euo pipefail

if [ $# -lt 4 ]; then
    sed -n '2,16p' "$0" >&2
    exit 2
fi

version=$1
arch=$2
bindir=$3
outdir=$4

root=$(cd -- "$(dirname -- "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

mkdir -p "$outdir"
outdir=$(cd "$outdir" && pwd)
bindir=$(cd "$bindir" && pwd)
binary=$bindir/windup

case "$arch" in
    amd64) rpm_arch=x86_64;  pacman_arch=x86_64;  appimage_arch=x86_64  ;;
    arm64) rpm_arch=aarch64; pacman_arch=aarch64; appimage_arch=aarch64 ;;
    *) echo "unknown arch '$arch' (want amd64 or arm64)" >&2; exit 2 ;;
esac

[ -x "$binary" ] || { echo "no executable at '$binary'" >&2; exit 1; }
for f in ffmpeg LICENSE.txt FFMPEG-SOURCE.txt; do
    [ -f "$bindir/$f" ] || {
        echo "no $f in '$bindir': run tools/fetch-ffmpeg.sh linux64 '$bindir' first" >&2
        exit 1
    }
done

APP_ID=io.github.spillebulle.windup

# Linked, so in the ELF's NEEDED list: libxkbcommon (keyboard input on the
# popup) and libpipewire (recording on KDE
# and GNOME; Debian 13 and Ubuntu 24.04 name its package -0t64, older ones
# -0). Dlopened, so invisible to any
# scan: the Wayland and X11 client libraries winit opens, and the Vulkan
# loader wgpu opens. A package missing the dlopened ones would install
# cleanly and then fail to open a window.
# libxdo is not here and must not come back: enigo pastes on X11 through
# x11rb, which speaks the protocol itself, so nothing links it. Asking for
# libxdo.so.3 anyway made the .rpm uninstallable on Fedora 45, which ships
# libxdo.so.4, and blocked the whole house archive.
DEB_DEPENDS="libc6, libgcc-s1, libxkbcommon0, libpipewire-0.3-0t64 | libpipewire-0.3-0, libwayland-client0, libx11-6, libxcursor1, libxrandr2, libxi6, libvulkan1"
# By soname, not package name, so one .rpm installs on Fedora and openSUSE
# alike (they name the same libraries differently).
RPM_SONAMES="libxkbcommon.so.0 libpipewire-0.3.so.0 libwayland-client.so.0 libX11.so.6 libXcursor.so.1 libXrandr.so.2 libXi.so.6 libvulkan.so.1"
PACMAN_DEPENDS="'glibc' 'gcc-libs' 'libxkbcommon' 'libpipewire' 'wayland' 'libx11' 'libxcursor' 'libxrandr' 'libxi' 'vulkan-icd-loader'"

DESCRIPTION_SHORT="Clipboard history and plain-text paste behind a hotkey"

# The pointer rule (docs/packaging.md), and what every install, upgrade and
# removal runs so it applies to the devices already plugged in. Never fails
# the transaction: a container has no udev to reload.
UDEV_RULE=70-windup-pointer.rules
UDEV_RELOAD='command -v udevadm >/dev/null && { udevadm control --reload-rules; udevadm trigger --subsystem-match=input --action=change; } || true'

# --- the house archive (STYLE-GUIDE §18.2) ----------------------------------
#
# The .deb and .rpm carry the archive's public key and write its source on
# install, so a machine that installs one package from the release page
# upgrades Windup with everything else from then on. What each format does is
# Spillebulle/packages ENROLMENT.md, the same in every application: the shared
# files are written by scriptlets, never shipped (dpkg refuses a second package
# shipping a path another owns), created only when absent, never removed.
ARCHIVE_KEYRING=spillebulle-archive
ARCHIVE_BASE=https://spillebulle.github.io/packages
archive_key=$root/packaging/linux/$ARCHIVE_KEYRING.asc
if [ -f "$archive_key" ] && command -v gpg >/dev/null 2>&1; then
    gpg --dearmor <"$archive_key" >"$work/$ARCHIVE_KEYRING.gpg"
    echo "==> packages will enrol the machine in $ARCHIVE_BASE"
else
    archive_key=
    echo "!! no archive key or no gpg: these packages will not enrol the machine" >&2
fi

# --- the shared tree --------------------------------------------------------

stage_tree() {
    local prefix=$1
    install -Dm755 "$binary" "$prefix/bin/windup"
    # Windup looks for ffmpeg at <exe>/../lib/windup/ffmpeg. It is not on the
    # PATH on purpose: a bundled build with the encoders the recorder needs
    # must not be shadowed by a distribution's cut-down one.
    install -Dm755 "$bindir/ffmpeg" "$prefix/lib/windup/ffmpeg"
    install -Dm644 "$bindir/LICENSE.txt" "$prefix/share/licenses/windup/ffmpeg/LICENSE.txt"
    install -Dm644 "$bindir/FFMPEG-SOURCE.txt" "$prefix/share/licenses/windup/ffmpeg/FFMPEG-SOURCE.txt"
    install -Dm644 "$root/packaging/$APP_ID.desktop" \
        "$prefix/share/applications/$APP_ID.desktop"
    # KWin matches the entry to the caller by the absolute path in Exec (it
    # resolves a bare name against its own working directory), which is what
    # lets Windup read the screen on KDE. The AppImage keeps the bare name.
    if [ "${2:-}" = system ]; then
        sed -i 's|^Exec=windup|Exec=/usr/bin/windup|'             "$prefix/share/applications/$APP_ID.desktop"
        # Lets the seat's user read mice and touchpads, never keyboards, so
        # Steps sees clicks on Wayland. Not in the AppImage, which cannot
        # install one: there the settings offer the input group instead.
        install -Dm644 "$root/packaging/linux/$UDEV_RULE" "$prefix/lib/udev/rules.d/$UDEV_RULE"
    fi
    install -Dm644 "$root/packaging/$APP_ID.metainfo.xml" \
        "$prefix/share/metainfo/$APP_ID.metainfo.xml"
    for size in 16 32 48 64 128 256; do
        install -Dm644 "$root/assets/icons/hicolor/$size.png" \
            "$prefix/share/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
    done
    install -Dm644 "$root/LICENSE" "$prefix/share/licenses/windup/LICENSE"
    install -Dm644 "$root/README.md" "$prefix/share/doc/windup/README.md"
    install -Dm644 "$root/CHANGELOG.md" "$prefix/share/doc/windup/CHANGELOG.md"
    install -Dm644 "$root/docs/linux.md" "$prefix/share/doc/windup/linux.md"
}

# --- .deb -------------------------------------------------------------------

deb_name="windup_${version}_${arch}.deb"
echo "==> $deb_name"
deb=$work/deb
stage_tree "$deb/usr" system
if [ -n "$archive_key" ]; then
    install -Dm644 "$work/$ARCHIVE_KEYRING.gpg" "$deb/usr/share/windup/$ARCHIVE_KEYRING.gpg"
fi
mkdir -p "$deb/DEBIAN"
cat >"$deb/DEBIAN/control" <<EOF
Package: windup
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Depends: $DEB_DEPENDS
Installed-Size: $(du -ks "$deb/usr" | cut -f1)
Maintainer: Spillebulle <spillebulle@gmail.com>
Homepage: https://github.com/Spillebulle/Windup
Description: $DESCRIPTION_SHORT
 Press Super+V and a popup opens at your cursor with everything you have
 copied, images included; pick an entry and Windup pastes it into the window
 you were in. Super+Shift+V pastes the clipboard as plain text.
 .
 Works on Wayland (COSMIC, KDE Plasma, GNOME, Sway, Hyprland and other
 wlroots desktops) and on X11.
EOF
cat >"$deb/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
fi
EOF
echo "$UDEV_RELOAD" >>"$deb/DEBIAN/postinst"
if [ -n "$archive_key" ]; then
    cat >>"$deb/DEBIAN/postinst" <<EOF

sources=/etc/apt/sources.list.d/spillebulle.sources
keyring=/etc/apt/keyrings/$ARCHIVE_KEYRING.gpg
if [ ! -e "\$sources.disabled" ]; then
    mkdir -p /etc/apt/keyrings || true
    [ -e "\$keyring" ] || install -m644 /usr/share/windup/$ARCHIVE_KEYRING.gpg "\$keyring" || true
    # Packages from before ENROLMENT.md shipped the keyring at
    # /usr/share/keyrings/, which an upgrade removes; point at the shared copy.
    if [ -e "\$sources" ] && grep -q '^Signed-By: /usr/share/keyrings/$ARCHIVE_KEYRING.gpg\$' "\$sources"; then
        sed -i "s|^Signed-By: /usr/share/keyrings/$ARCHIVE_KEYRING.gpg\\\$|Signed-By: \$keyring|" "\$sources" || true
    fi
    if [ ! -e "\$sources" ]; then
        printf '%s\n' \\
            'Types: deb' \\
            'URIs: $ARCHIVE_BASE/deb/' \\
            'Suites: ./' \\
            "Signed-By: \$keyring" > "\$sources" || true
    fi
fi
EOF
fi
cat >"$deb/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi
EOF
echo "$UDEV_RELOAD" >>"$deb/DEBIAN/postrm"
chmod 755 "$deb/DEBIAN/postinst" "$deb/DEBIAN/postrm"
dpkg-deb --build --root-owner-group "$deb" "$outdir/$deb_name" >/dev/null

# --- .rpm -------------------------------------------------------------------

echo "==> windup-${version}-1.${rpm_arch}.rpm"
rpmroot=$work/rpm
mkdir -p "$rpmroot"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
tree=$work/rpmtree
stage_tree "$tree/usr" system
rpm_key=/etc/pki/rpm-gpg/RPM-GPG-KEY-spillebulle
[ -n "$archive_key" ] && install -Dm644 "$archive_key" "$tree$rpm_key"
{
    echo "Name:           windup"
    echo "Version:        $version"
    echo "Release:        1"
    echo "Summary:        $DESCRIPTION_SHORT"
    echo "License:        GPL-3.0-or-later"
    echo "URL:            https://github.com/Spillebulle/Windup"
    echo "BuildArch:      $rpm_arch"
    for so in $RPM_SONAMES; do echo "Requires:       ${so}()(64bit)"; done
    echo "%global debug_package %{nil}"
    echo
    echo "%description"
    echo "Press Super+V and a popup opens at your cursor with everything you have"
    echo "copied; pick an entry and Windup pastes it into the window you were in."
    echo "Super+Shift+V pastes the clipboard as plain text. Wayland and X11."
    echo
    echo "%install"
    echo "cp -a $tree/usr %{buildroot}/"
    [ -n "$archive_key" ] && echo "cp -a $tree/etc %{buildroot}/"
    echo
    echo "%post"
    echo "command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || :"
    echo "$UDEV_RELOAD"
    if [ -n "$archive_key" ]; then
        echo "repo=/etc/yum.repos.d/spillebulle.repo"
        echo "if [ ! -e \"\$repo\" ] && [ ! -e \"\$repo.disabled\" ]; then"
        echo "    cat > \"\$repo\" <<'REPO'"
        echo "[spillebulle]"
        echo "name=Spillebulle"
        echo "baseurl=$ARCHIVE_BASE/rpm/"
        echo "enabled=1"
        echo "gpgcheck=1"
        echo "repo_gpgcheck=1"
        echo "gpgkey=file://$rpm_key"
        echo "REPO"
        echo "fi"
    fi
    echo
    echo "%postun"
    echo "command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || :"
    echo "$UDEV_RELOAD"
    echo
    echo "%files"
    [ -n "$archive_key" ] && echo "$rpm_key"
    echo "/usr/bin/windup"
    echo "/usr/lib/windup/"
    echo "/usr/lib/udev/rules.d/$UDEV_RULE"
    echo "/usr/share/applications/$APP_ID.desktop"
    echo "/usr/share/metainfo/$APP_ID.metainfo.xml"
    echo "/usr/share/icons/hicolor/*/apps/$APP_ID.png"
    echo "/usr/share/licenses/windup/"
    echo "/usr/share/doc/windup/"
} >"$rpmroot/SPECS/windup.spec"
rpmbuild --define "_topdir $rpmroot" --define "_buildhost windup-release" \
    -bb "$rpmroot/SPECS/windup.spec" >/dev/null
find "$rpmroot/RPMS" -name '*.rpm' -exec cp {} "$outdir/" \;

# --- Arch -------------------------------------------------------------------
#
# Built from the same staged tree, so it is the same files as the other two,
# plus the archive key and `windup.install`, which enrols the machine in the
# archive's pacman repository (ENROLMENT.md) so `pacman -Syu` upgrades it.

pkg_name="windup-bin-${version}-1-${pacman_arch}.pkg.tar.zst"
echo "==> $pkg_name"
arch_dir=$work/arch
mkdir -p "$arch_dir"
stage_tree "$arch_dir/tree/usr" system
arch_install=
if [ -n "$archive_key" ]; then
    install -Dm644 "$archive_key" "$arch_dir/tree/usr/share/windup/$ARCHIVE_KEYRING.asc"
    cp "$root/packaging/linux/windup.install" "$arch_dir/windup.install"
    arch_install="install=windup.install"
fi
tar -C "$arch_dir/tree" -cf "$arch_dir/windup-tree.tar" usr
cat >"$arch_dir/PKGBUILD" <<EOF
# Generated by packaging/linux/package.sh from the release binary.
pkgname=windup-bin
pkgver=$version
pkgrel=1
pkgdesc="$DESCRIPTION_SHORT"
arch=('$pacman_arch')
url="https://github.com/Spillebulle/Windup"
license=('GPL-3.0-or-later')
provides=('windup')
conflicts=('windup')
depends=($PACMAN_DEPENDS)
options=('!strip' '!debug')
$arch_install
source=('windup-tree.tar')
sha256sums=('SKIP')

package() {
    cp -a "\$srcdir/usr" "\$pkgdir/"
}
EOF
if command -v makepkg >/dev/null 2>&1; then
    (cd "$arch_dir" && PKGDEST="$outdir" makepkg --nodeps --noconfirm -f >/dev/null)
elif command -v docker >/dev/null 2>&1; then
    chmod -R a+rwX "$arch_dir"
    # makepkg refuses to run as root, so a throwaway user builds; everything
    # is handed back to the caller afterwards, or the cleanup trap could not
    # delete what the container left.
    docker run --rm -e HOST_ID="$(id -u):$(id -g)"         -v "$arch_dir:/build" -v "$outdir:/out" archlinux:base-devel bash -c '
        set -e
        useradd -m builder
        chown -R builder /build
        su builder -c "cd /build && makepkg --nodeps --noconfirm -f"
        cp /build/*.pkg.tar.zst /out/
        chown -R "$HOST_ID" /build /out
    ' >/dev/null
else
    echo "!! neither makepkg nor docker: no Arch package" >&2
    exit 1
fi

# --- AppImage ---------------------------------------------------------------
#
# The one format that runs on a distribution nobody chose, so it carries its
# linked libraries. The dlopened display and Vulkan libraries are the host's,
# deliberately: bundled ones would talk to the wrong driver. So is
# libpipewire where the host has one: the client library loads its modules
# from its own compiled-in module path, whose ABI matches its own version, so
# on a host with PipeWire only the host's library fits the host's modules.
# Windup links it, though, and would not start at all without one, so the
# build's copy goes in usr/lib/pipewire-fallback, outside the library path,
# and an AppRun hook puts it on LD_LIBRARY_PATH only when the host has none.
# Recording then fails there with a reason; everything else works.

appimage_name="Windup-${version}-${appimage_arch}.AppImage"
echo "==> $appimage_name"
appdir=$work/AppDir
stage_tree "$appdir/usr"
cp "$root/packaging/$APP_ID.desktop" "$appdir/$APP_ID.desktop"
cp "$root/assets/icons/hicolor/256.png" "$appdir/$APP_ID.png"
pipewire_lib=$(ldd "$binary" | awk '$1 == "libpipewire-0.3.so.0" { print $3 }')
[ -f "$pipewire_lib" ] || { echo "the build links no libpipewire-0.3.so.0" >&2; exit 1; }
install -Dm644 "$pipewire_lib" "$appdir/usr/lib/pipewire-fallback/libpipewire-0.3.so.0"
install -Dm644 "$root/packaging/linux/apprun-pipewire-fallback.sh" \
    "$appdir/apprun-hooks/windup-pipewire-fallback.sh"
tools=${APPIMAGE_TOOL_DIR:-$work/tools}
mkdir -p "$tools"
if [ ! -x "$tools/linuxdeploy" ]; then
    curl -fsSL -o "$tools/linuxdeploy" \
        "https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-${appimage_arch}.AppImage"
    chmod +x "$tools/linuxdeploy"
fi
export APPIMAGE_EXTRACT_AND_RUN=1 VERSION=$version
OUTPUT="$outdir/$appimage_name" "$tools/linuxdeploy" \
    --appdir "$appdir" \
    --desktop-file "$appdir/$APP_ID.desktop" \
    --icon-file "$appdir/$APP_ID.png" \
    --exclude-library 'libpipewire-0.3.so*' \
    --output appimage >/dev/null

echo
echo "built into $outdir:"
ls -1 "$outdir"
