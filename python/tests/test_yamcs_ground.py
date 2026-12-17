"""A ground station that reaches tcspecial through Yamcs, with no Yamcs: what
it writes for Yamcs, how it reads Yamcs's REST API, the beacon through a
Yamcs played here, and that Yamcs dies with it.

``tcsmoc.yamcs_ground``, which ping-yamcs and thermostat-yamcs share; their
own tests are beside them.
"""

import os
import re
import select
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import textwrap
import time
import unittest
from pathlib import Path

PYTHON = Path(__file__).resolve().parents[1]
ROOT = PYTHON.parent
sys.path.insert(0, str(PYTHON))

from tcsmoc import yamcs_ground  # noqa: E402
from tcsmoc.beacon import Arrived, Schedule  # noqa: E402
from tcsprotocol import configuration  # noqa: E402
from tcsprotocol.beacon import Beacon  # noqa: E402
from tcsprotocol.yamcs import NODE_COMMANDS  # noqa: E402


class WriteYamcsTest(unittest.TestCase):
    """The Yamcs configuration written from the templates, for each example
    that runs Yamcs."""

    def setUp(self):
        # Each removed as the test ends, passed or failed, as a
        # TemporaryDirectory would be: mkdtemp leaves that to its caller.
        self.home = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.home, ignore_errors=True)
        (self.home / "etc").mkdir()
        (self.home / "etc" / "processor.yaml.sample").write_text(
            'args:\n  stream: "tc_realtime"\n')
        runs = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, runs, ignore_errors=True)
        self.run = runs / "run"

    def test_every_template_name_is_filled_in(self):
        for example, instance in (("ping-yamcs", "ping"),
                                  ("thermostat-yamcs", "thermostat")):
            config = configuration.load(
                ROOT / "examples" / example / f"{example}.xtcs")
            yamcs_ground.write_yamcs(config, self.run, 1, self.home,
                                     instance, "a_test.py",
                                     NODE_COMMANDS)
            for written in ("etc/yamcs.yaml", f"etc/yamcs.{instance}.yaml",
                            "tcs-ccsds.xtce", "etc/processor.yaml"):
                text = (self.run / written).read_text()
                self.assertIsNone(re.search(r"\$\w", text), written)
            self.assertIn(f"  - {instance}\n",
                          (self.run / "etc" / "yamcs.yaml").read_text())

    def test_a_sample_that_is_not_5_14s_is_refused(self):
        (self.home / "etc" / "processor.yaml.sample").write_text("args: {}\n")
        config = configuration.load(
            ROOT / "examples" / "ping-yamcs" / "ping-yamcs.xtcs")
        with self.assertRaisesRegex(OSError, "Yamcs 5.14"):
            yamcs_ground.write_yamcs(config, self.run, 1, self.home, "ping",
                                     "a_test.py", NODE_COMMANDS)

    def test_where_yamcs_is_said_or_it_is_fetched(self):
        fetched = Path("/fetched/yamcs")
        self.assertEqual(
            yamcs_ground.yamcs_home(None, fetch=lambda: fetched), fetched)
        with self.assertRaisesRegex(ValueError, "bin/yamcsd"):
            yamcs_ground.yamcs_home(str(self.home))
        (self.home / "bin").mkdir()
        (self.home / "bin" / "yamcsd").touch()
        self.assertEqual(yamcs_ground.yamcs_home(str(self.home)), self.home)

    def _release(self, digest_ok=True):
        """A release archive, as fetched, and an opener that serves it.

        Args:
            digest_ok: Whether the archive is pinned as the release's.

        Returns:
            ``(opener, urls)``: the opener, and the URLs it was asked for.
        """
        import hashlib
        import io
        import tarfile
        out = io.BytesIO()
        with tarfile.open(fileobj=out, mode="w:gz") as tar:
            data = b"#!/bin/sh\n"
            info = tarfile.TarInfo(
                f"yamcs-{yamcs_ground.YAMCS_VERSION}/bin/yamcsd")
            info.size = len(data)
            info.mode = 0o755
            tar.addfile(info, io.BytesIO(data))
        archive = out.getvalue()
        machine = __import__("platform").machine()
        kind = yamcs_ground.YAMCS_ARCHIVES.get(machine, ("linux-x", ""))[0]
        digest = (hashlib.sha256(archive).hexdigest() if digest_ok
                  else "0" * 64)
        self._pinned = dict(yamcs_ground.YAMCS_ARCHIVES)
        yamcs_ground.YAMCS_ARCHIVES[machine] = (kind, digest)
        self.addCleanup(lambda: (yamcs_ground.YAMCS_ARCHIVES.clear(),
                                 yamcs_ground.YAMCS_ARCHIVES.update(
                                     self._pinned)))
        urls = []

        def opener(url):
            """Serves the archive."""
            urls.append(url)
            return io.BytesIO(archive)
        return opener, urls

    def test_yamcs_is_fetched_once_and_checked(self):
        opener, urls = self._release()
        cache = self.home / "cache"
        home = yamcs_ground.fetch_yamcs(cache, opener, say=lambda _: None)
        self.assertTrue((home / "bin" / "yamcsd").exists())
        self.assertEqual(len(urls), 1)
        self.assertIn(yamcs_ground.YAMCS_VERSION, urls[0])
        again = yamcs_ground.fetch_yamcs(cache, opener, say=lambda _: None)
        self.assertEqual(again, home)
        self.assertEqual(len(urls), 1, "fetched once, and kept")

    def test_an_archive_not_the_releases_is_refused(self):
        opener, _ = self._release(digest_ok=False)
        cache = self.home / "cache"
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            yamcs_ground.fetch_yamcs(cache, opener, say=lambda _: None)
        self.assertFalse(
            (cache / f"yamcs-{yamcs_ground.YAMCS_VERSION}").exists())


