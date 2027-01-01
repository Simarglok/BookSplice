#!/bin/zsh
# Packages of the commit checked by check.sh, for a beta or a stable release:
#   scripts/release/pack.sh <previous release in dist/ of the main checkout, such as 0.5.1-beta.5>
# They land in dist/rel-<version>. FFmpeg, libunwind.dll and the licenses for Windows come from the previous release.
setopt nonomatch; set -e; export PATH=/opt/homebrew/bin:$PATH; M=${BOOKSPLICE_MAIN:-$HOME/Git/BookSplice}; T=$PWD
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1); O=$M/dist/release-${1:?previous release}; R=$T/dist/rel-$V
if [[ $V = *-beta.* ]]; then
  APP="dist/BookSplice Beta.app"; W=dist/BookSplice-Beta; PRE=BookSplice-$V; NOTES=BETA.md
else
  APP=dist/BookSplice.app; W=dist/BookSplice-Windows; PRE=BookSplice; NOTES=README.md
fi
EXE=target/wincheck/x86_64-pc-windows-gnullvm/release/booksplice.exe; A="$APP/Contents/Resources"
for p in "$APP" $W $R; do [ ! -e $p ] || { echo "$p exists: move the old package away"; exit 1; }; done
for p in $M/target/media/mac/ffmpeg $M/target/notices $O/ffmpeg-9.0.3.tar.xz $EXE; do [ -e $p ] || { echo "missing input: $p"; exit 1; }; done
[ -z "$(find src Cargo.toml Cargo.lock -newer $EXE)" ] || { echo "Windows program is older than the source"; exit 1; }
mkdir -p $R; Z=$(mktemp -d); trap 'rm -rf $Z' EXIT
( PATH=$M/target/media/mac:$PATH BOOKSPLICE_NOTICES=$M/target/notices BOOKSPLICE_OUTPUT=$APP python3 scripts/mac.py 2>&1 | tail -1 ) &
ditto -x -k $O/*Windows-x64.zip $Z/win; mv $Z/win/* $W; wait
codesign --verify --deep --strict $APP && echo "signature ok"; echo "licenses: $(ls $A/Licenses | wc -l)"
strings -a $EXE | grep -qF $V || { echo "Windows program has another version"; exit 1; }
cp $EXE $W/BookSplice.exe; cp $NOTES $W/README.md; cp MCP.md $W/; cp notices/*.txt $W/Licenses/
# Old copies of these two keep working out of date without any error.
rm -rf $W/BookSplice-Local $W/BookSplice-Runtime
P=$(node web/plugin/package.mjs | tail -1); cp -R $P $W/BookSplice-Local; node scripts/runtime/bundle.cjs $W | tail -1
diff -r $W/BookSplice-Runtime $A/BookSplice-Runtime; diff -r $W/BookSplice-Local $A/BookSplice-Local; echo "plugin and runtime same on both systems"
ditto -c -k --keepParent $APP $R/$PRE-macOS-arm64.zip &
ditto -c -k --norsrc --noextattr --keepParent $W $R/$PRE-Windows-x64.zip &
if [[ $V = *-beta.* ]]; then
  N=$(grep -oE 'Web [0-9]+' docs/beta/index.html | head -1 | tr -d ' ')
  cp -R docs/beta $Z/beta; ditto -c -k --norsrc --noextattr --keepParent $Z/beta $R/$PRE-$N.zip
fi
wait
cp $O/ffmpeg-9.0.3.tar.xz $O/zlib-1.3.1.tar.gz $R/; ( cd $R; shasum -a 256 *.zip *.xz *.gz > SHA256.txt; ls -l )
# The top folder may differ between a beta and a stable release; the files in it should not.
names() { zipinfo -1 $1 | sed 's,^[^/]*/,,' | sort }
for k in macOS-arm64 Windows-x64 Web; do
  new=($R/*-$k*.zip(N)); old=($O/*-$k*.zip(N)); [ ${#new} = 1 ] && [ ${#old} = 1 ] || continue
  if diff <(names $old) <(names $new); then echo "$k: same file list as ${1}"; else echo "$k: CHECK the differences above"; fi
done
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' | "$APP/Contents/MacOS/BookSplice" --mcp | grep -o '"version":"[^"]*"'
