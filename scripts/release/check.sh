#!/bin/zsh
# Checks before a release, all at once. Run in the checkout of the feature branch:
#   scripts/release/check.sh <absolute log folder>
# Every line must end in 0. The Windows program lands in target/wincheck for pack.sh.
export PATH=/opt/homebrew/bin:$PATH; L=${1:?log folder}; mkdir -p $L; T=$PWD; M=${BOOKSPLICE_MAIN:-$HOME/Git/BookSplice}
W=$(ls -d $M/target/tools/llvm-mingw-*/bin | tail -1)
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
step() { n=$1; shift; "$@" >$L/$n 2>&1; r=$?; echo "$n $r"; [ $r = 0 ] || echo $n >>$L/failed }
rm -f $L/failed
( step clippy-mac cargo clippy --all-targets --locked -- -D warnings; step test-mac cargo test --locked; grep 'test result' $L/test-mac ) &
( export PATH=$PATH:$W CARGO_TARGET_DIR=$T/target/wincheck
  step clippy-win cargo clippy --all-targets --locked --target x86_64-pc-windows-gnullvm -- -D warnings
  step build-win cargo build --release --locked --target x86_64-pc-windows-gnullvm ) &
( cd web; step prompts node prompt-fixtures.mjs; step web-build node build.mjs
  # A stable release leaves docs/beta/ at the last beta.
  if [[ $V = *-beta.* ]]; then step beta node beta.mjs; fi
  step test-web node --test; step test-bridge node --test plugin/bridge.test.mjs ) &
wait
grep -hE '^(error|warning)' -A9 $L/clippy-mac $L/clippy-win | head -60
[ ! -e $L/failed ]
