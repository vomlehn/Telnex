"""The Tk windows' colours are the Slint windows' colours."""

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "python"))

from tcs_ui import theme  # noqa: E402

#: The one statement of the colours, which theme.py restates for Tk.
COLORS = Path(__file__).resolve().parents[2] / "ui" / "colors.slint"


def slint_colour(name):
    """Reads one colour from colors.slint.

    Args:
        name: The property's name, as colors.slint gives it.

    Returns:
        The colour, as lower-case #rrggbb.
    """
    found = re.search(
        r"out property <color> " + re.escape(name) + r": (#[0-9a-fA-F]{6});",
        COLORS.read_text(encoding="utf-8"),
    )
    if found is None:
        raise AssertionError(f"colors.slint states no {name}")
    return found.group(1).lower()


class ThemeTest(unittest.TestCase):
    def test_colours_are_the_slint_windows_colours(self):
        for python, slint in [
            ("BACKGROUND", "window"),
            ("ERROR_TEXT", "error-text"),
            ("CONCERN_TEXT", "concern-text"),
        ]:
            with self.subTest(python=python):
                self.assertEqual(
                    getattr(theme, python).lower(), slint_colour(slint)
                )


if __name__ == "__main__":
    unittest.main()
