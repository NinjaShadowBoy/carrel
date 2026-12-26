#!/usr/bin/env bash
# Builds the landing page into dist/ and publishes it to the gh-pages branch,
# which GitHub Pages serves at https://carrel.alexabena.space/.
#   site/publish.sh --build   only builds it, to look at the page locally
set -euo pipefail
cd "$(dirname "$0")"
bun build.ts
[ "${1:-}" = --build ] && exit

# Write the commit from a throwaway index: the working tree and the current
# branch are left alone.
GIT_DIR=$(git rev-parse --absolute-git-dir); export GIT_DIR
GIT_INDEX_FILE=$(mktemp -u); export GIT_INDEX_FILE
trap 'rm -f "$GIT_INDEX_FILE"' EXIT
(cd dist && GIT_WORK_TREE=$PWD git add --force .)
source=$(git rev-parse --short HEAD)
git fetch --quiet origin gh-pages 2>/dev/null && parent=(-p FETCH_HEAD) || parent=()
commit=$(git commit-tree "$(git write-tree)" "${parent[@]}" -m "Publish the landing page from $source" -m "${PUBLISH_TRAILER:-}")
git push origin "$commit:refs/heads/gh-pages"

# Once the new pages are up, tell the search engines that take part in IndexNow
# (Bing, Yandex and others; Google only reads the sitemap). The site is
# published either way, so a failure here is only reported.
site=https://$(cat CNAME)
key=$(basename dist/????????????????????????????????.txt .txt)
for _ in $(seq 30); do
  curl -fsS --max-time 10 "$site/?$commit" 2>/dev/null | cmp -s - dist/index.html && live=1 && break
  sleep 10
done
[ "${live:-}" ] || { echo "The new pages are not up after 5 minutes. Look at the Pages build on GitHub." >&2; exit 1; }
urls=$(grep -o '<loc>[^<]*' dist/sitemap.xml | sed 's/<loc>/"/;s/$/"/' | paste -sd,)
curl -sS --max-time 20 -o /dev/null -w 'Live. IndexNow answered %{http_code}\n' -H 'Content-Type: application/json; charset=utf-8' \
  -d "{\"host\":\"$(cat CNAME)\",\"key\":\"$key\",\"urlList\":[$urls]}" https://api.indexnow.org/indexnow || true
