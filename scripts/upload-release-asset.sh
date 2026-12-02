#!/usr/bin/env bash
# Uploads one file to the release with the given id. The release is a draft, and
# a draft has no tag to look it up by, so this goes by id through the REST API.
#
#   GH_TOKEN=... GITHUB_REPOSITORY=owner/repo scripts/upload-release-asset.sh ID FILE
set -euo pipefail

id="${1:?usage: upload-release-asset.sh RELEASE-ID FILE}"
file="${2:?usage: upload-release-asset.sh RELEASE-ID FILE}"
: "${GH_TOKEN:?GH_TOKEN is not set}"
: "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}"

name="$(basename "$file")"
case "$name" in
  *.gz) type=application/gzip ;;
  *) type=text/plain ;;
esac

curl -fsS -X POST \
  -H "Authorization: Bearer ${GH_TOKEN}" \
  -H "Accept: application/vnd.github+json" \
  -H "Content-Type: ${type}" \
  --data-binary "@${file}" \
  "https://uploads.github.com/repos/${GITHUB_REPOSITORY}/releases/${id}/assets?name=${name}" > /dev/null
printf 'uploaded %s\n' "$name"
