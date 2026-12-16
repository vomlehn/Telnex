tcspecial's next release: what has changed since 0.4.0. Not yet
released, and its version not yet chosen: each change that a user of
0.4.0 would notice adds its line here, and the file is renamed
`<version>.md` as the release is made.

## Upgrading from 0.4.0

The interface between the ground and the vehicle has changed, so a ground
station, its vehicle and the vehicle's configurations are upgraded
together: each program refuses a configuration that names another build's
interface. Do these in order, on a copy of each configuration first:

1. Rename `interval` on a device group, and `trigger_interval` and
   `poll_interval` on a node, to `polling_interval`.
2. Give a `polling_interval` to every node that is polled and is in no
   group: see "How often a device is polled is always stated" below.
3. Name the new interface in each configuration, in both spellings:

   ```
   tcs-verify --set-interface vehicle.ytcs vehicle.xtcs
   ```

4. Run `tcs-verify vehicle.ytcs vehicle.xtcs vehicle-sim.yaml`, which
   gives anything left with its file and line.
5. Move tcs-cfge's settings, before it is next started:

   ```
   mkdir -p ~/.tcs && mv ~/.tcs-cfge ~/.tcs/tcs-cfge
   ```

## Highlights

- **New device types**, all experimental: `bluetooth`, one value of a
  Bluetooth Low Energy sensor, read, notified or written by its service's
  and characteristic's UUIDs, without bluetoothd; `evdev`, a hand
  controller's absolute axes; `phc`, a PTP hardware clock's time and its
  offset from the system's; `usb`, a vendor-specific USB device, read and
  written by its own endpoints; and `v4l2`, a camera's newest frame, of at
  most 32 KiB. `iio` is now supported rather than experimental.
- **A rectangular wave aboard:** `rectangular_wave`, a function generator
  that drives a device with no word from the ground, set by its period,
  pulse duration or duty factor, rise and fall times and phase. The
  lander's strobes flash by one.
- **Programs sleep until something happens.** tcspecial's main loop no
  longer looks at each device every 20 ms: on the tees example an idle
  vehicle wakes once a second, for its beacon, where it woke 265 times.
  tcs-sim, tcs-moc and the cFS bus's ends sleep in the same way.
- **A vehicle that runs short of threads says so.** A node whose thread
  cannot start is left disabled and the vehicle flies on; QUERY_STATUS
  and QUERY_NODE say why. Only the threads the ground reaches the vehicle
  by, for beacons, commands and the ping, end the child, so that the
  supervisor falls back.
- **The ground can ask which build it is talking to:** QUERY_VERSION, and
  QUERY_STATUS_VERSION, by which a ground station refuses a status layout
  it cannot read instead of misreading it.
- **Less locked memory:** a device's link to the ground no longer has a
  thread and a stack of its own.
- **tcs-sim's controls and displays:** switches, a selector, sliders,
  constants, indicator lights and bar graphs, as components of the
  physical model.
- **Windows for more people:** a light, dark or high-contrast theme,
  chosen in `~/.tcs/tcs-ui/settings.yaml`, and controls, diagrams and
  plots that a screen reader can read. Red is kept for what is
  safety-critical: an error is orange and a concern yellow.
- **tcs-cfge** describes every field as the pointer rests on its name,
  and lists and draws the terminals nothing is linked to.
- **C has a configuration tree,** `tcs_config_parse`, and C++17 an
  interface of its own, `tcs::config`.
- **Links may carry `f32` and `f64`,** and the F´ bridge gives a source of
  floats, strings or a structure a channel of its own type.
- **UTF-16 and UTF-32 files:** a configuration, simulator file or node
  description may be written in any encoding its language requires a
  reader to take: UTF-8, UTF-16 and UTF-32 for YAML, UTF-8 and UTF-16 for
  XML. Each is found as the language says, refused with its line and
  column where its bytes are no text, and written back by tcs-cfge and
  `tcs-verify --set-interface` in the encoding it was read in. See
  "Character encodings" in the tcspecial manual.

## Incompatible changes

- **How often anything is polled is `polling_interval`.** It was
  `interval` on a device group, and `trigger_interval` or `poll_interval`
  on a node. The old names are refused, naming the new one, and the
  group's field has the new name in the Rust, C, C++ and Python readers.
  It is always the time from the start of one read to the start of the
  next, counted from when the read was due; `poll_interval` was counted
  from when the last read was made, and so drifted.
- **How often a device is polled is always stated.** A node that has to
  be polled -- an I2C, SPI or device-file device that is read, or any
  device that is asked by a `trigger` -- and that is in no group is
  refused without a `polling_interval`. It was read every 20 ms without
  saying so; state `20 ms` to keep that rate.
- **The interface digest is new,** as the steps above say.
- **A debug build is refused under `simulate: none`,** the flight
  setting, since flight software is always a release build. Build
  tcspecial with `cargo build --release`, or, for a test on a desk, give
  `--allow-debug-build`. A debug build's beacons say `test`.
- **A service thread that panics ends the child.** A panic in the
  commands, beacons, signals or segsend thread ends tcspecial's child with
  the bad status, and the supervisor starts another; the vehicle no longer
  runs on without the thread.
- **A refused memory lock no longer says to make the limit unlimited.** A
  release build is told whether the limit is below the 8 MiB it needs, the
  build maps more than it should (a fault to report), or the system refused
  for its own reason.
- **Release builds stop on integer overflow** rather than wrapping
  (`overflow-checks = true`). In a node's operation the overflow is
  reported against the node and the pass goes on.
- **QUERY_STATUS and QUERY_NODE answer more.** In the C interface,
  `tcs_client_query_node` takes one more argument, `int *thread`, and
  `tcs_vehicle_status` has fields for the signals and nodes threads; in
  Rust, `query_node` returns a `NodeAnswer`. A ground station in C or C++
  must be compiled again against this release's `tcsmoc-c.h`.
- **The F´ bridge's channels have moved:** a source of `f32` or `f64`, a
  string or a structure, which was sent as a `Datum`, has a channel of
  its own type, and the bridge's own channels and events are more, so
  the dictionary has to be loaded again.
- **Settings are under `~/.tcs`,** a directory for each program.
  `~/.tcs-cfge` is no longer read.
- **The scripts that make the kernel's dummy devices are no longer
  installed** by the tcspecial-test package. They are in a tcs-helpers
  checkout, and refuse to run outside a virtual machine unless given
  `--on-this-host`.
- **tcspecial refuses an option it does not know,** by name, rather than
  taking it for a configuration's.

## Fixed

- The main loop could wait for ever, if a node's thread finished its part
  of a pass before the loop began counting.
- A thread that did not fit under the limit on locked memory could end
  tcspecial with no message. It is now found first, and the message says
  what the limit is and what to change.
- The test `segsend`, given `--help`, deleted a file of that name.
- A connection a device closes is reported as a failure; it read as a
  device with nothing to say.
- `tcsload` refused, at start, configurations with only warnings. It
  refuses what may not fly, and logs the rest.
- tcspecial refused to run when started by a program that ignores
  SIGCHLD.
- A stream device simulated by tcs-sim never took another connection once
  its first had closed.
- `tcsx` stopped with "YAMCS_HOME: parameter not set" on the Yamcs
  examples, instead of fetching Yamcs.

## Warnings you may newly see

`tcs-verify` warns of each terminal of a node that nothing is linked to.
Link it, or mark it as meant with `<terminal>-optional: "true"`, such as
`moc-in-optional: "true"`. tcspecial runs either way.
