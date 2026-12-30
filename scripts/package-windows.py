#!/usr/bin/env python3
"""Build a Windows x64 installer and ZIP from the same manifest. Python 3.11+."""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
from windows_release import audit_payload, release_env, verify
from update_feed import generate, public_key

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)
TARGET = "x86_64-pc-windows-gnu"
VERSION = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--index-service", action="store_true", help="select the existing IndexPreview update channel")
parser.add_argument("--signing-key", type=Path, default=Path.home()/".config/possu-release/update.pem")
parser.add_argument("--release-version", default=VERSION, help="independent numeric package version X.Y.Z")
args = parser.parse_args()
if not re.fullmatch(r"(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*)", args.release_version):
    parser.error("Expected numeric X.Y.Z release version")
if tuple(map(int,args.release_version.split("."))) < tuple(map(int, VERSION.split("."))):
    parser.error("Release version below binary version")
VERSION = args.release_version
PREVIEW = args.index_service
CHANNEL = "index" if PREVIEW else "stable"
KEY = args.signing_key.resolve()
if not KEY.is_file():
    parser.error("Provide the existing Ed25519 key via --signing-key. See README for first use.")
PUBLIC = public_key(KEY)
FEATURES = "distribution,index-service"
NAME = f"Possu-{VERSION}-windows-x64" + ("-IndexPreview" if PREVIEW else "")
PACK = ROOT / "packaging/windows"
BUILD = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve()
OUT = BUILD / "dist"
NSIS = BUILD / "nsis/usr"
os.environ["PATH"] = str(BUILD / "mingw/usr/bin") + os.pathsep + os.environ["PATH"]
cc = "x86_64-w64-mingw32-gcc-posix"
if shutil.which(cc):
    os.environ.setdefault("CC_x86_64_pc_windows_gnu", cc)
    os.environ.setdefault("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER", cc)
CARGO = ["--locked", "-p", "possu", "--target", TARGET, "--features", FEATURES]


UPDATE = ["--locked", "-p", "possu-update", "--target", TARGET]
INDEX_VERSION = (PACK/"index-version.txt").read_text().strip()


def notices(output):
    tree = subprocess.check_output(["cargo", "tree", *CARGO, "--edges", "normal",
                                    "--prefix", "none", "--format", "{p}"], text=True)
    tree += subprocess.check_output(["cargo", "tree", *UPDATE, "--edges", "normal",
                                     "--prefix", "none", "--format", "{p}"], text=True)
    packages = {tuple(line.split()[:2]) for line in tree.splitlines()}
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked",
        "--format-version", "1", "--filter-platform", TARGET, "--features", FEATURES]))
    texts = {}
    lines = ["Possu third-party notices", "Exchange rate reference data: European Central Bank",
             "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml", ""]
    for pkg in meta["packages"]:
        if not pkg["source"] or (pkg["name"], "v"+pkg["version"]) not in packages:
            continue
        folder = Path(pkg["manifest_path"]).parent
        files = {p for p in folder.iterdir() if p.is_file() and
                 p.name.upper().startswith(("LICENSE","LICENCE","COPYING","NOTICE"))}
        if pkg["license_file"]:
            files.add(folder / pkg["license_file"])
        if not files and pkg["source"].startswith("git+"):
            files.update(p for p in folder.parent.parent.glob("LICENSE*") if p.is_file())
        ids = []
        for p in sorted(files):
            text = p.read_text(encoding="utf-8", errors="replace").strip()
            ids.append(str(texts.setdefault(text, len(texts)+1)))
        lines.append(f"{pkg['name']} {pkg['version']} | {pkg['license'] or ''} | "
                     f"{pkg['repository'] or ''} | {', '.join(ids)}")
    for text, number in texts.items():
        lines.extend(["", f"----- {number} -----", text])
    output.write_text("\n".join(lines), encoding="utf-8")