class ConnectYamcs:
    """A Yamcs whose vehicle answers the second CONNECT with ours."""

    def __init__(self, digest):
        self.digest = digest
        self.issued = []

    def issue(self, command, args):
        """Takes a command."""
        self.issued.append((command, args))

    def parameter(self, name):
        """What the vehicle says it runs, once it has had two CONNECTs."""
        if name == yamcs_ground.RUNNING and len(self.issued) >= 2:
            return bytes.fromhex(self.digest), 1
        return None


class ConnectTest(unittest.TestCase):
    def test_connect_goes_until_the_vehicle_answers_with_ours(self):
        yamcs = ConnectYamcs(DIGEST)
        said = []
        self.assertTrue(yamcs_ground.connect(yamcs, DIGEST, say=said.append))
        self.assertEqual([args["Sequence"] for _, args in yamcs.issued],
                         [1, 2])
        self.assertEqual(yamcs.issued[0],
                         (yamcs_ground.CONNECT,
                          {"Sequence": 1, "Checksum": DIGEST}))
        self.assertEqual(said, ["CONNECT 1 sent", "CONNECT 2 sent"])

    def test_a_vehicle_running_another_is_not_connected(self):
        yamcs = ConnectYamcs("ff" * 32)
        self.assertFalse(yamcs_ground.connect(yamcs, DIGEST, attempts=2))


class SetYamcs:
    """A Yamcs whose vehicle answers each SET_NODE with Success."""

    def __init__(self):
        self.issued = []

    def issue(self, command, args):
        """Takes a command."""
        self.issued.append((command, args))

    def parameters(self, names):
        """The answer to the last command, once one is sent.

        Args:
            names: The parameters asked for, which the answer has whatever
                   they are.

        Returns:
            The answer's sequence and status, and no times, as
            :meth:`tcsmoc.yamcs_ground.Yamcs.parameters` gives them, or
            ``None`` where there is no answer.
        """
        if not self.issued:
            return None
        sequence = self.issued[-1][1]["Sequence"]
        return ({"/TcsLink/Sequence": sequence,
                 "/TcsLink/Status": "Success"}, None)


