"""Build a flat GitHub Releases asset set. Only the verified public key enters the client."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


def public_key(key):
    der = subprocess.check_output(["openssl", "pkey", "-in", key, "-pubout", "-outform", "DER"])
    if len(der) != 44 or der[:12].hex() != "302a300506032b6570032100":
        raise ValueError("Expected an Ed25519 signing key")
    return der[12:].hex()


def sign(data, key):
    with tempfile.TemporaryDirectory() as temp:
        path = Path(temp) / "manifest"
        path.write_bytes(data)
        sig = subprocess.check_output(["openssl", "pkeyutl", "-sign", "-inkey", key,
                                       "-rawin", "-in", path])
    if len(sig) != 64:
        raise ValueError("Expected Ed25519 signature")
    return sig + data


def generate(payload, output, version, channel, key, service=None, service_version=None):
    output.mkdir(parents=True, exist_ok=True)

    def blob(path):
        with path.open("rb") as f:
            digest = hashlib.file_digest(f, "sha256").hexdigest()
        shutil.copyfile(path, output / (digest + ".blob"))
        return {"sha256": digest, "size": path.stat().st_size}

    manifest = {"schema": 1, "channel": channel, "version": version, "files": {}}
    for path in sorted(payload.rglob("*")):
        name = path.relative_to(payload).as_posix()
        if path.is_file() and name != "release.signed":
            if name not in ("PossuUpdate.exe", "bin/possu.exe") and not name.startswith(("licenses/", "resources/", "fonts/")):
                raise ValueError(f"Unexpected package file {name}")
            manifest["files"][name] = blob(path)
    if service:
        manifest["service"] = {"version": service_version, "installer": blob(service)}
    data = json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode()
    signed = sign(data, key)
    (payload / "release.signed").write_bytes(signed)
    (output / f"possu-{channel}.signed").write_bytes(signed)
