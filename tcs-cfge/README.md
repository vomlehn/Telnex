# tcs-cfge

**tcs-cfge edits a TCSpecial configuration as a diagram.**

A configuration is a graph, nodes joined by links, and a graph
is a thing better drawn than typed. tcs-cfge places nodes, joins them and
fills in what each needs, with the file on disk -- YAML, XML, or both
spellings at once -- kept in step as the work happens. It also edits the
simulator file and its physical model, and prints a configuration as a PDF.

Nothing in its windows is told apart by colour alone: every node type
differs from every other in its outline, its line, its border or its
size.

## Building

Cargo builds it from the repository's root, as part of the workspace:

```
cargo build -p tcs-cfge
```

`make` in this directory builds `index.html` from this file, and `make clean` removes it.

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/vomlehn/tcspecial/blob/main/LICENSE-APACHE)
or <http://www.apache.org/licenses/LICENSE-2.0>) or the MIT license
([LICENSE-MIT](https://github.com/vomlehn/tcspecial/blob/main/LICENSE-MIT) or <http://opensource.org/licenses/MIT>), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

## Deliverables

- **source:**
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
- **rpm:**
  - [`tcs-tools`](https://github.com/vomlehn/tcspecial/releases/tag/v0.3.1),
    0.3.1 on GitHub, the configuration editor and checkers: `tcs-cfge`,
    `tcs-verify` and `tcs-conflict`, and the Python package `tcs_ui`. Needs:
    - the C library and the other shared libraries it links: the
      distribution; installed with it.
    - `tcsmoc`, the same version: the same release; not fetched, so install
      it with this one, in one dnf command.
    - the display libraries (xkbcommon, X11, Xcursor, Xi, Xrender, EGL,
      OpenGL, Wayland): the distribution; installed with it.
    - Tk for Python (`python3-tkinter`): the distribution; recommended, so
      installed unless weak dependencies are off.
- **deb:**
  - [`tcs-tools`](https://github.com/vomlehn/tcspecial/releases/tag/v0.3.1),
    0.3.1 on GitHub, the configuration editor and checkers: `tcs-cfge`,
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

## See also

- [This page as HTML](https://vomlehn.github.io/tcspecial/tcs-cfge/index.html).
- [TCSpecial](https://vomlehn.github.io/tcspecial/): the project this crate is part of.
- [tcsos](https://vomlehn.github.io/tcspecial/tcsos/index.html): what the TCS programs ask of the operating system.
- [tcsprotocol](https://vomlehn.github.io/tcspecial/tcsprotocol/index.html): the protocol and configuration files the ground and the vehicle share.
- [tcsverify](https://vomlehn.github.io/tcspecial/tcsverify/index.html): checks a configuration, every problem with its file and line.
- [tcs-diagram](https://vomlehn.github.io/tcspecial/tcs-diagram/index.html): how a configuration is drawn.
- [The tcs-cfge manual](https://vomlehn.github.io/tcspecial/docs/tcs-cfge.html).
- [The tcs-cfge design](https://vomlehn.github.io/tcspecial/docs/tcs-cfge-design.html).
