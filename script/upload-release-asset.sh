#!/bin/sh
# Adds files to the release of the tag being built. GitHub's API drops a
# connection now and then, and a build of half an hour should not be lost to
# that, so the upload is tried a few times.
#
#   script/upload-release-asset.sh <file>...
set -eu
attempt=1
until gh release upload "$GITHUB_REF_NAME" "$@" --clobber; do
    if [ "$attempt" -ge 5 ]; then
        echo "upload failed $attempt times" >&2
        exit 1
    fi
    attempt=$((attempt + 1))
    sleep 15
done
