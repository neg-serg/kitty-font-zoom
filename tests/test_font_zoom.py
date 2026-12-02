"""Offline tests for font_zoom.py; no Kitty process or display is required."""

from __future__ import annotations

import importlib.util
import math
import sys
import types
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("font_zoom_under_test", ROOT / "font_zoom.py")
assert SPEC is not None and SPEC.loader is not None
font_zoom = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = font_zoom
SPEC.loader.exec_module(font_zoom)


class Window:
    def __init__(self, os_window_id: int):
        self.os_window_id = os_window_id


class Boss:
    """Records the private per-OS-window changer used by the watcher."""

    def __init__(self, ids=(1,)):
        self.os_window_map = {window_id: object() for window_id in ids}
        self.private_changes = []

    def _change_font_size(self, sizes):
        self.private_changes.append(sizes)


class PublicBoss:
    """A Kitty version without Boss._change_font_size."""

    def __init__(self, ids=(1,)):
        self.os_window_map = {window_id: object() for window_id in ids}
        self.public_changes = []

    def change_font_size(self, *args):
        self.public_changes.append(args)


class FontZoomTests(unittest.TestCase):
    def setUp(self):
        for name in (
            "_anchors",
            "_first_seen",
            "_last_pixels",
            "_last_self_change",
            "_paused",
        ):
            getattr(font_zoom, name).clear()

        self.now = 100.0
        self.sizes = {1: (1000, 1000)}
        self.fonts = {1: 12.0}
        self.options = types.SimpleNamespace(font_size=12.0)
        self.boss = Boss()

        kitty = types.ModuleType("kitty")
        fast_data_types = types.ModuleType("kitty.fast_data_types")
        fast_data_types.get_os_window_size = self.get_os_window_size
        fast_data_types.os_window_font_size = lambda window_id: self.fonts.get(window_id)
        fast_data_types.get_options = lambda: self.options
        kitty.fast_data_types = fast_data_types
        self.modules = mock.patch.dict(
            sys.modules,
            {"kitty": kitty, "kitty.fast_data_types": fast_data_types},
        )
        self.modules.start()
        self.clock = mock.patch.object(font_zoom.time, "monotonic", side_effect=lambda: self.now)
        self.clock.start()

    def tearDown(self):
        self.clock.stop()
        self.modules.stop()

    def get_os_window_size(self, window_id):
        size = self.sizes.get(window_id)
        if size is None:
            return None
        return {"width": size[0], "height": size[1]}

    def resize(self, window_id=1):
        font_zoom.on_resize(self.boss, Window(window_id), {})

    def set_user_var(self, value, key="font_zoom", window_id=1):
        font_zoom.on_set_user_var(
            self.boss, Window(window_id), {"key": key, "value": value}
        )

    def seed_anchor(self, window_id=1, *, current=None, anchor_font=12.0):
        self.sizes[window_id] = (100, 100)
        self.fonts[window_id] = anchor_font if current is None else current
        self.boss.os_window_map.setdefault(window_id, object())
        font_zoom._anchors[window_id] = font_zoom.Anchor(
            width=100, height=100, font_size=anchor_font
        )
        font_zoom._first_seen[window_id] = (
            self.now - font_zoom.STARTUP_SETTLE - 1.0
        )
        font_zoom._last_pixels[window_id] = (100, 100)

    def test_startup_anchor_and_settle_updates(self):
        self.sizes[1] = (1000, 800)
        self.resize()
        self.assertEqual(
            font_zoom._anchors[1],
            {"width": 1000, "height": 800, "font_size": 12.0},
        )
        self.assertEqual(font_zoom._first_seen[1], 100.0)
        self.assertEqual(self.boss.private_changes, [])

        self.now = 101.0
        self.sizes[1] = (1200, 900)
        self.fonts[1] = 13.5
        self.resize()
        self.assertEqual(
            font_zoom._anchors[1],
            {"width": 1200, "height": 900, "font_size": 13.5},
        )
        self.assertEqual(self.boss.private_changes, [])

    def test_sqrt_area_scaling_and_quarter_rounding(self):
        self.seed_anchor()
        self.sizes[1] = (150, 100)
        self.resize()
        expected = round(12.0 * math.sqrt(1.5) * 4) / 4
        self.assertEqual(expected, 14.75)
        self.assertEqual(self.boss.private_changes, [{1: 14.75}])

    def test_minimum_clamp(self):
        self.seed_anchor()
        self.sizes[1] = (1, 1)
        self.resize()
        self.assertEqual(self.boss.private_changes, [{1: 6.0}])

    def test_maximum_clamp(self):
        self.seed_anchor()
        self.sizes[1] = (1000, 1000)
        self.resize()
        self.assertEqual(self.boss.private_changes, [{1: 24.0}])

    def test_deadzone_below_and_at_boundary(self):
        self.seed_anchor(1, current=13.0)
        self.seed_anchor(2, current=13.01)
        self.sizes[1] = (120, 100)
        self.sizes[2] = (120, 100)
        self.resize(1)
        self.resize(2)
        self.assertEqual(self.boss.private_changes, [{1: 13.25}])

    def test_self_change_grace_then_scaling_resumes(self):
        self.now = 10.0
        self.seed_anchor()
        self.sizes[1] = (200, 100)
        self.resize()
        self.assertEqual(self.boss.private_changes, [{1: 17.0}])
        self.assertEqual(font_zoom._last_self_change[1], 10.0)

        self.fonts[1] = 17.0
        self.sizes[1] = (400, 100)
        self.now = 10.1
        self.resize()
        self.assertEqual(len(self.boss.private_changes), 1)

        self.now = 10.2
        self.resize()
        self.assertEqual(self.boss.private_changes, [{1: 17.0}, {1: 24.0}])

    def test_manual_zoom_reanchors_and_survives_later_resize(self):
        self.seed_anchor(current=14.0)
        self.resize()
        self.assertEqual(self.boss.private_changes, [])
        self.assertEqual(font_zoom._anchors[1]["font_size"], 14.0)

        self.sizes[1] = (200, 100)
        self.now += 1.0
        self.resize()
        self.assertEqual(self.boss.private_changes, [{1: 19.75}])
        self.assertEqual(font_zoom._anchors[1]["font_size"], 14.0)

    def test_off_on_pause_resume_and_bytes(self):
        self.seed_anchor(current=18.0)
        self.set_user_var(b"off")
        self.assertIn(1, font_zoom._paused)
        self.assertNotIn(1, font_zoom._anchors)
        self.assertEqual(self.boss.private_changes, [{1: 12.0}])

        self.sizes[1] = (120, 100)
        self.now += 1.0
        self.resize()
        self.assertEqual(len(self.boss.private_changes), 1)
        self.assertEqual(font_zoom._last_pixels[1], (120, 100))

        self.fonts[1] = 12.0
        self.set_user_var(b"on")
        self.assertNotIn(1, font_zoom._paused)
        self.assertEqual(
            font_zoom._anchors[1],
            {"width": 120, "height": 100, "font_size": 12.0},
        )

        self.sizes[1] = (240, 100)
        self.now += 1.0
        self.resize()
        self.assertEqual(self.boss.private_changes[-1], {1: 17.0})

        self.set_user_var("pause")
        self.assertIn(1, font_zoom._paused)
        self.set_user_var("on")
        self.assertNotIn(1, font_zoom._paused)

    def test_unrelated_user_variable_is_ignored(self):
        self.seed_anchor()
        before = dict(font_zoom._anchors)
        self.set_user_var("off", key="unrelated")
        self.assertEqual(font_zoom._anchors, before)
        self.assertEqual(font_zoom._paused, set())
        self.assertEqual(self.boss.private_changes, [])

    def test_stale_window_state_is_cleaned(self):
        self.seed_anchor()
        font_zoom._anchors[999] = font_zoom.Anchor(
            width=10, height=10, font_size=10.0
        )
        font_zoom._first_seen[999] = 1.0
        font_zoom._last_pixels[999] = (10, 10)
        font_zoom._paused.add(999)
        self.resize()
        for state in (
            font_zoom._anchors,
            font_zoom._first_seen,
            font_zoom._last_pixels,
        ):
            self.assertNotIn(999, state)
        self.assertNotIn(999, font_zoom._paused)
        self.assertIn(1, font_zoom._anchors)

    def test_missing_size_does_not_create_anchor(self):
        self.sizes.clear()
        self.resize()
        self.assertEqual(font_zoom._anchors, {})
        self.assertEqual(self.boss.private_changes, [])

        self.sizes[1] = (800, 600)
        self.resize()
        self.assertEqual(
            font_zoom._anchors[1],
            {"width": 800, "height": 600, "font_size": 12.0},
        )

    def test_public_fallback_uses_change_font_size_signature(self):
        self.seed_anchor()
        self.boss = PublicBoss()
        self.sizes[1] = (200, 100)
        self.resize()
        self.assertEqual(self.boss.public_changes, [(False, None, 17.0)])


if __name__ == "__main__":
    unittest.main()
