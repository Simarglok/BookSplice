"""Build a local, ad-hoc signed macOS bundle using FFmpeg on PATH."""
from pathlib import Path
import os, plistlib, shutil, subprocess, tempfile
os.chdir(Path(__file__).resolve().parents[1])
def run(*args):
    subprocess.run(args,check=True)
def sign(p):
    run("codesign","--force","--sign","-",p)
run("cargo","build","--locked","--release")
app=Path(os.environ.get("BOOKSPLICE_OUTPUT","dist/BookSplice.app"))
contents=app/"Contents"
bin=contents/"MacOS"
lib=contents/"Frameworks"
res=contents/"Resources"
for d in (lib,bin,res): d.mkdir(parents=True,exist_ok=True)
shutil.copy2("target/release/booksplice",bin/"BookSplice")
run("swiftc","-O","-suppress-warnings","scripts/validate.swift","-o",bin/"BookSpliceVerify")
run("swiftc","-parse-as-library","-O","-suppress-warnings","scripts/listen.swift","-o",bin/"BookSpliceListen")
with tempfile.TemporaryDirectory() as td:
    icons=Path(td)/"BookSplice.iconset"
    icons.mkdir()
    for n in (16,32,128,256,512):
        for multiplier,suffix in [(1,""),(2,"@2x")]:
            run("sips","-Z",str(n*multiplier),"icon.png","--out",icons/f"icon_{n}x{n}{suffix}.png")
    run("iconutil","-c","icns",icons,"-o",res/"BookSplice.icns")
# Betas and stable releases are separate apps; the version comes from Cargo.
import re
version=re.search(r'^version = "([^"]+)"',Path("Cargo.toml").read_text(),re.M)[1]
beta="-beta." in version
(contents/"Info.plist").write_bytes(plistlib.dumps(dict(
    CFBundleIdentifier="local.booksplice.beta" if beta else "local.booksplice.app",CFBundleName="BookSplice",
    CFBundleExecutable="BookSplice",CFBundlePackageType="APPL",
    CFBundleIconFile="BookSplice",CFBundleVersion="57",CFBundleShortVersionString=version.split("-")[0], CFBundleDisplayName="BookSplice Beta" if beta else "BookSplice", CFBundleLocalizations=["en","ru"],
    NSHighResolutionCapable=True,NSSpeechRecognitionUsageDescription="BookSplice recognises the first seconds of each chapter on this Mac to check chapter titles.",NSPrincipalClass="NSApplication")))
seen={}
def bundle(src,out):
    if out in seen:
        assert seen[out]==src.resolve()
        return
    seen[out]=src.resolve()
    shutil.copyfile(src,out)
    out.chmod(0o755)
    opts=[]
    if out.parent==lib: opts+=["-id","@loader_path/"+out.name]
    for row in subprocess.check_output(["otool","-L",src],text=True).splitlines()[1:]:
        old=row.strip().split(" (compatibility")[0]
        if old.startswith(("/usr/lib/","/System/Library/")): continue
        path=Path(old.replace("@loader_path",str(src.resolve().parent)))
        if not path.is_absolute():raise ValueError(old)
        if path.resolve()==src.resolve():continue
        bundle(path,lib/path.name)
        opts+=["-change",old,"@executable_path/../Frameworks/"+path.name]
    if opts: run("install_name_tool",*opts,out)
    sign(out)
for exe in ["ffmpeg","ffprobe"]:
    src=Path(shutil.which(exe)).resolve()
    bundle(src,bin/exe)
    for lic in [*src.parent.parent.glob("COPYING*"),src.parent.parent/"LICENSE.md"]:
        if lic.is_file(): shutil.copy(lic,res)
    run(bin/exe,"-version")
(res/"Licenses").mkdir(exist_ok=True)
for n in (Path(__file__).resolve().parent.parent/"notices").glob("*.txt"): shutil.copy(n,res/"Licenses")
if os.getenv("BOOKSPLICE_NOTICES"):
    shutil.copytree(os.environ["BOOKSPLICE_NOTICES"], res/"Licenses", dirs_exist_ok=True)
sign(bin/"BookSpliceVerify")
sign(bin/"BookSpliceListen")
market = subprocess.check_output(["node", "web/plugin/package.mjs"], text=True).strip()
shutil.copytree(market, res/"BookSplice-Local", dirs_exist_ok=True)
run("node", "scripts/runtime/bundle.cjs", res)
sign(app)
run("codesign","--verify","--deep","--strict",app)
print("Ready",app,len(seen))
