"""Release-only build path remapping and checks for Possu's Windows x64 executables."""
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-gnu"


def release_env():
    env = os.environ.copy()
    # Limit cross-crate optimization to the shipping pipeline, including the
    # updater and service. Keep unwind support for cache recovery.
    env["CARGO_PROFILE_RELEASE_LTO"] = "thin"
    flags = env.get("CARGO_ENCODED_RUSTFLAGS")
    args = flags.split("\x1f") if flags else env.get("RUSTFLAGS", "").split()
    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    # Only map dependencies in Cargo.lock. Scanning the entire local cache would
    # change compiler flags on unrelated downloads and can exceed the OS argv limit.
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked",
        "--filter-platform", TARGET, "--all-features",
    ], cwd=ROOT))
    # Rust applies the last matching rule. Include workspace-relative file!() paths.
    roots = [(Path.home(), "."), (ROOT, "."), (sysroot, "std"),
             (sysroot/"lib/rustlib/src/rust/library", "std")]
    for package in sorted(metadata["packages"], key=lambda pkg: pkg["manifest_path"]):
        directory = Path(package["manifest_path"]).parent
        if directory.is_relative_to(ROOT):
            src = directory / "src"
            roots.extend([(src, "app"), (src.relative_to(ROOT), "app")])
        else:
            roots.append((directory, "dep"))
    # Give each workspace source its own diagnostic ID. Keep dependency
    # locations intact because third-party file!() can have runtime uses.
    sources = sorted(path.relative_to(ROOT) for base in (ROOT/"src", ROOT/"crates")
                     for path in base.rglob("*.rs"))
    for number, source in enumerate(sources):
        label = f"app/{number}"
        roots.extend([(source, label), (ROOT/source, label)])
    args.extend(f"--remap-path-prefix={path}={name}" for path, name in roots)
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(args)
    return env


# Scan the uncompressed payload. A compressed installer alone cannot be audited
# by looking for plaintext. Never log the matched credential or surrounding data.
def audit(name, data):
    parts = Path(name).parts
    for part in parts:
        lower = part.lower()
        if (lower in {".git", ".cargo", ".env", "id_rsa", "id_ed25519", "credentials"}
                or lower.startswith(".env.")
                or lower.endswith((".pdb", ".pfx", ".p12", ".key", ".pem", ".rs"))):
            raise ValueError(f"{name}: unexpected development or key file")

    roots = [ROOT, Path.home(), Path(os.environ.get("CARGO_HOME", Path.home()/".cargo")).resolve()]
    for encoding in ("utf-8", "utf-16le"):
        for root in roots:
            if root != root.parent and str(root).encode(encoding) in data:
                raise ValueError(f"{name}: contains local build path")
        for kind in ("", "ENCRYPTED ", "RSA ", "EC ", "DSA ", "OPENSSH "):
            if f"-----BEGIN {kind}PRIVATE KEY-----".encode(encoding) in data:
                raise ValueError(f"{name}: private key marker")
        for prefix, charset, length in (
            ("github_pat_", rb"[A-Za-z0-9_]", 40),
            ("ghp_", rb"[A-Za-z0-9]", 36),
            ("gho_", rb"[A-Za-z0-9]", 36),
            ("ghu_", rb"[A-Za-z0-9]", 36),
            ("ghs_", rb"[A-Za-z0-9]", 36),
            ("ghr_", rb"[A-Za-z0-9]", 36),
            ("sk-proj-", rb"[A-Za-z0-9_-]", 32),
        ):
            marker = prefix.encode(encoding)
            unit = charset + (b"\x00" if encoding == "utf-16le" else b"")
            if marker in data and re.search(marker + rb"(?:" + unit + rb"){%d}" % length, data):
                raise ValueError(f"{name}: potential API token")


def audit_payload(folder):
    for file in folder.rglob("*"):
        if file.is_file():
            relative = file.relative_to(folder)
            if relative.as_posix() in ("bin/possu.exe", "PossuUpdate.exe"):
                verify(file)
            else:
                audit(relative, file.read_bytes())


def verify(exe):
    """Reject residual COFF symbols, debug directories, DWARF and private build paths."""
    data = Path(exe).read_bytes()
    pe = struct.unpack_from("<I", data, 60)[0]
    signature, machine, count, _, symbols, entries, size, _ = struct.unpack_from(
        "<4sHHIIIHH", data, pe)
    optional = pe + 24
    sections = optional + size
    if (data[:2] != b"MZ" or signature != b"PE\0\0" or machine != 0x8664
            or data[optional:optional+2] != b"\x0b\x02" or size < 168
            or not count or sections + 40 * count > len(data)):
        raise ValueError(f"{exe}: expected Windows x64 PE32+")
    names = [data[i:i+8].rstrip(b"\0") for i in range(sections, sections+40*count, 40)]
    # PE32+ data directories start at 112. IMAGE_DIRECTORY_ENTRY_DEBUG is entry 6.
    debug = struct.unpack_from("<II", data, optional + 112 + 6*8)
    if symbols or entries or any(debug) or any(
            name.startswith((b".debug", b".zdebug", b".stab", b"/")) for name in names):
        raise ValueError(f"{exe}: unexpected symbol or debug information")
    audit(Path(exe).name, data)
    # Nested dep/src/app/... paths belong to third-party libraries.
    for match in re.finditer(rb"app/[a-zA-Z0-9_/-]+[.]rs", data):
        if (not match.start() or data[match.start()-1] != ord("/")) and not match[0].startswith(b"app/Contents/"):
            raise ValueError(f"{exe}: workspace source path in release")
    if any(tag in data for tag in (b"Possu cache:", b"Possu index:")):
        raise ValueError(f"{exe}: development diagnostics in release")
    print(f"{Path(exe).name}: {len(data)} bytes, no COFF symbols, PE debug data or local build paths",
          file=sys.stderr)


if __name__ == "__main__":
    if sys.argv[1:2] == ["build"]:
        subprocess.run(["cargo", *sys.argv[1:]], env=release_env(), check=True)
    else:
        for exe in sys.argv[1:]:
            verify(exe)
