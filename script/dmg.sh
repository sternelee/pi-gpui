#!/bin/sh
# Builds "Pi-GPUI-<version>-<arch>.dmg" in target/release: a drag-to-Applications
# disk image around the app bundle `script/bundle.sh` produces.
#
# Signing follows bundle.sh: with SIGN_IDENTITY set (a "Developer ID
# Application: ..." certificate) the app is signed for distribution and can be
# notarized with script/notarize.sh; without it the app gets an ad-hoc
# signature, which runs on this Mac but not on someone else's without a
# right-click or `xattr -d com.apple.quarantine`.
#
#   script/dmg.sh                 ad-hoc signature
#   SIGN_IDENTITY="Developer ID Application: ..." script/dmg.sh
set -eu
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# The release spelling, matching the zip beside it ("aarch64", not "arm64").
case $(uname -m) in
    arm64) arch=aarch64 ;;
    *) arch=$(uname -m) ;;
esac
app="target/release/Pi GPUI.app"
dmg="target/release/Pi-GPUI-$version-$arch.dmg"
staging="target/release/dmg-staging"

# CI sets PI_GPUI_REUSE_APP=1: there the bundle has already been signed and
# notarized, and rebuilding it would throw that away. Everywhere else a
# bundle that is already there is stale - the binary inside is from whenever
# it was last built, not from the code in the tree - so it is rebuilt.
if [ "${PI_GPUI_REUSE_APP:-0}" != "1" ] || [ ! -d "$app" ]; then
    script/bundle.sh
fi
if [ ! -d "$app" ]; then
    echo "no app bundle at $app and bundle.sh did not produce one" >&2
    exit 1
fi

rm -rf "$staging" "$dmg"
mkdir -p "$staging"
# `ditto` keeps the bundle's signature, permissions and resource forks; `cp -R`
# can drop extended attributes and leave a signature that no longer verifies.
ditto "$app" "$staging/Pi GPUI.app"
ln -s /Applications "$staging/Applications"

# hdiutil is the only writer of HFS+/APFS images on macOS; the format is chosen
# by extension (.dmg) and the filesystem by -fs.
hdiutil create \
    -volname "Pi GPUI $version" \
    -srcfolder "$staging" \
    -fs HFS+ \
    -format UDZO \
    -imagekey zlib-level=9 \
    -ov \
    "$dmg"

rm -rf "$staging"

# Verify what a user would get, not what was built: mount the image, check the
# signature inside it, then detach.
mount_point=$(mktemp -d)
hdiutil attach "$dmg" -nobrowse -readonly -mountpoint "$mount_point" > /dev/null
if codesign --verify --deep --strict "$mount_point/Pi GPUI.app"; then
    echo "signature inside the image verifies"
else
    echo "warning: the app inside the image does not verify (ad-hoc is expected without SIGN_IDENTITY)" >&2
fi
hdiutil detach "$mount_point" > /dev/null
rmdir "$mount_point"

du -h "$dmg" | awk '{print "built " $2 " (" $1 ")"}'
