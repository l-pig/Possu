"""Check direct Cargo dependencies, including renamed, optional and target-specific ones."""
import json
import re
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
    # Keep the application dependency graph confined to Windows targets.
    # Build scripts and host-side tooling may run under WSL.
    for dep in package["dependencies"]:
        if dep["kind"] is None and name in {
                "possu", "possu-ui", "possu-platform", "possu-platform-windows",
                "possu-clipboard", "possu-files", "possu-search", "possu-preview",
        } and dep["target"] != "cfg(windows)":
            violations.append(f"{name} enables {dep['name']} outside the Windows target")
    dependencies = {dep["name"] for dep in package["dependencies"]}
    for dep in sorted(dependencies & {"rfd", "win-msgbox"}):
        violations.append(f"{name} imports {dep} instead of using Possu dialogs")
    for dep in sorted(dependencies & {"windows-registry", "win-desktop-utils", "wmi"}):
        violations.append(f"{name} imports a retired platform dependency {dep}")
    if name != "possu-platform-windows":
        for path in (Path(package["manifest_path"]).parent / "src").rglob("*.rs"):
            source = path.read_text(encoding="utf-8")
            if re.search(r'\bos::windows\b|"(LOCALAPPDATA|APPDATA|WINDIR)"', source):
                violations.append(f"{path.relative_to(workspace)} uses Windows-only APIs or directories")
        for dep in sorted(dependencies & {"windows", "windows-sys", "winapi", "windows-registry",
                                          "win-desktop-utils", "winapi-util", "clipboard-win", "windows-service", "interprocess", "known-folders"}):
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
# The launcher uses CPUI for scale, clipping, title-bar dragging and focus.
# Desktop fixtures may still inject input or inspect the actual window size.
popup = workspace / "crates/platform-windows/src/popup.rs"
for symbol in sorted(set(re.findall(
        r"\b(?:Dwm\w*|HiDpi|\w*DpiForWindow|GetForegroundWindow|GetActiveWindow|"
        r"GetCursorPos|GetWindowRect|SetWindowRgn|WM_(?:NC)?ACTIVATE|WM_(?:SET|KILL)FOCUS|"
        r"WM_(?:MOUSEMOVE|LBUTTONDOWN|LBUTTONUP|CAPTURECHANGED))\b",
        popup.read_text(encoding="utf-8")))):
    violations.append(f"launcher bypasses CPUI with {symbol}")
# Every screen tool shares the thread queue with helper windows and hotkeys.
native = workspace / "crates/platform-windows/src/native"
for path, symbols in [
    (native.with_suffix(".rs"), "EnumWindows|GetWindowRect|IsWindowVisible|IsIconic|ScreenToClient|ChildWindowFromPointEx"),
    (native.parent / "icons.rs", "SHGetFileInfoW|DrawIconEx|CreateDIBSection|DestroyIcon"),
    (native.parent / "links.rs", "CoCreateInstance|CoInitializeEx|GetArguments|GetPath"),
    (native.parent / "popup.rs", "GetWindowLongW|SetWindowLongW|SetWindowPos|SystemParametersInfoW|SetWindowSubclass|DefSubclassProc|RemoveWindowSubclass|GetKeyState|GetWindowThreadProcessId|GetCurrentThreadId"),
    (native.parent / "shell.rs", "LockWorkStation|SHEmptyRecycleBinW"),
    (native / "record/preview.rs", "MessageBoxW"),
    (native / "record/controls.rs", "CreateRoundRectRgn|SetWindowRgn|SetLayeredWindowAttributes|SetWindowDisplayAffinity|GetWindowLongPtrW|SetWindowLongPtrW"),
    (native / "scroll.rs", "WindowFromPoint|GetAncestor|GetDesktopWindow|SetWindowRgn|GdiFlush|DwmFlush"),
    (native / "record.rs", "GdiFlush|DwmFlush"),
    (native / "surface.rs", "DeleteObject|DeleteDC"),
    (native / "cursor.rs", "DeleteObject"),
    (native / "scroll/wheel.rs", "WindowFromPoint|GetAncestor|GetDesktopWindow"),
]:
    production = path.read_text(encoding="utf-8").split("#[cfg(test)]\nmod tests")[0]
    for name in re.findall(rf"\b({symbols})\s*\(", production):
        violations.append(f"{path.relative_to(workspace)} directly calls {name}")
