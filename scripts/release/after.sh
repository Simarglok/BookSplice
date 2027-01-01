#!/bin/zsh
# Checks after publishing, for the version in Cargo.toml:
#   scripts/release/after.sh <previous version of the same channel> [<last version of the other channel>]
# The first app must update to the new version, the second must not. Works on copies, never on /Applications.
setopt nonomatch; export PATH=/opt/homebrew/bin:$PATH; M=${BOOKSPLICE_MAIN:-$HOME/Git/BookSplice}; R=Simarglok/BookSplice
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1); S=$PWD/target/after-$V; mkdir -p $S/dl
version() { printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' | "$1/Contents/MacOS/BookSplice" --mcp | grep -o '"version":"[^"]*"' }
try() { mkdir -p $S/$1; ditto -x -k $M/dist/release-$1/*macOS-arm64.zip $S/$1; app=($S/$1/*.app)
  "$app[1]/Contents/MacOS/BookSplice" --update 2>&1 | tail -1; app=($S/$1/*.app)
  codesign --verify --deep --strict "$app[1]" && echo "$1 -> ${app[1]:t} $(version $app[1]), signature ok" }
( cd $S/dl; gh release download v$V -R $R --clobber && shasum -a 256 -c SHA256.txt && { D=$M/dist/release-$V; [ -e $D ] || { mkdir $D; cp $S/dl/* $D/ } } ) &
try ${1:?previous version} & [ -z "$2" ] || try $2 & wait
echo "Latest: $(gh release view -R $R --json tagName --jq .tagName)"
page=""; [[ $V = *-beta.* ]] && page=beta/
for i in {1..20}; do curl -s "https://simarglok.github.io/BookSplice/$page?$i" | grep -qF "BookSplice $V " && break; sleep 8; done
for p in "" beta/; do echo "/$p $(curl -s "https://simarglok.github.io/BookSplice/$p?y$V" | grep -oE 'BookSplice [0-9][0-9.a-z-]+ · Web [0-9]+' | head -1)"; done
cmp <(curl -s https://simarglok.github.io/BookSplice/${page}epub.wasm) docs/${page}epub.wasm && echo "live wasm is the built one"
# The download above has added a folder to dist/ of the main checkout.
scripts/release/prune-betas.sh
