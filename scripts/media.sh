#!/bin/sh
# Run from the repository root on an Apple Silicon Mac with LLVM-MinGW on PATH.
set -eu
mkdir -p target/media
cd target/media
src=ffmpeg-9.0.3
test -f "$src.tar.xz" || curl --fail --location "https://ffmpeg.org/releases/$src.tar.xz" -o "$src.tar.xz"
echo "ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da  $src.tar.xz" | shasum -a 256 -c -
test -d "$src" || tar -xf "$src.tar.xz"
build() (
    platform=$1
    shift
    mkdir -p "$platform"
    cd "$platform"
    ../"$src"/configure --disable-autodetect --disable-network --disable-debug --disable-doc --disable-ffplay \
        --disable-avdevice --disable-encoders --enable-encoder=aac,pcm_f32le,pcm_s16le,mjpeg,png,flac,wrapped_avframe \
        --disable-filters --enable-filter=aformat,anull,aresample,format,scale,null,transpose,crop,hflip,vflip,rotate,trim,atrim,sine,pan \
        --disable-decoders --enable-decoder='*pcm*,aac*,ac3*,alac,als,ape,atrac*,cook,dca,eac3,flac,mp1*,mp2*,mp3*,mpc*,opus,vorbis,vorbis*,wavpack,wma*,truehd,mlp,speex,tak,tta,amr*,g722,g723_1,g729,mjpeg,png,bmp,webp,gif' \
        --enable-zlib "$@"
    make -j8
)
case "${1:-both}" in
mac|both) build mac --enable-audiotoolbox --enable-encoder=aac_at ;;
esac
case "${1:-both}" in
win|both)
    test -f zlib-1.3.1.tar.gz || curl -fsSL https://zlib.net/fossils/zlib-1.3.1.tar.gz -o zlib-1.3.1.tar.gz
    echo "9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23  zlib-1.3.1.tar.gz" | shasum -a 256 -c -
    test -d zlib-1.3.1 || tar -xf zlib-1.3.1.tar.gz
    (cd zlib-1.3.1 && make -j6 -f win32/Makefile.gcc PREFIX=x86_64-w64-mingw32- libz.a)
    build win --arch=x86_64 --target-os=mingw32 --cross-prefix=x86_64-w64-mingw32- --disable-x86asm \
        --extra-cflags=-I../zlib-1.3.1 --extra-ldflags=-L../zlib-1.3.1 ;;
esac
