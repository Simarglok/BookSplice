#!/bin/zsh
# Browser and plugin smokes, after check.sh has built the web app:
#   scripts/release/smoke.sh <absolute log folder>
# Every line must end in 0. update-smoke runs alone at the end: it is sensitive to load.
export PATH=/opt/homebrew/bin:$PATH; L=${1:?log folder}; mkdir -p $L; cd web; rm -f $L/smoke-failed
run() { n=$1; shift; node "$@" >$L/$n 2>&1; r=$?; echo "$n $r"; [ $r = 0 ] || echo $n >>$L/smoke-failed }
( run ebook-chrome ebook-smoke.mjs chrome; run ebook-iphone ebook-smoke.mjs iphone ) &
( run cover cover-smoke.mjs; run cover-fixture cover-smoke.mjs --fixture; run plugin plugin/smoke.mjs ) &
( run main-chrome smoke.mjs chrome; run main-iphone smoke.mjs iphone ) &
wait; run update update-smoke.mjs
[ ! -e $L/smoke-failed ]
