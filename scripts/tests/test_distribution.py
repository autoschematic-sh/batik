import argparse
import hashlib
import importlib.util
import io
from pathlib import Path
import plistlib
import tempfile
import tarfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]


def module(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / f"{name}.py")
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


packager = module("package-release")
downloads = module("download-manifest")
runtime = module("fetch-runtime")


class Distribution(unittest.TestCase):
    def test_staged_helpers_match_desktop_runtime_lookup_on_all_platforms(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "source"
            binary.write_bytes(b"fixture executable")
            notices = root / "notices"
            notices.mkdir()
            (notices / "LICENSE").write_text("fixture notice")
            for platform, directory, suffix in [
                ("linux-x86_64", "usr/bin", ""),
                ("macos-universal", "Contents/MacOS", ""),
                ("windows-x86_64", "bin", ".exe"),
            ]:
                args = argparse.Namespace(platform=platform, output=root / platform,
                    binary=binary, autoschematic=binary, lsp=binary, licenses=notices,
                    neovim=None, version="0.1.0", bundle_id="sh.autoschematic.batik")
                bundle, bindir = packager.stage(args)
                self.assertEqual(bindir, bundle / directory)
                for name in ("batik", "autoschematic", "autoschematic-lsp"):
                    self.assertEqual((bindir / (name + suffix)).read_bytes(), binary.read_bytes())
                if platform == "macos-universal":
                    with (bundle / "Contents/Info.plist").open("rb") as stream:
                        self.assertEqual(plistlib.load(stream)["CFBundleExecutable"], "batik")
                with self.assertRaises(FileExistsError):
                    packager.stage(args)

    def test_download_manifest_only_advertises_real_artifacts_with_final_hashes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            artifact = root / "Batik-linux-x86_64.AppImage"
            artifact.write_bytes(b"final signed or packaged bytes")
            result = downloads.manifest("0.1.0", "https://example.com/releases/v0.1.0", root)
            self.assertEqual(len(result["downloads"]), 1)
            self.assertEqual(result["downloads"][0]["platform"], "linux-x86_64")
            self.assertEqual(result["downloads"][0]["sha256"], hashlib.sha256(artifact.read_bytes()).hexdigest())
            self.assertTrue(result["downloads"][0]["url"].endswith(artifact.name))
            with self.assertRaises(ValueError):
                downloads.manifest("0.1.0", "http://example.com", root)

    def test_absent_release_assets_do_not_produce_download_links(self):
        with tempfile.TemporaryDirectory() as temp:
            with self.assertRaises(ValueError):
                downloads.manifest("0.1.0", "https://example.com", Path(temp))

    def test_runtime_archive_is_verified_before_installing_helpers(self):
        archive = io.BytesIO()
        with tarfile.open(fileobj=archive, mode="w:gz") as tar:
            for name in ("autoschematic", "autoschematic-lsp", "LICENSE"):
                data = f"fixture {name}".encode()
                info = tarfile.TarInfo(name)
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
        contents = archive.getvalue()
        digest = hashlib.sha256(contents).hexdigest()
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with patch.object(runtime.urllib.request, "urlopen", return_value=io.BytesIO(contents)):
                runtime.fetch("0.14.8", "x86_64-unknown-linux-gnu", digest, root / "good")
            self.assertTrue((root / "good/autoschematic-lsp").is_file())
            with patch.object(runtime.urllib.request, "urlopen", return_value=io.BytesIO(contents)):
                with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                    runtime.fetch("0.14.8", "x86_64-unknown-linux-gnu", "0" * 64, root / "bad")
            self.assertFalse((root / "bad").exists())


if __name__ == "__main__":
    unittest.main()
