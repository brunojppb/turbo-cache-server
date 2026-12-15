import os
import pathlib
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name('require-new-tag.sh')
ENV = {
    **os.environ,
    'GIT_AUTHOR_NAME': 'test',
    'GIT_AUTHOR_EMAIL': 'test@example.com',
    'GIT_COMMITTER_NAME': 'test',
    'GIT_COMMITTER_EMAIL': 'test@example.com',
    'GIT_CONFIG_COUNT': '2',
    'GIT_CONFIG_KEY_0': 'commit.gpgsign',
    'GIT_CONFIG_VALUE_0': 'false',
    'GIT_CONFIG_KEY_1': 'tag.gpgsign',
    'GIT_CONFIG_VALUE_1': 'false',
}


def git(cwd, *args):
    subprocess.run(['git', *args], cwd=cwd, env=ENV, check=True, capture_output=True)


class RequireNewTagTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = pathlib.Path(directory.name)
        self.origin = self.root / 'origin.git'
        self.work = self.root / 'work'
        self.work.mkdir()
        git(self.root, 'init', '--bare', str(self.origin))
        git(self.work, 'init')
        git(self.work, 'remote', 'add', 'origin', str(self.origin))
        git(self.work, 'commit', '--allow-empty', '-m', 'first')

    def run_script(self, version):
        return subprocess.run(['bash', str(SCRIPT), version], cwd=self.work, env=ENV, capture_output=True, text=True)

    def test_existing_tag_fails(self):
        git(self.work, 'tag', '5.0.0')
        git(self.work, 'push', 'origin', '5.0.0')
        result = self.run_script('5.0.0')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('already exists', result.stdout + result.stderr)

    def test_missing_tag_passes(self):
        result = self.run_script('5.0.0')
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_unreachable_origin_fails(self):
        git(self.work, 'remote', 'set-url', 'origin', str(self.root / 'missing.git'))
        result = self.run_script('5.0.0')
        self.assertNotEqual(result.returncode, 0)


if __name__ == '__main__':
    unittest.main()
