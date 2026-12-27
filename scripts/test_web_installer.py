import hashlib
import prepare_demos
import importlib.util
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
import zlib

spec = importlib.util.spec_from_file_location("installer", Path(__file__).with_name("prepare-web-installer.py"))
installer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(installer)


class DemoTests(unittest.TestCase):
    def test_only_newer_beta_is_offered(self):
        for beta in ("", "filascan-v0.3.0-beta.19", "filascan-v1.0.2-beta.99"):
            self.assertEqual(prepare_demos.channels("filascan-v1.0.2", beta), {"stable": "1.0.2"})
        self.assertEqual(
            prepare_demos.channels("filascan-v1.0.2", "filascan-v1.0.10-beta.1"),
            {"stable": "1.0.2", "beta": "1.0.10-beta.1"},
        )

    def test_malformed_tag_is_rejected(self):
        with self.assertRaises(ValueError):
            prepare_demos.channels("filascan-v1.0.2", "filascan-v1.0.3")


class PackagingTests(unittest.TestCase):
    def setUp(self):
        self.image = bytearray(b"\xff" * 0x1000000)
        self.image[0] = 0xE9
        table = b"".join(struct.pack("<HBBII16sI", 0x50AA, kind, subtype, offset, size, name.encode(), 0)
                         for kind, subtype, offset, size, name in installer.LAYOUT)
        table += b"\xeb\xeb" + b"\xff" * 14 + hashlib.md5(table).digest()
        self.image[0x8000:0x8000 + len(table)] = table
        self.app = b"\xe9" + b"firmware" * 600
        self.image[0x200000:0x200000 + len(self.app)] = self.app

    def test_preserves_settings_and_selects_new_application(self):
        parts = installer.flash_parts(self.image, self.app)
        device = bytearray(b"\x42" * 0x1000000)
        for _, offset, data in parts:
            # Model sector erasure as performed before each serial flash write.
            end = (offset + len(data) + 4095) // 4096 * 4096
            device[offset:end] = b"\xff" * (end - offset)
            device[offset:offset + len(data)] = data
        for _, _, offset, size, name in installer.LAYOUT:
            if name in ("lic", "nvs", "phy_init", "map", "ota_1"):
                self.assertEqual(device[offset:offset + size], b"\x42" * size, name)
        self.assertEqual(device[0x9000:0xB000], b"\xff" * 8192)
        self.assertEqual(device[0x200000:0x200000 + len(self.app)], self.app)

    def test_rejects_changed_layout(self):
        struct.pack_into("<I", self.image, 0x8000 + 4 * 32 + 4, 0x14000)
        with self.assertRaisesRegex(ValueError, "layout changed"):
            installer.flash_parts(self.image, self.app)

    def test_rejects_mismatched_application(self):
        with self.assertRaisesRegex(ValueError, "images differ"):
            installer.flash_parts(self.image, b"\xe9wrong release")

    def test_rejects_corrupt_partition_table(self):
        self.image[0x8000 + len(installer.LAYOUT) * 32 + 16] ^= 1
        with self.assertRaisesRegex(ValueError, "checksum"):
            installer.flash_parts(self.image, self.app)

    def make_release(self, directory, version):
        directory.mkdir()
        name = f"FilaScan-{version}-ota.bin"
        (directory / name).write_bytes(self.app)
        (directory / "FilaScan-esp32s3.bin").write_bytes(self.image)
        manifest = (f'filename = "{name}"\nversion = "{version}"\n'
                    f'filesize = {len(self.app)}\ncrc32 = "{zlib.crc32(self.app):08x}"\n')
        (directory / "ota.toml").write_text(manifest)
        return manifest

    def test_publishes_separate_channels_and_pins_install_to_the_checked_version(self):
        with TemporaryDirectory() as work:
            root = Path(work)
            stable = self.make_release(root / "stable", "0.2.10")
            beta = self.make_release(root / "beta", "0.3.0-beta.1")
            output = root / "public"
            installer.prepare(root / "stable", output, root / "beta")
            self.assertEqual((output / "ota.toml").read_text(), stable)
            self.assertEqual((output / "ota-beta.toml").read_text(), beta)
            self.assertEqual((output / "releases/0.2.10.toml").read_text(), stable)
            self.assertEqual((output / "releases/0.3.0-beta.1.toml").read_text(), beta)
            self.assertIn('"name": "Spool Scanner"', (output / "manifest.json").read_text())
            self.assertIn('"version": "0.2.10"', (output / "manifest.json").read_text())

    def test_stable_only_deploy_and_wrong_channel_rejection(self):
        with TemporaryDirectory() as work:
            root = Path(work)
            self.make_release(root / "stable", "0.2.10")
            self.make_release(root / "beta", "0.3.0-beta.1")
            output = root / "public"
            installer.prepare(root / "stable", output)
            self.assertFalse((output / "ota-beta.toml").exists())
            with self.assertRaisesRegex(ValueError, "Invalid release version"):
                installer.prepare(root / "beta", output)
            with self.assertRaisesRegex(ValueError, "Invalid release version"):
                installer.prepare(root / "stable", output, root / "stable")


if __name__ == "__main__":
    unittest.main()
