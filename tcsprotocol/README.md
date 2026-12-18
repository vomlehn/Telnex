# tcsprotocol

**tcsprotocol, TCS Link Support, is what the ground software and the
vehicle software share.** Anything both ends of the link have to agree on is
written here, once, and both ends use it: the vehicle (tcspecial, the TCSpecial
Flight Executive) on one side, the ground stations and tools on the other.

That agreement covers two things.

**The link itself.** The commands the ground sends, the telemetry and beacons
the vehicle answers with, and how each is encoded. If the two ends defined
these separately, a change to one would be a link that no longer works.

**The configuration.** Every configuration file is read here, in YAML or XML,
and every rule about what a configuration may say is checked here. A
configuration describes the vehicle as a graph of nodes and the links between
them (`graph`), and every program that opens one reads it through this crate:

- tcspecial runs it aboard.
- tcs-moc and tcs-sim build their panels from it.
- tcs-cfge edits it.
- tcs-verify checks it.

So no program reads a file in a way of its own, and the error a person sees in
the editor is the one the vehicle would have refused the file with.

## What is in it

- `commands`, `telemetry`, `protocol`: the command and telemetry protocol.
- `link`: the commands and their answers, with no header: an opcode, a
  sequence and what each carries. The fixed commands -- CONNECT,
  RESTART_ARM and RESTART -- are described in XTCE in
  `xtce/fixed-sha256.xtce`, which never changes, and every other command in
  `xtce/link.xtce`. The code that packs and unpacks them,
  `src/fixed_sha256_packet.rs` and `src/link_packet.rs`, is generated from
  those files: run `make link-packet` here after changing `link.xtce`, and
  `make interface-digest`. A test pins `fixed-sha256.xtce`'s digest, and
  fails, saying it must never change, if it does. The fixed queries --
  QUERY_VERSION and QUERY_STATUS_VERSION -- are in a document of their own,
  `xtce/fixed-queries.xtce`, pinned the same way, and packed and unpacked
  by `src/fixed_queries_packet.rs` (`make fixed-queries-packet`).
  `xtce/fixed.xtce` holds the fixed commands as they were until 2026-12-17,
  with a 128-bit checksum; it is kept, and pinned, so that their opcodes,
  2 to 4, are never given to another command, and nothing reads them now.
