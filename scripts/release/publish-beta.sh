#!/bin/zsh
# Publishes a beta: tag, GitHub pre-release and the docs/beta/ pull request into main. Then deletes old betas.
#   scripts/release/publish-beta.sh "<one sentence about the changes>"
# Run after pack.sh, with the commit pushed. RELEASE_TRAILER is added to the commit, RELEASE_FOOTER to the pull request. Stable releases are published by hand, see AGENTS.md.
setopt nonomatch; set -e; R=Simarglok/BookSplice; T=$PWD; S=${1:?sentence}
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ $V = *-beta.* ]] || { echo "$V is not a beta"; exit 1; }
NAME="${V%%-*} Beta ${V##*.}"
# After a failure run it again: the tag and the release are taken as they are if they exist.
git fetch -q --tags origin; H=$(git rev-parse -q --verify "v$V^{commit}" || git rev-parse HEAD)
# What is published must be the commit, not later work in the checkout.
git diff --quiet $H -- BETA.md MCP.md Cargo.toml Cargo.lock src web docs scripts/mac.py || { echo "the checkout differs from $H"; exit 1; }
git merge-base --is-ancestor $H @{upstream} || { echo "push the commit first"; exit 1; }
RUN=$(gh run list -R $R -c $H -w Windows -L 1 --json databaseId --jq '.[0].databaseId'); [ -n "$RUN" ]
gh run watch $RUN -R $R --exit-status >/dev/null; echo "Windows workflow is green"
git rev-parse -q --verify "v$V" >/dev/null || git tag -a v$V -m "BookSplice $NAME" $H; git push -q origin v$V
# An upload can time out; gh then removes the unfinished release itself.
for i in 1 2 3 4; do
  gh release view v$V -R $R >/dev/null 2>&1 && break; [ $i != 4 ] || { echo "the release could not be uploaded"; exit 1; }
  ( cd dist/rel-$V; gh release create v$V -R $R --verify-tag --prerelease --latest=false --title "BookSplice $NAME" --notes-file $T/BETA.md * ) || sleep 5
done
D=$(mktemp -d); P=$D/pub; git worktree add -q -b publish/$V $P origin/main
trap 'git worktree remove --force $P; git branch -q -D publish/$V; rm -rf $D' EXIT
rsync -a --delete docs/beta/ $P/docs/beta/; git -C $P add docs/beta
git -C $P commit -qm "Publish the $NAME web app${RELEASE_TRAILER:+

$RELEASE_TRAILER}"; git -C $P push -q origin publish/$V
gh pr create -R $R --base main --head publish/$V --title "Publish the $NAME web app" --body "Only docs/beta: $S${RELEASE_FOOTER:+

$RELEASE_FOOTER}"
F=$(gh pr view publish/$V -R $R --json files --jq '.files[].path'); echo "$F"
if echo "$F" | grep -qv '^docs/beta/'; then echo "other files in the pull request, not merged"; exit 1; fi
gh pr merge publish/$V -R $R --merge; git push -q origin --delete publish/$V
scripts/release/prune-betas.sh