class SetNodeTest(unittest.TestCase):
    THERMOSTAT = (ROOT / "examples" / "thermostat-yamcs"
                  / "thermostat-yamcs.ytcs")

    def test_the_setpoint_goes_to_the_thermostat_as_its_binding_says(self):
        config = configuration.load(self.THERMOSTAT)
        yamcs = SetYamcs()
        status = yamcs_ground.set_node(yamcs, config, 7, "thermostat",
                                       "setpoint", "295.15")
        self.assertEqual(status, "Success")
        (command, args), = yamcs.issued
        self.assertEqual(command, "/TcsYamcs/SetNode")
        value = config.setting("thermostat", "setpoint", "295.15")
        self.assertEqual(args, {
            "Sequence": 7, "Node": config.node_id("thermostat"),
            "AttributeLength": len("setpoint"),
            "Attribute": b"setpoint".hex(),
            "ValueLength": len(value), "Value": value.hex()})

    def test_what_no_binding_names_is_refused_and_not_sent(self):
        config = configuration.load(self.THERMOSTAT)
        yamcs = SetYamcs()
        for attribute, said in (("band", "1"), ("setpoint", "warm")):
            with self.assertRaises(ValueError):
                yamcs_ground.set_node(yamcs, config, 7, "thermostat",
                                      attribute, said)
        self.assertEqual(yamcs.issued, [])


class StatusYamcs:
    """A Yamcs whose vehicle answers QUERY_STATUS_VERSION with a given
    number, and QUERY_STATUS with a vehicle whose segsend is missing."""

    def __init__(self, status_version):
        self.issued = []
        self.status_version = status_version

    def issue(self, command, args):
        """Takes a command."""
        self.issued.append((command, args))

    def parameters(self, names):
        """The answer to the last command, once one is sent.

        Args:
            names: The parameters asked for.

        Returns:
            The answer's values, as :meth:`tcsmoc.yamcs_ground.Yamcs.
            parameters` gives them, or ``None`` where there is no answer.
        """
        if not self.issued:
            return None
        command, args = self.issued[-1]
        sequence = args["Sequence"]
        if command == "/TcsYamcs/QueryStatusVersion":
            return ({"/TcsFixedQueries/Sequence": sequence,
                     "/TcsFixedQueries/Status": "Success",
                     "/TcsFixedQueries/StatusVersion":
                         self.status_version}, None)
        if command == "/TcsYamcs/QueryVersion":
            return ({"/TcsFixedQueries/Sequence": sequence,
                     "/TcsFixedQueries/Status": "Success",
                     "/TcsFixedQueries/Major": 1,
                     "/TcsFixedQueries/Minor": 2,
                     "/TcsFixedQueries/Patch": 3}, None)
        return ({"/TcsLink/Sequence": sequence, "/TcsLink/Status": "Success",
                 "/TcsLink/Segsend": "NotFound",
                 "/TcsLink/Signals": "NoError",
                 "/TcsLink/Nodes": "NoThread"}, None)


class StatusTest(unittest.TestCase):
    def test_every_status_version_the_rust_knows_has_a_layout(self):
        # A version `make status-version` adds is one this station must be
        # taught to read, or told it cannot.
        from tcsprotocol import fixed
        self.assertEqual(tuple(yamcs_ground.STATUS_LAYOUTS),
                         fixed.STATUS_VERSIONS)

    def test_the_status_is_read_by_the_version_the_vehicle_says(self):
        yamcs = StatusYamcs(1)
        said = yamcs_ground.query_status(yamcs, 7)
        self.assertEqual(said, {"status": "Success", "segsend": "NotFound",
                                "signals": "NoError", "nodes": "NoThread"})
        self.assertEqual(yamcs.issued,
                         [("/TcsYamcs/QueryStatusVersion", {"Sequence": 7}),
                          ("/TcsYamcs/QueryStatus", {"Sequence": 8})])

    def test_a_status_this_station_cannot_read_is_not_asked(self):
        yamcs = StatusYamcs(max(yamcs_ground.STATUS_LAYOUTS) + 1)
        with self.assertRaisesRegex(yamcs_ground.UnreadableStatus,
                                    "status version is"):
            yamcs_ground.query_status(yamcs, 7)
        self.assertEqual(yamcs.issued,
                         [("/TcsYamcs/QueryStatusVersion", {"Sequence": 7})])

    def test_the_version_comes_back(self):
        yamcs = StatusYamcs(1)
        self.assertEqual(yamcs_ground.query_version(yamcs, 3),
                         {"status": "Success", "version": (1, 2, 3)})
        self.assertEqual(yamcs_ground.query_status_version(yamcs, 4),
                         {"status": "Success", "status_version": 1})