def stage(folder):
    (folder/"bin").mkdir(parents=True)
    shutil.copyfile(BUILD/TARGET/"release/possu.exe", folder/"bin/possu.exe")
    shutil.copyfile(BUILD/TARGET/"release/possu-update.exe", folder/"PossuUpdate.exe")
    for line in (PACK/"assets.txt").read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        source, dest = line.split("|")
        files = sorted(ROOT.glob(source))
        if not files:
            raise FileNotFoundError(source)
        for src in files:
            path = folder / dest.replace("*.svg", src.name)
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, path)
    notices(folder/"licenses/ThirdParty.txt")


def build():
    compiler = shutil.which("makensis")
    if not compiler and (NSIS/"bin/makensis").is_file():
        compiler = str(NSIS/"bin/makensis")
        os.environ["NSISDIR"] = str(NSIS/"share/nsis")
    if not compiler:
        raise SystemExit("Install NSIS 3 (makensis) before packaging.")
    build_env = release_env()
    signing_env = dict(build_env, POSSU_UPDATE_PUBLIC=PUBLIC, POSSU_UPDATE_CHANNEL=CHANNEL)
    subprocess.run(["cargo", "build", "--release", *CARGO], check=True, env=signing_env)
    subprocess.run(["cargo", "build", "--release", *UPDATE], check=True,
                   env=signing_env)
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=OUT) as tmp:
        tmp = Path(tmp)
        payload = tmp/"Possu"
        stage(payload)
        audit_payload(payload)
        subprocess.run(["cargo", "build", "--release", "--locked", "--target", TARGET,
                        "-p", "possu-platform-windows", "--no-default-features",
                        "--features", "index-service", "--bin", "possu-index"], check=True, env=build_env)
        verify(BUILD/TARGET/"release/possu-index.exe")
        service = tmp/f"{NAME}-Service.exe"
        subprocess.run([compiler, "-V2", f"-DVERSION={INDEX_VERSION}", f"-DOUTPUT={service}",
                        f"-DPAYLOAD={payload}", f"-DSERVICE={BUILD/TARGET/'release/possu-index.exe'}",
                        str(PACK/"index-service.nsi")], check=True)
        options = [f"-DSERVICE_SETUP={service}", f"-DINDEX_VERSION={INDEX_VERSION}"]
        feed = tmp/"feed"
        generate(payload, feed, VERSION, CHANNEL, KEY, service, INDEX_VERSION)
        paths = sorted(payload.rglob("*"), reverse=True)
        size = sum(p.stat().st_size for p in paths if p.is_file())
        remove = tmp/"remove.nsh"
        remove.write_text("\n".join(
            ('Delete' if p.is_file() else 'RMDir') +
            ' "$INSTDIR\\' + str(p.relative_to(payload)).replace('/', '\\') + '"'
            for p in paths), encoding="utf-8")
        setup = tmp/f"{NAME}-Setup.exe"
        subprocess.run([compiler, "-V2", *options, f"-DVERSION={VERSION}", f"-DOUTPUT={setup}",
                        f"-DPAYLOAD={payload}", f"-DREMOVE_LIST={remove}",
                        f"-DSIZE_KB={(size+1023)//1024}", str(PACK/"installer.nsi")], check=True)
        archive = Path(shutil.make_archive(str(tmp/NAME), "zip", tmp, "Possu"))
        destination = OUT/"updates"/CHANNEL
        destination.parent.mkdir(exist_ok=True)
        if destination.exists():
            destination.rename(tmp/"previous-feed")
        feed.rename(destination)
        print(destination)
        sums = []
        artifacts = [setup, archive]
        for path in artifacts:
            with path.open("rb") as handle:
                sums.append(hashlib.file_digest(handle, "sha256").hexdigest()+"  "+path.name)
            path.replace(OUT/path.name)
            print(OUT/path.name)
        (OUT/f"{NAME}-SHA256SUMS.txt").write_text("\n".join(sums)+"\n", encoding="ascii")


if __name__ == "__main__":
    build()
