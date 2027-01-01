#!/bin/zsh
# Keeps the three newest beta releases on GitHub, of all versions together, and deletes older ones. Their tags stay.
#   scripts/release/prune-betas.sh [--check]
# --check deletes nothing and fails if there are too many. publish-beta.sh deletes, after.sh checks.
setopt pipefail; R=Simarglok/BookSplice; KEEP=3
all=$(gh api --paginate "repos/$R/releases?per_page=100" --jq '.[] | select(.prerelease and (.draft | not)) | .tag_name') || { echo "cannot read the releases"; exit 1; }
# Version sort: beta.10 is newer than beta.9. Anything that is not exactly a beta tag is left alone.
betas=(${(f)"$(echo "$all" | grep -xE 'v[0-9]+\.[0-9]+\.[0-9]+-beta\.[0-9]+' | sort -rV)"})
echo "betas kept: ${betas[1,$KEEP]:-none}"; old=(${betas[$KEEP+1,-1]})
[ ${#old} = 0 ] && exit 0
if [ "$1" = --check ]; then echo "TOO MANY betas on GitHub, run scripts/release/prune-betas.sh: $old"; exit 1; fi
for t in $old; do gh release delete $t -R $R --yes && echo "deleted $t, its tag stays" || exit 1; done
