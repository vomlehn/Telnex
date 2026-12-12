"""tools/ntss.py counts what it says it counts."""

import importlib.util
import subprocess
import tempfile
import unittest
from pathlib import Path

_SPEC = importlib.util.spec_from_file_location(
    "ntss", Path(__file__).resolve().parents[1] / "ntss.py")
ntss = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(ntss)


class TestModuleFilesTest(unittest.TestCase):
    def test_a_test_module_in_a_file_of_its_own_is_test_code(self):
        with tempfile.TemporaryDirectory() as top:
            top = Path(top)
            files = {
                "src/lib.rs": "pub mod graph;\n",
                "src/graph/mod.rs":
                    "pub mod handler;\n#[cfg(test)]\nmod tests;\n",
                "src/graph/tests.rs": "mod helpers;\n#[test]\nfn t() {}\n",
                "src/graph/tests/helpers.rs": "pub fn h() {}\n",
                "src/graph/handler.rs":
                    "#[cfg(all(test, unix))]\n#[allow(dead_code)]\n"
                    "mod tests;\npub fn f() {}\n",
                "src/graph/handler/tests.rs": "#[test]\nfn u() {}\n",
            }
            for name, text in files.items():
                (top / name).parent.mkdir(parents=True, exist_ok=True)
                (top / name).write_text(text)
            found = ntss.test_module_files(top, [Path(n) for n in files])
            self.assertEqual(found, {
                Path("src/graph/tests.rs"),
                Path("src/graph/tests/helpers.rs"),
                Path("src/graph/handler/tests.rs"),
            })


class IgnoredTest(unittest.TestCase):
    def test_a_numbered_resume_script_is_not_counted(self):
        top = Path(__file__).resolve().parents[2]
        ignored = subprocess.run(
            ["git", "-C", str(top), "check-ignore", "-q",
             "claude-resume-some-work-1"])
        self.assertEqual(ignored.returncode, 0,
                         "a resume script the SessionEnd hook writes would "
                         "be counted as tcspecial's shell code")


if __name__ == "__main__":
    unittest.main()
