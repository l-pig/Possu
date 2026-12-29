"""Check direct Cargo dependencies, including renamed, optional and target-specific ones."""
import json
import subprocess
from pathlib import Path

workspace = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
    cwd=workspace,
))
violations = []
for package in metadata["packages"]:
    name = package["name"]
    dependencies = {dep["name"] for dep in package["dependencies"]}
    if name != "possu-platform-windows":
        for dep in sorted(dependencies & {"windows", "windows-sys", "winapi", "windows-registry"}):
            violations.append(f"{name} directly imports {dep}")
    if name != "possu-platform" and "possu-platform-windows" in dependencies:
        violations.append(f"{name} bypasses possu-platform")
    if name in {"possu", "possu-ui"}:
        for target in package["targets"]:
            if "custom-build" in target["kind"]:
                continue
            source = Path(target["src_path"]).read_text(encoding="utf-8")
            if "#![forbid(unsafe_code)]" not in source.splitlines():
                violations.append(f"{target['src_path']} must forbid unsafe code")
if violations:
    raise SystemExit("\n".join(violations))
print("Platform boundaries verified for", len(metadata["packages"]), "workspace packages")
