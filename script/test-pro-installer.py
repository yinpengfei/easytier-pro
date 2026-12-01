"""Run as root on Linux; all binaries/service commands are isolated fakes.

No real service is stopped or changed. Test files live in one temporary directory.
"""
import hashlib
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest

INSTALLER = Path(__file__).with_name('install-pro.sh').resolve()


class InstallerTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix='pro-installer-test-')
        self.root = Path(self.tmp.name)
        self.bin = self.root / 'bin'
        self.tools = self.root / 'tools'
        self.packages = self.root / 'packages'
        for directory in [self.bin, self.tools, self.packages]:
            directory.mkdir()
        self.active = self.root / 'active'
        self.active.touch()
        self.events = self.root / 'events'
        self.events.touch()
        self.configuration = self.root / 'network.toml'
        self.configuration.write_text('network_name = "keep-me"\n')
        self.write_executable(self.bin / 'easytier-core', '#!/bin/sh\necho old-core\n')
        self.write_executable(self.bin / 'easytier-cli', '#!/bin/sh\necho old-cli\n')
        systemctl = r'''#!/bin/sh
case "$1" in
  cat) [ "$2" = easytier ] || exit 1; cat "$TEST_ROOT/network.toml" ;;
  show) echo "{ path=$TEST_ROOT/bin/easytier-core ; argv[]=redacted ; }" ;;
  is-active) test -f "$TEST_ROOT/active" ;;
  stop) echo stop >> "$TEST_ROOT/events"; rm -f "$TEST_ROOT/active" ;;
  start)
    echo start >> "$TEST_ROOT/events"
    if [ -f "$TEST_ROOT/fail-new" ] && grep -q new-core "$TEST_ROOT/bin/easytier-core"; then exit 1; fi
    touch "$TEST_ROOT/active" ;;
  *) exit 1 ;;
esac
'''
        self.write_executable(self.tools / 'systemctl', systemctl)
        self.write_executable(self.tools / 'uname', '#!/bin/sh\ncase "$1" in -s) echo Linux;; -m) echo x86_64;; esac\n')
        self.env = {**os.environ, 'PATH': f'{self.tools}:{os.environ["PATH"]}', 'TEST_ROOT': str(self.root)}
        # systemd's runtime directory is present on the test build machine.
        if not Path('/run/systemd/system').is_dir():
            self.skipTest('Run on a Linux systemd host (service calls are mocked).')
        self.make_package()

    def tearDown(self):
        self.tmp.cleanup()

    @staticmethod
    def write_executable(path, text):
        path.write_text(text)
        path.chmod(0o755)

    def make_package(self, extra=None):
        self.asset = self.packages / 'easytier-pro-linux-x86_64.tar.gz'
        with tarfile.open(self.asset, 'w:gz') as archive:
            for name, value in [('easytier-core', b'#!/bin/sh\necho new-core\n'), ('easytier-cli', b'#!/bin/sh\necho new-cli\n')]:
                member = tarfile.TarInfo(name)
                member.size = len(value)
                member.mode = 0o755
                archive.addfile(member, io.BytesIO(value))
            if extra is not None:
                archive.addfile(extra, io.BytesIO(b''))
        self.asset.with_name(self.asset.name + '.sha256').write_text(hashlib.sha256(self.asset.read_bytes()).hexdigest() + '  ' + self.asset.name + '\n')

    def run_installer(self, *options):
        return subprocess.run(['sh', str(INSTALLER), '--service', 'easytier', '--bin-dir', str(self.bin), '--state-dir', str(self.root / 'state'), '--package-dir', str(self.packages), '--health-timeout', '3', *options], env=self.env, text=True, capture_output=True, timeout=20)

    def assert_preserved_config(self):
        self.assertEqual(self.configuration.read_text(), 'network_name = "keep-me"\n')

    def test_upgrade_preserves_config_and_backups(self):
        result = self.run_installer()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('new-core', (self.bin / 'easytier-core').read_text())
        backups = list((self.root / 'state' / 'backups').glob('*/easytier-core'))
        self.assertEqual(len(backups), 1)
        self.assertIn('old-core', backups[0].read_text())
        self.assertTrue(self.active.exists())
        self.assert_preserved_config()

    def test_failed_start_restores_previous_binaries_and_service(self):
        (self.root / 'fail-new').touch()
        result = self.run_installer()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('old-core', (self.bin / 'easytier-core').read_text())
        self.assertIn('old-cli', (self.bin / 'easytier-cli').read_text())
        self.assertTrue(self.active.exists())
        self.assert_preserved_config()

    def test_checksum_failure_does_not_stop_service(self):
        with self.asset.open('ab') as stream:
            stream.write(b'corruption')
        result = self.run_installer()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('SHA-256 mismatch', result.stderr)
        self.assertEqual(self.events.read_text(), '')
        self.assert_preserved_config()

    def test_archive_path_traversal_is_rejected(self):
        self.make_package(tarfile.TarInfo('../escaped'))
        result = self.run_installer()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Unsafe/unexpected archive entry', result.stderr)
        self.assertEqual(self.events.read_text(), '')
        self.assertFalse((self.root / 'escaped').exists())

    def test_symlink_archive_is_rejected(self):
        member = tarfile.TarInfo('LICENSE')
        member.type = tarfile.SYMTYPE
        member.linkname = '/etc/passwd'
        self.make_package(member)
        result = self.run_installer()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('regular files only', result.stderr)
        self.assertEqual(self.events.read_text(), '')

    def test_inspect_does_not_create_backups_or_stop_service(self):
        result = self.run_installer('--check')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.root / 'state').exists())
        self.assertEqual(self.events.read_text(), '')

    def test_stopped_service_stays_stopped(self):
        self.active.unlink()
        result = self.run_installer()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(self.active.exists())
        self.assertEqual(self.events.read_text(), '')

    def test_repeated_identical_install_does_not_restart_or_duplicate_backup(self):
        for _ in range(2):
            result = self.run_installer()
            self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(list((self.root / 'state' / 'backups').glob('*/install.txt'))), 1)
        self.assertEqual(self.events.read_text(), 'stop\nstart\n')
        self.assertIn('no restart', result.stdout)
        self.assert_preserved_config()


if __name__ == '__main__':
    if os.geteuid() != 0:
        raise SystemExit('Run the isolated installer tests as root.')
    unittest.main(verbosity=2)
