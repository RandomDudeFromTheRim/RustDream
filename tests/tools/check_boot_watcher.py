"""Exercise boot completion gates without starting a game server."""
import os
from pathlib import Path
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
from winproc import run


class BootWatcherChecks(unittest.TestCase):
    def run_world(self, message, until_complete=False, exit_code=0):
        with tempfile.TemporaryDirectory(prefix="rustdream-boot-check-") as temporary:
            folder = Path(temporary)
            world = folder / "world.dmb"
            world.write_text(f"print({message!r}, flush=True)\nraise SystemExit({exit_code})\n",
                             encoding="utf-8")
            command = [sys.executable, str(ROOT / "tools/scripts/watch_boot.py"),
                       "--exe", sys.executable, "--dmb", str(world),
                       "--logs", str(folder / "logs"), "--max-sec", "5"]
            if until_complete:
                command.append("--until-init-complete")
            result = run(command, capture_output=True, text=True, timeout=15,
                         env=dict(os.environ, TEMP=temporary, TMP=temporary))
            return result.returncode, result.stdout + result.stderr

    def test_listening_mode_requires_world_milestone_before_launch(self):
        result = run([sys.executable, str(ROOT / "tools/scripts/watch_boot.py"),
                      "--dmb", "missing-world.dmb", "--", "--listen", "127.0.0.1:0"],
                     capture_output=True, text=True, timeout=5)
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertIn("add --until-init-complete", result.stderr)
        self.assertNotIn("no such .dmb", result.stderr)

    def test_world_completion_does_not_require_headless_mc_line(self):
        code, output = self.run_world("Initializations complete", True)
        self.assertEqual(code, 0, output)

    def test_mc_return_is_not_world_completion(self):
        code, output = self.run_world("MC initialized at tick 21, wall_seconds=1", True)
        self.assertEqual(code, 2, output)
        self.assertIn("World initialization did not complete", output)

    def test_default_mode_accepts_mc_return(self):
        code, output = self.run_world("MC initialized at tick 21, wall_seconds=1")
        self.assertEqual(code, 0, output)

    def test_clean_exit_without_milestone_is_failure(self):
        code, output = self.run_world("", True)
        self.assertEqual(code, 2, output)

    def test_process_failure_is_preserved(self):
        code, output = self.run_world("", True, 7)
        self.assertEqual(code, 7, output)

    def test_dm_runtime_headers_are_counted(self):
        code, output = self.run_world(
            "[12:00:00] Runtime in code/example.dm,1: cannot read null\nInitializations complete", True)
        self.assertEqual(code, 0, output)
        self.assertIn("1 runtime error lines", output)


if __name__ == "__main__":
    unittest.main()
