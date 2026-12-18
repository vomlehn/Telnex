"""The interface a configuration names, and the fixed commands' layouts.

A configuration's ``tcspecial`` section names, as ``interface``, the digest
of the ``link.xtce`` its commands are laid out by, and a ground station in
Python refuses one that is not this tree's as the Rust does. The fixed
commands are in ``fixed.xtce``, apart from the interface, and are packed by
the code tcs-xtce generates from it: these hold that code to the layouts the
design's table gives.
"""

import re
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from tcsprotocol import configuration, fixed  # noqa: E402
from tcsprotocol import interface  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]


def section(said):
    """A configuration whose ``tcspecial`` section is the minimal example's
    with its ``interface`` element replaced by ``said``, in a file of its
    own: the rest of the section is sound, so that what is refused is the
    interface.

    Args:
        said: What stands for the ``interface`` element, as XML.

    Returns:
        A pair: the temporary directory holding the file, which removes it
        when cleaned up, and the file's path.
    """
    directory = tempfile.TemporaryDirectory()
    path = Path(directory.name) / "vehicle.xtcs"
    minimal = (ROOT / "examples" / "minimal" / "minimal.xtcs").read_text()
    path.write_text(re.sub(r"<interface>[^<]*</interface>", said, minimal))
    return directory, path


class InterfaceTest(unittest.TestCase):
    def test_the_interface_is_link_and_types(self):
        # Not fixed.xtce or beacon.xtce beside it: no change to the interface
        # may touch the fixed commands or the beacon.
        self.assertEqual(
            interface.of_this_tree(),
            interface.of_files([interface.DOCUMENTS / "link.xtce",
                                interface.DOCUMENTS / "types.xtce"]),
        )
        self.assertNotEqual(
            interface.of_this_tree(),
            interface.of_files(sorted(interface.DOCUMENTS.glob("*.xtce"))),
        )

    def test_this_trees_interface_is_what_the_examples_name(self):
        named = configuration.load(ROOT / "examples" / "ping" / "ping.xtcs")
        self.assertEqual(
            named.tcspecial["interface"], interface.of_this_tree().hex()
        )

    def test_a_configuration_of_another_interface_is_refused(self):
        ours = interface.of_this_tree().hex()
        other = "0123456789abcdef0123456789abcdef"
        for said, words in [
            ("", ["interface is not stated"]),
            (f"<interface>{ours.upper()}</interface>",
             ["not an interface digest", "--interface-digest"]),
            (f"<interface>{other}</interface>", [other, ours, "interface:"]),
        ]:
            directory, path = section(said)
            with directory:
                with self.assertRaises(ValueError, msg=said) as refused:
                    configuration.load(path)
                for word in words:
                    self.assertIn(word, str(refused.exception), said)
                self.assertIn(str(path), str(refused.exception))
        directory, path = section(f"<interface>{ours}</interface>")
        with directory:
            configuration.load(path)


class FixedCommandsTest(unittest.TestCase):
    def test_connect_and_its_answer_are_the_tables_layouts(self):
        checksum = bytes(range(32))
        packed = fixed.connect(7, checksum)
        self.assertEqual(packed, bytes([9, 0, 0, 0, 7]) + checksum)

        answer = (bytes([9, 0, 0, 0, 7, 0]) + bytes(6) + bytes([1, 2])
                  + checksum + bytes([1, 2, 3, 0, 0, 0, 40]))
        read = fixed.answer(answer)
        self.assertEqual(read.kind, "connect")
        self.assertEqual(read.sequence, 7)
        self.assertEqual(read.status, fixed.SUCCESS)
        self.assertEqual(bytes(read.running), checksum)
        self.assertEqual(read.version, (1, 2, 3))
        self.assertEqual(read.newest_taken, 40)
        # And the vehicle's half answers with that layout.
        self.assertEqual(fixed.read_connect(packed), (7, checksum))
        self.assertEqual(fixed.answer(fixed.connect_answer(
            7, checksum, (1, 2, 3), 40)), read)

    def test_an_answer_of_the_wrong_length_is_refused(self):
        answer = (bytes([9, 0, 0, 0, 7, 0]) + bytes(8) + bytes(32)
                  + bytes([1, 2, 3, 0, 0, 0, 40]))
        self.assertIsNotNone(fixed.answer(answer))
        for wrong in (answer[:-1], answer + b"\0", b"", b"\x30" + answer[1:]):
            self.assertIsNone(fixed.answer(wrong), wrong.hex())


if __name__ == "__main__":
    unittest.main()