# Process metrics are sampled by sysinfo. Never force the OS to evict pages.
for path in native.parent.rglob("*.rs"):
    for name in re.findall(r"\b((?:K32)?(?:GetProcessMemoryInfo|EmptyWorkingSet)|SetProcessWorkingSetSize(?:Ex)?)\b",
                           path.read_text(encoding="utf-8")):
        violations.append(f"{path.relative_to(workspace)} uses native memory management via {name}")
# Keep the CPUI activation channel, run loop and foreground identity checks
# independent of raw platform handles. Native fixture drivers live in tests.rs.
for path in (native.parent / "standby.rs", native.parent / "clipboard.rs"):
    if re.search(r"\b(?:windows_sys|windows::Win32|winapi|HWND|WM_\w+)\b", path.read_text(encoding="utf-8")):
        violations.append(f"{path.relative_to(workspace)} directly uses a native API")
for path in (native.with_suffix(".rs"), native / "session.rs", native / "scroll.rs",
             native / "record/preview.rs", native / "record/frame.rs"):
    production = path.read_text(encoding="utf-8").split("#[cfg(test)]\nmod tests")[0]
    for name in re.findall(r"\b(CreateMutexW|FindWindowW|GetCursorPos|SHFileOperationW|GetForegroundWindow)\s*\(", production):
        violations.append(f"{path.relative_to(workspace)} directly calls {name}")
# The pin and its cross-process control path have no native handle contract.
for path in [native / "pinned.rs", native.parent / "pins.rs", native.parent / "pin_shortcut.rs",
             workspace / "crates/capture/src/pin.rs"]:
    if re.search(r"\b(?:windows_sys|windows|winapi|HWND|HDC|WM_\w+|VK_\w+|raw_window_handle)\b",
                 path.read_text(encoding="utf-8")):
        violations.append(f"{path.relative_to(workspace)} bypasses the portable pin backend")
# All screen tools receive physical keys through winit.
for path in [native.with_suffix(".rs"), *(native / f"{module}.rs" for module in
             ("session", "text", "properties", "ruler", "sampler", "tests")),
             workspace / "crates/capture/src/keyboard.rs"]:
    if re.search(r"\b(?:VK_\w+|GetKeyState|GetAsyncKeyState|VIRTUAL_KEY)\b", path.read_text(encoding="utf-8")):
        violations.append(f"{path.relative_to(workspace)} bypasses physical editor keys")
# Editing, including text and pen input, belongs to the software overlay.
for path in [native / "draw.rs", native / "text.rs", native / "session.rs",
             *native.joinpath("draw").glob("*.rs")]:
    if re.search(r"\b(?:HDC|HFONT|Gdi\w*|GetPointer\w*|Imm\w+|WM_IME_\w+|WM_POINTER\w*|"
                 r"WM_PAINT|BitBlt|TextOutW|CreateFontW|RoundRect|GetTextExtent\w*)\b",
                 path.read_text(encoding="utf-8")):
        violations.append(f"{path.relative_to(workspace)} bypasses the software overlay")
for path in [native.with_suffix(".rs"), *native.rglob("*.rs")]:
    if path.name == "tests.rs":
        continue
    production = path.read_text(encoding="utf-8").split("#[cfg(test)]\nmod tests")[0]
    if re.search(r"\b(?:SetProcessDpiAwarenessContext|GetDpiForSystem|SPI_GETWORKAREA)\b", production):
        violations.append(f"{path.relative_to(workspace)} bypasses display scaling or work area adapters")
    if re.search(r"\b(?:GetMessageW|TranslateMessage|DispatchMessageW|PostQuitMessage|SetTimer|KillTimer|"
                 r"RegisterClassW|CreateWindowExW|DefWindowProcW|GetKeyState|VK_\w+|PostMessageW|"
                 r"GetCapture|SetCapture|ReleaseCapture)\b",
                 production):
        violations.append(f"{path.relative_to(workspace)} bypasses the shared screen event loop")
    messages = set(re.findall(r"\bWM_\w+\b", production))
    if messages:
        violations.append(f"{path.relative_to(workspace)} uses native window messages {sorted(messages)}")
