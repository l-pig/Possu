"""Isolated release rehearsal under WSL. Test signing key and feeds never leave the fixture."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile
from update_feed import public_key, sign

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)
TARGET = "x86_64-pc-windows-gnu"
BIN = ROOT/"target"/TARGET/"release"


def exercise(work, key):
    install = work/"Possu"
    feed = work/"feed"
    feed.mkdir()
    with zipfile.ZipFile(next(Path("target/dist").glob("*-IndexPreview.zip"))) as z:
        z.extractall(work)
    exe = install/"bin/possu.exe"
    updater = install/"PossuUpdate.exe"
    shutil.copyfile(key.parent/"test-possu.exe", exe)
    shutil.copyfile(key.parent/"test-possu-update.exe", updater)
    manifest = install/"release.signed"
    remote = feed/"possu-index.signed"
    data = install/"UserData/settings"
    data.parent.mkdir()
    data.write_bytes(b"keep")
    resource = "resources/material/add.svg"

    def info(b):
        return {"size":len(b), "sha256":hashlib.sha256(b).hexdigest()}

    def signed():
        return sign(json.dumps(release,sort_keys=True).encode(),key)

    def change(name,b):
        meta = info(b)
        release["files"][name] = meta
        (feed/(meta["sha256"]+".blob")).write_bytes(b)

    def update(ok=True, mode="--apply"):
        result = subprocess.run([updater,mode,"--source",subprocess.check_output(["wslpath","-w",feed],text=True).strip()],capture_output=True,timeout=45)
        print(result.stdout.decode(errors="replace"),result.stderr.decode(errors="replace"))
        assert (result.returncode==0)==ok, result.returncode
        assert data.read_bytes()==b"keep"

    release = {"version":"0.1.0","channel":"index","schema":1,
               "files":{p.relative_to(install).as_posix():info(p.read_bytes())
                        for p in install.rglob("*") if p.is_file() and p!=manifest and data!=p}}
    manifest.write_bytes(signed())
    remote.write_bytes(manifest.read_bytes())
    update()
    original = (install/resource).read_bytes()
    release["version"]="0.1.1"
    change(resource,original+b"\n")
    remote.write_bytes(signed())
    update(mode="--check")
    assert (install/resource).read_bytes()==original
    remote.write_bytes(remote.read_bytes()[:-1]+b"!")
    update(False)
    remote.write_bytes(signed())
    blob = next(feed.glob("*.blob"))
    blob.write_bytes(b"x"*blob.stat().st_size)
    update(False)
    assert (install/resource).read_bytes()==original
    change(resource,original+b"\n")
    update()
    assert (install/resource).read_bytes()==original+b"\n"
    good = manifest.read_bytes()
    # Simulate interruption after moving the current file to its backup.
    stage = install/".possu-update"
    (stage/"old"/resource).parent.mkdir(parents=True)
    for name in ["before","after"]:
        (stage/name).write_bytes(good)
    (stage/"pending").touch()
    (install/resource).rename(stage/"old"/resource)
    update(mode="--check")
    assert (install/resource).read_bytes()==original+b"\n" and not stage.exists()
    release["version"]="0.1.2"
    release["files"].pop(resource)
    change("licenses/new.txt",b"test")
    remote.write_bytes(signed())
    update(False)  # install self-test rejects missing required asset
    assert manifest.read_bytes()==good and not (install/"licenses/new.txt").exists()
    assert (install/resource).read_bytes()==original+b"\n"
    change(resource,original)
    change("bin/possu.exe",exe.read_bytes()+b"test-overlay")
    change("PossuUpdate.exe",updater.read_bytes()+b"test-overlay")
    remote.write_bytes(signed())
    update()
    assert exe.read_bytes().endswith(b"test-overlay") and updater.read_bytes().endswith(b"test-overlay")
    update()
    remote.write_bytes(good)
    update(False)
    release["version"]="0.1.3"
    change("UserData/settings",b"bad")
    remote.write_bytes(signed())
    update(False)
    print("Incremental update rehearsal passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        key = Path(tmp)/"ephemeral.pem"
        subprocess.run(["openssl","genpkey","-algorithm","ED25519","-out",key],check=True)
        binaries=["possu.exe","possu-update.exe"]
        # Test builds use a throwaway trust anchor. Keep release artifacts untouched.
        for filename in binaries:
            if (BIN/filename).is_file():
                shutil.copy2(BIN/filename,Path(tmp)/filename)
        try:
            for flags in [["-p","possu","--features","distribution,index-service"],["-p","possu-update"]]:
                subprocess.run(["cargo","build","--release","--locked","--target",TARGET,*flags],
                               env=dict(os.environ,POSSU_UPDATE_PUBLIC=public_key(key),POSSU_UPDATE_CHANNEL="index"),check=True)
            for filename in binaries:
                shutil.copy2(BIN/filename,Path(tmp)/("test-"+filename))
        finally:
            for filename in binaries:
                saved=Path(tmp)/filename
                if saved.exists():
                    shutil.copy2(saved,BIN/(filename+".restore"))
                    (BIN/(filename+".restore")).replace(BIN/filename)
        windows_tmp = subprocess.check_output(["powershell.exe","-NoProfile","-Command",
                                               "[IO.Path]::GetTempPath()"],text=True).strip()
        base = subprocess.check_output(["wslpath","-u",windows_tmp],text=True).strip()
        with tempfile.TemporaryDirectory(dir=base,prefix="Possu-Test-") as work:
            exercise(Path(work),key)
