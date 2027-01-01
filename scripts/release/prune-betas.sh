#!/bin/zsh
# Keeps the three newest betas, of all versions together, and deletes older ones in two places:
# releases on GitHub (their tags stay) and dist/release-<version> in the main checkout.
#   scripts/release/prune-betas.sh [--check]
# --check deletes nothing and fails if there are too many. publish-beta.sh and after.sh run it without --check.
setopt pipefail nonomatch; R=Simarglok/BookSplice; M=${BOOKSPLICE_MAIN:-$HOME/Git/BookSplice}; KEEP=3; bad=0
# Version sort: beta.10 is newer than beta.9. Anything that is not exactly a beta version is left alone.
newest() { grep -xE '[0-9]+\.[0-9]+\.[0-9]+-beta\.[0-9]+' | sort -rV }

all=$(gh api --paginate "repos/$R/releases?per_page=100" --jq '.[] | select(.prerelease and (.draft | not)) | .tag_name') || { echo "cannot read the releases on GitHub"; exit 1; }
v=(${(f)"$(echo "$all" | sed 's/^v//' | newest)"}); old=(${v[$KEEP+1,-1]})
echo "GitHub, betas kept: ${v[1,$KEEP]:-none}"
for b in $old; do
  if [ "$1" = --check ]; then echo "  TOO MANY: $b"; bad=1
  elif gh release delete v$b -R $R --yes; then echo "  deleted $b, its tag stays"
  else echo "  could not delete $b"; bad=1; fi
done

v=(${(f)"$(for d in $M/dist/release-*(/N); do echo ${d:t}; done | sed 's/^release-//' | newest)"}); old=(${v[$KEEP+1,-1]})
echo "$M/dist, betas kept: ${v[1,$KEEP]:-none}"
for b in $old; do
  d=$M/dist/release-$b
  # Only archives of a release may go. An app in here could still be in use, see "Before deleting files outside git".
  other=$(ls -A $d | grep -vE '^(BookSplice-.*\.zip|SHA256\.txt|ffmpeg-.*\.tar\.xz|zlib-.*\.tar\.gz|\.DS_Store)$')
  if [ "$1" = --check ]; then echo "  TOO MANY: release-$b"; bad=1
  elif [ -n "$other" ]; then echo "  release-$b holds other files, not deleted: $other"; bad=1
  elif rm -r $d; then echo "  deleted release-$b"
  else bad=1; fi
done
exit $bad
