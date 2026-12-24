# Examples

Each example is a directory holding these files:

- `<name>.ytcs` is a tcspecial configuration.
- `<name>.xtcs` is the same configuration in XML.
- `<name>.xtce` is the configuration's own XTCE: what the vehicle sends the
  ground, each node a parameter of the type it sends. tcs-verify writes it
  from the configuration (`make xtce` writes every example's), and nobody
  edits it.
- `<name>-sim.yaml` is the tcs-sim configuration that simulates its devices.
- `<name>.pdf` is the configuration as tcs-cfge prints it: its top page, and
  then each subdiagram's page, each headed by which page it is. `make
  example-pdfs`, in the top directory, prints every example's again.

An example whose device is a program of its own holds that program too,
beside those files: `simple-app` does, with a Python 3 device and a Rust
ground station. An example may hold a ground program without holding a
device: `beacon` does, its ground station watching something tcspecial sends
on its own account, and so does `ping`, whose ground station is Python 3.

## Running an example

### Installed: tcsx

The `tcspecial-examples` package installs every example under
`/opt/tcs/share/examples/tcspecial`, laid out as here, with the programs
each runs, the Rust ground stations `beacon` and `lorem_gateway` among
them, and `tcsx`, which runs an example from there as its `make run-*`
target does from here:

```sh
tcsx                        # list the examples, and what any needs
tcsx thermostat             # run one, by tcs-moc
tcsx --no-memlock ping -v   # one whose ground station is its own
```

`--no-memlock` is for a desk whose limit on locked memory is too small for
tcspecial to lock its memory into RAM. The simulation mode is each example's
simulator file's; a run in another mode is one with a simulator file that
states it, named by `DEVICE_SIM_YAML`. Arguments after the name go to the example's
own ground station. The examples through Yamcs use the Yamcs release
`YAMCS_HOME` names, or, where it names none, the one their ground station
fetches the first time and keeps in `~/.cache/tcspecial`; Yamcs needs Java.
`TCSX_EXAMPLES` and `TCSX_BIN` point `tcsx` at other examples and programs,
such as these and a build's `target/debug`.

### In a checkout

Each `make run-*` below is run in this directory, or from the
repository's top as `make -C examples run-*`, and builds what it runs
first. `make help` lists the targets, including the ones that run
tcspecial on each example.

## Simple examples

Each shows one thing at its simplest: a device's data reaching the ground,
the vehicle saying it is alive, the vehicle answering a ping. Start with
`minimal`, the smallest configuration that does anything.

| Directory | Description |
|---|---|
| `minimal` | The smallest working configuration: one UDP device whose telemetry goes to the ground (MOC) through a gateway. |
| `beacon` | The one thing a ground station knows without asking: a window showing the spacecraft's beacon, built from the two halves any ground station would use -- `tcsmoc::beacon` to listen and `tcs-ui`'s panel to show it. |
| `ping` | The ground pings a `ping` vehicle node and times the answer: the round trip, and the two halves of it. The ground station is Python 3, with the beacon panel and the halves it is built from written again in Python under `python/`, and tests that hold them to the Rust. |
| `ping-yamcs` | The ping example with Yamcs between the ground station and the vehicle: a `gateway_yamcs` gateway puts a CCSDS primary header on every packet to and from the ground, the beacon included, and `ping_yamcs.py` runs Yamcs on tcspecial's own XTCE and pings through it from the ping example's window. Needs a Yamcs release unpacked somewhere. |
| `memusage` | How much memory tcspecial has, and how deep each of its threads has been into its stack, watched through Yamcs: `memusage.py` has Yamcs send QUERY_THREADS and prints the answer, and given several configurations watches a tcspecial on each in one Yamcs, an instance each. Needs a Yamcs release unpacked somewhere. |
| `tees` | The four nodes that do nothing to what passes: a `tee-gateway` sends each command on to a heater and back to the ground, a `tee-device` sends each reading to the ground and on aboard, and a `null-gateway` and a `null-device` drop what they are sent. `tcspecial/tests/tees.rs` flies it. Printed by tcs-cfge: [`tees.pdf`](tees/tees.pdf). |
| `consolidator` | Three sensors' readings -- a `u16`, an `i32` and a `u8`, each at its own pace -- put together by a `consolidator` computation into one datum, a structure of the three, and sent down when all three are new or every two seconds. Each sensor's default goes in its place until it reports -- 255 for the battery, a charge no reading can be -- and its latest reading, held, after. A held reading looks like a new one, so `battery_age.py`, an `app_all_veh` program, sends how many seconds since the battery last reported, a fourth input beside the charge it is about. The datum arrives as the consolidator's own, which the configuration's own XTCE describes member by member, and the consolidator's `Configuration` in tcs-moc, after a Query, says how often each input went in held or with its default. `make run-consolidator` runs it, its sensors sending from the start, and needs Python 3; `tcspecial/tests/consolidator.rs` flies it. Printed by tcs-cfge: [`consolidator.pdf`](consolidator/consolidator.pdf). |
| `wave` | Two `rectangular_wave` computations, function generators aboard that take nothing: `pattern`, a `u16` moving between 100 and 4000 every 2 s with 100 ms edges, high a quarter of the time, and `heartbeat`, a `boolean` true for half of every second, driving two devices tcs-sim simulates, `scope` and `lamp`. Nothing is sent to the ground. Printed by tcs-cfge: [`wave.pdf`](wave/wave.pdf). |
| `fprime` | A vehicle that answers to an F´ flight computer rather than to the ground: a `gateway_fprime` node sends each reading, the temperature a `to_kelvin` node makes of it and what a `thermostat` node decides of that, to the deployment's bridge component at its `bridge_base`, and takes the bridge's commands on to a heater. `tcspecial/tests/fprime.rs` flies it, and `make fprime-test` runs the bridge itself, in `fprime/`, against it. Printed by tcs-cfge: [`fprime.pdf`](fprime/fprime.pdf). |
| `cfs` | A vehicle that answers to a cFS flight computer: tcspecial joins its software bus as an SBN peer, a `gateway_cfs` node publishes each reading as its `tlm_base` plus the reading's node id, and a command published as its `cmd_msgid` goes on to a heater. Every link is carried over the one peer, as message IDs. `make run-cfs` runs tcs-moc on it, tcs-sim simulating the cFS side; `tcspecial/tests/cfs.rs` flies it against a test playing the cFS side, and `tcspecial/tests/cfs_ground.rs` commands it from tcsmoc. Printed by tcs-cfge: [`cfs.pdf`](cfs/cfs.pdf). |

Table: The simple examples

### minimal

Its configuration, printed by tcs-cfge: [`minimal.pdf`](minimal/minimal.pdf).

The smallest configuration that does anything: one device, `sensor`, a
program on this host at `127.0.0.28:5001` that sends its readings over UDP,
and one gateway, `ground`, a `gateway_radio` node that takes them down. The
sensor's `world-out` link carries each reading to `ground`, which sends it to
its `ground_base` plus the sensor's node id: `127.0.0.27:5101`, the sensor
being node 1 and `ground` node 0. tcs-sim simulates `sensor`, sending a
packet of 16 bytes every second.

```
make run-simple
```

That runs tcs-moc on the example, which starts tcspecial and tcs-sim itself and
shows a panel for `sensor`: when its last packet arrived, what it said, and
how many there have been.

Languages:

- MOC: Rust -- tcs-moc.
- Vehicle: Rust -- tcspecial.
- Device: Rust -- tcs-sim simulates `sensor`, a network device.

### beacon

Its configuration, printed by tcs-cfge: [`beacon.pdf`](beacon/beacon.pdf).

What a ground station can know about a spacecraft without asking it anything.
tcspecial sends a beacon every `beacon.default_interval` for as long as it
runs, over a socket of its own, whether or not anything has connected to it --
so this example commands nothing and still says whether the vehicle is alive,
which build it is, and whether the configuration it is serving is the one the
ground read.

It is also the example of how a ground program is put together, because almost
nothing in it is its own:

- `tcsmoc::beacon` binds the socket, reads each datagram, counts the beacons
  that did not arrive, compares the digest in each one with the ground's own
  and says how stale the last one is. No window, no toolkit: a ground station
  with no screen -- a logger, a test -- uses exactly this.
- `tcs-ui` holds the panel, as markup other windows import, and works out
  what to show on it: which colour the indicator is, and the two lines beside
  it.
- `beacon`, the program here, reads the configuration to find where the
  beacons are, starts the loop on a thread, and puts each pass in the window.
  That is all of it, but for a button.

A beacon is a line of text, ten fields with a colon between each: the name
`tcspecial`, the version as `major.minor.patch`, the configuration's SHA-256
digest in lower-case hex, the beacon's number in decimal, `restart` while a
restart the ground commanded is under way and the MOC has not connected
since or `normal` otherwise, `flight` or `test` for whether tcspecial found
test code in its run or its build, `locked` or `unlocked` for whether its
memory is locked into RAM, `ask-status` or `status-ok` for whether the
ground should send QUERY_STATUS, the link digest -- of what tcspecial
worked out of its configuration, as `tcs-verify --links` prints it -- and the
interface's digest, both in hex:

```
tcspecial:0.1.0:00f794c5cc1d619f9ff082ae70f5ffdd2b8e83b73d4ac6743a4b278c028a28ed:42:normal:flight:locked:status-ok:89ab...4567:0123...cdef
```

It is text so that it can be read as it is, in a packet capture or with any UDP
listener. tcspecial writes every beacon and `tcsmoc::beacon` reads it with
`tcsprotocol::Beacon`, and this example's test writes the beacon it sends
the same way. The window shows it differently, as `tcspecial v0.1.0 sha256
<digest>`.

After the indicator, on its `Status:` row, is the stage the indicator is at,
in a word: `Unheard` before any beacon has arrived, `Heard` while beacons are
arriving, `Aging` once several are missing, and `Waiting` once nothing is
being heard. It changes as the stage does.

The window is white, as the ping example's is, and its button is drawn the
way that window draws its own.

The button starts tcspecial on the same configuration and stops it, so that
the indicator can be watched coming on with the first beacon and going out
after the last. The window opens with it saying `Start tcspecial`, because
tcspecial is not running. Pressed, it starts tcspecial and says
`Stop tcspecial`; pressed again, it stops tcspecial with `kill()` and says
`Start tcspecial`, which is where it began. tcspecial is the binary beside
`beacon`, run directly rather than through `cargo run`, so that the kill stops
tcspecial itself. Closing the window stops it as well, and so does the watcher dying,
which the kernel is told to see to; and a tcspecial that stops by itself puts
the button back to `Start tcspecial`.

tcs-moc shows the same panel from the same library, in a row beside its command
link, which is the point of their being apart: an operator who has read one has
read the other.

The beacon's ports are this example's own -- a hundred above the ones the other
examples use -- so the watcher can be left running while another example is
looked at. It opens a window, so it wants a display.

```
make run-beacon
```

That builds tcspecial and the watcher and opens the window, and tcspecial
starts when the button is pressed. Without make:

```
cargo build --bin tcspecial --bin tcsload --bin beacon
cargo run --bin beacon               # beacon.ytcs
cargo run --bin beacon -- --xml      # beacon.xtcs
```

Languages:

- MOC: Rust -- the `beacon` program, on `tcsmoc::beacon` and `tcs-ui`.
- Vehicle: Rust -- tcspecial.
- Device: Rust -- tcs-sim simulates `sensor`, a network device.

### ping

Its configuration, printed by tcs-cfge: [`ping.pdf`](ping/ping.pdf).

The ground sends a ping up to the gateway node, which hands it to the `ping`
node; the `ping` node answers with the vehicle's time on the end, and the
answer comes back down. What a ping and its answer say is
`tcsprotocol::node::vehicle::ping`:

```
ping #<count> <seconds>.<nanoseconds>                    up
ping #<count> <seconds>.<nanoseconds> <seconds>.<nanoseconds>   down
```

The ground station, `ping_gateway.py`, is Python 3. It reads its
configuration's XML, the default, or with `--yaml` the YAML, and asks
libtcsmoc-c (`cargo build -p tcsmoc-c`) where its links arrive, which it reads
with PyYAML (`python3-yaml` on Debian and Ubuntu). Its window shows the beacon panel, the last ping sent and
when, the last answer and when, and three times: the round trip, MOC to
tcspecial, and tcspecial to MOC. The last two are each read across two clocks,
so each includes their offset and may be negative; their sum is the round
trip. Press `Send ping` to send one: it clears the time received until its own
answer, matched by count, arrives.

It is built the way the `beacon` program is, from the same two halves written
again in Python: `python/tcsmoc/beacon.py` after `tcsmoc::beacon`,
`tcs-ui/python/tcs_ui/beacon_panel.py` after `tcs-ui`, and
`python/tcsprotocol` for the ping format, the beacon and the configuration.
The interface digest beacons are checked against is worked out with tcsxtce,
tcs-xtce's runtime, from the tcs-xtce checkout beside this tree.
`ping-common/ping_ground.py` is the ping's own part, with no window, and
`ping-common/ping_window.py` the window, both shared with `ping-yamcs`. The Rust
crate beside them is the tests that hold the Python to the Rust; `cargo test`
runs them.

```
make run-ping                                   # the vehicle and the window
python3 examples/ping/ping_gateway.py --pings 3 # no window: three pings
python3 examples/ping/ping_gateway.py --yaml    # ping.ytcs, not ping.xtcs
```

It sends a CONNECT of its own as soon as the vehicle is started, carrying the
configuration's checksum, with `python/tcsmoc/listening.py`, and again each
second until the vehicle answers with that checksum: a vehicle sends nothing
down, the ping node's answers included, until it has taken one. `--pings`
waits for it before the first ping; `-v` says when it is matched. It is sent
from the configuration's `tcs_cmd.send`, so tcs-moc cannot be run on the same
configuration beside it.

`ping_gateway.py` starts the vehicle itself: tcspecial from the build, on the
same configuration. It kills it when it exits, however it exits -- if it is
killed or crashes, the kernel is told to kill tcspecial -- so a vehicle is
running exactly while its ground station is. Build tcspecial first (`make
run-ping` does). To run the vehicle yourself, in another terminal, say
`--no-vehicle`:

```
cargo build --bin tcsload --bin segsend                # read and log for it
cargo run --bin tcspecial -- examples/ping/ping.xtcs   # in one terminal
python3 examples/ping/ping_gateway.py --no-vehicle    # in another
```

Its simulator file states `simulate: none`, the flight setting, and so it is run as
flight itself: a beacon saying `test` -- from a tcspecial built with
`visual`, say -- puts `TEST CODE` first on the window's
line, and the pings go on. `ping_yamcs.py` does the same; `thermostat_yamcs.py`
runs tcspecial under `simulate: all` and expects test code.

Its ports are all in the seven thousands, which no other example uses.

tcs-moc pings it too: `make runmocy TCSPECIAL_CONFIG_FILE=examples/ping/ping`,
then the `Ping node` button beside `Command`. It is the same panel, kept by
`tcsmoc::ping`, which `ping_ground.py` is written after.

Languages:

- MOC: Python 3 -- `ping_gateway.py`, on `python/`; or Rust, in tcs-moc.
- Vehicle: Rust -- tcspecial, whose `ping` node answers.
- Device: none. The `ping` node is the vehicle's own, and nothing is
  simulated.

### ping-yamcs

Its configuration, printed by tcs-cfge: [`ping-yamcs.pdf`](ping-yamcs/ping-yamcs.pdf).

The ping example with [Yamcs](https://yamcs.org) at the ground end. The
vehicle and what is timed are the same; what differs is the configuration's
gateway, `yamcs`, so every packet to and from the ground carries a CCSDS
primary header, which tcspecial adds as each goes and takes off as each
arrives:

| What | Which way | APID |
|------|-----------|------|
| the beacon | down | `beacon.apid`, 0x100 |
| CONNECT and its answer | up, down | `tcs_cmd.apid`, 0x101 |
| a ping | up | the gateway node's `apid_base`, 0x200 |
| its answer | down | `apid_base` plus the ping node's node id, 0x201 |

Table: ping-yamcs's packets and their APIDs

A device nothing in the drawing touches would report as telemetry of
`device_telemetry.apid_base`, 0x300, plus its node id. This vehicle has
none, so Yamcs is given no container for one -- until one is added to the
configuration, when it is.

`ping_yamcs.py` writes a Yamcs configuration from the tcspecial one -- the ports
and the APIDs, stated once -- with a mission database of tcspecial's own XTCE
and a wrapper that puts the header around it. The wrapper and Yamcs's links are
generated by `python/tcsprotocol/yamcs.py`: a container named after each
node whose data reaches the ground, `pingPacket` here; a command for each
gateway node; and a link on every port. Of the node commands the template
has, a mission database holds only those its ground station names as its
own, `NODE_COMMANDS` in its program: `ping_yamcs.py` names QUERY_THREADS,
QUERY_CONSOLIDATOR and QUERY_STATUS, which it does not send itself but an
operator may from Yamcs's web interface -- QUERY_STATUS when a beacon says
`ask-status`. The ping node has an interface document
of its own, `tcsprotocol/xtce/ping.xtce`, which states a ping and its answer
field by field -- the prefix `ping #`, the count, the seconds and the nine
digits of nanoseconds, and for the answer the space and the vehicle's time -- so
`pingPacket` holds the answer as those fields, `ReplyCount`, `ReplySentSeconds`
and the rest, and the gateway node, whose data goes only to the ping node, takes
the document's command, `Ping`, with the arguments `Count`, `SentSeconds` and
`SentNanoseconds`. Yamcs's web interface shows both as the text they are. A node
with no such document is given a parameter named after it, of the type the
example's own XTCE, `ping-yamcs.xtce`, says it sends -- bytes, whole, for a
string -- and a gateway node whose data goes anywhere else a command named after
it that carries its data whole. Nothing in the wrapper is written by hand per
APID, so a node added to the configuration is decoded by Yamcs the next time the
example runs, and no line of it is wider than 80 columns. A node whose data the
configuration types -- a conversion's or a vote's value in its unit, a
thermostat's decision -- is given a parameter of that type instead: see
thermostat-yamcs. It starts Yamcs and tcspecial, has Yamcs send CONNECT until
the vehicle answers with the configuration's checksum, then pings through Yamcs
-- the ping split into the document's fields by the code tcs-xtce generates from
it, which `python/tcsprotocol/ping.py` calls -- and reads the answers back over
Yamcs's REST API, putting each together again from its fields.

Its window is the ping example's, from `ping-common`: the beacon panel, and
the ping panel with its `Send ping` button. Starting Yamcs, its REST API,
CONNECT and the beacon through Yamcs are `python/tcsmoc/yamcs_ground.py`'s,
which thermostat-yamcs shares. The beacon panel is fed the beacon's own bytes,
which the Yamcs wrapper keeps whole as the `BeaconBody` parameter, so it
checks the configuration's checksum and the beacon's number and ages the
indicator just as the ping example's does. With `--pings` there is no window:
it prints the first beacon and each exchange, and stops.

```
make run-ping-yamcs     # the window
python3 examples/ping-yamcs/ping_yamcs.py --pings 3
python3 examples/ping-yamcs/ping_yamcs.py --describe   # what it read
```

Yamcs and tcspecial are stopped when the window is closed or the pings are
done, and are killed with `ping_yamcs.py` if it is killed or crashes, so
neither is left holding the example's ports.

An answer's arrival time is when Yamcs received it, to the millisecond, as
finely as Yamcs says; so a half of a sub-millisecond round trip can come out
a fraction of a millisecond negative.

The Rust crate beside it is its tests, which `cargo test` runs: `agrees.rs`
holds the ports, APIDs and checksum `ping_yamcs.py --describe` reads from
`ping-yamcs.xtcs` to what `tcsprotocol` reads from `ping-yamcs.ytcs`, and
the generated wrapper's APIDs, for the example and for a copy with more nodes,
to the ones `tcsprotocol` counts; `wrapper.rs` works the generated wrapper
as Yamcs would, decoding the beacon, the answers -- a ping's field by field,
every byte of it read -- and each added node's data as the vehicle frames them,
and encoding CONNECT and a ping, its fields as text, for the vehicle to unframe
and read as the ping `tcsprotocol` writes, with the interpreter of
`examples/yamcs-common`; and `python.rs` runs `test_ping_yamcs.py`, which also
holds every line of the written wrapper to 80 columns. None needs Yamcs or opens
a window.

`YAMCS_HOME` is where a Yamcs release is unpacked, holding `bin/yamcsd`;
where it is unset, Yamcs 5.14.0, which it was written against, is fetched
from <https://github.com/yamcs/yamcs/releases> the first time, checked,
and kept in `~/.cache/tcspecial`. Yamcs's web interface is at
<http://localhost:16090> meanwhile, showing every packet and parameter.

Yamcs sends its commands from a port the system chooses and takes the
answers on the same socket, so the configuration's `tcs_cmd.send` is
`127.0.0.1:0`: commands from any port of this host.

Its ports are all in the sixteen thousands, which no other example uses.

Languages:

* tcspecial configuration: YAML (`ping-yamcs.ytcs`) or XML (`ping-yamcs.xtcs`)
* Yamcs configuration: YAML templates (`python/tcsmoc/yamcs-templates`)
  and an XTCE template (`python/tcsprotocol/yamcs.xtce`)
* ground program: Python 3 (`ping_yamcs.py`), with Yamcs (Java)

## Devices on the kernel's dummy devices

Each is one of the device types whose far end is a device the kernel makes
rather than a file or a socket tcs-sim can make, and each is flown against the
kernel's dummy device for it by `tcspecial/tests/kernel-dummies.rs`,
which plays the device's far end through the kernel: that is what makes CAN,
GPIO and IIO supported. The IIO test cannot pass on a kernel whose `iio_dummy`
has no buffer, such as Ubuntu's: see "What Is Supported and What Is
Experimental" in `docs/tcspecial-design.rst`. The
devices need root to make, so nothing here makes them. The scripts that do
are tcs-helpers', in the checkout beside this one, never installed. Each
refuses to run while anyone but you can use any of them, saying what `chmod`
fixes it, and refuses on a machine that is not a virtual machine unless
`--on-this-host` comes first. From the tcspecial checkout, once after each
boot:

```
sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host
```

With no other arguments it makes the CAN bus, the GPIO chip and the I2C stub
bus; `sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host iio` makes the
IIO sensor alone, and `all` makes every one this kernel can, saying which it
cannot. Where types are named, it refuses, and makes nothing, if this kernel
lacks a module one of them needs, saying which. It gives what it makes to the
user who ran it, and prints the number the kernel gave the GPIO chip, the I2C
bus and the IIO sensor. Each type also has a script of its own in tcs-helpers'
`bin/`: `mkvcan`, `mkgpio`, `mki2c` and `mkiio`.

`sudo ../tcs-helpers/bin/rm-kernel-dummies --on-this-host` takes away
whichever were made, or the types named; one that fails to go is reported and
the rest are still removed. Each type's own is `rmvcan`, `rmgpio`, `rmi2c` or
`rmiio`. Nothing any of them does survives a reboot.

The tests make their own devices in a virtual machine, not with these:
`make kernel-dummies-test`, described in the manual's "Making the Kernel's
Dummy Devices".

| Directory | Description |
|---|---|
| `can` | A motor controller, an ODrive S1, on the CAN bus `vcan0`, as two devices: its Heartbeat frames, identifier 0x121, go to the ground, and each command the ground sends goes to it as a Set_Axis_State frame, identifier 0x127. |
| `gpio` | Two lines of a GPIO chip: a TI DRV5032 Hall switch on line 0, a `gpio_in`, reports its level to the ground twice a second as a `u8`, and a `u8` 1 or 0 from the ground drives a lamp on line 1, a `gpio_out`, through a TI TPS22918 load switch. |
| `i2c` | Two chips on an I2C bus: a TI INA226 power monitor at 0x40, an `i2c`, set up when it is opened and read for its bus voltage twice a second, which goes to the ground as a `u16`, and a TI TMP117 temperature sensor at 0x48, an `i2c_tmass`, read once a second, whose reading goes to the ground in kelvin. Nothing goes up. |
| `iio` | A sensor's sample buffer, read through the kernel's IIO subsystem, its whole sample sets going to the ground. Nothing goes up: a buffer is read and never written. |

Table: The examples on the kernel's dummy devices

### can

Its configuration, printed by tcs-cfge: [`can.pdf`](can/can.pdf).

`vcan0` is the kernel's virtual CAN bus: a bus with no wire, whose members are
the sockets bound to it. tcspecial joins it as two of them, one for each
identifier, and tcs-sim joins it as the motor, sending a status frame a second
and counting the commands. On a vehicle the interface is the controller's,
such as `can0`, and nothing else changes.

```
make run-can
```

### gpio

Its configuration, printed by tcs-cfge: [`gpio.pdf`](gpio/gpio.pdf).

The switch is a `gpio_in`, whose line is watched, and the lamp a `gpio_out`,
whose line is driven: see "A GPIO Device" in the manual. The chip is one of the
kernel's `gpio-sim`, whose lines exist in memory: a line's `pull` file sets what
an input is pulled to, which tcspecial reads as the line's level, and its
`value` file says what an output is driven to. tcs-sim pulls the switch's line
the other way every second and counts the lamp's changes. The configuration
names `/dev/gpiochip1`, which is what the simulated chip is on a host with one
chip of its own; the number is given as chips appear, so write the one
tcs-helpers' `bin/mk-kernel-dummies` printed.

```
make run-gpio
```

### i2c

Its configuration, printed by tcs-cfge: [`i2c.pdf`](i2c/i2c.pdf).

The monitor is an `i2c` read register by register: each time tcspecial opens
it, it writes the INA226's configuration register and reads it back, and then
reads the bus voltage register at each poll. The sensor is an `i2c_tmass`,
which is read as an `i2c` is; `kelvin`, a `to_kelvin` node, turns its count
into kelvin for the ground. The bus is the kernel's `i2c-stub`, an adapter whose
chips are banks of registers in memory: tcs-sim writes them from what the
simulator file joins each chip to -- a battery for the monitor, a thermal mass
for the sensor -- and tcspecial reads them. The configuration names
`/dev/i2c-1`, which is what the stub is on a host with one bus of its own;
write the number tcs-helpers' `bin/mk-kernel-dummies` printed.

```
make run-i2c
```

### iio

Its configuration, printed by tcs-cfge: [`iio.pdf`](iio/iio.pdf).

The sensor is one of the kernel's `iio_dummy`, whose buffer a software trigger
fills a hundred times a second: the dummy device is the whole sensor, and
tcs-sim makes nothing. Its buffer is there only where the kernel's `iio_dummy`
was built with `CONFIG_IIO_SIMPLE_DUMMY_BUFFER`, which a stock distribution
kernel's is not; tcs-helpers' `bin/mk-kernel-dummies iio` says so where it was
not, and that is why the type is still experimental. The configuration names
`/dev/iio:device1`, which is what the dummy is on a host with one sensor of its
own; write the number tcs-helpers' `bin/mk-kernel-dummies` printed.

```
make run-iio
```

Languages, for all four:

- MOC: Rust -- tcs-moc.
- Vehicle: Rust -- tcspecial.
- Device: the kernel's dummy device, with tcs-sim playing the device's far end
  for CAN, GPIO and I2C.

## More complex examples

Each puts the vehicle to work on its devices: what they send, and what is done
with it aboard and on the ground.

| Directory | Description |
|---|---|
| `thermostat` | Three temperature sensors on a thermal mass, two TI TMP117s on I2C and a TI LM71 on SPI, converted to kelvin, voted on, and fed to a thermostat that drives two heaters, every one simulated by tcs-sim, so that it runs on any desk. The setpoint is commanded from the ground, and tcs-moc plots the temperatures and the heaters. |
| `thermostat-yamcs` | The thermostat, with Yamcs as its ground station, over CCSDS packets: the zone's temperature and the three readings arrive in Yamcs as temperatures in kelvin, and the thermostat's decision as on or off, each a parameter the configuration types, and a Python 3 program shows them. |
| `battery` | A power bus through an orbit: a TI INA226 power monitor read over I2C, a shunt, the battery's charge counted by a Python 3 program, and the science load shed in eclipse by a thermostat. tcs-sim simulates every device, joined to a physical model of a sun, a solar array, loads, a bus and a battery. |
| `orbit` | A small spacecraft in low Earth orbit, its inside and its sunlit panel read through each pass of the Earth's shadow, its battery's voltage, and a heater on the battery switched by a thermostat to keep the inside warm. tcs-sim simulates every device on a physical model of the box, the Sun and the Earth. **Uses provisional features**: see [Examples that use provisional features](#examples-that-use-provisional-features). |
| `descent` | A lander's terminal descent: a radar altimeter's altitude flown down by a Python 3 guidance program throttling the engine, a Doppler velocimeter, and a touchdown switch that speaks the moment the lander is down. tcs-sim simulates every device, joined to a physical model of an engine and the body it brakes. |
| `lander` | A lunar landing in two dimensions, flown by hand from tcs-sim's joystick and watched from the Earth through Yamcs, 1.3 s away: two tcspecials, one for each axis, sharing one simulated world. |
| `xmas-lander` | Xmas Lander: the lander example flown as a sleigh with Santa Claus in it, sparkles for its plumes and presents for a crash's debris, onto a pad twice as wide, the top of a chimney, within landing limits half as wide again. The lander's two configurations, with a simulator file of its own. |
| `simple-app` | A device that is a program rather than hardware: an `app_dev` node sending a line of text one word per packet, and a ground station that prints the line. Two programs of its own beside the configuration: the device in Python 3, the ground station in Rust. |

Table: The more complex examples

### thermostat

Its configuration, printed by tcs-cfge: [`thermostat.pdf`](thermostat/thermostat.pdf).

A control loop, aboard. Three temperature sensors are read together, once a
second, as the group `zone_temps`: `temp_1`, `temp_2` and `temp_3`. Each
reading goes through a conversion of its own to kelvin -- `to_k1`, `to_k2`,
`to_k3`, the parts differing in format and scale -- and the three meet at
`consensus_temp`, which takes their median, so that one sensor failing cannot
take the zone's temperature with it. `thermostat` holds that to a setpoint,
293.15 K with a half band of 2 K, and drives two heaters, each through a GPIO
line of its own, `gpio-out-tmass1` and `gpio-out-tmass2`, which go on and off
together. Each switch is a `gpio_inout`: it drives its line, and every second
sends the ground the last value it was told, so the ground follows the
heaters on a beat. The ground commands the setpoint: the configuration's
`commands` section lets the gateway set `thermostat.setpoint`, and tcs-moc
gives the thermostat a panel of its own for it, though it sends the ground
nothing -- type the setpoint in kelvin under its `Configuration`, and press
`Set` (see "Each panel has three buttons" in the tcs-moc manual).

The sensors are temperature sensors on the zone, in
`thermostat-common/thermostat.ytcs` with the rest of the vehicle: `temp_1` and
`temp_2` on an I2C bus, of type `i2c_tmass`, and `temp_3` a SPI peripheral,
of type `spi_tmass`. The heaters' switches are lines 4 and 5 of
`/dev/gpiochip1`. On a desk every one of them is a simulated device: each is
reached over UDP at its `sim_address` -- the sensors at 127.0.0.4:5201 to
5203, where tcs-sim answers with the zone's temperature, and the switches at
5204 and 5205, where tcs-sim takes what the vehicle drives them to -- so the
example needs no dummy device, no sudo and no hardware. Flown, the buses and
the chip are opened. The buses themselves are flown against simulated devices
by `make simulated-devices-test`, with `tests/manual/thermostat.ytcs`.

tcs-sim joins the simulated devices to the vehicle's physical model, in the
world section of `thermostat-sim.yaml`, a link to
`thermostat-common/thermostat-sim.yaml`, which thermostat-yamcs's simulator
file is a link to too: a zone with two heaters of its own, four watts each,
`heater_1_power` and `heater_2_power`. All three sensors are joined to
`zone.temperature`, each from
a place of its own on the zone, so their readings agree and the vote
produces a temperature. The zone starts at 292.15 K, inside the band, and
cools towards its surroundings, 288.15 K, just inside the
plot's lower red, which swing half a kelvin over a ninety minute orbit; each
heater's switch is joined to `zone.heater_1` or `zone.heater_2`, so the
heaters warm it while the vehicle has them on: the loop closes through
tcspecial.
The heaters are four watts each, and either alone holds the band, the
thermostat cycling whichever are working; a heater disabled in tcs-sim shows
in the temperature, and with both disabled the zone falls into the plot's
lower red.

A heater whose switch's panel in tcs-sim is not enabled is unpowered, or
failed: it stays off whatever the thermostat decides, and enabled again it
takes the latest decision at once. The ground sees it in the temperature: its
switch goes on reporting what it was told.

```
make run-thermostat
```

That runs tcs-moc on the example, as `run-simple` does, and tcs-moc opens its
plot window beside its own: each sensor's temperature and their vote over
the last ten seconds, a dot at each reading, with the setpoint's rule and the
thermostat's band, and under them a strip for each heater's switch,
`gpio-out-tmass1` and `gpio-out-tmass2`, on while it was told on. Press
Connect in tcs-moc, and Enable on each device in tcs-sim, to start the data and
the heating; press Disable on a heater's switch in tcs-sim to take it away, and
the zone falls behind in the cold part of the orbit.

Languages:

- MOC: Rust -- tcs-moc.
- Vehicle: Rust -- tcspecial, whose conversions, vote, thermostat and log are
  its own nodes.
- Device: Rust -- tcs-sim simulates the three sensors, with the zone
  they read, and the heaters' switches, on the kernel's simulated GPIO
  chip.

### memusage

Its configuration, printed by tcs-cfge: [`memusage.pdf`](memusage/memusage.pdf).

A vehicle to watch the memory of: a `gateway_yamcs` node and three ping
nodes, each a thread of its own, answering to Yamcs. Nothing is pinged.
`memusage.py` has Yamcs send QUERY_THREADS, on the node command link, every
five seconds -- one of the two node commands it names as its own, its
`NODE_COMMANDS`, and so of the two its mission databases have; the other is
QUERY_STATUS, for an operator to send from Yamcs's web interface when a
beacon says `ask-status` -- and prints what each tcspecial answers: what the whole process
has mapped, resident and locked, the limit on what it may lock, where what is
mapped is -- code, libraries, stacks, heap, as `tcsmoc.memory.breakdown`
puts it together -- and, for each thread, what it is for, its node, the most
of its stack it has used of the stack it was given, and what of the heap its
node built.

```
make run-memusage
make run-memusage NO_MEMLOCK=1   # a desk's small limit
make run-memusage \
    MEMUSAGE="examples/memusage/memusage.xtcs examples/ping-yamcs/ping-yamcs.xtcs"
```

The last watches two tcspecials, as a vehicle that runs more than one would
have them, in one Yamcs: one server, with an instance for each, named after
its configuration, `memusage` and `ping_yamcs`, each with its own links and
mission database, and a parameter list, `memusage`, of the answer's
parameters, which Yamcs's web interface at http://localhost:18090 shows. The
two can run at once -- other ports, another state file, no log in common --
which `tcs-conflict` says of them. A configuration given to it must answer
to Yamcs and take node commands from any port, `device_command.source_base`
with port 0, since Yamcs sends QUERY_THREADS from a port the system chooses.
`--save DIR` writes each tcspecial's answer to `DIR/INSTANCE.json`, which
`tcs-memory --answer` holds to the configuration's memory baseline: `make
memory-check-yamcs` does both (see the [tcs-memory
manual](../docs/tcs-memory.html)). `test_memusage.py` is its tests, which
need no Yamcs; `cargo test` runs them.

Languages:

- MOC: Python 3 -- `memusage.py`, through Yamcs.
- Vehicle: Rust -- tcspecial.

### thermostat-yamcs

Its configuration, printed by tcs-cfge: [`thermostat-yamcs.pdf`](thermostat-yamcs/thermostat-yamcs.pdf).

The thermostat example with [Yamcs](https://yamcs.org) at the ground end,
as ping-yamcs is the ping example with it. The vehicle is the thermostat's
-- the same conversions, vote, thermostat, heaters, GPIO lines and log,
from the file both include, `thermostat-common/thermostat.ytcs`, with the same
three sensors, and the same simulator file,
`thermostat-common/thermostat-sim.yaml`, physical model and all, each
example's being a link to it; the two cannot run at once, their heaters
being the same lines of one GPIO chip -- and what differs is
the configuration's gateway, `yamcs`, so every packet to and from the
ground carries a CCSDS primary header:

| What | Which way | APID |
|------|-----------|------|
| the beacon | down | `beacon.apid`, 0x110 |
| CONNECT and its answer | up, down | `tcs_cmd.apid`, 0x111 |
| SET_NODE and its answer | up, down | `tcs_cmd.apid`, 0x111 |
| what Yamcs sends the gateway node | up | its `apid_base`, 0x400 |
| `consensus_temp` | down | `apid_base` plus its node id, 0x400 |
| `gpio-out-tmass1`, `gpio-out-tmass2` | down | 0x402 and 0x403 |
| `to_k1`, `to_k2`, `to_k3` | down | 0x408 to 0x40a |

Table: thermostat-yamcs's packets and their APIDs

`thermostat_yamcs.py` writes Yamcs's configuration with
`python/tcsmoc/yamcs_ground.py`, as `ping_yamcs.py` does, its mission
database generated by `python/tcsprotocol/yamcs.py`. That gives each node
drawn into the gateway node a parameter of the type the example's own
XTCE, `thermostat-yamcs.xtce`, says its data are, copied from there:
tcs-verify writes that file from the configuration (`make xtce`), so the
Python works out nothing of its own. A conversion's or a vote's value is a
float in its unit, with the unit in a `UnitSet`, read from its four bytes of
a signed count of the unit's steps through a calibrator, and what a heater's
switch was told is the whole number its GPIO lines are, a `u8`. So Yamcs's
web interface, at <http://localhost:17090>, shows `consensus_temp` and
`to_k1` to `to_k3` as temperatures in K and `gpio-out-tmass1` and
`gpio-out-tmass2` as the numbers their lines were told. Beside them is
`world_ambient_temp`, the simulated world's ambient temperature, which the
vehicle does not send: a local parameter in K, which `thermostat_yamcs.py`
sets from the simulator file's `ambient_temp`, read by
`tcs-verify --ambient`, once the vehicle has answered CONNECT.

It starts Yamcs, then tcs-sim -- every device sending from the start, as
though its panel's button had been pressed -- and, once tcs-sim says it is
ready, tcspecial, each reading `simulate: all` from the run's simulator
file; has Yamcs send CONNECT until
the vehicle answers with the configuration's checksum; and reads the
parameters back over Yamcs's REST API. Its window shows the beacon panel
above the thermostat's: the zone's temperature, each reading, and each line
sensing a heater, on or off. Under them is a plot of the last minute, drawn
as tcs-moc's plot window draws it: the temperatures in kelvin as traces, the
thermostat's band behind them -- white within `half_band` of the setpoint,
pale yellow within two, pale orange beyond, each region said in words -- its
setpoint as a rule, and the thermostat's decision as a strip, green with
`on` written in it while it is on. The band and the setpoint are drawn only
as far as now, so while the minute fills from the left they end where the
readings do. With `--seconds` there is no window: it prints
every value each `--every` seconds, and a line each time a heater's line
changes, and stops. tcs-sim draws a window of its own, so either wants a
display. Every device sending from the start includes the heaters'
switches, so both start enabled; press Disable on one in tcs-sim's window to
take its heater away, and its line goes low and stays low while the zone
falls behind in the cold part of the orbit. Its GPIO lines are the thermostat
example's, so the two are not run at once.

The setpoint is set from the ground, as the configuration's command binding
allows. In the window, type it in kelvin in the `setpoint (K)` field under the
thermostat's readings and press `Set` or Return; with `--setpoint K` it is set
once, as soon as the vehicle has answered CONNECT, in either mode. Yamcs
sends SET_NODE, a command of the mission database's template stated again
from `tcsprotocol/xtce/link.xtce`, to the thermostat node, its value encoded
as the binding says by `tcsprotocol::graph::settings::encoded`, and the
vehicle's answer is shown: `setpoint = 300.15 K: Success`. The plot draws the
band about the new setpoint from the moment it was sent, the stretch before
staying about the old one. It does so whatever the vehicle answered: the band
shows what the ground sent, and the readings show whether the vehicle took
it, as the heaters hold the zone about the new setpoint or do not. The band's
rules are `tcsmoc::band`'s, which tcs-moc's plot draws by too, called through
`tcsmoc.band`; the plot is `tcs_ui.plot.ThermostatPlot`, for any Yamcs
thermostat window. SET_NODE and QUERY_STATUS are the
node commands `thermostat_yamcs.py` names as its own, its `NODE_COMMANDS`,
and so the ones its mission database has; QUERY_STATUS is for an operator
to send from Yamcs's web interface when a beacon says `ask-status`.

```
make run-thermostat-yamcs   # the window
python3 examples/thermostat-yamcs/thermostat_yamcs.py --seconds 120
python3 examples/thermostat-yamcs/thermostat_yamcs.py --seconds 120 --setpoint 300.15
python3 examples/thermostat-yamcs/thermostat_yamcs.py --describe
```

Yamcs, tcs-sim and tcspecial are stopped when it ends and killed with it if
it is killed or crashes.

The Rust crate beside it is its tests: `agrees.rs` holds the ports, APIDs,
forms and checksum `thermostat_yamcs.py --describe` reads from
`thermostat-yamcs.xtcs` to what `tcsprotocol` reads from
`thermostat-yamcs.ytcs`, the Python's form of every node of every example
to `Form::of`, and its table of units to `tcsprotocol::unit`; `wrapper.rs`
works the generated mission database as Yamcs would, with
`examples/yamcs-common`'s interpreter, on what the vehicle sends -- each
value as `value_bytes` makes it, in every unit there is, and each decision --
and SET_NODE, as Yamcs encodes it, as the vehicle reads it;
`shared.rs` holds its simulator file to the thermostat example's; and
`python.rs` runs `test_thermostat_yamcs.py`. None needs
Yamcs or opens a window.

Its own ports are all in the seventeen thousands, which no other example
uses. Its sensors and its heaters' switches are thermostat-common's,
simulated at the thermostat example's ports, 5201 to 5205, so the two are
not run at once.

Languages:

* tcspecial configuration: YAML (`thermostat-yamcs.ytcs`) or XML
  (`thermostat-yamcs.xtcs`)
* ground program: Python 3 (`thermostat_yamcs.py`), with Yamcs (Java)
* devices: Rust -- tcs-sim, as in the thermostat example

### battery

Its configuration, printed by tcs-cfge: [`battery.pdf`](battery/battery.pdf).

A spacecraft's power bus through an orbit: the example of a chip read
register by register, of a computation that is a program, and of physical
with events in it.

`monitor`, a TI INA226 power monitor at 0x40 on an I2C bus, has its
configuration register written as it opens and is read for its bus voltage
register twice a second, and `bus_volts` makes its two bytes, 1.25 millivolts
a count, volts. `shunt`, the shunt in the battery's
lead, sends the battery's current twice a second over UDP, port 5301, and
`battery_amps` makes it amperes. `charge` is a `process` node running
`charge.py`, a Python 3 program beside the configuration that counts the
current coulomb by coulomb into the battery's state of charge, a ratio, and
sets itself full whenever the current falls to nought. `shedding`, a
thermostat around 0.4, sheds the science instrument below three tenths by
driving `science`, port 5302, and restores it above half.

tcs-sim simulates all three, joined to the vehicle's physical model, in
the world section of `battery-sim.yaml`: a sun, a solar array, two loads, a bus and a battery,
each a part simulated alone and joined under `connections`. The orbit is six
minutes and the battery small, so that a run sees, in one orbit, the battery
charge and fill, the eclipse drain it, the science load shed and the sun bring
it back. Going into shadow and out, and the battery reaching full, are events
of the model's, met at their moments.

The monitor is a chip on the kernel's `i2c-stub` bus, which needs root to
make, once a boot:

```
sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host i2c
make run-battery
```

Press Connect in tcs-moc, and Enable on each device in tcs-sim, to start the
data.

Languages:

- MOC: Rust -- tcs-moc.
- Vehicle: Rust -- tcspecial, whose conversions, thermostat and log are its
  own nodes -- and Python 3, the charge count, which is a program of the
  example's.
- Device: Rust -- tcs-sim simulates the power monitor, as the INA226's
  registers on the stub bus, the shunt and the science switch.

### orbit

Its configuration, printed by tcs-cfge: [`orbit.pdf`](orbit/orbit.pdf).

**This example uses experimental and provisional parts of tcs-sim's
physical model, which may change or become unsupported**: see [Examples that
use provisional features](#examples-that-use-provisional-features).

A small spacecraft in its surroundings: a 12U CubeSat, 22.6 by 22.6 by 36.6
centimetres, in a 500 km orbit round the Earth, its solar cells on +Z turned
to the Sun, its -Z face a radiator and the rest wrapped in multi-layer
insulation. The orbit is a real one, 95 minutes, of which about 36 are in the
Earth's shadow, and the run is in real time, starting about five minutes
before the shadow.

On the vehicle, `inside_temp` and `panel_temp` send their readings every
second over UDP, ports 5301 and 5302, two bytes in the 7.8125 thousandths of
a degree a TI TMP117 counts in, and `inside` and `panel` make them kelvin.
`monitor`, port 5303, sends the battery's voltage, which `bus_volts` makes
volts. `heating`, a thermostat around 288.15 K (15 degrees Celsius) with a
half band of 1 K, drives `heater`, port 5304. The ground sets its setpoint,
as in the thermostat example.

tcs-sim simulates all four, joined to the physical model in the world
section of `orbit-sim.yaml`:

- a `sun` at the Earth, its orbit worked out from its altitude and its beta
  angle, 20 degrees;
- a `structure`, `sat`: the box, its six panels and its inside, each a
  thermal mass, lit by the sun as its attitude, `sun_pointing`, turns it,
  and radiating to space;
- a battery, two Panasonic NCR18650B cells in series, with a solar array,
  two loads -- the flight computer and the radio, each behind a regulator,
  `law: regulated` -- and a 6 W heater, all on the battery's voltage, and
  each heating the inside, `at: sat.interior`, or the panel the cells are
  on;
- and the inside sensor, which goes quiet below 6 V on the battery or
  outside the TMP117's rated range.

What a run shows, over the first orbit: `panel` falls fast as each shadow
starts -- by twenty kelvin or more in ten minutes, once a pass of the sun
has warmed it -- and `inside` follows more slowly; the
heater comes on as the inside falls below 287.15 K; `bus_volts` falls through
the shadow, the heater and the loads drawing on the battery with nothing
from the array, and the heater giving less as it falls; and in the sun the
panel warms past 300 K, the battery charges to 8.4 V, and the inside warms
past the band.

```
make run-orbit
```

`tcsx orbit` runs it too, saying that it uses provisional features; both give
`--provisional-physical` to tcs-moc, which gives it to tcs-sim. Press Connect
in tcs-moc, and Enable on each device in tcs-sim, to start the data.

Languages:

- MOC: Rust -- tcs-moc.
- Vehicle: Rust -- tcspecial, whose conversions and thermostat are its own
  nodes.
- Device: Rust -- tcs-sim simulates the sensors, the monitor and the
  heater's switch.

### descent

Its configuration, printed by tcs-cfge: [`descent.pdf`](descent/descent.pdf).

A lander's terminal descent over the Moon: the example of a computation that
drives an actuator with a value, and of a sensor that speaks the moment
something happens.

`radar`, a radar altimeter on UDP port 5401, sends the altitude ten times a
second, which `altitude` makes metres. `guidance` is a `process` node running
`guidance.py`, a Python 3 program beside the configuration that works out the
rate of descent from the altitudes, flies a rate that slows as the ground
nears, and answers a throttle, a ratio, which drives `engine`, port 5404:
four bytes of a value, which tcs-sim's engine reads as the ratio it is.
`doppler`, port 5402, sends the velocity for the ground, and `touchdown`,
port 5403, a switch on a landing leg, says `1` when the lander is down.

tcs-sim simulates all four, joined to the vehicle's physical model, in
the world section of `descent-sim.yaml`: an engine and the body it brakes, five hundred metres
up and falling at twenty metres a second. The body falls by the rocket
equation, and the moment it reaches the ground is found ahead of time and met
exactly; tcs-sim's touchdown switch waits on the model for it, and
speaks then. A run lands in about seventy-five seconds.

```
make run-descent
```

Press Connect in tcs-moc, and Enable on each device in tcs-sim, `engine` and
`radar` first: the lander does not start falling until a simulated device
starts.

Languages:

- MOC: Rust -- tcs-moc.
- Vehicle: Rust -- tcspecial, whose conversions and log are its own nodes --
  and Python 3, the guidance, which is a program of the example's.
- Device: Rust -- tcs-sim simulates the radar, the velocimeter, the
  switch and the engine.

### lander

Its two configurations, printed by tcs-cfge: [`lander-a.pdf`](lander-a/lander-a.pdf)
and [`lander-b.pdf`](lander-b/lander-b.pdf).

A lunar landing in two dimensions, flown by hand, watched from the Earth
through [Yamcs](https://yamcs.org): the example of two tcspecials sharing
one simulated world, and of a link with the Moon's delay in it.

`lander-a` flies the X axis and `lander-b` the Y axis. Each reads its axis
of the joystick in tcs-sim's window and drives that axis's thruster
with it, the pilot in the loop and nothing aboard working out a thrust;
and each sends its axis's position, velocity and acceleration, and the
joystick's value, down through its `gateway_yamcs` node. `lander-a` sends
the fuel left too, and `lander-b` whether the lander has landed or crashed.
The two have their own ports, state files and log directories, so they run
at once; `tcs-conflict` checks the pair.

One tcs-sim simulates the devices of both, in one world: a `lander` that
falls under the Moon's gravity, burns fuel, whose mass counts, as it
thrusts, and lands or crashes on the landscape, and the `joystick` it is
flown with. The two share one simulator file,
`lander-common/lander-sim.yaml`, each directory's `-sim.yaml` a link to
it, and each device in it says whose it is with `configuration`. A
landing is the lander wholly on the pad within 6.1 m/s down and 2.44 m/s
across, twice the Apollo lunar module's limits; touching any other
ground, or dropping below the display's bottom line off either side, is
a crash.
Each landing is rated in tcs-sim's picture as *Efficiency N%*: the least
propellant any pilot could have landed with from where the lander was
taken over, over what was used, with *w/ Autoland* where Autoland flew it
after the flight's first two seconds; a lift-off from the pad is not
rated, until the lander starts again. The
lander has no thrust down, so its joystick has no arm below its middle. A
landing does not end the flight: the lander stands on the pad, a smiling
face drawn over it, until thrust greater than its weight lifts it off
again, or until it has stood there 10 s and starts again. After a crash
the lander stays down until Restart, or starts again by itself with a full
tank after a pause. Each flight that starts by itself, tcs-sim's Autoland
flies, until someone takes the joystick, unless someone flew any of the
flight before it by hand.

`lander/lander_yamcs.py` is the ground station. It makes a landscape at
random from a seed -- `--seed N`, or one it chooses, which it writes at the
head of the run's copy of the simulator file -- and writes it into that copy;
starts one Yamcs with an instance for each vehicle, and between each instance
and its vehicle a relay on every link that holds each datagram 1.3 s, the time
light takes from the Moon, both ways; starts tcs-sim with both configurations
and both tcspecials; and has each vehicle answer CONNECT, through the delay. Its
window, the MOC's, shows the landscape and the lander where it was said to
be, the values, the fuel, the joystick as it was held, and whether it has
landed or crashed, all 1.3 s behind tcs-sim's. Its sky starts empty and
fills in with tcs-sim's stars as lander-a sends them down, a few to a packet,
round and round, until the ground has them all and sends a quench up through
lander-a's `gateway_sky`; a packet lost, as UDP may lose one, just leaves
fewer stars until a later pass. Its Restart button sends a
command up to lander-b, whose gateway passes it to the device that starts
the lander again: it arrives 1.3 s later, and is seen 1.3 s after that.
Closing
tcs-sim's window,
or the MOC's, stops everything. Yamcs's web interface is at
<http://localhost:19090>.

```
make run-lander
```

The two halves can run on two machines, the Moon's and the MOC's, as
tcs-developer's booth provisioning runs them: `--no-ground` on the Moon's
starts tcs-sim and the two tcspecials and nothing of the ground's, until
tcs-sim's window closes, and `--no-vehicle --no-simulator` on the MOC's the
rest. Both are given the same `--seed`, so that both make one landscape,
and the same `--configs DIR`, a directory laid out as `examples/` is, with
`lander-a/`, `lander-b/` and `lander-common/`, whose configurations put the
ground's end of each link at the MOC machine's address and the vehicle's at
the Moon machine's. The relays then pass commands on from the ground's
address, the one the vehicles take them from.

```
python3 examples/lander/lander_yamcs.py --configs DIR --seed 7 --no-ground
python3 examples/lander/lander_yamcs.py --configs DIR --seed 7 \
    --no-vehicle --no-simulator
```

`lander/` also builds a second ground station, `lander-station`, in Rust:
the same station without Yamcs or Python, which is what runs the example in
a web page (see the tcswebasm repository). It makes the landscape the same
way, from its own random numbers, so a seed gives it another landscape than
the Python's; starts tcs-sim and both tcspecials; sends each CONNECT itself,
CCSDS-framed as a Yamcs gateway takes it; holds what goes up and what comes
down 1.3 s each way itself, rather than with relays; and shows the same
window, drawn with tcs-sim's own pictures, with the same three buttons.
Closing its window stops everything.

```
make run-lander-station
make run-lander-station SEED=7
```

Fly it from tcs-sim's window: hold the button down in the joystick's middle
square and drag along an arm; letting go centres it.

tcs-sim's window has the lander's pane at its left and its device
panels beside it, three to a row. It asks for the top right of the display
and says how much width that leaves; the MOC's window takes the top left
and shrinks its landscape to fit that width, and is kept under tcs-sim's
where the two overlap. On Wayland a compositor places a window as it likes,
so on KDE Plasma `lander/lander-windows.kwinrule`, imported in System
Settings, Window Management, Window Rules, puts tcs-sim's window at the top
right of a display 1707 logical pixels wide; its comment says how to change
that for another. The joystick takes nothing while the world is paused,
and the bottom engine, once lit, burns at no less than a tenth of its full
thrust, as the Apollo lunar module's descent engine did.

Languages:

- MOC: Python 3 -- `lander_yamcs.py`, its window and its relays -- and
  Java, Yamcs.
- Vehicle: Rust -- two tcspecials, whose conversions are their own nodes.
- Device: Rust -- tcs-sim simulates every sensor and both thrusters, and
  draws the window the lander is flown from.

### xmas-lander

The lander example, for the season: the same two tcspecials and the same
ground stations, flying the same lander, drawn as a sleigh with Santa Claus
in it. Its directory holds only its simulator file,
`xmas-lander/xmas-lander-sim.yaml`; the vehicles are `lander-a` and
`lander-b`, unchanged, since nothing aboard knows what it is flying.

The simulator file differs from `lander-common/lander-sim.yaml` in four
ways:

1. The lander states `appearance: sleigh`, and so tcs-sim draws it as a
   green sleigh on gold runners, Santa in it with his sack behind him,
   instead of the white lander; the sack empties as the fuel burns. A
   landing says "Ho ho ho! Landed", and a crash "On Christmas Eve,
   everyone can hear you CRASH!".
   The flight is the lander's; only the pictures and the words change.
2. Where the lander's engines show flame, the sleigh streams sparkles,
   yellow and white, twinkling eight times a second, more of them the
   harder it thrusts; the white strobes lander-a flashes are a lantern on
   the sleigh's front curl.
3. In a crash, wrapped presents fly where the lander's fragments would,
   in three colours, each tied with a yellow ribbon and bow; the fireball
   is the same. Now and then a reindeer gallops across the sky, about one
   every thirty seconds; one in each seven has a glowing red nose. The
   stars twinkle, some of them red and some green. In tcs-sim's pane
   and the web page the reindeer's sleigh bells jingle as it gallops,
   Santa says "Ho ho ho!" on a landing, and a crash thumps; the pane's
   Sound button turns the sound off and on.
4. The `outline`, what meets the ground, is the sleigh's silhouette,
   43.5 m long and 40.5 m high; the `pad` is 180 m wide, twice the lander
   example's 90 m, with a brick chimney 60 m high standing on it,
   `chimney`, whose top is the pad and whose walls a sleigh can crash
   into, dressed with a garland and four stockings; and a landing is within 9.15 m/s down and 3.66 m/s
   across, half as wide again as the lander example's limits,
   `landing_speed` and `landing_drift`.

The ground stations make each run's landscape at random, as the lander
example's do, with a pad as wide as the shipped file's and the chimney
on it.

```
make run-xmas-lander
make run-xmas-lander-station
make run-xmas-lander-station SEED=7
```

The first runs it through Yamcs, as `make run-lander` does, giving
`lander_yamcs.py` `--simulator examples/xmas-lander/xmas-lander-sim.yaml`;
its window draws the lander's outline, which here is the sleigh's
silhouette, in white, and the chimney as ground, its top marked as the
lander's pad is, but says the sleigh's words. The second runs it with
`lander-station`, given `--simulator=` the same file, whose window draws
the sleigh in colour, as tcs-sim's does. Fly it as the lander is flown: see [lander](#lander).

Languages: as the lander example's.

### simple-app

Its configuration, printed by tcs-cfge: [`simple-app.pdf`](simple-app/simple-app.pdf).

The one example that runs end to end on one host, and the one to look at to
see what an app node is. Two programs, both in `examples/simple-app`:

- `lorem_dev.py` is the device, a Python 3 program that uses nothing outside
  the standard library. tcspecial starts it from the configuration, as
  the `executable` of the `app_dev` node named `lorem`, and runs it with the
  node's name and `app-device-arg` -- which for this device is the line of
  the text to send, counting from one. It sends one word per packet and then a
  packet holding the line terminator.
- `lorem_gateway` is the ground station, a Rust program in the crate beside the
  configuration. It gets `lorem`'s words from the configuration's gateway node,
  `gateway-1`, with one function call,
  `tcsmoc::gateway::GatewayReceiver::receive_into`, which works out from the
  configuration which port they arrive at and puts each
  word in a buffer made before the loop, so that the loop allocates nothing; it writes out each word
  with one space between them, and stops when the terminator arrives. Before
  its first word it sends a CONNECT of its own, carrying the configuration's
  checksum, with `tcsmoc::listening`, and sends it again each second until
  the vehicle answers with that checksum: a vehicle sends nothing down until
  it has taken one, and nothing else in this example sends one. It sends it
  from the configuration's `tcs_cmd.send`, so tcs-moc cannot be run on the
  same configuration beside it; `-v` says when it is matched.

```
make run-simple-app
```

That checks for Python 3, builds the vehicle and the ground station, starts
the vehicle in the background and the ground in the foreground, prints the
line, and then stops the vehicle. To watch the two separately, run them in two
terminals instead, in either order:

```
cargo build                   # lorem_gateway and tcspecial
cargo run --bin lorem_gateway # in one terminal: the ground (--xml for XML)
cargo run --bin tcspecial -- examples/simple-app/simple-app.ytcs   # in another
```

Run the vehicle from the repository's root, where the configuration's
`executable` path starts. Either order works because the device waits a couple
of seconds before its first word: the vehicle sends each word to the ground
station's address as soon as it has it, and a word sent before
`lorem_gateway` is listening is lost.

The text itself is `simple_app`'s library: the first paragraph of the lorem
ipsum text as one array per line, each holding that line's words. Nothing
holds a line terminator; the end of a word array is the end of the line, and
what stands for it on the wire is the one constant both programs read.

Languages:

- MOC: Rust -- `lorem_gateway`, on `tcsmoc::gateway`.
- Vehicle: Rust -- tcspecial, which runs the device as its `app_dev` node.
- Device: Python 3 -- `lorem_dev.py`.

## Reading a configuration in a program

Two examples that fly nothing: each is a program that reads a configuration
file, writes it out again from what it read, and checks that the copy -- the
*echo* -- is the file. They show the two ways a program of your own reads a
configuration through tcsprotocol's reader, the one every TCS program reads
with, so that it is given exactly what the vehicle would be. Both read the
same two samples, one configuration in YAML and in XML with every part a
file may have, in `echo-common/samples/`, and share the code that writes
each part, in `echo-common/`. `make` in either directory builds and runs
every version; `cargo test -p echo-callbacks -p echo-tree` does too.

| Directory | Description |
|---|---|
| [`echo-callbacks`](echo-callbacks/index.html) | Reads a file through callbacks the reader calls for each part as it reads it, each node's before its type's and every part's before the file's, and echoes each part as it comes. No tree is made. In Rust, in C built as C and as C++, in C++ on its own interface (one handler class, methods returning their own types), and in Python. |
| [`echo-tree`](echo-tree/index.html) | Reads a file whole into the tree the reader makes of it, then echoes it by walking the tree. In Rust, in C built as C and as C++, in C++, and in Python. |

Table: The examples that read a configuration in a program

## Examples that use provisional features

Some of tcs-sim's physical model is **experimental and provisional**: the
vehicle in its surroundings -- a sun's orbit worked out from its altitude, a
`structure`, `at`, a load's `law`, a heater's `supply`, and a device that
goes quiet without its power or outside its range, among others. These may
change or become unsupported, and every program refuses a file using them
unless given `--provisional-physical`. "The vehicle in its surroundings" in
[`docs/tcs-sim-design.rst`](../docs/tcs-sim-design.rst) says what they are,
and feedback on them is wanted, at
<https://github.com/vomlehn/tcspecial/issues>.

These examples use them:

| Example | What it uses |
|---|---|
| `orbit` | A sun's body, altitude and beta; a `structure` and its attitude; `at` on the battery, the loads, the heater and the solar array; the loads' `law`; the heater's `supply`; and the inside sensor's `powered_by`, `min_voltage`, `at`, `min_temp` and `max_temp` |

Table: The examples that use provisional features

Each says so at the head of its simulator file and of its section here, and
each part used is marked `Provisional` there. In the code, tcsprotocol's
`node::physical::provisional::EXAMPLES` is the one list of them: `make
run-*`, `tcsx` and the tests that read every example give the flag, or allow
the parts, for these and no others, and a test holds that list to the
examples' simulator files, so that an example that starts using them unlisted
is refused, as a user's file would be. `tcs-verify` names everything such a
file uses in its warning:

```
cargo run -q --bin tcs-verify -- --provisional-physical \
    examples/orbit/orbit.ytcs examples/orbit/orbit-sim.yaml
```

## How the examples are arranged

Each example has a pair of loopback hosts of its own, which need nothing set
up: its MOC software on an odd host, such as `127.0.0.27` for `minimal`, and
its vehicle, tcspecial and tcs-sim, on the even host after it, `127.0.0.28`.
Yamcs always sends from `127.0.0.1`, so every example commanded through
Yamcs has that as its MOC host. Each example also logs in a directory of its
own, `/tmp/telemetry/<name>`, which `tcsx` makes afresh before running it, so
two examples can run at once -- but two through Yamcs, whose web port is the
same, or two that are one vehicle, as the two thermostats are: no two share a
socket, a log directory or a state file, which a test holds them to. The table of pairs, and why, is
"Each example's own hosts" in the tcspecial manual, `docs/tcspecial.rst`.

Two examples that are one example with another ground station share what
they have in common from a directory of its own, which is not an example:
`ping-common` holds the ping link and the window that `ping` and
`ping-yamcs` both show, and `ping.ytcs` and `ping.xtcs`, the ping node,
which both configurations include; `thermostat-common` holds
`thermostat.ytcs` and `thermostat.xtcs`, the vehicle both thermostat
configurations include, and `thermostat-sim.yaml`, the simulator file,
physical model and all, which each thermostat example's `-sim.yaml` is a
link to, so that each is found beside its configuration by name. Each
configuration includes its common file as a subdiagram called
`thermostat-common`, at its path from its own directory,
`../thermostat-common/thermostat`, and keeps for itself only what
differs: its `tcspecial` section, its gateway node -- called `gateway` in
both, which is the name the common file's links send to -- and, for the
thermostat, the three sensors, whose ports differ. A common file is not
checked on its own, having no `tcspecial` section; it is checked as part
of each configuration that includes it. A test holds the links to the
shared simulator file:
`examples/thermostat-yamcs/tests/shared.rs`. `yamcs-common` is not an
example either: it is the Rust the tests of the examples through Yamcs share.

A configuration and its simulator file are matched by device name. The
simulator file can't name a device the configuration doesn't have, nor one
the simulator would not simulate: a device that is a program, which
tcspecial runs itself. `tcs-verify` refuses either, as tcs-sim does. A device
that is only driven, such as `tees`' heater, is simulated like any other:
tcs-sim counts what the vehicle sends it.

The YAML and XML files must say the same thing, so change both together.

Every device a simulator file names says `simulate: true` -- itself or in
its group, not both -- for tcs-sim to simulate it; `simulate: false` would
leave it to the real device. Every simulator file also has a `tcs-sim` section
giving the address at which
tcs-sim says it has made its simulated devices, a port no other example uses,
so that tcs-moc starts tcspecial only once they are there. Every simulator
file states the run's simulation mode in a `tcspecial` section, which every
program reads there: `simulate: all`, the run being one with simulated and
dummy devices only, but for `ping` and `ping-yamcs`, which run as a flight
does, `simulate: none`. A run with no simulator file gets the flight
setting, `none`, and refuses every simulated and dummy device. A `network` or
`device-file` node is a real device under any mode, whether or not tcs-sim
answers at its far end. See "Simulated, Dummy or
Real Devices: simulate" in the manual.

The examples' programs -- `beacon`, `lorem_gateway` and `ping_gateway.py` --
are quiet unless given `-v` or `--verbose`: they print what they are for and
any error, and with the flag they also say what they are doing, such as where
they are listening. A tcspecial one of them starts is started `--quiet`, so
that its startup summary does not fill the console, unless the program was
given `-v` itself; whatever stops tcspecial starting is said either way.

They also take `--yaml` or `--xml`, but not both, saying which of the
example's two configuration files to read. With neither, `beacon` and
`lorem_gateway` read the YAML and `ping_gateway.py` the XML. A file named on the
command line beside one of the two has to be the spelling it asks for, and a
vehicle the program starts reads the same file.

## Adding an example

Two sets of tests find the examples on their own, so adding one means adding
its directory here, and a row to the table of its section above; there's no
list in the tests to update:

- `tcs-verify/tests/examples.rs` runs `tcs-verify` on each configuration and its
  simulator file (any error or warning fails), and checks that the YAML and
  XML read as the same configuration.
- `tcs-cfge/tests/schema.rs` validates each XML file against `tcspecial.xsd`,
  checks each YAML key against `tcspecial.schema.json`, and checks that every
  file names its schema (`../../tcsprotocol/schema/...`).

`make` in this directory builds `index.html` from this file, with the head
every TCS page pandoc makes carries (see `pandoc.mk` at the top) -- which is
where the tables' cells are told to sit at the top of their row, markdown
having no way to say so.

