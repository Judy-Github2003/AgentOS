"""Install a hash-locked, intentionally minimal Windows x64 Freefall runtime."""
from __future__ import annotations
from pathlib import Path, PurePosixPath
import hashlib, json, sys, zipfile
def keep(name):
    pieces=name.split("/")
    if "__pycache__" in pieces or name.endswith(".pyc"): return False
    root=pieces[0].lower()
    if ".dist-info" in root or any(s in name.lower() for s in ["license","copyright","copying","thirdparty","notice"]):
        return True
    if root=="pyside6":
        if name.startswith(("PySide6/plugins/platforms/","PySide6/plugins/styles/","PySide6/plugins/imageformats/","PySide6/plugins/iconengines/","PySide6/support/")):return True
        if name.startswith("PySide6/translations/qtbase_zh_"): return True
        if len(pieces)!=2: return False
        f=pieces[-1]
        if f.startswith("Qt6") and f.endswith(".dll"):return f[3:-4] in ("Core","Gui","Widgets","Network","Svg","OpenGL","PrintSupport")
        if f.endswith(".pyd"):return f[2:-4] in ("Core","Gui","Widgets","Network","Svg","OpenGL","PrintSupport")
        return f.endswith((".py",".json",".dll")) and f not in ("opengl32sw.dll","pyside6qml.abi3.dll")
    if "tests" in pieces or "test" in pieces or "demos" in pieces or "examples" in pieces:return False
    if root in ("pythonwin","adodbapi","isapi","win32comext"):return False
    if root.startswith("pywin32") and name.endswith(".pth"): return False
    if root.startswith("uiautomation-") and ".data" in root:return False
    if name.endswith((".pyi",".lib",".obj",".chm",".html",".rst",".exe")):return False
    return True
def install(root):
    dest=root/"python"/"Lib"/"site-packages"
    if dest.exists() and any(dest.iterdir()):raise ValueError("destination must be empty")
    dest.mkdir(exist_ok=True,parents=True)
    locked=json.loads((root/"wheels.lock.json").read_text(encoding="utf-8-sig"))
    for wheel,digest in sorted(locked.items()):
        source=root/"wheels"/wheel
        if hashlib.sha256(source.read_bytes()).hexdigest()!=digest:raise RuntimeError(wheel)
        with zipfile.ZipFile(source) as z:
            for info in z.infolist():
                name=info.filename
                if info.is_dir() or not keep(name):continue
                parts=PurePosixPath(name)
                if parts.is_absolute() or ".." in parts.parts or "\\" in name or ":" in name:raise ValueError(name)
                target=dest/parts
                target.parent.mkdir(parents=True,exist_ok=True)
                with target.open("xb") as f:f.write(z.read(info))
        print("Installed",wheel,flush=True)
    # Pre-create comtypes' usual empty namespace in the build tree. No bindings
    # are generated in the installation directory while the application runs.
    gen=dest/"comtypes"/"gen"
    gen.mkdir(exist_ok=True)
    if not (gen/"__init__.py").exists():
        (gen/"__init__.py").write_text("# comtypes.gen package, directory for generated files.\n",encoding="utf-8")
if __name__=="__main__":install(Path(sys.argv[1]).resolve())