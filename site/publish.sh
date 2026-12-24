#!/usr/bin/env bash
# Builds the landing page and publishes it to the gh-pages branch, which GitHub
# Pages serves at https://ninjashadowboy.github.io/carrel/.
#   site/publish.sh --build   only bundles main.ts, to look at the page locally
set -euo pipefail
cd "$(dirname "$0")"
bun build main.ts --outfile=main.js --minify --target=browser
[ "${1:-}" = --build ] && exit

# Write the commit from a throwaway index: the working tree and the current
# branch are left alone.
GIT_DIR=$(git rev-parse --absolute-git-dir); export GIT_DIR
GIT_INDEX_FILE=$(mktemp -u); export GIT_INDEX_FILE
trap 'rm -f "$GIT_INDEX_FILE"' EXIT
GIT_WORK_TREE=$PWD git add --force .
git rm --quiet --cached main.ts publish.sh
source=$(git rev-parse --short HEAD)
git fetch --quiet origin gh-pages 2>/dev/null && parent=(-p FETCH_HEAD) || parent=()
commit=$(git commit-tree "$(git write-tree)" "${parent[@]}" -m "Publish the landing page from $source" -m "${PUBLISH_TRAILER:-}")
git push origin "$commit:refs/heads/gh-pages"
