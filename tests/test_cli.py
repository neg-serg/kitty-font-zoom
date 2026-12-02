"""Integration tests for kitty-font-zoom using fake subprocesses and a Unix socket."""

from __future__ import annotations

import json
import os
import socket
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(
    os.environ.get("KITTY_FONT_ZOOM_BIN", ROOT / "target/debug/kitty-font-zoom")
)


class CliTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not BINARY.is_file():
            raise unittest.SkipTest(f"build {BINARY} before running CLI tests")

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="kitty-font-zoom-test-")
        self.addCleanup(self.temp.cleanup)
        base = Path(self.temp.name)
        self.bin = base / "bin"
        self.bin.mkdir()
        self.log = base / "argv.jsonl"
        self.log.touch()
        self.write_fake("hyprctl", self.hyprctl_source())
        self.write_fake("kitten", self.kitten_source())

        self.server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.pid = 100000 + os.getpid()
        while True:
            self.socket_path = f"/tmp/kitty-{self.pid}"
            try:
                self.server.bind(self.socket_path)
                break
            except OSError:
                self.pid += 1
        self.addCleanup(self.remove_socket)

        self.env = os.environ.copy()
        self.env.update(
            {
                "PATH": f"{self.bin}{os.pathsep}{self.env.get('PATH', '')}",
                "FZ_TEST_LOG": str(self.log),
                "FZ_TEST_WINDOW_JSON": json.dumps({"pid": self.pid}),
                "FZ_TEST_HYPRCTL_EXIT": "0",
                "FZ_TEST_KITTEN_EXIT": "0",
                "FZ_TEST_LISTING": "",
            }
        )

    def remove_socket(self):
        self.server.close()
        try:
            os.unlink(self.socket_path)
        except FileNotFoundError:
            pass

    def write_fake(self, name, source):
        path = self.bin / name
        path.write_text(source, encoding="utf-8")
        path.chmod(0o755)

    @staticmethod
    def hyprctl_source():
        return textwrap.dedent(
            f"""\
            #!{sys.executable}
            import json, os, sys
            with open(os.environ["FZ_TEST_LOG"], "a", encoding="utf-8") as log:
                log.write(json.dumps(["hyprctl", *sys.argv[1:]]) + "\\n")
            code = int(os.environ.get("FZ_TEST_HYPRCTL_EXIT", "0"))
            if code:
                raise SystemExit(code)
            sys.stdout.write(os.environ.get("FZ_TEST_WINDOW_JSON", ""))
            """
        )

    @staticmethod
    def kitten_source():
        return textwrap.dedent(
            f"""\
            #!{sys.executable}
            import json, os, sys
            with open(os.environ["FZ_TEST_LOG"], "a", encoding="utf-8") as log:
                log.write(json.dumps(["kitten", *sys.argv[1:]]) + "\\n")
            if sys.argv[-1] == "set-user-vars":
                sys.stdout.write(os.environ.get("FZ_TEST_LISTING", ""))
            code = int(os.environ.get("FZ_TEST_KITTEN_EXIT", "0"))
            if code:
                print("fake kitten failure", file=sys.stderr)
                raise SystemExit(code)
            """
        )

    def run_cli(self, *args, env=None):
        child_env = self.env.copy()
        if env:
            child_env.update(env)
        return subprocess.run(
            [str(BINARY), *args],
            env=child_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
            timeout=5,
        )

    def calls(self):
        return [json.loads(line) for line in self.log.read_text().splitlines()]

    def reset_calls(self):
        self.log.write_text("")

    def assert_quiet_success(self, result):
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"")
        self.assertEqual(result.stderr, b"")

    def expected_hyprctl(self):
        return ["hyprctl", "activewindow", "-j"]

    def expected_kitten(self, *args):
        return ["kitten", "@", "--to", f"unix:{self.socket_path}", *args]

    def test_usage_and_unknown_verb_exit_two(self):
        for args in ((), ("unknown",)):
            with self.subTest(args=args):
                self.reset_calls()
                result = self.run_cli(*args)
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, b"")
                self.assertEqual(
                    result.stderr,
                    b"Usage: kitty-font-zoom up|down|reset|off|on|toggle\n",
                )
                self.assertEqual(self.calls(), [])

    def test_up_down_reset_argv(self):
        for verb, amount in (("up", "+0.5"), ("down", "-0.5"), ("reset", "0")):
            with self.subTest(verb=verb):
                self.reset_calls()
                self.assert_quiet_success(self.run_cli(verb))
                self.assertEqual(
                    self.calls(),
                    [
                        self.expected_hyprctl(),
                        self.expected_kitten("set-font-size", "--", amount),
                    ],
                )

    def test_off_on_keep_doubled_variable_prefix(self):
        for verb in ("off", "on"):
            with self.subTest(verb=verb):
                self.reset_calls()
                self.assert_quiet_success(self.run_cli(verb))
                self.assertEqual(
                    self.calls(),
                    [
                        self.expected_hyprctl(),
                        self.expected_kitten(
                            "set-user-vars", f"font_zoom=font_zoom={verb}"
                        ),
                    ],
                )

    def test_toggle_off_to_on(self):
        self.env["FZ_TEST_LISTING"] = "other=x\nfont_zoom=off\n"
        self.assert_quiet_success(self.run_cli("toggle"))
        self.assertEqual(
            self.calls(),
            [
                self.expected_hyprctl(),
                self.expected_kitten("set-user-vars"),
                self.expected_kitten("set-user-vars", "font_zoom=on"),
            ],
        )

    def test_toggle_on_to_off(self):
        self.env["FZ_TEST_LISTING"] = "font_zoom=on\n"
        self.assert_quiet_success(self.run_cli("toggle"))
        self.assertEqual(self.calls()[-1][-1], "font_zoom=off")

    def test_toggle_missing_or_other_value_defaults_off(self):
        for listing in ("", "font_zoom=pause\n", "other=off\n"):
            with self.subTest(listing=listing):
                self.reset_calls()
                self.env["FZ_TEST_LISTING"] = listing
                self.assert_quiet_success(self.run_cli("toggle"))
                self.assertEqual(self.calls()[-1][-1], "font_zoom=off")

    def test_hyprctl_failure_is_quiet_early_success(self):
        result = self.run_cli("up", env={"FZ_TEST_HYPRCTL_EXIT": "1"})
        self.assert_quiet_success(result)
        self.assertEqual(self.calls(), [self.expected_hyprctl()])

    def test_invalid_or_empty_pid_is_quiet_early_success(self):
        for document in ("not-json", "{}", '{"pid":null}', '{"pid":false}'):
            with self.subTest(document=document):
                self.reset_calls()
                result = self.run_cli("up", env={"FZ_TEST_WINDOW_JSON": document})
                self.assert_quiet_success(result)
                self.assertEqual(self.calls(), [self.expected_hyprctl()])

    def test_missing_socket_is_quiet_early_success(self):
        missing_pid = self.pid + 1000
        result = self.run_cli(
            "up", env={"FZ_TEST_WINDOW_JSON": json.dumps({"pid": missing_pid})}
        )
        self.assert_quiet_success(result)
        self.assertEqual(self.calls(), [self.expected_hyprctl()])

    def test_kitten_failure_is_ignored_and_silent(self):
        result = self.run_cli("up", env={"FZ_TEST_KITTEN_EXIT": "9"})
        self.assert_quiet_success(result)
        self.assertEqual(len(self.calls()), 2)


if __name__ == "__main__":
    unittest.main()