# Check each graph separately. A workspace build unifies features and can hide leaks.
for flags in ([], ["--no-default-features"]):
    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "-p", "possu-search", "--target", "x86_64-pc-windows-gnu",
        "--edges", "normal", "--prefix", "none", *flags,
    ], cwd=workspace, text=True)
    packages = {line.split()[0] for line in tree.splitlines() if line}
    forbidden = {"arboard", "global-hotkey", "possu-clipboard", "possu-capture", "cpui", "cpui-desktop"}
    if flags:
        forbidden.update({"memmap2", "windows", "crc32fast"})
    for dep in sorted(forbidden & packages):
        violations.append(f"possu-search {flags} pulls in {dep}")
# Screen tools and test drivers can own handles. The launcher cannot.
host = workspace / "crates/ui/src/desktop/host.rs"
for path in [host, *host.with_suffix("").rglob("*.rs")]:
    if re.search(r"\b(?:windows_sys|windows::Win32|winapi|HWND|raw_window_handle|WM_\w+)\b", path.read_text(encoding="utf-8")):
        violations.append(f"{path.relative_to(workspace)} uses native launcher handles")
# No direct bindings or raw handle adapter in the desktop backend.
desktop_deps = subprocess.check_output([
    "cargo", "tree", "--locked", "-p", "possu-platform-windows",
    "--target", "x86_64-pc-windows-gnu", "--no-default-features",
    "--features", "native-extras", "--edges", "normal", "--depth", "1", "--prefix", "none",
], cwd=workspace, text=True)
for dep in {line.split()[0] for line in desktop_deps.splitlines() if line} & {
        "windows", "windows-sys", "winapi", "winapi-util", "raw-window-handle"}:
    violations.append(f"desktop-only backend directly imports {dep}")
# A desktop-only build must not compile volume readers or screen capture.
tree = subprocess.check_output([
    "cargo", "tree", "--locked", "-p", "possu", "--target", "x86_64-pc-windows-gnu",
    "--no-default-features", "--features", "desktop", "--edges", "normal,features",
    "--prefix", "none",
], cwd=workspace, text=True)
for item in ("possu-capture ", 'windows feature "ApplicationModel_DataTransfer"',
             'possu-platform feature "capture"',
             'possu-search feature "native-index"', 'possu-platform-windows feature "native-index"',
             'windows feature "Win32_Media_MediaFoundation"'):
    if item in tree:
        violations.append(f"desktop-only build pulls in {item}")
tree = subprocess.check_output([
    "cargo", "tree", "--locked", "-p", "possu", "--target", "x86_64-pc-windows-gnu",
    "--edges", "normal,features", "--prefix", "none",
], cwd=workspace, text=True)
if 'windows feature "Win32_Media_MediaFoundation"' in tree:
    violations.append("default build pulls in Media Foundation")
# Check actual resolved features, including those enabled via another crate.
for features, expected in {
    "desktop-core": "",
    "visual-core": "",
    "native-index": "native-index",
    "index-service": "index-service,native-index",
    "desktop": "desktop,links,native-extras",
    "native-index,screen-core": "capture,desktop,native-index",
}.items():
    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "-p", "possu", "--target", "x86_64-pc-windows-gnu",
        "--no-default-features", "--features", features, "--edges", "normal",
        "--prefix", "none", "--format", "{p}|{f}",
    ], cwd=workspace, text=True)
    for line in tree.splitlines():
        package, _, enabled = line.removesuffix(" (*)").partition("|")
        if package.startswith(("auto-launch ", "rightkit-autostart ", "windows-registry ")) and "desktop" not in expected:
            violations.append(f"{features} pulls in Windows login services")
        if package.startswith("possu-platform-windows ") and enabled != expected:
            violations.append(f"{features} enables native backend features {enabled}")
        if "screen-core" in features:
            if package.startswith("possu-ui ") and "native-extras" in enabled:
                violations.append(f"{features} enables native UI extras")
        elif package.startswith("possu-capture "):
            violations.append(f"{features} pulls in screen tools")
if violations:
    raise SystemExit("\n".join(violations))
print("Platform boundaries verified for", len(metadata["packages"]), "workspace packages")
