"""Tests for the desktop's theme and window rule (spec rev 145, "The
desktop"). Run with `python3 -I sandbox/desktop/test_desktop.py`; they need
no display.
"""
import importlib.util
import os
import re
import unittest

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.dirname(os.path.dirname(here))


def load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(here, f"{name}.py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


theme = load("make_theme")
arrange = load("arrange")


class WindowRule(unittest.TestCase):
    def test_one_window_is_maximized(self):
        acts, known = arrange.layout([], [10])
        self.assertEqual(acts, [(10, "maximize")])
        self.assertEqual(known, [10])

    def test_a_second_window_snaps_both_to_halves_older_on_the_left(self):
        acts, known = arrange.layout([10], [10, 11])
        self.assertEqual(acts, [(10, "left"), (11, "right")])
        self.assertEqual(arrange.layout(known, [10, 11])[0], [], "two windows were moved again with nothing new")

    def test_a_third_window_opens_maximized_and_leaves_the_others(self):
        acts, _ = arrange.layout([10, 11], [10, 11, 12])
        self.assertEqual(acts, [(12, "maximize")])

    def test_back_to_one_window_it_is_maximized_and_back_to_two_they_snap(self):
        self.assertEqual(arrange.layout([10, 11], [11])[0], [(11, "maximize")])
        self.assertEqual(arrange.layout([10, 11, 12], [10, 12])[0], [(10, "left"), (12, "right")])

    def test_halves_fill_the_work_area_under_the_top_bar(self):
        area, ext = (0, 34, 1280, 766), (1, 1, 38, 1)
        self.assertEqual(arrange.half("left", area, ext), (0, 34, 638, 727))
        self.assertEqual(arrange.half("right", area, ext), (640, 34, 638, 727))

    def test_resolve_extents_falls_back_to_magnus_frame(self):
        self.assertEqual(arrange.resolve_extents([]), (1, 1, 38, 1))
        self.assertEqual(arrange.resolve_extents([0, 0, 0, 0]), (1, 1, 38, 1))
        self.assertEqual(arrange.resolve_extents([2, 2, 40, 2]), (2, 2, 40, 2))


def app_tokens():
    """The app's own light and dark colors, from desktop/ui/theme.js."""
    with open(os.path.join(root, "desktop/ui/theme.js")) as f:
        src = f.read()
    out = {}
    for mode in ("LIGHT", "DARK"):
        block = src[src.index(f"const {mode} = {{"):]
        block = block[: block.index("};")]
        out[mode.lower()] = {k.strip('"'): v for k, v in re.findall(r'("?[\w-]+"?):\s*"(#[0-9A-Fa-f]{6})"', block)}
    blue = src[src.index('{ id: "blue"'):]
    blue = blue[: blue.index("\n")]
    for mode in ("light", "dark"):
        part = blue[blue.index(f"{mode}: {{"):]
        part = part[: part.index("}")]
        out[mode].update({k.strip('"'): v for k, v in re.findall(r'("?[\w-]+"?):\s*"(#[0-9A-Fa-f]{6})"', part)})
    return out


class Colors(unittest.TestCase):
    def test_every_desktop_color_is_one_of_the_apps(self):
        tokens = app_tokens()
        for mode, p in theme.PALETTES.items():
            allowed = {v.upper() for v in tokens[mode].values()}
            for name, value in p.items():
                for v in value if isinstance(value, list) else [value]:
                    self.assertIn(v.upper(), allowed, f"{mode} {name} {v} is not one of the app's colors")

    def test_the_wallpaper_matches_the_app_theme_and_magnus_icon(self):
        tokens = app_tokens()
        for mode, c in theme.WALLPAPER.items():
            allowed = {v.upper() for v in tokens[mode].values()}
            for k, v in c.items():
                self.assertIn(v.upper(), allowed, f"{mode} wallpaper {k} {v} is not one of the app's colors")
            svg = theme.wallpaper_svg(mode)
            self.assertIn(f'fill="{c["bg"]}"', svg)
            self.assertIn('points="34.4,19 40.4,19 30.8,50 24.8,50"', svg)
            self.assertIn(f'fill="{c["iconFill"]}"', svg)

    def test_both_looks_have_a_whole_window_theme(self):
        for mode in ("light", "dark"):
            files = theme.xfwm4_files(mode)
            for part in ["top-left", "top-right", "left", "right", "bottom", "bottom-left", "bottom-right"] + [f"title-{i}" for i in range(1, 6)]:
                for state in ("active", "inactive"):
                    self.assertIn(f"{part}-{state}.xpm", files)
            for glyph in ("close", "hide", "maximize", "maximize-toggled"):
                for look in ("active", "inactive", "prelight", "pressed"):
                    self.assertIn(f"{glyph}-{look}.xpm", files)
            self.assertIn('"  c None"', files["top-left-active.xpm"], "the top corners are not rounded")


class SemanticAndVirtualDisplayTests(unittest.TestCase):
    def test_magnus_desktop_cdp_port_and_display_guards(self) -> None:
        import pathlib
        import subprocess

        desktop = pathlib.Path(__file__).with_name("magnus-desktop")
        browser = pathlib.Path(__file__).with_name("magnus-browser")
        for script in (desktop, browser):
            res = subprocess.run(["sh", "-n", str(script)], capture_output=True, text=True)
            self.assertEqual(res.returncode, 0, res.stderr)

        content_desktop = desktop.read_text()
        self.assertIn("NO_AT_BRIDGE=0", content_desktop)
        content_browser = browser.read_text()
        self.assertIn("--remote-debugging-address=127.0.0.1", content_browser)
        self.assertNotIn("0.0.0.0", content_browser)

        for disp, expected in ((":0", "9222"), (":10", "9232"), (":25", "9247")):
            out = subprocess.run(
                ["sh", str(desktop), "cdp-port", disp],
                capture_output=True,
                text=True,
            )
            self.assertEqual(out.returncode, 0, out.stderr)
            self.assertEqual(out.stdout.strip(), expected)

        for bad in (":1", ":9", ":26", "0"):
            out = subprocess.run(
                ["sh", str(desktop), "cdp-port", bad],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(out.returncode, 0)

        for cmd in ("virtual-start", "virtual-stop"):
            out = subprocess.run(
                ["sh", str(desktop), cmd, ":0"],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(out.returncode, 0)

    def test_semantic_redaction_validation_and_cdp_loopback(self) -> None:
        import importlib.util
        import json
        import pathlib

        sem_path = pathlib.Path(__file__).with_name("semantic.py")
        spec = importlib.util.spec_from_file_location("magnus_semantic", sem_path)
        assert spec and spec.loader
        sem = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(sem)

        self.assertEqual(sem.parse_display(":0"), 0)
        self.assertEqual(sem.parse_display(":10"), 10)
        with self.assertRaises(ValueError):
            sem.parse_display(":9")

        self.assertEqual(sem.validate_node_ref("atspi:0.1.2"), "atspi:0.1.2")
        self.assertEqual(sem.validate_node_ref("cdp:0:14"), "cdp:0:14")
        with self.assertRaises(ValueError):
            sem.validate_node_ref("cdp:../bad")

        self.assertEqual(sem.validate_keys("ctrl+shift+Tab"), "ctrl+shift+Tab")
        with self.assertRaises(ValueError):
            sem.validate_keys("ctrl+c;id")

        self.assertIsNone(
            sem._cdp_ws_path({"webSocketDebuggerUrl": "ws://192.168.1.9:9222/devtools/page/1"}, 9222)
        )
        self.assertIsNone(
            sem._cdp_ws_path({"webSocketDebuggerUrl": "ws://127.0.0.1:9999/devtools/page/1"}, 9222)
        )
        self.assertEqual(
            sem._cdp_ws_path({"webSocketDebuggerUrl": "ws://127.0.0.1:9222/devtools/page/1"}, 9222),
            "/devtools/page/1",
        )

        cleaned = sem.redact_and_cap_tree(
            {
                "ok": True,
                "title": "token sk-proj-1234567890abcdef",
                "nodes": [
                    {
                        "ref": "cdp:0:1",
                        "role": "textbox",
                        "input_type": "password",
                        "label": "Password",
                        "value": "s3cr3t-pw",
                    },
                    {
                        "ref": "cdp:0:2",
                        "role": "textbox",
                        "label": "Verification Code",
                        "value": "918273",
                    },
                    {
                        "ref": "cdp:0:3",
                        "role": "button",
                        "label": "Pin tab",
                        "text": "Pin tab",
                    },
                ],
            },
            2,
        )
        self.assertTrue(cleaned["truncated"])
        self.assertEqual(cleaned["total_nodes"], 3)
        self.assertEqual(len(cleaned["nodes"]), 2)
        self.assertNotIn("s3cr3t-pw", json.dumps(cleaned))
        self.assertNotIn("918273", json.dumps(cleaned))
        self.assertNotIn("sk-proj-1234567890abcdef", json.dumps(cleaned))
        self.assertEqual(cleaned["nodes"][0]["value"], "[REDACTED]")

        pin_only = sem.redact_and_cap_tree(
            {"ok": True, "nodes": [{"ref": "cdp:0:3", "role": "button", "text": "Pin tab"}]},
            10,
        )
        self.assertEqual(pin_only["nodes"][0]["text"], "Pin tab")


if __name__ == "__main__":
    unittest.main()
