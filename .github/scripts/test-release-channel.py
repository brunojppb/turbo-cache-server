import pathlib
import subprocess
import sys
import unittest

SCRIPT = pathlib.Path(__file__).with_name('release-channel.py')


def run(*args):
    return subprocess.run([sys.executable, str(SCRIPT), *args], capture_output=True, text=True)


class ReleaseChannelTests(unittest.TestCase):
    def test_stable_versions(self):
        for version in ['1.0.0', '10.20.30']:
            with self.subTest(version=version):
                result = run(version)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, 'prerelease=false\n')

    def test_prerelease_versions(self):
        for version in ['2.0.0-rc.1', '1.0.0-alpha', '1.0.0-0.3.7']:
            with self.subTest(version=version):
                result = run(version)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, 'prerelease=true\n')

    def test_missing_argument_fails(self):
        result = run()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, '')


if __name__ == '__main__':
    unittest.main()
