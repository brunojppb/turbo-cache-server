import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name('check-rust-version.py')
ROOT = pathlib.Path(__file__).resolve().parents[2]


class RustVersionTests(unittest.TestCase):
    def run_check(self, dockerfile, toolchain):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = pathlib.Path(directory.name)
        (root / 'Dockerfile').write_text(dockerfile)
        (root / 'rust-toolchain.toml').write_text(toolchain)
        return subprocess.run([sys.executable, str(SCRIPT), str(root)], capture_output=True, text=True)

    def test_repository_versions_match(self):
        result = subprocess.run([sys.executable, str(SCRIPT), str(ROOT)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_mismatch_fails_and_names_both_versions(self):
        result = self.run_check('ARG RUST_VERSION=1.100.0\n', '[toolchain]\nchannel = "1.100.1"\n')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('1.100.0', result.stderr)
        self.assertIn('1.100.1', result.stderr)

    def test_missing_arg_fails(self):
        result = self.run_check('FROM rust:1.100.0\n', '[toolchain]\nchannel = "1.100.0"\n')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Dockerfile', result.stderr)

    def test_missing_channel_fails(self):
        result = self.run_check('ARG RUST_VERSION=1.100.0\n', '[toolchain]\ncomponents = []\n')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('rust-toolchain.toml', result.stderr)

    def test_matching_versions_pass(self):
        result = self.run_check('ARG RUST_VERSION=1.2.3\n', '[toolchain]\nchannel = "1.2.3"\n')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('Rust 1.2.3 matches', result.stdout)


if __name__ == '__main__':
    unittest.main()
