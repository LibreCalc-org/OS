#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

version="${1:-}"
version="${version#v}"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
	echo "usage: $0 <major.minor.patch[-pre]>" >&2
	exit 1
fi
if (( ${#version} > 7 )); then
	echo "the firmware header has room for a version of 7 characters" >&2
	exit 1
fi
tag="v$version"

cd "$(git rev-parse --show-toplevel)"

if [[ -n "$(git status --porcelain)" ]]; then
	echo "working tree is not clean" >&2
	exit 1
fi
if [[ "$(git branch --show-current)" != main ]]; then
	echo "releases are made from main" >&2
	exit 1
fi
git fetch --tags origin
git merge --ff-only origin/main
if [[ "$(git rev-parse HEAD)" != "$(git rev-parse origin/main)" ]]; then
	echo "main has commits that aren't pushed" >&2
	exit 1
fi
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
	echo "tag $tag already exists" >&2
	exit 1
fi

python3 tools/update_avatars.py

sed -i -E '/^\[workspace\.package\]/,/^\[/ s/^version = ".*"/version = "'"$version"'"/' Cargo.toml
grep -q "^version = \"$version\"" Cargo.toml || { echo "failed to set version in Cargo.toml" >&2; exit 1; }
cargo metadata --format-version 1 >/dev/null

git add Cargo.toml Cargo.lock apps/settings/src/img
git commit -m "Version bump to $tag"
git tag -a "$tag"
git push --atomic origin main "$tag"