class YamcsValueTest(unittest.TestCase):
    """Reading what Yamcs's REST API says."""

    def test_reception_times_are_read_to_the_millisecond(self):
        self.assertEqual(yamcs_ground.reception_ns("1970-01-01T00:00:01.250Z"),
                         1_250_000_000)
        self.assertEqual(yamcs_ground.reception_ns(None), 0)

    def test_values_are_read_by_their_type(self):
        self.assertEqual(
            yamcs_ground.eng_value({"type": "BINARY", "binaryValue": "AAE="}),
            b"\x00\x01")
        self.assertEqual(yamcs_ground.eng_value({"type": "STRING",
                                                 "stringValue": "x"}), "x")
        self.assertEqual(yamcs_ground.eng_value({"type": "UINT32",
                                                 "uint32Value": 4}), 4)
        # A value in its unit, and a decision, as the typed parameters of
        # thermostat-yamcs arrive.
        self.assertEqual(yamcs_ground.eng_value({"type": "DOUBLE",
                                                 "doubleValue": 293.15}),
                         293.15)
        self.assertIs(yamcs_ground.eng_value({"type": "BOOLEAN",
                                              "booleanValue": True}), True)
        self.assertEqual(yamcs_ground.eng_value({"type": "SINT64",
                                                 "sint64Value": "-3"}), -3)
        # An array of aggregates, as an answer to QUERY_THREADS carries its
        # threads; and a type this does not know.
        self.assertEqual(yamcs_ground.eng_value({
            "type": "ARRAY", "arrayValue": [{
                "type": "AGGREGATE", "aggregateValue": {
                    "name": ["Role", "StackBytes"],
                    "value": [{"type": "ENUMERATED", "stringValue": "Node"},
                              {"type": "UINT32", "uint32Value": 65536}]}}]}),
            [{"Role": "Node", "StackBytes": 65536}])
        self.assertIsNone(yamcs_ground.eng_value({"type": "TIMESTAMP"}))


#: The examples' beacon interval, five seconds, in nanoseconds.
INTERVAL = 5_000_000_000

#: A checksum, as the configuration's would be.
DIGEST = "00112233445566778899aabbccddeeff" * 2


def beacon(sequence, digest=DIGEST):
    """A beacon's bytes, as tcspecial sends them and Yamcs holds them.

    Args:
        sequence: Its number.
        digest:   The checksum of the configuration it announces, as hex.

    Returns:
        The bytes.
    """
    return Beacon(sequence=sequence, version=(0, 1, 0),
                  digest=bytes.fromhex(digest)).to_bytes()


class BeaconYamcs:
    """A Yamcs that holds one beacon, received when the test says."""

    def __init__(self):
        self.body = None

    def parameter(self, name):
        """The beacon and when it arrived, or ``None``."""
        return self.body if name == yamcs_ground.BEACON_BODY else None