- `status_version`: the status version, the number of the layout of
  QUERY_STATUS's answer, which QUERY_STATUS_VERSION answers with. `make
  status-version` writes it from `xtce/status-versions.txt`, adding a
  version when, and only when, that layout's digest is not on the list;
  `make generated-check` fails while either is stale.
- `beacon`: the beacon, a line of text with ten fields between colons,
  `tcspecial:1.2.3:<sha256>:42:normal:flight:locked:status-ok:<links>:<interface>`,
  at most 230 bytes, the link digest being of what was worked out of the
  configuration (`graph::link_table`), so that a person can read it in a
  capture or a log with no decoder. Its layout is in `xtce/beacon.xtce`, as
  text fields, packed and unpacked by the code generated from it,
  `src/beacon_packet.rs` (`make beacon-packet`), and a test pins its digest as
  it does `fixed-sha256.xtce`'s; what each field says is checked here, and
  `../python/tcsprotocol/beacon.py` reads and packs a beacon by calling this,
  through tcsmoc-python.
- `node::vehicle::ping`: what a ping and its answer say. The ping node's
  interface document, `xtce/ping.xtce`, states the same field by field for
  the ground stations that read XTCE; its tests pack and unpack pings with
  the code generated from it, `src/ping_packet.rs` (`make ping-packet`),
  and hold the bytes to this module's; tcsmoc-python compiles it in too, for
  the ground stations that hand a ping to Yamcs field by field. It is no
  part of the interface.
- `interface`: the digest of `xtce/link.xtce`, which every beacon carries,
  and which every configuration names as its `tcspecial` section's
  `interface`, so that a configuration written for another interface is
  refused by every program. `tcs-verify --interface-digest` prints it. `make
  interface-digest` here regenerates `src/interface_digest.rs` after
  `link.xtce` changes; every configuration is then given the new digest.
- `crc`: the CCSDS CRC-16, for what is kept on storage rather than carried
  by a transport that checks it, such as tcspecial's state file.
- `config_digest`: the digest of a configuration, which both ends report, so
  each can tell whether the other read the same files.
- `graph`: the configuration, a graph of nodes, with its checks, and the
  ports each link to the ground arrives at.
- `node`: one module per node type, giving each type's attributes and how
  they are checked. tcspecial and tcs-sim have trees of the same shape, one
  for the node aboard and one for the simulator's simulated device.
- `format`, `config`, `types`, `endpoint_config`, `whole`, `trigger`: reading
  the files. One parser per format, one set of types for both, one grammar
  for whole numbers, one for trigger bytes.
- `graph::handler`: how a configuration file is read, in two layers. Each
  language has its own set of callbacks (`yaml::Handler`, `xml::Handler`),
  called for each thing a file holds as it is read, so a program can make
  what it wants of a file; `yaml::Tree` and `xml::Tree` are the library's own
  handlers, which make the `GraphFile` every program reads, and
  `yaml::Observing` and `xml::Observing` make it and show each thing to an
  `Observer` as it is made.
- `sim_handler`: how a simulator file is read, in the same two layers: its
  own `yaml` and `xml` callbacks, and the trees that make a `SimConfigFile`.
  Both sets are C and C++ through `tcsmoc-c` (`tcs_yaml_parse`,
  `tcs_sim_yaml_parse` and the rest), and Python through
  `tcsprotocol.handler` and `tcsprotocol.sim_handler`.
- `sim_config`: the simulator's own configuration file.
- `verify`: what a problem in a configuration is about, so that tcs-verify and
  the editor can put it beside the line that has to change.
- `parameters`, `display`: what both test windows, tcs-moc and tcs-sim, show
  about a device, and where on the screen each window goes.
- `error`: the errors all of the above return.

## What tcsprotocol is not

It has no network code for the ground. Opening a link to the vehicle,
sending a command, receiving data and listening for beacons are all in
`tcsmoc`, which builds on this crate and re-exports it. The flight software
itself is `tcspecial`.

## Who uses it

Every crate in the workspace that has anything to do with the link or a
configuration: tcspecial, tcsmoc, tcs-moc, tcs-sim, tcs-cfge and tcs-verify,
and `examples/beacon`.

## Building and testing

```
cargo build -p tcsprotocol
cargo test -p tcsprotocol
cargo doc -p tcsprotocol --open
```

`make` in this directory builds `index.html` from this file, and
`make clean` removes it.

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/vomlehn/tcspecial/blob/main/LICENSE-APACHE)
or <http://www.apache.org/licenses/LICENSE-2.0>) or the MIT license
([LICENSE-MIT](https://github.com/vomlehn/tcspecial/blob/main/LICENSE-MIT) or <http://opensource.org/licenses/MIT>), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

## Deliverables

- **crates.io:**
  - `tcsprotocol`, what the ground and the vehicle share: the command and
    telemetry protocol, the beacon, and how every configuration file is read
    and checked ([crates.io](https://crates.io/crates/tcsprotocol)). Needs:
    - a Rust toolchain: [rustup](https://rustup.rs) or the system; not
      supplied.
    - `tcsos`, `tcsxtce`, `serde`, `serde_json`, `serde_norway`,
      `quick-xml`, `encoding_rs`, `sha2`, `leb128` and `thiserror`:
      crates.io; Cargo fetches them.

## See also

- [This page as HTML](https://vomlehn.github.io/tcspecial/tcsprotocol/index.html).
- [TCSpecial](https://vomlehn.github.io/tcspecial/): the project this is part of.
- [tcsos](https://vomlehn.github.io/tcspecial/tcsos/index.html): what the TCS programs ask of the operating
  system, which this uses.
- [tcsmoc](https://vomlehn.github.io/tcspecial/tcsmoc/index.html), what a ground station is built on, and [tcsmoc-c](https://vomlehn.github.io/tcspecial/tcsmoc-c/index.html), the same for C and C++.
- [The tcspecial
manual](https://vomlehn.github.io/tcspecial/docs/tcspecial.html) and
[design](https://vomlehn.github.io/tcspecial/docs/design.html).
