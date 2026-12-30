#!/usr/bin/env python3
"""Validate both update channels and assemble a flat GitHub Releases directory, offline."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile

from windows_release import audit


def digest(file):
    with file.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def collect(dist, channel, temp, output):
    directory = dist/"updates"/channel
    manifest = directory/f"possu-{channel}.signed"
    signed = manifest.read_bytes()
    (temp/"signature").write_bytes(signed[:64])
    (temp/"body").write_bytes(signed[64:])
    subprocess.run(["openssl","pkeyutl","-verify","-pubin","-inkey",temp/"public.pem",
                    "-rawin","-in",temp/"body","-sigfile",temp/"signature"],check=True)
    data = json.loads(signed[64:])
    version = data["version"]
    if data["channel"] != channel or not re.fullmatch(r"[0-9]+[.][0-9]+[.][0-9]+",version):
        raise ValueError("Wrong package or channel")
    name = f"Possu-{version}-windows-x64"+("-IndexPreview" if channel=="index" else "")
    checks = dist/f"{name}-SHA256SUMS.txt"
    expected = {f"{name}-Setup.exe", f"{name}.zip"}
    for line in checks.read_text().splitlines():
        sha, filename = line.split("  ")
        expected.remove(filename)
        if digest(dist/filename) != sha:
            raise ValueError(filename)
        shutil.copyfile(dist/filename,output/filename)
    if expected:
        raise ValueError(expected)
    shutil.copyfile(checks,output/checks.name)
    with zipfile.ZipFile(output/f"{name}.zip") as z:
        if z.read("Possu/release.signed") != signed:
            raise ValueError("Mismatched ZIP and update manifest")
        if {n for n in z.namelist() if not n.endswith("/")} != {"Possu/release.signed"} | {"Possu/"+p for p in data["files"]}:
            raise ValueError("Unexpected ZIP contents")
        for path, meta in data["files"].items():
            content = z.read("Possu/"+path)
            audit(path, content)
            if hashlib.sha256(content).hexdigest()!=meta["sha256"]:
                raise ValueError(path)
    blobs = list(data["files"].values())
    blobs.append(data["service"]["installer"])
    for b in blobs:
        if not re.fullmatch("[0-9a-f]{64}",b["sha256"]):
            raise ValueError("Invalid checksum")
        path = directory/(b["sha256"]+".blob")
        if path.stat().st_size != b["size"] or digest(path) != b["sha256"]:
            raise ValueError(path)
        if not (output/path.name).exists():
            shutil.copyfile(path,output/path.name)
    shutil.copyfile(manifest,output/manifest.name)
    return version


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--signing-key",type=Path,default=Path.home()/".config/possu-release/update.pem")
    args = parser.parse_args()
    os.chdir(Path(__file__).resolve().parents[1])
    dist = Path(os.environ.get("CARGO_TARGET_DIR","target")).resolve()/"dist"
    with tempfile.TemporaryDirectory(dir=dist) as tmp:
        temp=Path(tmp)
        output=temp/"release"
        output.mkdir()
        subprocess.run(["openssl","pkey","-in",args.signing_key,"-pubout","-out",temp/"public.pem"],check=True)
        versions = {collect(dist,c,temp,output) for c in ["stable","index"]}
        if len(versions)!=1:
            raise ValueError("Both channels must target this release")
        destination = dist/"github"/versions.pop()
        destination.parent.mkdir(exist_ok=True)
        if destination.exists():
            destination.rename(temp/"previous")
        output.rename(destination)
        print(destination,len(list(destination.iterdir())),"assets")