class YamcsBeaconsTest(unittest.TestCase):
    """The beacon link through Yamcs, read as a beacon from a socket is
    read."""

    def setUp(self):
        self.link = configuration.BeaconLink(
            send=configuration.HostPort("127.0.0.1", 16550),
            recv=configuration.HostPort("127.0.0.1", 16650))
        self.yamcs = BeaconYamcs()
        self.now = 10**18

    def beacons(self):
        """The beacon link through this test's Yamcs, at this test's time.

        Returns:
            The :class:`tcsmoc.yamcs_ground.YamcsBeacons`.
        """
        return yamcs_ground.YamcsBeacons(self.yamcs, self.link,
                                       Schedule.for_interval(INTERVAL),
                                       DIGEST, INTERVAL,
                                       clock=lambda: self.now)

    def test_each_new_beacon_is_heard_and_checked(self):
        beacons = self.beacons()
        self.assertIsNone(beacons.next_pass().at)
        self.yamcs.body = (beacon(1), self.now)
        first = beacons.next_pass()
        self.assertIs(first.arrived, Arrived.BEACON)
        self.assertIn("tcspecial v0.1.0", first.said)
        # The same one again is not another beacon.
        self.assertIs(beacons.next_pass().arrived, Arrived.NOTHING)
        # A skipped number is remarked on, as from the beacon socket.
        self.yamcs.body = (beacon(3), self.now + 1)
        third = beacons.next_pass()
        self.assertIs(third.arrived, Arrived.BEACON)
        self.assertTrue(any("did not arrive" in remark
                            for remark in third.remarks), third.remarks)

    def test_a_beacon_for_another_configuration_is_said_to_differ(self):
        beacons = self.beacons()
        self.yamcs.body = (beacon(1, "ff" * 32), self.now)
        heard = beacons.next_pass()
        self.assertTrue(heard.remarks, "a differing checksum is remarked on")

    def test_the_latest_beacon_is_shown_at_once_and_an_old_one_is_not(self):
        self.yamcs.body = (beacon(7), self.now - INTERVAL // 2)
        self.assertIsNotNone(self.beacons().next_pass().at)
        self.yamcs.body = (beacon(7), self.now - 2 * INTERVAL)
        self.assertIsNone(self.beacons().next_pass().at)


class YamcsDiesWithThisProgramTest(unittest.TestCase):
    """A ground station that is killed, and runs no ``finally``, takes its
    Yamcs with it."""

    def test_yamcs_is_killed_when_this_program_is(self):
        with tempfile.TemporaryDirectory() as home:
            home = Path(home)
            (home / "bin").mkdir()
            # A FIFO, so that the fake's pid is waited for, not looked for.
            pid_file = home / "pid"
            os.mkfifo(pid_file)
            # A yamcsd that ends by becoming something else, as the real
            # one ends by becoming Java.
            yamcsd = home / "bin" / "yamcsd"
            yamcsd.write_text(textwrap.dedent(f"""\
                #!/bin/sh
                echo $$ > {pid_file}
                exec sleep 60
                """))
            yamcsd.chmod(0o755)
            with socket.socket() as unused:
                unused.bind(("127.0.0.1", 0))
                port = unused.getsockname()[1]
            program = subprocess.Popen([
                sys.executable, "-c",
                "import sys; from pathlib import Path; "
                f"sys.path.insert(0, {str(PYTHON)!r}); "
                "from tcsmoc.yamcs_ground import Yamcs; "
                f"Yamcs({str(home)!r}, Path({str(home)!r}), {port}, "
                "'ping').start()"])
            try:
                yamcs = read_within(pid_file, 10)
                self.assertTrue(yamcs, "the fake yamcsd never started")
                yamcs = int(yamcs)
                # Opened while it runs, so that the pid is the fake's and
                # no later process's: the pidfd is readable once it exits.
                gone = os.pidfd_open(yamcs)
                try:
                    program.send_signal(signal.SIGKILL)
                    program.wait()
                    # The kernel kills it as the program ends, but on a
                    # machine busy with every other test that can take
                    # seconds: thirty is a bound for a failure, not a
                    # pause, since the pidfd wakes this as it exits.
                    select.select([gone], [], [], 30)
                finally:
                    os.close(gone)
                if alive(yamcs):
                    # It may end between the look and the kill.
                    try:
                        os.kill(yamcs, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    self.fail("Yamcs outlived the program that ran it")
            finally:
                if program.poll() is None:
                    program.kill()
                    program.wait()


def read_within(fifo, seconds):
    """Reads what is written to a FIFO, waiting at most a while for it.

    Opened without blocking, so that a writer that never comes is waited
    for only as long as ``seconds``; Linux makes such a FIFO readable only
    once a writer has written, or has come and gone.

    Args:
        fifo:    The FIFO.
        seconds: How long to wait for what is written.

    Returns:
        What was written, stripped: empty if nothing was in time.
    """
    reader = os.open(fifo, os.O_RDONLY | os.O_NONBLOCK)
    try:
        said = b""
        deadline = time.monotonic() + seconds
        while not said.endswith(b"\n"):
            left = deadline - time.monotonic()
            if left <= 0 or not select.select([reader], [], [], left)[0]:
                break
            got = os.read(reader, 64)
            if not got:
                break
            said += got
        return said.decode().strip()
    finally:
        os.close(reader)


def alive(pid):
    """Whether a process is running: not gone, and not a zombie waiting to
    be reaped, which has stopped all the same.

    Args:
        pid: The process's id.

    Returns:
        Whether it runs.
    """
    try:
        state = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1]
    except OSError:
        return False
    return state.split()[0] != "Z"


if __name__ == "__main__":
    unittest.main()
