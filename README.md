# TCSpecial
TCSpecial: flight software that relays commands and telemetry between an operation center and devices

This is TCSpecial. Its TCSpecial Flight Executive is flight software for
computers that relay data between a set of devices and a remote operations
center (OC). It was designed for spacecraft several light seconds away, such
as at the Moon, which shaped it to work over unreliable communication links.
However, it works over any distance, and can be extended to use reliable
links.

TCSpecial runs as a process of its own, so the kernel keeps it in a fault
domain apart from the rest of the vehicle's software. Because it reaches the
operations center, an F´ flight computer or cFS's software bus over UDP, it
can also run on a processor of its own, isolating faults further still. And
a vehicle may run several TCSpecials, each with its own group of devices,
so that one that fails leaves the rest running.

# Status

> **Warning:** TCSpecial is an alpha release. It is not fully tested, it
> is not feature complete, and it is subject to rapid change. Until 1.0,
> any change to its API changes the minor version number (0.1 to 0.2), so
> a release that changes only the patch number never breaks code built
> against it. Feedback is welcome, even at this stage: open an issue at
> https://github.com/vomlehn/tcspecial/issues.

0.4.0 is released: its packages, for Ubuntu, Debian and Fedora, are on
[GitHub](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0), and
its operational crates on [crates.io](https://crates.io/crates/tcspecial).
The Python packages, `tcspecial-moc` and `tcs-ui`, are to go on PyPI;
PyPI publication is pending, and until then they come with the packages.

Work is under way on integrating TCSpecial, with its telemetry log, the TCS
Onboard Log [tcslog](https://github.com/vomlehn/tcslog), and its packet compiler
[tcs-xtce](https://github.com/vomlehn/tcs-xtce), with NASA's core Flight System
(cFS) and JPL's F´ (F Prime): see docs/third-party.rst.

TCSpecial is the hub of the TCS software: tcs-xtce, tcslog, tcslog-tools
and tcs-helpers are the libraries and tools it is built from and works
with, and docs/manual.rst links to their documents.

> **Note:** integration with cFS and F´ is a work in progress, and the plan
> may change as it is. A vehicle can answer to an F´ flight computer through
> the bridge component in fprime/ (`make fprime-test` tests it), and to cFS's
> software bus through SBN (`make cfs-test` flies the cfs example against a
> real cFS).

# Features

* **Devices on the interfaces a vehicle has**: I²C, SPI, serial lines,
  HDLC, CAN, GPIO lines, IIO sensors, sockets and device files, each a
  node in a graph the configuration states.
* **Computing aboard**: compute nodes vote between redundant sensors,
  convert units and run thermostats, and tcspecial keeps a record aboard
  of what it sent, in tcslog's segmented log.
* **Extensible in any language**: a node can be a program of its own --
  in Python, C, a shell script, Rust or anything else the vehicle can run
  -- that tcspecial starts and connects into the graph, over file
  descriptors carrying length-prefixed packets, so it links against
  nothing of tcspecial's and needs no rebuild of it.
* **Checked before it flies**: a configuration is checked as it is
  loaded, and refused with every problem's file and line; tcs-verify
  gives the same answers on the ground.
* **No allocation in flight**: tcspecial allocates its memory as it
  starts, and nothing after it enters its main loop.
* **A ground that can be told everything**: every beacon says what the
  vehicle is running and how it is, in readable text; commands and
  telemetry go over UDP to a ground station built on tcsmoc, in Rust, C,
  C++ or Python, or through Yamcs.

# Installation

On Ubuntu 22.04 or later, Debian 12 or later, or a current Fedora,
install the packages from the
[0.4.0 release](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
giving each file's path, `./` included. On Ubuntu or Debian:

     release=https://github.com/vomlehn/tcspecial/releases/download/v0.4.0
     for p in tcspecial tcsmoc tcs-tools tcspecial-test tcspecial-examples
     do curl -fLO "$release/${p}_0.4.0-1_amd64.deb"; done
     sudo apt update && sudo apt install ./*.deb

On Fedora, the same files end `-0.4.0-1.x86_64.rpm`, and `sudo dnf
install ./*.rpm` installs them. Everything goes under `/opt/tcs`.
Then check the installation, which takes a few seconds and needs no
`sudo`: each check prints `ok:` or `FAIL:`, and each script exits 0 if
all passed.

     for p in tcspecial tcs-tools tcspecial-test tcspecial-examples
     do /opt/tcs/libexec/check/$p; done

[Installing](https://vomlehn.github.io/tcspecial/docs/tcspecial.html#installing),
in the manual, says what each package holds, how to check and remove
them, and how to use the crates, the Python and the C library.

# Getting started

[Getting started](docs/getting-started.html) takes you from nothing to a
vehicle, a simulator of its hardware and a ground station running on your
desk, in about fifteen minutes, from the released packages: no build. On
the packages installed:

     export PATH=/opt/tcs/bin:$PATH
     tcsx --no-memlock thermostat

Then press `Connect` in tcs-moc's window. The guide also covers the
lander through Yamcs, and a container for older systems. If something
goes wrong, see
[Troubleshooting](https://vomlehn.github.io/tcspecial/docs/tcspecial.html#troubleshooting).

# Documentation

* [Getting started](docs/getting-started.html): from the packages to a
  vehicle, a simulator and a ground station on your desk.
* [Building a vehicle](docs/building-a-vehicle.html): a lunar lander's
  science deck, built in ten stages, each a configuration that runs.
* [The tcspecial manual](docs/tcspecial.html): installing, running the
  programs, every device type and attribute of a configuration, the
  examples, troubleshooting, and building from the source.
* [TCS Design and Documentation](docs/manual.html): every TCS manual --
  tcs-moc, tcs-sim, tcs-cfge, tcs-verify and the rest -- and every design
  document, by the category of code it is about.
* [The examples](examples/index.html): working configurations, each with
  a diagram.

# Building

From a checkout, with the two checkouts every build needs beside it:

     git clone https://github.com/vomlehn/tcspecial.git
     git clone https://github.com/vomlehn/tcs-helpers.git
     git clone https://github.com/vomlehn/tcs-xtce.git
     cd tcspecial
     make install-tools
     make                 # build tcspecial, then run every test
     make check           # cargo check, clippy, rustfmt, and the rest

`make install-tools` leaves out virtme-ng, QEMU, flex, bison and
libelf-dev, which only the tests on the kernel's dummy devices need,
unless you choose to run those tests: it asks, and keeps your answer in
`~/.tcs/tcspecial/settings.yaml`. You need none of them unless you run
those tests. To install them later, run
`make install-tools KERNEL_DUMMIES=on`. See
[Only for the tests on dummy devices](https://vomlehn.github.io/tcspecial/docs/tcspecial.html#only-for-the-tests-on-dummy-devices).

[Building from the Source](https://vomlehn.github.io/tcspecial/docs/tcspecial.html#building-from-the-source),
in the manual, says what each step needs and does, lists the other
targets, and covers the packages, the cFS and F´ sides, and the other
TCS projects. A tcspecial for a vehicle is built with only the device
types it flies: see
[Building tcspecial for a vehicle](https://vomlehn.github.io/tcspecial/docs/tcspecial.html#building-tcspecial-for-a-vehicle).

# Where things are

Each top-level directory, by the category of TCS code it holds, as
`categories.toml` lists them: see "Operational code and its names" in
[the design](docs/tcspecial-design.html), and "Code categories" in
[tcs-helpers' README](https://github.com/vomlehn/tcs-helpers#code-categories).

Operational code, which a mission depends on while it operates:

* [`tcspecial/`](docs/tcspecial.html): the flight software, the TCSpecial Flight
  Executive.
* [`tcsprotocol/`](tcsprotocol/): TCS Link Support, what the vehicle and
  the ground share: the protocol, and how every configuration is read and
  checked.
* [`tcsmoc/`](tcsmoc/) and [`tcsmoc-c/`](tcsmoc-c/): the TCSpecial MOC
  Correspondent, what a ground station is built on, in Rust and for C and
  C++.
* [`tcsverify/`](docs/tcs-verify-design.html): the configuration checker as a library, which
  tcspecial and every program that reads a configuration asks.
* `tcsapp/`: the file interfaces an app node's program runs with.
* `tcsos/`: what tcspecial and the rest ask of the operating
  system -- files, sockets, processes, time -- on Linux, and in a web page
  the browser's substitutes for them, which tcswebasm runs on.
* [`python/`](python/): tcsprotocol and tcsmoc for ground stations
  written in Python, through the extension module tcsmoc-python builds.

Software tools, which make or check what operational code is built from or
loads:

* [`tcs-cfge/`](docs/tcs-cfge.html): the graphical configuration editor.
* [`tcs-verify/`](docs/tcs-verify.html): the configuration checker as a program.
* [`tcs-conflict/`](docs/tcs-conflict.html): whether two configurations can be run
  at once.
* `tcs-diagram/`: how a configuration is drawn, for tcs-cfge
  and tcspecial's visual window, which never flies.
* `tcs-ui/`: the window pieces tcs-moc and the desk tools
  share: the beacon and ping panels, fonts and colours, in Rust and Slint,
  and in Python, `tcs-ui/python`, a distribution of its own.
* `tools/`: `tools/convert-format.py`, which rewrites a
  configuration from the old shape into the new.

Verification tools, used only to test:

* [`tcs-moc/`](docs/tcs-moc.html): the test ground station.
* [`tcs-sim/`](docs/tcs-sim.html): the device simulator.
* `app_dev/`, `app_all_dev/`,
  `app_device_veh/`,
  `app_gateway_veh/` and
  `app_all_veh/`: the five test apps, one for each app node
  type.
* `tests/`: the configurations the tests read -- the ids, the
  refused ones, the simulated devices -- and `tests/manual/`, the editor's
  example.
* `cfs/` and `fprime/`: NASA's cFS and JPL's F´
  software, generated or written for them, that tcspecial is tested
  beside; see [docs/third-party.html](docs/third-party.html). It is not TCS
  software, and `make ntss` does not count it.
* `bin/`: scripts for a desk, such as those that make and remove the
  kernel's dummy devices (tcs-helpers' `bin/mk-kernel-dummies`).

Infrastructure, which builds, packages, documents and checks the rest:

* [`docs/`](docs/): every manual and design document.
* `packaging/`: what the `.deb` and `.rpm` packages are made
  from: their control files, specs and install hooks.
* [`container/`](container/): the test container, in which the packages
  are installed and a checkout built without touching the machine.
* `bin/install-tools`, which `make install-tools` runs, and
  `tools/ntss.py`, which `make ntss` runs: it counts the non-test source
  statements of every tcs project checked out beside this one, by category,
  subproject and language, as tables or, with `CSV=1`, comma-separated
  values; and, after the tables, their non-test documents, each counted
  once whatever forms it is kept in.
* `.cargo/`, `.claude/` and `.github/`: settings for cargo, Claude Code and
  GitHub's workflows.

Examples:

* [`examples/`](examples/): working configurations and the programs they
  run; see [its README](examples/index.html).
* [`docs/building-a-vehicle/`](docs/building-a-vehicle.html): the guide's
  lander, built a stage at a time.

# License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)
or <http://www.apache.org/licenses/LICENSE-2.0>) or the MIT license
([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

Each package lists the Rust crates compiled into its programs and
libraries, with their licenses and the notices those require, in
`/opt/tcs/share/doc/<package>/THIRD-PARTY-NOTICES`.

The graphical programs -- tcs-cfge, tcs-moc, tcs-sim and tcspecial's visual
window -- are built with [Slint](https://slint.dev), under its
royalty-free license for desktop applications, which asks for this
attribution:

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

That license does not cover embedded systems, which is one more reason the
visual window is never in a tcspecial that flies.

# Mandatory Note About the Name

The TCSpecial name indicates that it is a central process
for handling telemetry and commands. Yet, it is strangely similar to the TC
Special on the menu of Jose Arrendo's Uptown Enchilada Bar, an item which
brings back very fond memories even after 30 years.

# Deliverables

- **crates.io:**
  - `tcspecial`, the flight software, the `tcspecial` program, and with the
    `visual` feature its window, which never flies
    ([crates.io](https://crates.io/crates/tcspecial)).
    Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsprotocol`, `tcsverify`, `tcsapp`, `tcsos`, `tcslog`, `serde`,
      `log`, `env_logger`, `thiserror` and `socket2`: crates.io; Cargo
      fetches them.
    - with `visual`, `tcs-diagram` and `slint`: crates.io; Cargo fetches
      them.
    - with `visual`, for its window, the system's display libraries
      (fontconfig, xkbcommon, X11 or Wayland, EGL, OpenGL): the
      distribution; not supplied.
  - `tcsprotocol`, what the ground and the vehicle share: the command and
    telemetry protocol, the beacon, and how every configuration file is read
    and checked ([crates.io](https://crates.io/crates/tcsprotocol)). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsos`, `tcsxtce`, `serde`, `serde_json`, `serde_norway`,
      `quick-xml`, `encoding_rs`, `sha2`, `leb128` and `thiserror`:
      crates.io; Cargo fetches them.
    - `tcscrc`, every CRC and simple checksum by name, which a framing
      node's `checksum` names: [tcscrc](https://github.com/vomlehn/tcscrc),
      a Rust library with C/C++ and Python bridges, a deliverable of its
      own; crates.io; Cargo fetches it.
  - `tcsmoc`, what a ground station is built on: commands, the vehicle's data
    from a gateway node, beacons, the cFS software bus
    ([crates.io](https://crates.io/crates/tcsmoc)). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsprotocol`, `tcsos`, `serde` and `thiserror`: crates.io; Cargo
      fetches them.
  - `tcsos`, what the TCS programs ask of the operating system, on Linux and in
    a web page ([crates.io](https://crates.io/crates/tcsos)). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `libc` and `signal-hook`: crates.io; Cargo fetches them.
    - in a web page, `wasm-bindgen`, `wasm_thread`, `web-sys` and
      `web-time`: crates.io; Cargo fetches them.
  - `tcsverify`, the checks of a configuration, every problem with its file and
    line ([crates.io](https://crates.io/crates/tcsverify)). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsprotocol`, `tcsos` and `serde_json`: crates.io; Cargo fetches
      them.
  - `tcsapp`, the file interfaces an app node's program is run with, both ends
    ([crates.io](https://crates.io/crates/tcsapp)). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsos`: crates.io; Cargo fetches it.
  - `tcs-diagram`, how a configuration is drawn: panes, node shapes, link
    routes and colours ([crates.io](https://crates.io/crates/tcs-diagram)).
    It is not operational code and never flies: it is published because
    tcspecial's `visual` window draws with it, which may be used in ground
    testing on real devices, not simulated ones. Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsprotocol`: crates.io; Cargo fetches it.
- **source:**
  - `tcs-ui`, the window pieces the ground programs share: the beacon panel and
    what to show on it (built from this repository, not published on
    crates.io). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsmoc` and `tcsos`: this repository; Cargo builds them from it.
    - `slint`: crates.io; Cargo fetches it.
    - to build and run its windows, the system's display libraries
      (fontconfig, xkbcommon, X11 or Wayland, EGL, OpenGL): the
      distribution; not supplied.
  - `tcs-cfge`, the configuration editor, the `tcs-cfge` program (built from
    this repository, not published on crates.io). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsprotocol`, `tcsverify`, `tcs-diagram` and `tcsos`: this repository;
      Cargo builds them from it.
    - `slint`, `rfd`, `serde`, `serde_norway`, `quick-xml`,
      `miniz_oxide`, `path-clean` and `similar`: crates.io; Cargo fetches them.
    - to build and run its windows, the system's display libraries
      (fontconfig, xkbcommon, X11 or Wayland, EGL, OpenGL): the
      distribution; not supplied.
    - for its file dialogs, D-Bus and an XDG desktop portal: the
      distribution; not supplied.
  - `tcs-verify`, the `tcs-verify` program, which prints a configuration's
    problems (built from this repository, not published on crates.io). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsverify`, `tcsprotocol` and `tcsos`: this repository; Cargo builds
      them from it.
  - `tcs-conflict`, the `tcs-conflict` program, which says whether two
    configurations can run at once (built from this repository, not published
    on crates.io). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsverify`: this repository; Cargo builds it from it.
  - `tcs-moc`, the test ground station, the `tcs-moc` program (built from this
    repository, not published on crates.io). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsmoc`, `tcs-ui`, `tcs-verify`, `tcsverify`, `tcsprotocol` and `tcsos`:
      this repository; Cargo builds them from it.
    - `slint` and `serde`: crates.io; Cargo fetches them.
    - to build and run its windows, the system's display libraries
      (fontconfig, xkbcommon, X11 or Wayland, EGL, OpenGL): the
      distribution; not supplied.
  - `tcs-sim`, the device simulator, the `tcs-sim` program (built from this
    repository, not published on crates.io). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsmoc`, `tcs-ui`, `tcs-verify`, `tcsverify`, `tcsprotocol` and `tcsos`:
      this repository; Cargo builds them from it.
    - `slint`, `serde`, `rand`, `rand_distr`, `getrandom` and `cpal`:
      crates.io; Cargo fetches them.
    - to build and run its windows, the system's display libraries
      (fontconfig, xkbcommon, X11 or Wayland, EGL, OpenGL): the
      distribution; not supplied.
    - to build and play Xmas Lander's sounds, ALSA's library, libasound
      (to build, `libasound2-dev` or `alsa-lib-devel`): the distribution;
      not supplied.
- **rpm:**
  - [`tcspecial`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the flight software: the `tcspecial` program and its
    systemd unit, `tcspecial.service`. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
  - [`tcsmoc`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, what a ground station is built on: `libtcsmoc-c`,
    shared and static, its header `tcsmoc-c.h` and `tcsmoc-c.pc`; the Python
    packages `tcsprotocol` and `tcsmoc`; the configuration schemas. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - Python 3.10 or later and PyYAML (`python3`, `python3-pyyaml`): the
      distribution; installed with it.
    - pkgconf (`pkgconf-pkg-config`): the distribution; recommended, so
      installed unless weak dependencies are off.
  - [`tcs-tools`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the configuration editor and checkers: `tcs-cfge`,
    `tcs-verify` and `tcs-conflict`, and the Python package `tcs_ui`. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - `tcsmoc`, the same version: the same release; not fetched, so install
      it with this one, in one dnf command.
    - the display libraries (xkbcommon, X11, Xcursor, Xi, Xrender, EGL,
      OpenGL, Wayland): the distribution; installed with it.
    - Tk for Python (`python3-tkinter`): the distribution; recommended, so
      installed unless weak dependencies are off.
  - [`tcspecial-test`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the test ground station and the simulator: `tcs-moc`,
    `tcs-sim`, `tcs-relay` and `segsend`, and the five test apps. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - `tcspecial`, the same version: the same release; not fetched, so
      install it with this one, in one dnf command.
    - the display libraries (xkbcommon, X11, Xcursor, Xi, Xrender, EGL,
      OpenGL, Wayland): the distribution; installed with it.
  - [`tcspecial-examples`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the examples -- configurations in both spellings,
    simulator files, diagrams, the Python ground stations, the `beacon` and
    `lorem_gateway` programs -- and `tcsx`, which runs them. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - `tcspecial-test`, `tcs-tools` and `tcsmoc`, the same version: the same
      release; not fetched, so install it with this one, in one dnf command.
    - Python 3.10 or later and Tk for Python (`python3`, `python3-tkinter`),
      and procps-ng: the distribution; installed with it.
    - the display libraries (xkbcommon, X11, Xcursor, Xi, Xrender, EGL,
      OpenGL, Wayland): the distribution; installed with it.
  - [`tcspecial-doc`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the manuals and designs, as HTML and PDF. Needs:
    - `tcspecial-examples`, the same version: the same release; not fetched,
      so install it with this one, in one dnf command.
- **deb:**
  - [`tcspecial`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the flight software: the `tcspecial` program and its
    systemd unit, `tcspecial.service`. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
  - [`tcsmoc`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, what a ground station is built on: `libtcsmoc-c`,
    shared and static, its header `tcsmoc-c.h` and `tcsmoc-c.pc`; the Python
    packages `tcsprotocol` and `tcsmoc`; the configuration schemas. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - Python 3.10 or later and PyYAML (`python3`, `python3-yaml`): the
      distribution; installed with it.
    - pkgconf: the distribution; recommended, so installed unless recommends
      are off.
  - [`tcs-tools`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the configuration editor and checkers: `tcs-cfge`,
    `tcs-verify` and `tcs-conflict`, and the Python package `tcs_ui`. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - `tcsmoc`, the same version: the same release; not fetched, so install
      it with this one, in one apt command.
    - Python 3.10 or later: the distribution; installed with it.
    - the display libraries (xkbcommon, X11, Xcursor, Xi, Xrender, EGL,
      OpenGL, Wayland): the distribution; installed with it.
    - Tk for Python (`python3-tk`): the distribution; recommended, so
      installed unless recommends are off.
  - [`tcspecial-test`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the test ground station and the simulator: `tcs-moc`,
    `tcs-sim`, `tcs-relay` and `segsend`, and the five test apps. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - `tcspecial`, the same version: the same release; not fetched, so
      install it with this one, in one apt command.
    - the display libraries (xkbcommon, X11, Xcursor, Xi, Xrender, EGL,
      OpenGL, Wayland): the distribution; installed with it.
  - [`tcspecial-examples`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the examples -- configurations in both spellings,
    simulator files, diagrams, the Python ground stations, the `beacon` and
    `lorem_gateway` programs -- and `tcsx`, which runs them. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - `tcspecial-test`, `tcs-tools` and `tcsmoc`, the same version: the same
      release; not fetched, so install it with this one, in one apt command.
    - Python 3.10 or later and Tk for Python (`python3`, `python3-tk`), and
      procps: the distribution; installed with it.
    - the display libraries (xkbcommon, X11, Xcursor, Xi, Xrender, EGL,
      OpenGL, Wayland): the distribution; installed with it.
  - [`tcspecial-doc`](https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0),
    0.4.0 on GitHub, the manuals and designs, as HTML and PDF. Needs:
    - `tcspecial-examples`, the same version: the same release; not fetched,
      so install it with this one, in one apt command.
- **PyPI:**
  - `tcspecial-moc`, the Python packages `tcsprotocol` and `tcsmoc`:
    tcsprotocol and tcsmoc for ground stations written in Python (not yet
    published). Needs:
    - Python 3.10 or later: the system; not supplied.
    - PyYAML: PyPI; pip installs it.
    - `tcsprotocol._rust` and `libtcsmoc-c`, the Rust it calls: this
      project; carried in the wheel `make python-wheel` builds, and
      installed with it.
  - `tcs-ui`, the Python package `tcs_ui`: the beacon panel, the theme and
    the fonts of the Tk windows the examples' ground stations show (not yet
    published). Needs:
    - Python 3.10 or later: the system; not supplied.
    - `tcspecial-moc`: PyPI; pip installs it.
    - Tk for Python: the system; not supplied.

# See also

* [TCS Design and Documentation](https://vomlehn.github.io/tcspecial/docs/manual.html):
  every TCS manual and design document, by the category of the code it
  is about, of which TCSpecial is the hub.
* [The tcspecial
manual](https://vomlehn.github.io/tcspecial/docs/tcspecial.html):
  how to write a configuration, and how to run the flight software and the
  programs that test it. tcs-cfge, tcs-moc, tcs-sim and tcs-verify each have a
  manual of their own, beside it.

* [The tcspecial design](https://vomlehn.github.io/tcspecial/docs/design.html): the specification, and why
  each rule is what it is.

* [The examples](https://vomlehn.github.io/tcspecial/examples/index.html): working configurations, each
  with a diagram.

* [tcsmoc](https://vomlehn.github.io/tcspecial/tcsmoc/index.html), [tcsprotocol](https://vomlehn.github.io/tcspecial/tcsprotocol/index.html) and
  [tcsmoc-c](https://vomlehn.github.io/tcspecial/tcsmoc-c/index.html): the libraries a ground station is
  built on, and what the ground and the vehicle share: the TCSpecial MOC
  Correspondent, TCS Link Support, and the Correspondent for C and C++.

* The rest of the packages, each with a page of its own:
  [tcsos](https://vomlehn.github.io/tcspecial/tcsos/index.html), what the programs ask of the operating
  system; [tcsapp](https://vomlehn.github.io/tcspecial/tcsapp/index.html), an app node's interfaces;
  [tcsverify](https://vomlehn.github.io/tcspecial/tcsverify/index.html), the configuration checks;
  [tcs-diagram](https://vomlehn.github.io/tcspecial/tcs-diagram/index.html), how a configuration is drawn;
  [tcs-ui](https://vomlehn.github.io/tcspecial/tcs-ui/index.html), the ground windows' shared pieces, and
  its [Python spelling](https://vomlehn.github.io/tcspecial/tcs-ui/python/index.html); the programs
  [tcs-verify](https://vomlehn.github.io/tcspecial/tcs-verify/index.html),
  [tcs-conflict](https://vomlehn.github.io/tcspecial/tcs-conflict/index.html),
  [tcs-cfge](https://vomlehn.github.io/tcspecial/tcs-cfge/index.html), [tcs-moc](https://vomlehn.github.io/tcspecial/tcs-moc/index.html)
  and [tcs-sim](https://vomlehn.github.io/tcspecial/tcs-sim/index.html); and
  [tcspecial-moc](https://vomlehn.github.io/tcspecial/python/index.html), the Python package.

* [Third-party integration](https://vomlehn.github.io/tcspecial/docs/third-party.html): how tcspecial would
  work with cFS and F´.

* [Parts to simulate](https://vomlehn.github.io/tcspecial/docs/simulated-parts.html): the real sensors and
  actuators tcs-sim could simulate next, for cubesats and small undersea
  vehicles, each the part its field uses.
