#!/usr/bin/env bash
# Fail when the origin remote already has the tag. Usage: require-new-tag.sh VERSION
set -euo pipefail
version="$1"
status=0
git ls-remote --exit-code --tags origin "refs/tags/$version" || status=$?
if [ "$status" -eq 0 ]; then
  echo "::error::Tag $version already exists"
  exit 1
fi
if [ "$status" -ne 2 ]; then
  exit "$status"
fi
