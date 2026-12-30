"""Regression tests for the release artifact gate. No compiler or installed app required."""
import struct
import tempfile
import unittest
from pathlib import Path

from windows_release import ROOT, audit, audit_payload, verify


class ReleaseChecks(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name)/"sample.exe"
        self.pe = 128
        self.data = bytearray(1024)
        self.data[:2] = b"MZ"
        struct.pack_into("<I", self.data, 60, self.pe)
        struct.pack_into("<4sHHIIIHH", self.data, self.pe, b"PE\0\0", 0x8664, 1, 0, 0, 0, 240, 0)
        struct.pack_into("<H", self.data, self.pe+24, 0x20b)
        self.section = self.pe + 24 + 240
        self.data[self.section:self.section+5] = b".text"

    def test_clean(self):
        self.path.write_bytes(self.data)
        verify(self.path)

    def test_debug_data(self):
        for offset, value in [(self.pe+12, b"\x01"), (self.pe+16, b"\x01"),
                              (self.pe+24+112+48, b"\x01"), (self.section, b".debug"),
                              (self.section, b"/134")]:
            with self.subTest(offset=offset, value=value):
                data = self.data.copy()
                data[offset:offset+len(value)] = value
                self.path.write_bytes(data)
                with self.assertRaisesRegex(ValueError, "symbol or debug"):
                    verify(self.path)

    def test_sensitive_payload(self):
        for encoding in ("utf-8", "utf-16le"):
            for value in ("-----BEGIN PRIVATE KEY-----", "-----BEGIN OPENSSH PRIVATE KEY-----",
                          "ghp_" + "x"*36, "github_pat_" + "y"*50, "sk-proj-" + "z"*32):
                with self.subTest(encoding=encoding, prefix=value[:4]):
                    self.path.write_bytes(self.data + b"!" + value.encode(encoding))
                    with self.assertRaisesRegex(ValueError, "private key|API token") as error:
                        verify(self.path)
                    self.assertNotIn(value, str(error.exception))

    def test_payload_includes_external_resources(self):
        folder = self.path.parent
        nested = folder/"resources"/"icons"
        nested.mkdir(parents=True)
        (nested/"sample.svg").write_text("-----BEGIN RSA PRIVATE KEY-----")
        with self.assertRaisesRegex(ValueError, "private key"):
            audit_payload(folder)

    def test_dev_files(self):
        for name in ("fonts/.env.local", "licenses/user.PFX", "resources/secret.key",
                     "resources/.git/config", "bin/possu.pdb", "resources/main.rs"):
            with self.assertRaisesRegex(ValueError, "development or key"):
                audit(name, b"")
        audit("licenses/ThirdParty.txt", b"-----BEGIN PUBLIC KEY----- ghp_example")

    def test_workspace_sources(self):
        self.path.write_bytes(self.data + b"dep/src/app/popup.rs\0app/42")
        verify(self.path)
        self.path.write_bytes(self.data + b"app/desktop/index.rs")
        with self.assertRaisesRegex(ValueError, "workspace source path"):
            verify(self.path)

    def test_dev_messages(self):
        for marker in (b"Possu index:", b"Possu cache:"):
            self.path.write_bytes(self.data + marker)
            with self.assertRaisesRegex(ValueError, "development diagnostics"):
                verify(self.path)

    def test_private_paths(self):
        for encoding in ("utf-8", "utf-16le"):
            with self.subTest(encoding=encoding):
                self.path.write_bytes(self.data + str(ROOT).encode(encoding))
                with self.assertRaisesRegex(ValueError, "local build path"):
                    verify(self.path)


if __name__ == "__main__":
    unittest.main()
