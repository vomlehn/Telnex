# tcs-ui

**tcs-ui is the window pieces the TCSpecial ground programs share, and what to show on them.**

It is the other half of `tcsmoc::beacon`. That one listens and
says what is true of the spacecraft -- how stale the last beacon is, what it
said, whether anything is being heard; this one says what that looks like:
which colour the indicator is, with a word beside it so that colour never
carries the meaning alone, and the two lines of text beside it.

They are apart because the facts outlast any one window: a ground station
with no window wants the facts with no toolkit linked in. tcs-moc and the
desk tools use it; no operational code does. Its Tk panel, for Python
windows, is `tcs-ui/python`; the indicator's colours and their rule are
`tcsmoc::beacon::Lamp`'s, so that both say the same.

It also holds what every window is drawn in: the colours, stated once in
`ui/colors.slint` for each theme -- light, dark and high contrast -- and
the reader of the person's own `~/.tcs/tcs-ui/settings.yaml`, which says
which theme (`src/settings.rs`). And it wraps what a person types in or
presses: `ui/button.slint`'s `Button`, `ui/combobox.slint`'s `ComboBox` and
`ui/field.slint`'s `Field`, a text field whose hint is drawn in the theme's
colour, Slint's own pale grey falling short of high contrast's 7 to 1. Each
has an edge that is black in high contrast (`ui/edge.slint`), Slint's own
being too faint there, so a window uses
these and never Slint's. See
[Accessibility](https://vomlehn.github.io/tcspecial/docs/accessibility.html),
"Themes".

## Building

Cargo builds it from the repository's root, as part of the workspace:

```
cargo build -p tcs-ui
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
- **PyPI:**
  - `tcs-ui`, the Python package `tcs_ui`: the beacon panel, the theme and
    the fonts of the Tk windows the examples' ground stations show (not yet
    published). Needs:
    - Python 3.10 or later: the system; not supplied.
    - `tcspecial-moc`: PyPI; pip installs it.
    - Tk for Python: the system; not supplied.

## See also

- [This page as HTML](https://vomlehn.github.io/tcspecial/tcs-ui/index.html).
- [TCSpecial](https://vomlehn.github.io/tcspecial/): the project this crate is part of.
- [tcsos](https://vomlehn.github.io/tcspecial/tcsos/index.html): what the TCS programs ask of the operating system.
- [tcsmoc](https://vomlehn.github.io/tcspecial/tcsmoc/index.html): what a ground station is built on.
- [The tcs-moc manual](https://vomlehn.github.io/tcspecial/docs/tcs-moc.html).
