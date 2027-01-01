"""Build self-contained Paper Windows setup with MinGW-w64 (no downloads).
Usage: python installer/build_installer.py --release path/to/compiled/bin --output path/to/Paper_Setup.exe
Optional CC and WINDRES environment variables select the Windows cross tools.
"""
from pathlib import Path
import argparse, os, re, subprocess, tempfile, zipfile

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--release", required=True, type=Path)
parser.add_argument("--output", required=True, type=Path)
args = parser.parse_args()
release = args.release.resolve()
output = args.output.resolve()
version = re.search(r'^version = "([^"]+)"', (root/'Cargo.toml').read_text(), re.M)[1]
assert version == "0.17.2", "Update version fields in paper_setup.c and manifest before releasing."
cc = os.environ.get("CC", "x86_64-w64-mingw32-gcc")
windres = os.environ.get("WINDRES", "x86_64-w64-mingw32-windres")
for name in ("paper.exe","paper-cli.exe"):
    assert (release/name).is_file() and (release/name).read_bytes()[:2] == b"MZ", name
def quoted(path):
    return '"'+path.resolve().as_posix()+'"'
def resource(path, desc, filename, payload):
    version_numbers = version.replace(".",",")+",0"
    source = f'''1 ICON {quoted(root/'assets/paper.ico')}
1 24 {quoted(root/'installer/paper_setup.manifest')}
1 VERSIONINFO
 FILEVERSION {version_numbers}
 PRODUCTVERSION {version_numbers}
 FILEOS 0x40004L
 FILETYPE 0x1L
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "FileDescription", "{desc}\\0"
   VALUE "ProductName", "Paper\\0"
   VALUE "OriginalFilename", "{filename}\\0"
   VALUE "FileVersion", "{version}\\0"
   VALUE "ProductVersion", "{version}\\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
'''
    source += ''.join(f"{i} RCDATA {quoted(f)}\n" for i,f in payload)
    source += ''.join(f"{i} RCDATA {quoted(root/'assets'/f)}\n" for i,f in [(201,'Inter-Regular.ttf'),(202,'Inter-Bold.ttf')])
    path.write_text(source)
def compile_program(tmp, name, desc, payload, uninstaller=False):
    rc=tmp/(name+".rc"); obj=tmp/(name+".o"); exe=tmp/name
    resource(rc,desc,name,payload)
    subprocess.run([windres,"-i",str(rc),"-O","coff","-o",str(obj)],check=True,cwd=root)
    command=[cc,"-municode","-mwindows","-Os","-s","-static","-Wall","-Wextra",
             "-finput-charset=UTF-8","-fexec-charset=UTF-8","-D_WIN32_WINNT=0x0601"]
    if uninstaller:command.append("-DPAPER_UNINSTALL")
    command += [str(root/'installer/paper_setup.c'),str(obj),"-o",str(exe),
                "-lole32","-luuid","-lshell32","-ladvapi32","-luser32","-lgdi32","-lcomctl32","-ldwmapi","-luxtheme","-lmsimg32"]
    subprocess.run(command,check=True,cwd=root)
    return exe
with tempfile.TemporaryDirectory(prefix="paper-setup-") as path:
    tmp=Path(path)
    notices=tmp/"third-party-notices.zip"
    with zipfile.ZipFile(notices,"w",zipfile.ZIP_DEFLATED,compresslevel=6) as z:
        for p in sorted((root/'third-party-notices-v2').rglob('*')):
            if p.is_file(): z.write(p,p.relative_to(root/'third-party-notices-v2'))
        for name in ('Inter-OFL.txt','DejaVuSans-LICENSE.txt'):
            if name not in z.namelist(): z.write(root/'assets'/name,name)
    uninstaller=compile_program(tmp,"paper-uninstall.exe","Paper Uninstaller",[],True)
    payload=list(enumerate([release/'paper.exe',release/'paper-cli.exe',root/'README.md',root/'LICENSE',notices,uninstaller],101))
    exe=compile_program(tmp,"Paper_Setup.exe","Paper Setup",payload)
    data=exe.read_bytes()
    for _,path in payload:
        assert path.read_bytes() in data, f"Missing installation payload: {path}"
    output.parent.mkdir(parents=True,exist_ok=True)
    output.write_bytes(data)
    print(f"Built and verified {output} ({len(data):,} bytes), including all six resource payloads.")
