# Makefile for TCSpecial

# Project variables
PROJECT_NAME := tcspecial
MOC_NAME := tcs-moc
SIM_NAME := tcs-sim
GUI_NAME := tcs-cfge
DOCS_DIR := docs

DESIGN=$(DOCS_DIR)/design.rst
RUST = .

# Where installing puts things.
#
# Everything under one prefix, /opt/tcs, which the filesystem hierarchy
# standard (3.0, section 3.13) gives an add-on software package of its own:
# /opt/<package>, with its host configuration in /etc/opt/<package> and its
# variable data in /var/opt/<package>. One prefix for every TCS package --
# tcspecial, tcslog, tcslog-tools and tcs-xtce alike -- so that a ground
# station or a vehicle has one bin, one lib and one include to be told of:
#
#   make install                         # the packages, with apt-get, dnf
#                                        # or zypper, into /opt/tcs
#   make install-files PREFIX=$HOME/tcs  # a copy somewhere a user may write
#   make install-files DESTDIR=/tmp/pkg  # staged, for building a package
#
# DESTDIR is prepended to everything and is not part of any path a program
# looks in, which is what lets a package be built in a staging directory.
#
# Under the prefix, by kind, as a package under /usr would have it:
#   bin/         the programs a person runs
#   sbin/        <package>-links, one per package, which an administrator
#                runs to link that package's programs into /usr/local/bin
#   libexec/     programs other programs run: the five test app programs
#   lib/         libtcsmoc-c, its pkg-config file, and the Python packages,
#                in lib/python3/site-packages, which names no minor version
#   include/     tcsmoc-c.h
#   share/       tcs-cfge's data, the documents and the example configurations
#
# HOOKS=1 also installs what makes /opt/tcs usable without being told: a
# profile.d script per package that puts bin/ on PATH, an ld.so.conf.d file
# that puts lib/ on the loader's path, a .pth file that puts the Python on
# python3's, and tcspecial's systemd unit. Each lies outside the prefix -- in
# /etc and /usr/lib -- and is named after its package, so that no two
# packages own a file. Off by default, so that an install by a developer
# changes nothing outside the prefix without being asked; `make stage`, which
# the packages are built from, turns it on.
PREFIX ?= /opt/tcs
DESTDIR ?=
SYSCONFDIR ?= /etc/opt/tcs
LOCALSTATEDIR ?= /var/opt/tcs
HOOKS ?= 0
# Where what sits beside this tree is, BESIDE, and the ports' lock,
# TCS_PORTS_LOCK: see beside.mk.
include $(CURDIR)/beside.mk
# tcs-helpers, the packaging scripts and make rules the TCS projects share:
# a checkout of https://github.com/vomlehn/tcs-helpers, beside this one
# unless TCS_HELPERS names another, used where it is rather than installed.
# Installing and packaging check it first: see the tcs-helpers target.
TCS_HELPERS ?= $(BESIDE)/tcs-helpers
TCS_HELPERS_REQUIRED := 0.25.0
# The scripts that make and remove the kernel's dummy devices, kept in
# tcs-helpers, never installed, and run on this machine only when asked to,
# by the targets below that say --on-this-host: see "Kernel dummy devices"
# in its README.
KERNEL_DUMMIES = $(TCS_HELPERS)/bin
# The head every page pandoc makes carries, PANDOC_HEAD: see pandoc.mk.
include $(CURDIR)/pandoc.mk
# tcs-xtce, whose generator, tcs-xtce, writes the link's codecs and whose
# checker checks the documentation's headers: a checkout of
# https://github.com/vomlehn/tcs-xtce beside this one. See the tcs-xtce
# target in tcsprotocol/Makefile.
TCS_XTCE := $(BESIDE)/tcs-xtce
BINDIR = $(PREFIX)/bin
SBINDIR = $(PREFIX)/sbin
LIBEXECDIR = $(PREFIX)/libexec
CHECKDIR = $(LIBEXECDIR)/check
LIBDIR = $(PREFIX)/lib
INCLUDEDIR = $(PREFIX)/include
DATADIR = $(PREFIX)/share
DOCDIR = $(DATADIR)/doc
EXAMPLEDIR = $(DATADIR)/examples/$(PROJECT_NAME)
PYTHONDIR = $(LIBDIR)/python3/site-packages
TCS_CFGE_DATA = $(DESTDIR)$(DATADIR)/$(GUI_NAME)
# The XTCS, YTCS and simulator schemas, tcsprotocol/schema: tcspecial's and
# not tcs-cfge's, since they define the formats every program reads.
SCHEMADIR = $(DATADIR)/tcspecial/schema

# Where the hooks go. Debian's places; the RPM writes its .pth file when
# it is installed, in Fedora's place, which names python3's minor version:
# see packaging/rpm/tcsmoc.spec.
PROFILEDIR ?= /etc/profile.d
LDCONFDIR ?= /etc/ld.so.conf.d
SYSTEMDDIR ?= /usr/lib/systemd/system
PTHDIR ?= /usr/lib/python3/dist-packages

# The configuration to run, named without a suffix.
#
# TCSPECIAL_CONFIG_FILE is the stem, and `$(TCSPECIAL_CONFIG_FILE).ytcs` or
# `.xtcs` the configuration. So:
#   make run     TCSPECIAL_CONFIG_FILE=examples/minimal/minimal
#   make runmocy TCSPECIAL_CONFIG_FILE=examples/thermostat/thermostat
#   make runsim  TCSPECIAL_CONFIG_FILE=examples/minimal/minimal
#
# It names a configuration to run and is nothing the programs look for. A
# configuration states where commands are taken and where beacons go in its
# own `tcspecial` section, so there is one file.
#
# Every program takes the configuration file as a command line argument. The
# simulator file reaches tcs-sim through the environment: runmocy passes it
# because tcs-moc hands its own configuration to the tcspecial and tcs-sim it
# starts but never reads the simulation file, and runsim passes it because
# tcs-sim run on its own needs both, and the two must describe the same set or
# the names will not match.
#
# The fixture lives under tests/manual because running it is something a
# person does at a terminal: it opens sockets and device nodes.
TCSPECIAL_CONFIG_FILE=tests/manual/thermostat

# The simulator settings for that configuration.
#
# The file beside it, `<stem>-sim.yaml`, as every example names its own.
# Named rather than worked out by the programs, because tcs-sim reads it from
# the environment and a name nothing has is a run with nothing simulated.
#   make runsim TCSPECIAL_CONFIG_FILE=mine TCSPECIAL_SIM_FILE=mine-bench.yaml
TCSPECIAL_SIM_FILE ?= $(TCSPECIAL_CONFIG_FILE)-sim.yaml

# What the programs log, which every run target passes on. A variable rather
# than a word in each recipe, so that it can be overridden the way the device
# set is:
#   make runmocy RUST_LOG=debug
#   make run TCSPECIAL_CONFIG_FILE=examples/minimal/minimal RUST_LOG=debug
RUST_LOG = info

# The run's simulation mode is not given here: it is the simulator file's,
# simulate: none, some or all in its tcspecial section, which every program a
# run target starts reads there. See "Simulation Modes" in
# docs/tcspecial-design.rst.

# Whether the tcspecial a run target starts locks its memory into RAM, which
# it does unless given --no-memlock. NO_MEMLOCK=1 gives it, for a desk whose
# limit on locked memory is too small for the lock: see "Locking memory" in
# docs/tcspecial.rst.
#   make runmocy NO_MEMLOCK=1
NO_MEMLOCK =
MEMLOCK_FLAG = $(if $(NO_MEMLOCK),--no-memlock)

RELEASE = --release
RELEASE =

# Default target
all: hooks-if-there build test

# Display help
.PHONY: help
help:
	@echo "Makefile for TCSpecial"
	@echo ""
	@echo "Usage:"
	@echo "  make all         - Build and test the project"
	@echo "  make build       - Build tcspecial"
	@echo "  make buildmoc    - Build tcs-moc"
	@echo "  make buildsim    - Build tcs-sim"
	@echo "  make buildgui    - Build tcs-cfge"
	@echo "  make test        - Run all tests"
	@echo "  make embedded-docs - Build the code's own documentation" \
		"into docs/api"
	@echo "  make test-all    - make check, whole-set and package-check"
	@echo "  make whole-set   - Test against the TCS checkouts beside" \
		"this, not crates.io"
	@echo "  make package-check - Build each published crate from its" \
		"package"
	@echo "  make run         - Run tcspecial"
	@echo "  make runmocy     - Run tcs-moc, which starts tcspecial and" \
		"tcs-sim"
	@echo "  make runmocx     - As runmocy, on the XML configuration"
	@echo "  make runsim      - Run tcs-sim alone"
	@echo "  make runguiy     - Run tcs-cfge on the YAML configuration"
	@echo "  make runguix     - Run tcs-cfge on the XML configuration"
	@echo "  make runsimguiy  - Run tcs-cfge on the YAML configuration" \
		"and the simulator's"
	@echo "  make runsimguix  - Run tcs-cfge on the XML configuration and" \
		"the simulator's"
	@echo "  make runverifyy  - Check the device set, reading its YAML"
	@echo "  make runverifyx  - Check the device set, reading its XML"
	@echo "  make runcomparexy - Check the device set's XML and YAML say" \
		"the same thing"
	@echo "  make comparespellings - Do that for every shipped" \
		"configuration"
	@echo "  make set-interfaces - Write this build's interface digest" \
		"into every shipped configuration"
	@echo "  make verify      - Check one version 2 configuration"
	@echo "  make mkvcan      - Make the virtual CAN bus a CAN device" \
		"needs"
	@echo "  make mkstubs     - Make every dummy device this kernel can:" \
		"I2C, GPIO, IIO and virtual CAN"
	@echo "  make rmvcan      - Remove the virtual CAN buses"
	@echo "  make rmstubs     - Remove every dummy device those made"
	@echo "  make fprime-build - Build the F´ bridge and its test" \
		"deployment, with F´'s tools"
	@echo "  make fprime-test  - Build them and test the bridge against" \
		"tcspecial and tcs-sim"
	@echo "                     (FPRIME_SCRATCH, or FPRIME_FRAMEWORK and" \
		"FPRIME_VENV: see fprime/Makefile)"
	@echo "  make simulated-devices-test - Run tcspecial against tcs-sim" \
		"with a device of each type"
	@echo "  make cfs-build   - Build cFS with SBN for this machine, in" \
		"a scratch directory"
	@echo "  make cfs-test    - Build it and fly the cfs example against" \
		"it, tested from the cFS's ground"
	@echo "                     (CFS_PRISTINE, SBN_SRC and CFS_SCRATCH:" \
		"see cfs/Makefile)"
	@echo "  make kernel-dummies-test - Run tcspecial against the" \
		"kernel's vcan, gpio-sim and iio_dummy"
	@echo "                     in a virtual machine, on a long-term" \
		"kernel it builds once"
	@echo "                     (KERNEL=host boots this machine's;" \
		"LEFT_OUT=iio leaves a kind out)"
	@echo "  make check       - cargo check, clippy, a format check," \
		"the spellings"
	@echo "                     compared, the names checked and an" \
		"HTML check"
	@echo "  make wasm-check  - Check what tcswebasm builds, for a" \
		"web page (needs nightly)"
	@echo "  make wasm-crates - Compare the crates wasm-check checks" \
		"with tcswebasm's Cargo.toml"
	@echo "  make memory-check - Warn where tcspecial maps more than" \
		"its committed baselines"
	@echo "  make memory-baseline - Measure again and write the" \
		"baselines, to commit and push"
	@echo "  make memory-check-yamcs / memory-baseline-yamcs - The" \
		"same through Yamcs"
	@echo "  make operational-names - Fail where operational code is" \
		"built from a"
	@echo "                     tool's crate, or a directory is in no" \
		"category"
	@echo "  make release-set - Fail where a TCS deliverable this is" \
		"built from"
	@echo "                     is not the release set's version, or" \
		"is a checkout"
	@echo "  make crates-used-check - Fail where the manual's Crates" \
		"Used table"
	@echo "                     is not what the manifests and" \
		"Cargo.lock say"
	@echo "  make generated-check - Fail where tcsprotocol's committed" \
		"codecs are"
	@echo "                     not what the pinned tcs-xtce" \
		"generates"
	@echo "  make screenshots - Make the GUI manuals' screenshots" \
		"again, drawn in memory"
	@echo "  make example-pdfs - Print every example's configuration to" \
		"examples/NAME/NAME.pdf"
	@echo "  make html        - Write index.html, the site's top page," \
		"from README.md"
	@echo "  make html-check  - Fail where a committed HTML page is" \
		"behind its source, or a link leads nowhere"
	@echo "  make hooks       - Have git run tcs-helpers' pre-commit" \
		"hook, which remakes"
	@echo "                     the page of each document a commit" \
		"changes and adds it"
	@echo "  make format      - Reformat the source"
	@echo "  make release     - Build with optimizations"
	@echo "  make clean       - Remove build artifacts"
	@echo "  make distclean   - Remove everything that can be rebuilt"
	@echo "  make ntss        - Count each tcs project's non-test source" \
		"statements and documents (CSV=1: as CSV)"
	@echo "  make install-tools - Install the tools building, testing and" \
		"packaging need"
	@echo "                     (DRY_RUN=1: show what it would do;"
	@echo "                     PACKAGING=0: no packaging tools)"
	@echo "  make install     - Build the packages and install them with" \
		"apt-get, dnf or zypper"
	@echo "                     (DRY_RUN=1: show what it would do)"
	@echo "  make uninstall   - Remove the installed packages the same way"
	@echo "  make install-build - The release build install-files copies"
	@echo "  make install-files - Copy a build already made under PREFIX" \
		"(/opt/tcs)"
	@echo "  make install-tcspecial, install-tcsmoc, install-tcs-tools," \
		"install-tcspecial-test, install-tcspecial-doc," \
		"install-tcspecial-examples"
	@echo "                   - Copy one package's files from a build" \
		"already made"
	@echo "  make install-data - Install tcs-cfge's descriptions"
	@echo "  make install-schemas - Install the configuration schemas"
	@echo "  make uninstall-files - Take away what install-files put in" \
		"place"
	@echo "  make links       - Link the installed programs into" \
		"LINKDIR (/usr/local/bin)"
	@echo "  make unlinks     - Take those links away"
	@echo "  make stage       - Install each package into build/stage"
	@echo "  make deb         - Build the .debs into build/packages"
	@echo "  make rpm         - Build the RPMs into build/packages"
	@echo "  make packages    - Build both"
	@echo "                     (each strips what it installs;" \
		"STRIP=0 keeps it as built)"
	@echo "  make lint-packages - Check the packages and their shell" \
		"scripts"
	@echo "                     (with lintian, rpmlint and shellcheck)"
	@echo ""
	@echo "Installing:  make install, which asks for sudo to install" \
		"the packages"
	@echo ""
	@echo "Configuration: make runmocy" \
		"TCSPECIAL_CONFIG_FILE=examples/minimal/minimal"
	@echo "Logging:     make runmocy RUST_LOG=debug"

# Build the project
.PHONY: build
build:
	( \
		set -eu; \
		echo "Building the project..."; \
		cd $(RUST) && cargo build $(RELEASE) --bin tcspecial \
			--bin tcsload; \
		echo "✓ Build complete" \
	) 2>&1 | tee build.out

# Build the project
.PHONY: buildmoc
buildmoc:
	( \
		set -eu; \
		echo "Building the project..."; \
		cd $(RUST) && cargo build $(RELEASE) --bin tcs-moc; \
		echo "✓ Build complete" \
	) 2>&1 | tee build.out

# Build the project
.PHONY: buildsim
buildsim:
	( \
		set -eu; \
		echo "Building the project..."; \
		cd $(RUST) && cargo build $(RELEASE) --bin tcs-sim; \
		echo "✓ Build complete" \
	) 2>&1 | tee build.out

# Build the configuration editor
.PHONY: buildgui
buildgui:
	( \
		set -eu; \
		echo "Building the project..."; \
		cd $(RUST) && cargo build $(RELEASE) --bin tcs-cfge; \
		echo "✓ Build complete" \
	) 2>&1 | tee build.out

# Run tests
.PHONY: test
test:
	( \
		set -eu; \
		echo "Running tests..."; \
		cd $(RUST) && cargo test; \
		$(MAKE) --no-print-directory doc-headers; \
		echo "✓ Tests complete"; \
	)

# Every non-trivial function, in Rust, C, C++ and Python, has a header:
# what it does, what each parameter means and what it returns, in its
# language's own convention. The checker is tcs-xtce's, run from its
# checkout; it checks every file git tracks but target/.
.PHONY: doc-headers
doc-headers: tcs-xtce-checkout
	python3 -I $(TCS_XTCE)/tests/doc_headers.py

# The program documentation, as HTML, from the comments in the code:
# rustdoc's of every library crate, in DOC_DIR/rust/doc; Doxygen's of
# tcsmoc-c.h, in DOC_DIR/c/html; and pydoc's of the Python packages, in
# DOC_DIR/python. Only public items are documented, and no generated code,
# whose reference is what it was generated from. Made, never committed:
# the pages change with every change to the code.
DOC_DIR := $(CURDIR)/docs/api

# Rustdoc's command, which refuses a warning, such as a link to an item
# that has no page, as the compiler's are refused.
RUSTDOC := RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --lib

.PHONY: embedded-docs
embedded-docs: embedded-docs-rust embedded-docs-c embedded-docs-python

# Made under target/, beside what is already compiled there, and only the
# pages copied out. The old pages go first, since rustdoc leaves those of
# an item that has gone.
.PHONY: embedded-docs-rust
embedded-docs-rust:
	rm -rf $(BUILT_DOCS) $(DOC_DIR)/rust
	cd $(RUST) && $(RUSTDOC)
	mkdir -p $(DOC_DIR)/rust
	cp -R $(BUILT_DOCS) $(DOC_DIR)/rust/doc

# Where cargo doc leaves its pages.
BUILT_DOCS = $(or $(CARGO_TARGET_DIR),target)/doc

.PHONY: embedded-docs-c
embedded-docs-c:
	rm -rf $(DOC_DIR)/c
	mkdir -p $(DOC_DIR)/c
	cd tcsmoc-c && DOC_DIR=$(DOC_DIR) doxygen Doxyfile

# pydoc imports what it documents, and the packages load the Rust they are
# built on, so that is built first. The writer of the pages is tcs-xtce's,
# run from its checkout as the header checker is.
.PHONY: embedded-docs-python
embedded-docs-python: tcs-xtce-checkout
	cd $(RUST) && cargo build -p tcsmoc-c -p tcsmoc-python
	rm -rf $(DOC_DIR)/python
	PYTHONPATH=$(CURDIR)/python python3 \
		$(TCS_XTCE)/python/pydoc-pages.py $(DOC_DIR)/python \
		tcsprotocol tcsmoc

# Rustdoc's and Doxygen's warnings refused, without leaving any pages in
# DOC_DIR: part of make check. Doxygen is not needed to build TCS, so where
# it is missing this says so and checks the Rust alone. The Rust is checked
# with its private items too, which are never published, so that a link in a
# private item's comment that leads nowhere is caught as well; that build goes
# first, so that what is left in target/doc is the public one.
.PHONY: embedded-docs-check
embedded-docs-check:
	cd $(RUST) && $(RUSTDOC) -q --document-private-items
	cd $(RUST) && $(RUSTDOC) -q
	@if command -v doxygen > /dev/null; then \
		$(MAKE) --no-print-directory embedded-docs-c \
			DOC_DIR=$(CURDIR)/target/doxygen-check; \
	else \
		echo "warning: doxygen is not installed, so tcsmoc-c.h's" \
			"comments are not checked; on Ubuntu or Debian," \
			"sudo apt install doxygen" >&2; \
	fi

# Stop, saying what to do, unless the tcs-xtce checkout beside this one is
# there with the tag of the release tcsprotocol pins tcsxtce, its runtime,
# to; and build that release's generator under target/, which the codecs
# are generated with: see the target of that name in tcsprotocol/Makefile.
.PHONY: tcs-xtce
tcs-xtce:
	@$(MAKE) --no-print-directory -C tcsprotocol tcs-xtce

# Stop, saying what to do, unless the tcs-xtce checkout is there, at any
# version: see the target of that name in tcsprotocol/Makefile.
.PHONY: tcs-xtce-checkout
tcs-xtce-checkout:
	@$(MAKE) --no-print-directory -C tcsprotocol tcs-xtce-checkout

# Stop, saying what to do, unless the tcs-helpers checkout is there and
# at least TCS_HELPERS_REQUIRED.
.PHONY: tcs-helpers
tcs-helpers:
	@if [ ! -x "$(TCS_HELPERS)/bin/tcs-helpers" ]; then \
		echo "No tcs-helpers checkout at $(TCS_HELPERS): clone" \
			"https://github.com/vomlehn/tcs-helpers beside this" \
			"repository, or set TCS_HELPERS to where it is." >&2; \
		exit 1; \
	fi
	@"$(TCS_HELPERS)/bin/tcs-helpers" --require $(TCS_HELPERS_REQUIRED)

# Fail where the Rust this would be built with is not the newest stable:
# see "The newest stable Rust" in tcs-helpers' README. rust-toolchain.toml
# keeps the build on the stable channel; this notices a newer release.
.PHONY: rust-current
rust-current: tcs-helpers
	"$(TCS_HELPERS)/bin/rust-current"

# Run the tcspecial application
.PHONY: run
run:
	( \
		set -eu; \
		echo "Running $(PROJECT_NAME)..."; \
		cd $(RUST); \
		cargo build -q --bin segsend --bin tcsload; \
		RUST_LOG=$(RUST_LOG) \
			DEVICE_SIM_YAML=$(TCSPECIAL_SIM_FILE) \
			cargo run -q --bin tcspecial -- \
			$(MEMLOCK_FLAG) $(TCSPECIAL_CONFIG_FILE).ytcs \
	)

# Running tcs-moc on one spelling of the tcspecial configuration.
#
# $(1) is that spelling, by its extension -- ytcs or xtcs. A configuration
# may be written in either and they describe the same devices, so which one
# a run reads is a choice, and a run that always read the YAML could not
# exercise the other at all.
#
# Only the suffix is given here. The stem comes from TCSPECIAL_CONFIG_FILE, so
# a device set is still chosen the way every other target chooses it, and the
# simulator file is untouched: it is tcs-sim's, and tcs-moc only passes it on.
#
# tcs-moc starts the tcspecial and tcs-sim built beside it, and tcspecial the
# segsend and tcsload beside it, so all four are built first: in a checkout never built,
# they would not be there, and in one built before they could be stale.
define runmoc_on
	( \
		set -eu; \
		echo "Running $(MOC_NAME) on" \
			"$(basename $(TCSPECIAL_CONFIG_FILE)).$(1)..."; \
		cd $(RUST); \
		cargo build -q --bin tcspecial --bin tcs-sim --bin segsend \
			--bin tcsload; \
		RUST_LOG=$(RUST_LOG) \
			DEVICE_SIM_YAML=$(TCSPECIAL_SIM_FILE) \
			cargo run -q --bin tcs-moc -- $(MEMLOCK_FLAG) \
			$(basename $(TCSPECIAL_CONFIG_FILE).$(1)).$(1) \
	)
endef

# Run the MOC application, on each spelling of the tcspecial configuration.
#
# One target per spelling rather than one target and a variable, so that a
# spelling is asked for the way everything else here is asked for -- by name,
# with nothing to remember about which variable selects it.
.PHONY: runmocy
runmocy:
	$(call runmoc_on,ytcs)

.PHONY: runmocx
runmocx:
	$(call runmoc_on,xtcs)

# Checking one spelling of a device set without running anything.
#
# $(1) is that spelling -- ytcs or xtcs -- as runmoc_on takes it, and for the
# same reason: a set may be written in either, the two are transcribed by hand,
# and a check that only ever read the YAML would leave the XML unchecked.
#
# Both files of the set are given, because tcs-verify checks the pair: every
# device simulated, every simulated device a device, and every setting one
# that device can have. A good set prints nothing and the target succeeds; a
# bad one prints a line per problem and the target fails, which is what makes
# this usable from another recipe.
define runverify_on
	( \
		set -eu; \
		echo "Verifying $(basename $(TCSPECIAL_CONFIG_FILE)).$(1)..."; \
		cd $(RUST) && cargo run -q --bin tcs-verify -- \
			$(basename $(TCSPECIAL_CONFIG_FILE).$(1)).$(1) \
			$(TCSPECIAL_SIM_FILE) \
	)
endef

# Verify a device set, in each spelling of the tcspecial configuration.
#
# One target per spelling rather than one target and a variable, as with the
# runmoc targets: a spelling is asked for by name, with nothing to remember
# about which variable selects it.
.PHONY: runverifyy
runverifyy:
	$(call runverify_on,ytcs)

.PHONY: runverifyx
runverifyx:
	$(call runverify_on,xtcs)

# Check that the two spellings of a device set say the same thing.
#
# tcs-verify's three-file form: the XML and the YAML of one configuration, each
# checked with the simulator file as runverifyy and runverifyx check them, and
# then compared -- every section, attribute and value, as the programs read
# them, so two that pass are two whose digests tcspecial and tcs-moc agree on.
# The two are written by hand, and an edit made to one and not the other leaves
# both valid: nothing else notices.
.PHONY: runcomparexy
runcomparexy:
	( \
		set -eu; \
		echo "Comparing $(TCSPECIAL_CONFIG_FILE).xtcs with" \
			"$(TCSPECIAL_CONFIG_FILE).ytcs..."; \
		cd $(RUST) && cargo run -q --bin tcs-verify -- \
			$(TCSPECIAL_CONFIG_FILE).xtcs \
			$(TCSPECIAL_CONFIG_FILE).ytcs \
			$(TCSPECIAL_SIM_FILE) \
	)

# The stages of docs/building-a-vehicle.rst, each a directory holding
# deck.ytcs, deck.xtcs and deck-sim.yaml. Its common directory holds the
# files the later stages include, which are not stages.
VEHICLE_GUIDE_STAGES = $(wildcard docs/building-a-vehicle/stage-*)

# Every configuration shipped in both spellings, with the simulator file each
# is checked beside: the fixtures and the examples. A list of stems
# and simulator files rather than a pattern, so that a configuration may be
# checked beside a simulator file not named for it. THERMOSTAT_YAMCS is a
# stem too long to write twice on one line.
#
THERMOSTAT_YAMCS = examples/thermostat-yamcs/thermostat-yamcs
SPELLINGS = \
	tests/manual/thermostat:tests/manual/thermostat-sim.yaml \
	tests/consolidator/yamcs:tests/consolidator/yamcs-sim.yaml \
	tests/undrawn/undrawn:tests/undrawn/undrawn-sim.yaml \
	examples/minimal/minimal:examples/minimal/minimal-sim.yaml \
	examples/consolidator/consolidator:examples/consolidator/consolidator-sim.yaml \
	examples/thermostat/thermostat:examples/thermostat/thermostat-sim.yaml \
	$(THERMOSTAT_YAMCS):$(THERMOSTAT_YAMCS)-sim.yaml \
	examples/simple-app/simple-app:examples/simple-app/simple-app-sim.yaml \
	examples/beacon/beacon:examples/beacon/beacon-sim.yaml \
	examples/fprime/fprime:examples/fprime/fprime-sim.yaml \
	examples/cfs/cfs:examples/cfs/cfs-sim.yaml \
	examples/lander-a/lander-a:examples/lander-a/lander-a-sim.yaml \
	examples/lander-b/lander-b:examples/lander-b/lander-b-sim.yaml \
	examples/lander-a/lander-a:examples/xmas-lander/xmas-lander-sim.yaml \
	examples/lander-b/lander-b:examples/xmas-lander/xmas-lander-sim.yaml \
	example:example-sim.yaml \
	$(foreach stage,$(VEHICLE_GUIDE_STAGES), \
		$(stage)/deck:$(stage)/deck-sim.yaml)

# The examples that use the experimental and provisional parts of tcs-sim's
# physical model, which what reads them gives --provisional-physical for
# and for no others. tcsprotocol's provisional::EXAMPLES is the one
# statement of which they are, and a test holds this to it. See "Examples
# that use provisional features" in examples/README.md.
PROVISIONAL_EXAMPLES = orbit

# Every shipped configuration, both spellings: the examples, the thermostat
# fixture, the consolidator-to-Yamcs fixture, the undrawn-device fixture,
# the top-level example and the
# stages of "Building a Vehicle", but
# not the simulator files, which name no interface, nor the files in
# examples/*-common and docs/building-a-vehicle/common that others include,
# which have no tcspecial section to name one in.
SHIPPED_CONFIGURATIONS = example.ytcs example.xtcs \
	tests/manual/thermostat.ytcs tests/manual/thermostat.xtcs \
	tests/consolidator/yamcs.ytcs tests/consolidator/yamcs.xtcs \
	tests/undrawn/undrawn.ytcs tests/undrawn/undrawn.xtcs \
	$(filter-out $(wildcard examples/*-common/*), \
		$(wildcard examples/*/*.ytcs) \
		$(wildcard examples/*/*.xtcs)) \
	$(VEHICLE_GUIDE_CONFIGURATIONS)

# The stages' configurations, both spellings.
VEHICLE_GUIDE_CONFIGURATIONS = \
	$(foreach stage,$(VEHICLE_GUIDE_STAGES),$(stage)/deck.ytcs \
		$(stage)/deck.xtcs)

# Write this build's interface digest into every shipped configuration, in
# place and changing nothing else, after tcsprotocol/xtce/link.xtce changes:
# tcs-verify --set-interface, which says what it changed. A test in
# tcs-verify/tests/examples.rs fails while one is stale.
.PHONY: set-interfaces
set-interfaces:
	cd $(RUST) && cargo run -q --bin tcs-verify -- --set-interface \
		$(SHIPPED_CONFIGURATIONS)

# Every shipped configuration's own XTCE, the file beside it of its name
# with the extension .xtce: what the vehicle flying it sends the ground. One
# for each configuration, its two spellings saying the same; written from
# the YAML spelling, and from example.ytcs's. Not the stages of "Building a
# Vehicle", which are teaching material and have no own XTCE beside them.
OWN_XTCE_CONFIGURATIONS = $(filter %.ytcs, \
	$(filter-out $(VEHICLE_GUIDE_CONFIGURATIONS),$(SHIPPED_CONFIGURATIONS)))

# Write each one's own XTCE again, after a configuration or
# tcsprotocol/xtce/types.xtce changes: tcs-verify --xtce, which says what it
# wrote.
.PHONY: xtce
xtce:
	cd $(RUST) && cargo run -q --bin tcs-verify -- --xtce \
		$(OWN_XTCE_CONFIGURATIONS)

# Fail where one is not what tcs-verify would write, naming each, so that a
# configuration and what the ground is told of it are reviewed together.
.PHONY: xtce-check
xtce-check:
	cd $(RUST) && cargo run -q --bin tcs-verify -- --xtce-check \
		$(OWN_XTCE_CONFIGURATIONS) >/dev/null

# Fail where operational code -- what flies, and what a ground station is
# built on -- is built from or imports code with a non-operational name, a
# name with a hyphen or an underscore after tcs or tcslog, or where
# categories.toml leaves a directory out of every category or disagrees
# with a name. The rules, and the check, are tcs-helpers'
# operational-names, which every TCS project runs; see "Operational code
# and its names" in docs/tcspecial-design.rst. The tcspecial checked is the
# one install-build builds, with every crate installed, whose features
# cargo pools: should it have the visual window, that is a warning, since
# such a build is for the desk and never flies.
.PHONY: operational-names
operational-names: tcs-helpers
	$(TCS_HELPERS)/bin/operational-names \
		$(addprefix --install ,$(INSTALL_CRATES)) \
		--desk-feature tcspecial/visual=tcs-diagram \
		--pyproject python/pyproject.toml \
		--pyproject tcs-ui/python/pyproject.toml

# Fail where a TCS deliverable this is built from -- a crate on crates.io
# or a Python distribution -- is at another version than the release
# set's, or taken from a checkout of another project rather than from
# crates.io. The set, and the check, are tcs-helpers' release-set: see
# "The release set" in its README.
.PHONY: release-set
release-set: tcs-helpers
	$(TCS_HELPERS)/bin/release-set

# Build and test tcspecial against the other TCS projects as they stand in
# the checkouts beside it, rather than as they are on crates.io: every
# crate of the release set that one of them holds is patched to it, in a
# cargo home of its own, which the builds tests start read as well, and
# release-set puts the lock back afterwards, the patched build having
# rewritten it to take those crates from the checkouts. Run it
# before publishing a set, so that a change in one project that breaks
# another is found while both can still change. Each checkout must be at
# the set's version.
WHOLE_SET_HOME := $(CURDIR)/target/whole-set

.PHONY: whole-set
whole-set: tcs-helpers
	$(TCS_HELPERS)/bin/release-set --cargo-home $(WHOLE_SET_HOME) \
		-- cargo test --workspace

# Package each crate this tree publishes -- those whose manifests do not
# say publish = false -- and build it from its package, as crates.io
# will: what a package leaves out that the tree has, such as a generated
# file git ignores, fails here rather than for whoever installs it. A
# yanked crate in the lock fails it too, since cargo only warns of one,
# and a program's package carries the lock it is installed with.
.PHONY: package-check
package-check:
	cd $(RUST) && cargo package --allow-dirty $$(cargo metadata -q \
		--no-deps --format-version 1 | python3 -c 'import json, sys; \
		print(" ".join("-p " + p["name"] for p in \
		json.load(sys.stdin)["packages"] if p["publish"] != []))') \
		> target/package-check.log 2>&1; \
		status=$$?; cat target/package-check.log; exit $$status
	@if grep -q "in Cargo.lock is yanked" target/package-check.log; \
	then \
		grep "in Cargo.lock is yanked" target/package-check.log \
			| sort -u >&2; \
		echo "package-check: the lock holds yanked crates, which" \
			"a published program would be built with: cargo" \
			"update -p each" >&2; \
		exit 1; \
	fi

# Everything make check does, and then the two above.
.PHONY: test-all
test-all: check whole-set package-check

# Fail where tcsprotocol's committed codecs are not what the tcs-xtce its
# runtime is pinned to generates from their documents: see the target of
# that name in tcsprotocol/Makefile.
.PHONY: generated-check
generated-check:
	@$(MAKE) --no-print-directory -C tcsprotocol generated-check

# Fail where the manual's Crates Used table is not what the manifests take
# from crates.io and Cargo.lock builds: a crate missing or not used, or
# its Asked or Locked out of date. The table is written by hand; this is
# what keeps it true.
.PHONY: crates-used-check
crates-used-check:
	cd $(RUST) && python3 -I bin/crates-used-check docs/tcspecial.rst

# Compare the two spellings of every one of them.
#
# Every pair is compared before the target fails, so one run says every set
# that has drifted rather than only the first; the failures are named again
# at the end, under what was printed for each.
.PHONY: comparespellings
comparespellings:
	( \
		set -u; \
		cd $(RUST) && cargo build -q --bin tcs-verify || exit 1; \
		failed=""; \
		for pair in $(SPELLINGS); do \
			stem=$${pair%%:*}; sim=$${pair#*:}; \
			echo "Comparing $$stem.xtcs with $$stem.ytcs..."; \
			cargo run -q --bin tcs-verify -- \
				$$stem.xtcs $$stem.ytcs $$sim \
				|| failed="$$failed $$stem"; \
		done; \
		if [ -n "$$failed" ]; then \
			echo "The two spellings differ, or do not verify," \
				"for:$$failed"; \
			exit 1; \
		fi; \
		echo "Every configuration says the same thing in both" \
			"spellings" \
	)

# Run the simulation application
.PHONY: runsim
runsim:
	( \
		set -eu; \
		echo "Running $(SIM_NAME)..."; \
		cd $(RUST) && RUST_LOG=$(RUST_LOG) \
			DEVICE_SIM_YAML=$(TCSPECIAL_SIM_FILE) \
			cargo run -q --bin tcs-sim -- \
			$(TCSPECIAL_CONFIG_FILE).ytcs \
	)

# Make the virtual CAN bus a CAN device needs.
#
# A CAN controller is a network interface rather than a device file, so a host
# with no CAN hardware has no bus at all and a CAN device has nowhere to run.
# mkvcan creates the kernel's virtual one -- removing any left from a previous
# run first -- which is enough for both ends to be real: tcs-sim joins the bus
# as one member and tcspecial's handler as another.
#
# For flying a CAN example on this machine, so it makes the bus here, with
# --on-this-host and a password for sudo: the tests make theirs in a virtual
# machine (kernel-dummies-test). Deliberately not a prerequisite of test or
# of the run targets: a target that asked for a password in the middle of a
# build would be a surprise.
#
# Nothing it does survives a reboot, so it is run again after one. It also
# takes the bus out from under anything already on it, which is why it is a
# target of its own and not part of a run.
.PHONY: mkvcan
mkvcan: tcs-helpers
	$(KERNEL_DUMMIES)/mkvcan --on-this-host

# Make every dummy device a device set may need.
#
# The four types the simulator cannot simply be the far end of: a device on a
# bus has to answer when a master addresses it, a discrete line is a wire, a
# sensor's buffer is filled by the sensor, and a CAN controller is a network
# interface rather than a file. The kernel makes a dummy device for each, and
# there is one script per type -- mki2c, mkgpio, mkiio and mkvcan, in
# tcs-helpers' bin/ -- because a host that needs one commonly does not need the
# others, and one script that made all four could fail on a type nobody had
# asked for.
#
# A fifth, mkuinput, makes nothing: tcs-sim makes its simulated input
# devices itself, through the kernel's uinput, and the script gives the
# user that and the event devices it makes.
#
# This target is the convenience of having them all, by way of
# mk-kernel-dummies all, which makes every type this kernel can and says
# which it cannot. For one type alone, run its script, or the mkvcan target
# above.
#
# Not a prerequisite of anything, for the reasons mkvcan is not: this is for
# flying a device set that names an I2C, GPIO, IIO or CAN device on this
# machine, and kernel-dummies-test makes its own in a virtual machine.
#
# Each prints the numbers it made, which are assigned as devices appear and so
# are not the same from one run to the next.
.PHONY: mkstubs
mkstubs: tcs-helpers
	sudo $(KERNEL_DUMMIES)/mk-kernel-dummies --on-this-host all

# Put the host back the way it was found.
#
# The cleanup halves of the two targets above, which call these rather than
# carrying a copy, so that undoing a dummy device is one command whether it is
# done on its own or as the first half of remaking one.
#
# One script per type again, and each is the cleanup half of its own mk script,
# which calls it rather than carrying a copy -- so undoing a dummy device is the
# same code whether it is done on its own or as the first half of remaking one.
#
# None is destructive beyond its own dummy device. rmvcan removes the virtual
# CAN interfaces and leaves the driver loaded; rmgpio and rmiio remove the chip
# and the sensor this tree made, by name, since a host's own sit in the same
# numbering, and leave another program's alone. rmi2c is the blunt one: an
# i2c-stub adapter *is* the module, so there is no way to take away one chip
# and leave another. rmuinput removes its udev rule and leaves uinput loaded,
# since other programs make input devices through it too.
#
# All of them take a dummy device out from under anything using it, so none is
# for a moment when a tcs-sim is running. rmstubs is rm-kernel-dummies,
# which removes them in the reverse of making them and goes on past one that
# fails, saying which.
.PHONY: rmvcan
rmvcan: tcs-helpers
	$(KERNEL_DUMMIES)/rmvcan --on-this-host

.PHONY: rmstubs
rmstubs: tcs-helpers
	sudo $(KERNEL_DUMMIES)/rm-kernel-dummies --on-this-host

# Check one version 2 configuration.
#
# One file and not a pair: a version 2 configuration has no simulator file
# beside it -- how a node is simulated is the node's own business -- so this
# names the file itself rather than a stem the way the runverify targets do.
#
# The same TCS_CFGE_FILE the editor takes, so that checking what was just edited
# is the same name in both commands.
.PHONY: verify
verify:
	( \
		set -eu; \
		echo "Checking $(TCS_CFGE_FILE)..."; \
		cd $(RUST) && cargo run -q --bin tcs-verify -- \
			$(TCS_CFGE_FILE) \
	)

# The configuration to edit, and to check.
#
# A name of its own rather than TCSPECIAL_CONFIG_FILE, which the run targets
# use: that variable names a device *set* -- a stem, with a tcspecial
# configuration and a simulator file either side of it -- where this is one
# configuration, which has no simulator file beside it.
#
# It need not exist yet: tcs-cfge writes it as edits are made and keeps its
# history beside it, so starting on a name that is not there is how a new
# configuration is begun.
#
# The default is the shipped example, which is what somebody opening the
# editor to see what it does wants to be looking at. It does get rewritten --
# tcs-cfge saves every edit as it is made, that being the point of it -- and
# that is a thing the example can survive where a scratch file could not: it
# is in the repository, so a stray edit shows up in `git status` and comes
# back with `git checkout example.ytcs`, where an editor opened on a name
# nobody keeps leaves its work somewhere nobody looks.
#
#   make runguiy
#   make runguiy TCS_CFGE_FILE=tests/manual/thermostat
#   make verify  TCS_CFGE_FILE=example.ytcs
TCS_CFGE_FILE = example.ytcs

# The simulator's own configuration, for the runsimgui targets.
#
# Named by its stem, like TCS_CFGE_FILE, and defaulting to the configuration's
# stem with `sim` on the end -- which is what the shipped sets are called, and
# is the one convention there is. The runguiy and runguix targets ignore it: a
# session given no simulator file edits the configuration alone, and the menu
# entry that would edit the simulator's groups is greyed.
#
#   make runsimguiy
#   make runsimguiy TCS_CFGE_FILE=vehicle TCS_CFGE_SIM=othersim
TCS_CFGE_SIM = $(basename $(TCS_CFGE_FILE))sim

# Running tcs-cfge on one spelling of a configuration.
#
# $(1) is that spelling -- ytcs or xtcs -- as runmoc_on takes it, and for the
# same reason: a configuration may be written in either, the two describe the
# same graph, and the extension is what says which to write. An editor that
# only ever opened the YAML would leave the XML to be written by hand.
#
# The spelling comes from the target and not from TCS_CFGE_FILE, so whatever
# extension that variable carries is replaced -- exactly as runmoc_on replaces
# the one on a device set's stem.
define rungui_on
	( \
		set -eu; \
		mkdir -p $(dir $(TCS_CFGE_FILE)); \
		echo "Running $(GUI_NAME) on" \
			"$(basename $(TCS_CFGE_FILE)).$(1)..."; \
		cd $(RUST) && cargo run -q --bin tcs-cfge -- \
			$(basename $(TCS_CFGE_FILE)).$(1) \
	)
endef

# Running tcs-cfge on one spelling of a configuration and a simulator
# configuration beside it.
#
# $(1) is the configuration's spelling, as rungui_on takes it. $(2) is the
# simulator configuration, by its stem.
#
# The simulator file is YAML whichever spelling the configuration is in, and
# that is not an oversight: a simulator configuration is a YAML file, and
# tcs-cfge refuses a second argument whose name does not say so. A session
# editing the XML spelling of a graph is still editing the one simulator file
# beside it.
define tcs_simgui_on
	( \
		set -eu; \
		mkdir -p $(dir $(TCS_CFGE_FILE)) $(dir $(2)); \
		echo "Running $(GUI_NAME) on" \
			"$(basename $(TCS_CFGE_FILE)).$(1) and" \
			"$(basename $(2)).yaml..."; \
		cd $(RUST) && cargo run -q --bin tcs-cfge -- \
			$(basename $(TCS_CFGE_FILE)).$(1) \
			$(basename $(2)).yaml \
	)
endef

# Run the configuration editor, on each spelling.
#
# One target per spelling rather than one target and a variable, as with the
# runmoc and runverify targets: a spelling is asked for by name, with nothing
# to remember about which variable selects it.
.PHONY: runguiy
runguiy:
	$(call rungui_on,ytcs)

.PHONY: runguix
runguix:
	$(call rungui_on,xtcs)

# And with the simulator's configuration beside it, which is what adds the
# simulation settings to each device's window and lights the menu entry for
# the simulator's groups.
.PHONY: runsimguiy
runsimguiy:
	$(call tcs_simgui_on,ytcs,$(TCS_CFGE_SIM))

.PHONY: runsimguix
runsimguix:
	$(call tcs_simgui_on,xtcs,$(TCS_CFGE_SIM))

# Clean build artifacts
.PHONY: clean
clean:
	@echo "Cleaning build artifacts..."
	-cargo clean
	rm -f build.out
	rm -rf $(SIMULATED_DEVICES_RUN)
	@echo "✓ Clean complete"


# Remove everything that can be rebuilt.
#
# Everything here is either ignored by git or not tracked by it: the build
# directory, the dependency lock file, and the HTML built from the .rst
# sources. Nothing git tracks is touched, so this cannot lose work.
#
# It used to delete the crates and Cargo.toml as well, from when the tree was
# generated out of design.rst and could be regenerated. The source is written
# by hand now, so deleting it was a way to lose a working tree and nothing
# else.
#
# Note it removes Cargo.lock, which the project does not track: the next build
# resolves dependency versions afresh.
.PHONY: distclean
distclean: clean
	@echo "Removing everything that can be rebuilt..."
	rm -rf target
	rm -f Cargo.lock
	$(MAKE) -C $(DOCS_DIR) clean
	@echo "✓ Clean complete"

# What is installed, by package.
#
# Four packages, since a package with operational code holds nothing else
# (see "The categories of TCS software" in docs/manual.rst):
#
#   tcspecial       operational code: what flies, the flight executive
#   tcsmoc          operational code: what a ground station is built on,
#                   libtcsmoc-c and the Python tcsprotocol and tcsmoc
#   tcs-tools       software tools: tcs-cfge and tcs-verify, which write and
#                   check configurations, and tcs_ui
#   tcspecial-test  verification tools: tcs-moc, tcs-sim, the test segsend
#                   and the five test apps
#   tcspecial-doc   the manuals and designs
#   tcspecial-examples
#                   examples: every example, its configurations and the
#                   programs it runs, and tcsx, which runs one
#
# Each install-<package> target below installs one, so the lists here are
# the whole account of which file is in which package, for `make install`,
# the .debs and the RPMs alike.
#
# The five test apps are what the five app node types are tested with, and
# are run by tcspecial rather than by a person, so they go in libexec: a
# configuration names one as `executable: /opt/tcs/libexec/app_dev`. A
# mission's own app is its own program, installed wherever its node's
# `executable` says. tcsapp's stray_app is a test and is not installed.
#
# The examples' Rust ground stations, beacon and lorem_gateway, go in bin
# beside tcspecial, where beacon looks for the tcspecial it starts; only
# tcsx, which runs them, is linked onto everybody's path.
#
# segsend is in the test package rather than the flight one: the segsend
# this tree builds deletes each segment it is given, which is for testing,
# and a vehicle that flew it would throw its telemetry away. A mission puts
# its own segsend beside tcspecial instead, and no package of ours then owns
# the file or overwrites it on an upgrade. The test one goes in the same
# bin, beside tcspecial, which is where tcspecial looks for it.
FLIGHT_BIN := tcspecial tcsload
TOOLS_BIN := tcs-cfge tcs-verify tcs-conflict
TEST_BIN := tcs-moc tcs-relay tcs-sim segsend
TEST_LIBEXEC := app_dev app_all_dev app_gateway_veh app_device_veh app_all_veh
EXAMPLES_BIN := beacon lorem_gateway
PACKAGES := tcspecial tcsmoc tcs-tools tcspecial-test tcspecial-doc \
	    tcspecial-examples
# Its programs with windows are built with Slint, whose royalty-free
# license asks for its badge where they are downloaded: make
# publish-release adds it to the notes of every release (see tcs-helpers'
# README).
RELEASE_ATTRIBUTION := slint

# The crates the examples' ground stations come from.
EXAMPLES_CRATES := beacon_example simple_app

# The crates those come from, built together by install-build.
INSTALL_CRATES := tcspecial tcs-verify tcs-conflict tcs-cfge tcsmoc-c \
		  tcsmoc-python \
		  tcs-moc tcs-sim \
		  $(TEST_LIBEXEC) $(EXAMPLES_CRATES)

# The crates each package's programs and libraries are built from, whose
# dependencies its THIRD-PARTY-NOTICES lists: every crate compiled into a
# program has license notices that must go with it, which tcs-helpers'
# third-party-notices.py gathers. segsend is a program of the tcspecial
# crate's.
FLIGHT_CRATES := tcspecial
MOC_CRATES := tcsmoc-c tcsmoc-python
TOOLS_CRATES := tcs-cfge tcs-verify tcs-conflict
TEST_CRATES := tcs-moc tcs-sim tcspecial $(TEST_LIBEXEC)

# Where cargo puts a release build.
RELEASE_DIR = $(or $(CARGO_TARGET_DIR),target)/release

# The versions, read from where each is stated so that it is stated once: the
# workspace's Cargo.toml, [workspace.metadata.tcs], for the packages, tcsmoc-c's for libtcsmoc-c's
# own, which tcsmoc-c.pc says, and tcsmoc-c/abi-version for
# libtcsmoc-c's ABI version, which is its soname -- libtcsmoc-c.so.<ABI>
# -- and the name its file is installed under. The ABI version goes up only when
# a program built against the old tcsmoc-c.h would not work with the new
# library: see tcsmoc-c/build.rs, which reads the same file to set the
# soname, for exactly when.
VERSION := $(shell sed -n \
	   '/^\[workspace.metadata.tcs\]/,/^\[/s/^version = "\(.*\)"/\1/p' \
	   Cargo.toml)
LIBTCS_VERSION := $(shell sed -n 's/^version *= *"\(.*\)"/\1/p' \
		    tcsmoc-c/Cargo.toml)
LIBTCS_ABI := $(shell cat tcsmoc-c/abi-version)
LIBTCS_SONAME := libtcsmoc-c.so.$(LIBTCS_ABI)

# The examples, for tcspecial-examples: their configurations, in both
# spellings, with their XTCE, simulator files and diagrams, and the Python
# programs they run -- devices, compute nodes and ground stations, with
# what ping-common's two share -- and the KWin window rules the lander's
# windows are placed by, each at its path in the checkout,
# examples/NAME/..., which is how each configuration names its programs and
# how each ground station finds its neighbours. Taken from git, so that a
# scratch file left in examples/ is not shipped, and without the tests. A
# simulator file two examples share is a link in each to the one in their
# -common directory, and is installed as the same link. A program's
# #!/usr/bin/env python3 is installed as #!/usr/bin/python3, where Debian
# and Fedora both put it and as both want an installed script to say.
EXAMPLE_FILES = examples/index.html $(shell git ls-files \
		'examples/*/*.ytcs' 'examples/*/*.xtcs' 'examples/*/*.xtce' \
		'examples/*/*-sim.yaml' 'examples/*/*.svg' 'examples/*/*.pdf' \
		'examples/*/*.py' \
		'examples/*/*.kwinrule' \
		| grep -v '/test_[^/]*\.py$$')

# Whether what is installed is stripped: 1, the default, or 0.
#
# Stripped by default because what is installed is what is run, on a vehicle
# whose storage is small and on ground stations alike, and a release build
# carries its symbol tables and the standard library's debug information:
# stripping takes a fifth to a quarter off what each package installs, and
# libtcsmoc-c.a from 33 MB to 24 MB. Executables and shared libraries are
# stripped of everything they do not need to be linked or run
# (--strip-unneeded); the static library only of its debug information
# (--strip-debug), because a program linked with it needs its symbols. `make
# packages STRIP=0` keeps everything as cargo built it, for a build to be
# debugged.
#
# Stripped as it is installed, so that the stage, and so the .debs and the
# RPMs cut from it, hold the same files; the RPM specs keep rpmbuild from
# stripping again or splitting out debug information of its own.
STRIP ?= 1

# Strips installed files, unless STRIP=0: $(1) the executables and shared
# libraries, $(2) the static libraries. Any value but 0 strips, so that a
# STRIP left in the environment by a cross toolchain, naming its strip
# program, does not quietly turn stripping off.
define strip_installed
	if [ "$(STRIP)" != 0 ]; then \
		set -e; \
		for file in $(1); do strip --strip-unneeded $$file; done; \
		for file in $(2); do strip --strip-debug $$file; done; \
	fi
endef

# Installs $(1)-links in sbin, with the package's own programs, $(2),
# written into it: see tcs-helpers' packaging/links.sh.in. Written in
# rather than found when it runs, because bin is shared by every TCS
# package and one package's links must never touch another's.
define install_links
	install -d -m 755 $(DESTDIR)$(SBINDIR)
	$(SUBST) -e 's|@PACKAGE@|$(1)|g' -e 's|@PROGRAMS@|$(2)|g' \
		$(TCS_HELPERS)/packaging/links.sh.in \
		> $(DESTDIR)$(SBINDIR)/$(1)-links
	chmod 755 $(DESTDIR)$(SBINDIR)/$(1)-links
endef

# Installs $(1)'s installation check of its programs, $(2), in
# libexec/check, made by tcs-helpers' make-check.sh from its template and
# packaging/check/$(1).sh. The minimal example's configuration and
# simulator file come first, as here-documents writing them into the
# check's own directory, so that the checks read the example as it is when
# the package is built, its interface digest included.
define install_check
	install -d -m 755 build/check
	{ \
		echo "cat > \"\$$files/minimal.ytcs\" <<'END_OF_FILE'"; \
		cat examples/minimal/minimal.ytcs; \
		echo END_OF_FILE; \
		echo "cat > \"\$$files/minimal-sim.yaml\" <<'END_OF_FILE'"; \
		cat examples/minimal/minimal-sim.yaml; \
		echo END_OF_FILE; \
		cat packaging/check/$(1).sh; \
	} > build/check/$(1).sh
	$(MAKE_CHECK) $(1) $(PREFIX) "$(2)" build/check/$(1).sh \
		$(DESTDIR)$(CHECKDIR)/$(1)
endef

# A template from packaging/ with the paths it is installed for put in.
SUBST = sed -e 's|@PREFIX@|$(PREFIX)|g' -e 's|@SYSCONFDIR@|$(SYSCONFDIR)|g' \
	    -e 's|@LOCALSTATEDIR@|$(LOCALSTATEDIR)|g' \
	    -e 's|@LIBTCS_VERSION@|$(LIBTCS_VERSION)|g'

# A release build of everything that is installed.
#
# One cargo run for every crate, so that the dependencies they share are
# built once. tcspecial is built with its default features: every device
# type and not the visual window, which never flies.
.PHONY: install-build
install-build:
	cargo build --release $(addprefix -p ,$(INSTALL_CRATES))

# Count each tcs project's and subproject's non-test source statements, of
# the main checkout of every ../tcs* project beside this one, never a git
# worktree, by the categories each one's categories.toml puts its code in;
# and at the end, on a line of their own, the non-test documents of all of
# them, each once however many forms it is kept in (a page's .rst and its
# .html, a README and its index.html). See tools/ntss.py for what is
# counted. The main line is counted as it
# stands, committed or not, new files included. Printed, not kept: the
# counts are of other repositories too, as they stand when it is run.
# CSV=1 prints them as comma-separated values, for a spreadsheet: the
# statements, then the documents by project, then the totals of both.
# NTSS_SKIP names the checkouts beside this one not to count:
# tcspecial-factor is an old copy of tcspecial, which would count it
# twice.
NTSS_SKIP ?= tcspecial-factor

.PHONY: ntss
ntss:
	python3 tools/ntss.py --tcs-helpers $(TCS_HELPERS) \
		$(addprefix --skip ,$(NTSS_SKIP)) $(if $(filter 1,$(CSV)),--csv)

# Install the tools building, testing, checking, documenting and packaging
# this project need, with the system's own package manager, under sudo:
# see bin/install-tools, which a container can run as root too. DRY_RUN=1
# shows the commands and runs none; PACKAGING=0 leaves out what only make
# packages and make lint-packages need.
.PHONY: install-tools
install-tools:
	TCS_HELPERS=$(TCS_HELPERS) bin/install-tools \
		$(if $(filter 1,$(DRY_RUN)),--dry-run) \
		$(if $(filter 0,$(PACKAGING)),--no-packaging)

# Copy every package's files into place from a build already made,
# under PREFIX and DESTDIR: what `make install` once did, kept for
# development and for `make stage`, which cuts the packages from it; `make
# install` installs the packages. The build is cargo's release build of the
# crates that are installed, and no more, made before the copy rather than
# as part of it: `make install-build` as the user and `sudo make
# install-files` installs without building anything as root.
.PHONY: install-files
install-files: $(addprefix install-,$(PACKAGES))

# The flight software: what a vehicle runs.
#
# /etc/opt/tcs/tcspecial and /var/opt/tcs/tcspecial are made empty. The
# first is where the systemd unit looks for the vehicle's configuration,
# which is the mission's and is not shipped: an example put there would be
# flown by a vehicle whose own had not been installed yet, and a vehicle
# with no configuration is one that says so, rather than one flying the
# wrong devices. The second is for the state file and the telemetry log,
# which a configuration names.
#
# Its README, licenses and notices go with it; the manuals are
# tcspecial-doc's.
.PHONY: install-tcspecial
install-tcspecial: tcs-helpers
	@echo "Installing $(PROJECT_NAME) under $(DESTDIR)$(PREFIX)..."
	install -d -m 755 $(DESTDIR)$(BINDIR)
	install -m 755 $(addprefix $(RELEASE_DIR)/,$(FLIGHT_BIN)) \
		$(DESTDIR)$(BINDIR)
	$(call strip_installed,$(addprefix $(DESTDIR)$(BINDIR)/,$(FLIGHT_BIN)),)
	$(call install_links,tcspecial,$(FLIGHT_BIN))
	$(call install_check,tcspecial,$(FLIGHT_BIN))
	install -d -m 755 $(DESTDIR)$(DOCDIR)/$(PROJECT_NAME)
	install -m 644 README.md LICENSE-APACHE LICENSE-MIT \
		$(DESTDIR)$(DOCDIR)/$(PROJECT_NAME)
	$(THIRD_PARTY_NOTICES) . \
		$(DESTDIR)$(DOCDIR)/$(PROJECT_NAME)/THIRD-PARTY-NOTICES \
		tcspecial $(FLIGHT_CRATES)
	install -d -m 755 $(DESTDIR)$(SYSCONFDIR)/$(PROJECT_NAME) \
		$(DESTDIR)$(LOCALSTATEDIR)/$(PROJECT_NAME)
	if [ "$(HOOKS)" = 1 ]; then \
		set -e; \
		install -d -m 755 $(DESTDIR)$(PROFILEDIR) \
			$(DESTDIR)$(SYSTEMDDIR); \
		$(SUBST) -e 's|@PACKAGE@|tcspecial|g' \
			packaging/hooks/profile.sh.in \
			> $(DESTDIR)$(PROFILEDIR)/tcspecial.sh; \
		$(SUBST) packaging/hooks/tcspecial.service.in \
			> $(DESTDIR)$(SYSTEMDDIR)/tcspecial.service; \
		chmod 644 $(DESTDIR)$(PROFILEDIR)/tcspecial.sh \
			$(DESTDIR)$(SYSTEMDDIR)/tcspecial.service; \
	fi

# What a ground station is built on: libtcsmoc-c for C and C++, and the
# Python tcsprotocol and tcsmoc, with the schemas they read.
#
# Cargo builds it as libtcsmoc_c, a crate's name having no hyphen, and it is
# installed as libtcsmoc-c. libtcsmoc-c.so is installed under its soname,
# libtcsmoc-c.so.<ABI>, which is what a program built against it asks for at
# run time, and linked to by libtcsmoc-c.so, which is what the linker looks
# for. tcsmoc-c.h goes
# in include/ itself, as <tcsmoc-c.h>. The library is not executable, as
# Debian wants a shared library to be; the RPM spec makes it so, as rpm wants.
#
# A wheel of the Python package, tcspecial-moc, with the Rust it is built
# on beside its modules -- tcsprotocol._rust and libtcsmoc-c -- so that pip
# installs a ground station that needs nothing else from this tree, in
# $(WHEEL_DIR). It is tagged as what it holds: CPython 3.10 and later, by
# the stable ABI, on this machine's Linux. PyPI refuses a linux_* tag, so
# the wheel cannot be uploaded by mistake: the package is not published
# until it is tested and stable.
WHEEL_DIR = $(or $(CARGO_TARGET_DIR),target)/wheels
.PHONY: python-wheel
python-wheel:
	cd $(RUST) && cargo build --release -p tcsmoc-c -p tcsmoc-python
	set -e; \
	tmp=$$(mktemp -d -t tcspecial-wheel.XXXXXXXXXX); \
	trap 'rm -rf "$$tmp"' EXIT; \
	cp -RL python "$$tmp/"; \
	rm -rf "$$tmp/python/build" "$$tmp/python/tests" \
		"$$tmp"/python/*.egg-info; \
	find "$$tmp" -name __pycache__ -type d -prune -exec rm -rf {} +; \
	install -m 644 $(RELEASE_DIR)/libtcsmoc_python.so \
		"$$tmp/python/tcsprotocol/_rust.abi3.so"; \
	install -m 644 $(RELEASE_DIR)/libtcsmoc_c.so \
		"$$tmp/python/tcsprotocol/libtcsmoc-c.so"; \
	strip --strip-unneeded "$$tmp/python/tcsprotocol/_rust.abi3.so" \
		"$$tmp/python/tcsprotocol/libtcsmoc-c.so"; \
	python3 -m pip wheel --quiet --no-deps --no-build-isolation \
		-w "$$tmp/wheel" "$$tmp/python"; \
	python3 -m wheel tags --remove --python-tag cp310 --abi-tag abi3 \
		--platform-tag linux_$$(uname -m) "$$tmp"/wheel/*.whl \
		> /dev/null; \
	mkdir -p $(WHEEL_DIR); \
	mv "$$tmp"/wheel/*.whl $(WHEEL_DIR)/
	@ls $(WHEEL_DIR)/tcspecial_moc-*.whl

# The Python is installed by pip into a directory of its own, with the
# extension module tcsmoc-python builds, the Rust it is built on, put in the
# copy as tcsprotocol/_rust.abi3.so -- abi3, so one file serves every python3
# from 3.10 on, and stripped there so that pip's record of it is right --
# and without compiling it, so that the path names no Python version and any
# python3 can read it; the .pth hook is what puts that directory on python3's
# path.
# pip is given a copy of python/ made for the purpose, with the links in it
# followed: setuptools builds in the directory it is given and keeps what
# it built there, so a file renamed or removed in the tree would otherwise
# go on being installed from python/build, and a build left in the tree by
# `sudo make install-files` would be root's. The direct_url.json pip
# writes names that copy, which is gone by then, so it is removed, with its
# line in RECORD.
.PHONY: install-tcsmoc
install-tcsmoc: install-schemas tcs-helpers
	@echo "Installing tcsmoc under $(DESTDIR)$(PREFIX)..."
	install -d -m 755 $(DESTDIR)$(INCLUDEDIR) \
		$(DESTDIR)$(LIBDIR)/pkgconfig $(DESTDIR)$(PYTHONDIR)
	install -m 644 tcsmoc-c/include/tcsmoc-c.h \
		$(DESTDIR)$(INCLUDEDIR)
	install -m 644 $(RELEASE_DIR)/libtcsmoc_c.so \
		$(DESTDIR)$(LIBDIR)/$(LIBTCS_SONAME)
	ln -sf $(LIBTCS_SONAME) $(DESTDIR)$(LIBDIR)/libtcsmoc-c.so
	install -m 644 $(RELEASE_DIR)/libtcsmoc_c.a \
		$(DESTDIR)$(LIBDIR)/libtcsmoc-c.a
	$(call strip_installed,$(DESTDIR)$(LIBDIR)/$(LIBTCS_SONAME), \
		$(DESTDIR)$(LIBDIR)/libtcsmoc-c.a)
	$(SUBST) packaging/tcsmoc-c.pc.in \
		> $(DESTDIR)$(LIBDIR)/pkgconfig/tcsmoc-c.pc
	chmod 644 $(DESTDIR)$(LIBDIR)/pkgconfig/tcsmoc-c.pc
# The schemas the Python reads are tcsprotocol/schema, which install-schemas
# puts under $(SCHEMADIR): the installed package reaches them through a link, as
# python/tcsprotocol/schema does in the source tree, rather than carrying a
# second copy that could differ from the first.
	set -e; \
	tmp=$$(mktemp -d -t tcspecial-py.XXXXXXXXXX); \
	trap 'rm -rf "$$tmp"' EXIT; \
	cp -RL python "$$tmp/"; \
	rm -rf "$$tmp/python/build" "$$tmp"/python/*.egg-info; \
	find "$$tmp" -name __pycache__ -type d -prune -exec rm -rf {} +; \
	install -m 644 $(RELEASE_DIR)/libtcsmoc_python.so \
		"$$tmp/python/tcsprotocol/_rust.abi3.so"; \
	if [ "$(STRIP)" != 0 ]; then \
		strip --strip-unneeded "$$tmp/python/tcsprotocol/_rust.abi3.so"; \
	fi; \
	python3 -m pip install --quiet --upgrade --no-deps \
		--no-build-isolation --no-compile \
		--target $(DESTDIR)$(PYTHONDIR) "$$tmp/python"; \
	dist=$$(echo $(DESTDIR)$(PYTHONDIR)/tcspecial_moc-*.dist-info); \
	rm -f "$$dist/direct_url.json"; \
	sed -i '/^tcspecial_moc-[^/]*\.dist-info\/direct_url\.json,/d' \
		"$$dist/RECORD"; \
	schema=$(DESTDIR)$(PYTHONDIR)/tcsprotocol/schema; \
	rm -rf "$$schema"; \
	ln -s $$(realpath -m --relative-to=$(PYTHONDIR)/tcsprotocol \
		$(SCHEMADIR)) "$$schema"; \
	sed -i '/^tcsprotocol\/schema\//d' "$$dist/RECORD"
	install -d -m 755 $(DESTDIR)$(DOCDIR)/tcsmoc/tcsmoc-c \
		$(DESTDIR)$(DOCDIR)/tcsmoc/python
	install -m 644 README.md LICENSE-APACHE LICENSE-MIT \
		$(DESTDIR)$(DOCDIR)/tcsmoc
	$(THIRD_PARTY_NOTICES) . \
		$(DESTDIR)$(DOCDIR)/tcsmoc/THIRD-PARTY-NOTICES \
		tcsmoc $(MOC_CRATES)
	install -m 644 tcsmoc-c/index.html \
		$(DESTDIR)$(DOCDIR)/tcsmoc/tcsmoc-c
	install -m 644 python/README.md \
		$(DESTDIR)$(DOCDIR)/tcsmoc/python
	if [ "$(HOOKS)" = 1 ]; then \
		set -e; \
		install -d -m 755 $(DESTDIR)$(PROFILEDIR) \
			$(DESTDIR)$(LDCONFDIR) $(DESTDIR)$(PTHDIR); \
		$(SUBST) -e 's|@PACKAGE@|tcsmoc|g' \
			packaging/hooks/profile-moc.sh.in \
			> $(DESTDIR)$(PROFILEDIR)/tcsmoc.sh; \
		echo $(LIBDIR) \
			> $(DESTDIR)$(LDCONFDIR)/tcsmoc.conf; \
		echo $(PYTHONDIR) \
			> $(DESTDIR)$(PTHDIR)/tcsmoc.pth; \
		chmod 644 $(DESTDIR)$(PROFILEDIR)/tcsmoc.sh \
			$(DESTDIR)$(LDCONFDIR)/tcsmoc.conf \
			$(DESTDIR)$(PTHDIR)/tcsmoc.pth; \
	fi
	@if [ "$(HOOKS)" = 1 ] && [ -z "$(DESTDIR)" ]; then \
		echo "Run ldconfig as root so the loader finds" \
			"$(LIBTCS_SONAME)."; \
	fi

# The software tools: tcs-cfge, the configuration editor, with its data;
# tcs-verify, the configuration checker; and tcs_ui, the Python window
# pieces, whose distribution, tcs-ui, is pip's to install from a copy of
# tcs-ui/python, as tcsmoc's is, and which has a .pth file of its own.
.PHONY: install-tcs-tools
install-tcs-tools: install-data tcs-helpers
	@echo "Installing tcs-tools under $(DESTDIR)$(PREFIX)..."
	install -d -m 755 $(DESTDIR)$(BINDIR) $(DESTDIR)$(PYTHONDIR) \
		$(DESTDIR)$(DOCDIR)/tcs-tools
	install -m 755 $(addprefix $(RELEASE_DIR)/,$(TOOLS_BIN)) \
		$(DESTDIR)$(BINDIR)
	$(call strip_installed,$(addprefix $(DESTDIR)$(BINDIR)/,$(TOOLS_BIN)),)
	$(call install_links,tcs-tools,$(TOOLS_BIN))
	$(call install_check,tcs-tools,$(TOOLS_BIN))
	set -e; \
	tmp=$$(mktemp -d -t tcs-ui-py.XXXXXXXXXX); \
	trap 'rm -rf "$$tmp"' EXIT; \
	cp -RL tcs-ui/python "$$tmp/"; \
	rm -rf "$$tmp/python/build" "$$tmp/python/tests" \
		"$$tmp"/python/*.egg-info; \
	find "$$tmp" -name __pycache__ -type d -prune -exec rm -rf {} +; \
	python3 -m pip install --quiet --upgrade --no-deps \
		--no-build-isolation --no-compile \
		--target $(DESTDIR)$(PYTHONDIR) "$$tmp/python"; \
	dist=$$(echo $(DESTDIR)$(PYTHONDIR)/tcs_ui-*.dist-info); \
	rm -f "$$dist/direct_url.json"; \
	sed -i '/^tcs_ui-[^/]*\.dist-info\/direct_url\.json,/d' \
		"$$dist/RECORD"
	install -m 644 README.md LICENSE-APACHE LICENSE-MIT \
		$(DESTDIR)$(DOCDIR)/tcs-tools
	$(THIRD_PARTY_NOTICES) . \
		$(DESTDIR)$(DOCDIR)/tcs-tools/THIRD-PARTY-NOTICES \
		tcs-tools $(TOOLS_CRATES)
	if [ "$(HOOKS)" = 1 ]; then \
		set -e; \
		install -d -m 755 $(DESTDIR)$(PROFILEDIR) $(DESTDIR)$(PTHDIR); \
		$(SUBST) -e 's|@PACKAGE@|tcs-tools|g' \
			packaging/hooks/profile.sh.in \
			> $(DESTDIR)$(PROFILEDIR)/tcs-tools.sh; \
		echo $(PYTHONDIR) > $(DESTDIR)$(PTHDIR)/tcs-tools.pth; \
		chmod 644 $(DESTDIR)$(PROFILEDIR)/tcs-tools.sh \
			$(DESTDIR)$(PTHDIR)/tcs-tools.pth; \
	fi

# The documents: the manuals and designs. Their figures are the examples'
# diagrams, which they find at ../examples, as in the source tree, so
# share/doc/tcspecial-doc/examples links to the examples tcspecial-examples
# installs, which tcspecial-doc depends on.
.PHONY: install-tcspecial-doc
install-tcspecial-doc: tcs-helpers
	@echo "Installing tcspecial-doc under $(DESTDIR)$(PREFIX)..."
	install -d -m 755 $(DESTDIR)$(DOCDIR)/tcspecial-doc/docs/shots
	install -m 644 README.md LICENSE-APACHE LICENSE-MIT \
		$(DESTDIR)$(DOCDIR)/tcspecial-doc
	# Its notices say it owes none: nothing in it is compiled, and the one
	# thing not TCS's own, the stylesheet each page embeds, is in the
	# public domain. Every package carries the file, which a release
	# checks for.
	install -m 644 packaging/tcspecial-doc-notices \
		$(DESTDIR)$(DOCDIR)/tcspecial-doc/THIRD-PARTY-NOTICES
	install -m 644 $(DOCS_DIR)/*.html $(DOCS_DIR)/*.svg \
		$(DESTDIR)$(DOCDIR)/tcspecial-doc/docs
	install -m 644 $(DOCS_DIR)/shots/*.png \
		$(DESTDIR)$(DOCDIR)/tcspecial-doc/docs/shots
	ln -sfn ../../examples/$(PROJECT_NAME) \
		$(DESTDIR)$(DOCDIR)/tcspecial-doc/examples

# The examples, the ground stations built for them and tcsx, which runs one
# from them: see examples/tcsx. An example file that starts with "#!" is a
# program to run, so it is installed executable and the rest are not.
.PHONY: install-tcspecial-examples
install-tcspecial-examples: tcs-helpers
	@echo "Installing tcspecial-examples under $(DESTDIR)$(PREFIX)..."
	install -d -m 755 $(DESTDIR)$(BINDIR) \
		$(DESTDIR)$(DOCDIR)/tcspecial-examples
	install -m 755 $(addprefix $(RELEASE_DIR)/,$(EXAMPLES_BIN)) \
		examples/tcsx $(DESTDIR)$(BINDIR)
	$(call strip_installed, \
		$(addprefix $(DESTDIR)$(BINDIR)/,$(EXAMPLES_BIN)),)
	$(call install_links,tcspecial-examples,tcsx)
	$(call install_check,tcspecial-examples,$(EXAMPLES_BIN) tcsx)
	install -m 644 README.md LICENSE-APACHE LICENSE-MIT \
		$(DESTDIR)$(DOCDIR)/tcspecial-examples
	$(THIRD_PARTY_NOTICES) . \
		$(DESTDIR)$(DOCDIR)/tcspecial-examples/THIRD-PARTY-NOTICES \
		tcspecial-examples $(EXAMPLES_CRATES)
	if [ "$(HOOKS)" = 1 ]; then \
		set -e; \
		install -d -m 755 $(DESTDIR)$(PROFILEDIR); \
		$(SUBST) -e 's|@PACKAGE@|tcspecial-examples|g' \
			packaging/hooks/profile.sh.in \
			> $(DESTDIR)$(PROFILEDIR)/tcspecial-examples.sh; \
		chmod 644 $(DESTDIR)$(PROFILEDIR)/tcspecial-examples.sh; \
	fi
	for file in $(EXAMPLE_FILES); do \
		to=$(DESTDIR)$(EXAMPLEDIR)/$${file#examples/}; \
		if [ -L $$file ]; then \
			install -d -m 755 $$(dirname $$to) && \
				ln -sfn $$(readlink $$file) $$to || exit 1; \
			continue; \
		fi; \
		mode=644; \
		[ "$$(head -c 2 $$file)" != '#!' ] || mode=755; \
		install -D -m $$mode $$file $$to || exit 1; \
		if [ "$$(head -n 1 $$file)" = '#!/usr/bin/env python3' ]; then \
			sed -i '1s|.*|#!/usr/bin/python3|' $$to || exit 1; \
		fi; \
	done

# The verification tools: the test ground station, the device simulator,
# the test segsend and the five test apps.
#
# tcs-moc starts the tcspecial and the tcs-sim beside it, so these go in the
# same bin as tcspecial does: see child_command in tcs-moc/src/main.rs.
.PHONY: install-tcspecial-test
install-tcspecial-test: tcs-helpers
	@echo "Installing tcspecial-test under $(DESTDIR)$(PREFIX)..."
	install -d -m 755 $(DESTDIR)$(BINDIR) $(DESTDIR)$(LIBEXECDIR) \
		$(DESTDIR)$(DOCDIR)/tcspecial-test
	install -m 755 $(addprefix $(RELEASE_DIR)/,$(TEST_BIN)) \
		$(DESTDIR)$(BINDIR)
	install -m 755 $(addprefix $(RELEASE_DIR)/,$(TEST_LIBEXEC)) \
		$(DESTDIR)$(LIBEXECDIR)
	$(call strip_installed,$(addprefix $(DESTDIR)$(BINDIR)/,$(TEST_BIN)) \
		$(addprefix $(DESTDIR)$(LIBEXECDIR)/,$(TEST_LIBEXEC)),)
	$(call install_links,tcspecial-test,$(TEST_BIN))
	$(call install_check,tcspecial-test,$(TEST_BIN))
	install -m 644 README.md LICENSE-APACHE LICENSE-MIT \
		$(DESTDIR)$(DOCDIR)/tcspecial-test
	$(THIRD_PARTY_NOTICES) . \
		$(DESTDIR)$(DOCDIR)/tcspecial-test/THIRD-PARTY-NOTICES \
		tcspecial-test $(TEST_CRATES)
	if [ "$(HOOKS)" = 1 ]; then \
		set -e; \
		install -d -m 755 $(DESTDIR)$(PROFILEDIR); \
		$(SUBST) -e 's|@PACKAGE@|tcspecial-test|g' \
			packaging/hooks/profile.sh.in \
			> $(DESTDIR)$(PROFILEDIR)/tcspecial-test.sh; \
		chmod 644 $(DESTDIR)$(PROFILEDIR)/tcspecial-test.sh; \
	fi

# Install tcs-cfge's data -- the description tree and its schemas -- for
# tcs-tools.
#
# The whole of tcs-cfge/share, with its structure: the description tree's shape
# is part of what it means -- a description at vehicle/compute/vote.yaml is
# about the Rust at node/vehicle/compute/vote.rs -- so a flat copy would lose
# half of it.
#
# Into share/tcs-cfge under the prefix, which is where an installed tcs-cfge
# looks: one level up from its own bin. See `tcs_cfge::nodes::data_dir` for
# where the editor looks and in what order.
#
# Mode 644 and directories 755: these are read by everybody and written by
# whoever installed them. A person's own descriptions belong in
# $XDG_DATA_HOME/tcs-cfge, which the editor looks in first, rather than in a
# directory that an upgrade overwrites.
.PHONY: install-data
install-data:
	@echo "Installing $(GUI_NAME) data into $(TCS_CFGE_DATA)..."
	@cd $(GUI_NAME)/share && find . -type d \
		-exec install -d -m 755 $(TCS_CFGE_DATA)/{} \;
	@cd $(GUI_NAME)/share && find . -type f \
		-exec install -m 644 {} $(TCS_CFGE_DATA)/{} \;
	@echo "✓ $(GUI_NAME) data installed"

# Install the XTCS, YTCS and simulator schemas of tcsprotocol/schema under
# $(SCHEMADIR), for tcsmoc: they define the formats every program reads,
# and tcsprotocol's Python reads them.
.PHONY: install-schemas
install-schemas:
	@install -d -m 755 $(DESTDIR)$(SCHEMADIR)
	@install -m 644 tcsprotocol/schema/README \
		tcsprotocol/schema/*.xsd tcsprotocol/schema/*.json \
		$(DESTDIR)$(SCHEMADIR)
	@echo "✓ schemas installed"

# Take away what `make install-files` put in place, with the same PREFIX,
# DESTDIR and HOOKS it was given; `make uninstall` removes the packages.
# The links `make links` made in LINKDIR go first, while the scripts that
# know which they are are still there, so that none is left pointing at a
# program that is gone.
#
# Not the configuration in /etc/opt/tcs/tcspecial or the state and telemetry
# in /var/opt/tcs/tcspecial, which are the mission's rather than this
# program's: their directories go only if they are empty. Directories under
# the prefix go when nothing else is in them, which leaves those another TCS
# package installed into.
.PHONY: uninstall-files
uninstall-files:
	-for package in $(PACKAGES); do \
		script=$(DESTDIR)$(SBINDIR)/$$package-links; \
		[ -x $$script ] && $$script --remove --dir $(LINKDIR); \
	done; true
	rm -f $(addprefix $(DESTDIR)$(BINDIR)/,$(FLIGHT_BIN) $(TOOLS_BIN) \
		$(TEST_BIN))
	rm -f $(addprefix $(DESTDIR)$(LIBEXECDIR)/,$(TEST_LIBEXEC))
	rm -f $(addprefix $(DESTDIR)$(SBINDIR)/,$(addsuffix -links,$(PACKAGES)))
	rm -f $(addprefix $(DESTDIR)$(CHECKDIR)/,$(PACKAGES))
	rm -f $(DESTDIR)$(INCLUDEDIR)/tcsmoc-c.h
	rm -f $(DESTDIR)$(LIBDIR)/libtcsmoc-c.so \
		$(DESTDIR)$(LIBDIR)/libtcsmoc-c.a \
		$(DESTDIR)$(LIBDIR)/$(LIBTCS_SONAME)
	rm -f $(DESTDIR)$(LIBDIR)/pkgconfig/tcsmoc-c.pc
	rm -rf $(addprefix $(DESTDIR)$(PYTHONDIR)/,tcsprotocol tcsmoc \
		tcs_ui tcspecial_moc-*.dist-info tcs_ui-*.dist-info)
	rm -rf $(TCS_CFGE_DATA) $(DESTDIR)$(DATADIR)/tcspecial \
		$(DESTDIR)$(EXAMPLEDIR) \
		$(addprefix $(DESTDIR)$(DOCDIR)/,$(PACKAGES))
	if [ "$(HOOKS)" = 1 ]; then \
		rm -f $(addprefix $(DESTDIR)$(PROFILEDIR)/,$(addsuffix .sh, \
			$(PACKAGES))) \
			$(DESTDIR)$(LDCONFDIR)/tcsmoc.conf \
			$(DESTDIR)$(PTHDIR)/tcsmoc.pth \
			$(DESTDIR)$(PTHDIR)/tcs-tools.pth \
			$(DESTDIR)$(SYSTEMDDIR)/tcspecial.service; \
	fi
	-for dir in $(DESTDIR)$(INCLUDEDIR) \
		$(DESTDIR)$(LIBDIR)/pkgconfig $(DESTDIR)$(PYTHONDIR) \
		$(DESTDIR)$(LIBDIR)/python3 $(DESTDIR)$(LIBDIR) \
		$(DESTDIR)$(CHECKDIR) \
		$(DESTDIR)$(LIBEXECDIR) $(DESTDIR)$(SBINDIR) \
		$(DESTDIR)$(BINDIR) \
		$(DESTDIR)$(DATADIR)/examples $(DESTDIR)$(DOCDIR) \
		$(DESTDIR)$(DATADIR) $(DESTDIR)$(PREFIX) \
		$(DESTDIR)$(SYSCONFDIR)/$(PROJECT_NAME) \
		$(DESTDIR)$(SYSCONFDIR) \
		$(DESTDIR)$(LOCALSTATEDIR)/$(PROJECT_NAME) \
		$(DESTDIR)$(LOCALSTATEDIR); do \
		[ -d $$dir ] && rmdir --ignore-fail-on-non-empty $$dir; \
	done; true

# Where `make links` links the installed programs, and from where
# uninstall-files removes them: see tcs-helpers' packaging.mk.
LINKDIR ?= /usr/local/bin

# The packaging targets -- install, uninstall, stage, deb, rpm, packages,
# lint-packages, links, unlinks and publish-release -- are tcs-helpers'
# packaging.mk's, shared by the TCS projects; see it for what each does.
# Each of PACKAGES is staged by its own install-<package>, from one
# release build, with the configuration and state directories under
# /etc/opt/tcs and /var/opt/tcs, and built from packaging/deb/<package>
# and packaging/rpm/<package>.spec, which read the parts they share from
# packaging/rpm. Without a tcs-helpers checkout new enough to have
# packaging.mk, the targets stop as the tcs-helpers target says.
STAGE_TARGET = install-$$package
STAGE_VARS   = SYSCONFDIR=/etc/opt/tcs LOCALSTATEDIR=/var/opt/tcs
RPM_DEFINES  = --define "_sourcedir $(CURDIR)/packaging/rpm"
# The scripts in bin/ that make and remove the dummy devices are not
# packaged, but lint-packages checks them with shellcheck as well, so that
# they are held to what the packaged scripts are.
LINT_SCRIPTS = $(wildcard bin/*)
ifneq ($(wildcard $(TCS_HELPERS)/packaging/packaging.mk),)
include $(TCS_HELPERS)/packaging/packaging.mk
stage: install-build
else
.PHONY: install
install: tcs-helpers
.PHONY: uninstall
uninstall: tcs-helpers
.PHONY: stage
stage: tcs-helpers
.PHONY: deb
deb: tcs-helpers
.PHONY: rpm
rpm: tcs-helpers
.PHONY: packages
packages: tcs-helpers
.PHONY: portable-packages
portable-packages: tcs-helpers
.PHONY: lint-packages
lint-packages: tcs-helpers
.PHONY: links
links: tcs-helpers
.PHONY: unlinks
unlinks: tcs-helpers
.PHONY: check-stage
check-stage: tcs-helpers
.PHONY: check-installed
check-installed: tcs-helpers
.PHONY: publish-release
publish-release: tcs-helpers
endif

# Check code quality
#
# Every crate is linted with its tests, examples and benches as well as its
# library and programs: a warning in a test is a warning, and a check that
# looks only at what ships lets one sit until it is copied somewhere that
# does.
#
# With tcspecial built with no optional device type and with each one alone
# as well as with all of them: a gate that leaves a reference to a type's
# module outside it breaks only the builds without that type, which a
# workspace built with every type never makes. The types are what a build
# with the defaults says it contains, which is every type, so that the list
# is not written down a second time here; see "Which Node Types Are Built" in
# docs/design.rst. And with the visual window, test code that no default
# build has and so nothing else would ever build.
#
# And every configuration compared in its two spellings, which must say the
# same thing: a change made to one and not the other leaves both files valid,
# and an edit by hand is made to one file at a time. And the names held to
# what they say: operational code is built only from operational code, and
# categories.toml puts every directory in a category. And every function's
# header held to the TCS rule, by tcs-xtce's checker.
#
# And last, every test, which is the slowest step. A change
# that left a test failing while all of the above passed has been pushed,
# when an example was changed and a test elsewhere still expected the old
# one.
# The tests of the Python tools in tools/, such as ntss.py.
.PHONY: tools-test
tools-test:
	python3 -m unittest discover -s tools/tests

# The tests of what decides whether the tests on the kernel's dummy devices
# are run, and their tools installed: kernel-dummies in
# ~/.tcs/tcspecial/settings.yaml. make check runs them.
.PHONY: kernel-dummies-setting-test
kernel-dummies-setting-test:
	tests/kernel-dummies/kernel-dummies-setting-test

# The tests of the part of kernel-dummies-test that runs in the virtual
# machine, run here with stand-ins for what it runs, so that nothing is made;
# make check runs them.
.PHONY: kernel-dummies-guest-test
kernel-dummies-guest-test:
	tests/kernel-dummies/kernel-dummies-guest-test

# The test of how the kernel's build is named in the cache, so that two
# configurations never share one; make check runs it.
.PHONY: kernel-tree-test
kernel-tree-test:
	tests/kernel-dummies/kernel-tree-test

.PHONY: check
check:
	@$(MAKE) --no-print-directory rust-current
	@echo "Running cargo check..."
	cd $(RUST) && cargo check
	cd $(RUST) && cargo clippy --workspace --all-targets -- -D warnings
	cd $(RUST) && cargo clippy -p $(PROJECT_NAME) --no-default-features \
		-- -D warnings
	cd $(RUST) && for type in $$(cargo run -q -p $(PROJECT_NAME) \
			--bin $(PROJECT_NAME) -- --types | tr , ' '); do \
		echo "tcspecial with $$type alone"; \
		cargo clippy -q -p $(PROJECT_NAME) --no-default-features \
			--features $$type \
			-- -D warnings || exit 1; \
	done
	cd $(RUST) && cargo clippy -p $(PROJECT_NAME) --features visual \
		--all-targets -- -D warnings
	cd $(RUST) && cargo test -q -p $(PROJECT_NAME) --features visual \
		--lib visual
	cd $(RUST) && cargo test -q -p $(PROJECT_NAME) --features visual \
		--test visual
	cd $(RUST) && cargo fmt -- --check
	$(MAKE) --no-print-directory comparespellings
	$(MAKE) --no-print-directory tools-test
	$(MAKE) --no-print-directory kernel-dummies-setting-test
	$(MAKE) --no-print-directory kernel-dummies-guest-test
	$(MAKE) --no-print-directory kernel-tree-test
	$(MAKE) --no-print-directory xtce-check
	$(MAKE) --no-print-directory wasm-check
	$(MAKE) --no-print-directory operational-names
	$(MAKE) --no-print-directory release-set
	$(MAKE) --no-print-directory generated-check
	$(MAKE) --no-print-directory crates-used-check
	$(MAKE) --no-print-directory doc-headers
	$(MAKE) --no-print-directory embedded-docs-check
	$(MAKE) --no-print-directory html-check
	$(MAKE) --no-print-directory -C container check
	$(MAKE) --no-print-directory memory-check
	cd $(RUST) && cargo test -q

# What tcswebasm builds for a web page, checked as it builds it: the
# simulator, the ground station and the two examples' programs, and
# tcspecial with the node types the page's examples use. A call into a
# Linux-only module from code every platform builds is found here when it is
# made: tcs-sim's build for a page was once broken that way for two days
# before tcswebasm was next built. tcs-sim's Linux-only modules each have a
# stand-in elsewhere (tcs-sim/src/node/device/absent.rs) for this reason.
#
# It needs nightly Rust with rust-src and the wasm32 target, as tcswebasm
# does. Where they are missing it says so and passes, so that make check
# runs on a machine without them; the warning says what to install.
WASM_TARGET := wasm32-unknown-unknown
WASM_FLAGS := -C target-feature=+atomics,+bulk-memory,+mutable-globals \
	-D warnings
WASM_CHECK := cargo +nightly check -q --target $(WASM_TARGET) \
	-Z build-std=std,panic_abort --target-dir target/wasm-check
# What tcswebasm's Cargo.toml takes from this tree: tcspecial's node types,
# and the other crates. make wasm-crates holds these to that file.
WASM_TCSPECIAL_FEATURES := gpio_in,gpio_out,gpio_inout,i2c_tmass,spi_tmass
WASM_CRATES := tcsos tcs-sim tcs-moc lander-example beacon_example
# tcswebasm, a checkout of https://github.com/vomlehn/tcswebasm, beside this
# one unless TCSWEBASM names another.
TCSWEBASM ?= $(BESIDE)/tcswebasm

# The lists above, compared with tcswebasm's Cargo.toml, so that a crate or a
# node type the page gains is checked here too. Where there is no tcswebasm
# checkout it says so and passes.
#
# tcswebasm names the main checkout's crates, so it is the main checkout's
# path they are looked for under, in a worktree as well: with the
# worktree's, none was found, and every one was said to be missing.
.PHONY: wasm-crates
wasm-crates:
	@if [ ! -f $(TCSWEBASM)/Cargo.toml ]; then \
		echo "wasm-crates: SKIPPED: no tcswebasm checkout at" \
			"$(TCSWEBASM) to compare WASM_CRATES and" \
			"WASM_TCSPECIAL_FEATURES with"; \
		exit 0; \
	fi; \
	bin/compare-wasm-crates $(TCSWEBASM)/Cargo.toml $(BESIDE_MAIN) \
		$(WASM_TCSPECIAL_FEATURES) $(WASM_CRATES) && \
	echo "wasm-crates: the lists agree with $(TCSWEBASM)/Cargo.toml"

# What tcspecial maps, held to the baselines under baselines/memory/: see
# docs/tcs-memory.rst. tcs-memory starts the release tcspecial on each
# configuration, asks it QUERY_THREADS and stops it; a figure grown past its
# baseline by more than 2% or 32 KiB is warned of, with what to do. A warning
# only: make check goes on, since growth may be meant, and is accepted by
# make memory-baseline and a commit. Release builds only, since no vehicle
# flies a debug one. The configurations are those a tcsmoc station can
# match, which answer over UDP rather than to Yamcs and have no device
# tcs-sim must make; MEMORY_YAMCS's are measured through Yamcs instead.
MEMORY_CONFIGURATIONS := examples/ping/ping.ytcs
MEMORY_YAMCS := examples/memusage/memusage.ytcs
TCS_MEMORY = $(RELEASE_DIR)/tcs-memory
# Where the answers memusage.py saves through Yamcs go, one per instance,
# each written over by the next.
MEMORY_SAVED ?= /tmp/tcs-memory

.PHONY: memory-built
memory-built:
	cd $(RUST) && cargo build -q --release --bin tcspecial --bin segsend \
		--bin tcsload \
		--bin tcs-memory

.PHONY: memory-check
memory-check: memory-built
	-$(TCS_MEMORY) check $(MEMORY_CONFIGURATIONS)

# Measures again and writes the baselines, printing the git commands that
# commit and push them: a baseline holds nobody's build to it until then.
.PHONY: memory-baseline
memory-baseline: memory-built
	$(TCS_MEMORY) accept $(MEMORY_CONFIGURATIONS)

# The same for MEMORY_YAMCS, through Yamcs (fetched the first time, as the
# Yamcs examples fetch it): memusage.py runs each and saves its answer, which
# tcs-memory reads. Not part of make check, which does not start Yamcs.
.PHONY: memory-saved
memory-saved: memory-built
	python3 examples/memusage/memusage.py --polls 1 --no-memlock \
		--tcspecial $(RELEASE_DIR)/tcspecial --save $(MEMORY_SAVED) \
		$(MEMORY_YAMCS) > /dev/null

# Each answer is saved under its Yamcs instance's name, which memusage.py
# makes from the configuration's with each hyphen an underscore.
.PHONY: memory-check-yamcs
memory-check-yamcs: memory-saved
	-for c in $(MEMORY_YAMCS); do \
		i=$$(basename $$c .ytcs | tr - _); \
		$(TCS_MEMORY) check --answer $(MEMORY_SAVED)/$$i.json $$c; \
	done

.PHONY: memory-baseline-yamcs
memory-baseline-yamcs: memory-saved
	for c in $(MEMORY_YAMCS); do \
		i=$$(basename $$c .ytcs | tr - _); \
		$(TCS_MEMORY) accept --answer $(MEMORY_SAVED)/$$i.json $$c \
			|| exit 1; \
	done

.PHONY: wasm-check
wasm-check: wasm-crates
	@if ! rustup +nightly target list --installed 2>/dev/null \
			| grep -qx $(WASM_TARGET) \
		|| ! rustup +nightly component list --installed 2>/dev/null \
			| grep -q '^rust-src'; then \
		echo "wasm-check: SKIPPED: the web page's build is not" \
			"checked; install it with: rustup toolchain install" \
			"nightly --component rust-src --target $(WASM_TARGET)"; \
		exit 0; \
	fi; \
	echo "Checking what tcswebasm builds, for $(WASM_TARGET)..."; \
	cd $(RUST) && export TIMER_RESOLUTION=1 RUSTFLAGS='$(WASM_FLAGS)' && \
	$(WASM_CHECK) $(addprefix -p ,$(WASM_CRATES)) && \
	$(WASM_CHECK) -p $(PROJECT_NAME) --no-default-features \
		--features $(WASM_TCSPECIAL_FEATURES)

# The F´ bridge, which F´'s own tools build rather than cargo: see
# fprime/Makefile, which says where it looks for F´ and how to say
# otherwise. Whatever is given here -- FPRIME_SCRATCH, FPRIME_FRAMEWORK,
# FPRIME_VENV, FPRIME_CONFIG -- is passed on.
.PHONY: fprime-build
fprime-build:
	$(MAKE) -C fprime build

# Build the bridge and run its test: tcs-sim simulating the fprime
# example's devices, tcspecial flying it, and F´'s ground system commanding
# the bridge in an F´ deployment and reading its channels, holding the ports'
# lock while it runs. tcs-sim's window opens for the length of the test.
.PHONY: fprime-test
fprime-test:
	$(MAKE) -C fprime test

# Where simulated-devices-test keeps what a run leaves, emptied at the start of
# each.
SIMULATED_DEVICES_RUN = $(CURDIR)/tests/simulated-devices/run

# Run tcspecial against tcs-sim with a device of each type tcs-sim simulates,
# and check that each one's data reaches the ground: see
# tests/simulated-devices/simulated-devices-test. CAN and GPIO are tested only
# where a virtual CAN bus or a gpio-sim chip is already there. tcs-sim's window
# opens for the length of the test.
.PHONY: simulated-devices-test
simulated-devices-test:
	cd $(RUST) && cargo build --bin tcspecial --bin tcsload --bin tcs-sim \
		--bin tcs-verify
	flock $(TCS_PORTS_LOCK) \
		$(CURDIR)/tests/simulated-devices/simulated-devices-test \
		$(CURDIR) $(SIMULATED_DEVICES_RUN)

# cFS itself, with SBN v7.0.1 and its UDP module, built with cFS's own tools
# from a cFS checkout and an SBN checkout into a scratch directory: see
# cfs/Makefile, which says where it looks for each and how to say
# otherwise. Whatever is given here -- CFS_PRISTINE, SBN_SRC, CFS_SCRATCH,
# CFS_CONFIG -- is passed on.
.PHONY: cfs-build
cfs-build:
	$(MAKE) -C cfs build

# Build cFS and fly the cfs example against it: the test that the wire
# format tcspecial speaks is SBN's and not only ours. tcspecial is peered
# with cFS's SBN, and the test commands it through CI_LAB and reads it
# through TO_LAB, holding the ports' lock while it runs.
.PHONY: cfs-test
cfs-test:
	$(MAKE) -C cfs test

# Fly tcspecial against the kernel's dummy devices for a CAN bus, a GPIO chip
# and an IIO sensor, playing each device's far end through the kernel: see
# tcspecial/tests/kernel-dummies.rs. Plain cargo test leaves these tests out,
# since their devices need root to make. This builds them, then boots a
# kernel in a throwaway virtual machine (virtme-ng's vng), whose
# root makes the devices with tcs-helpers' mk-kernel-dummies, runs them, and
# removes the devices: see tests/kernel-dummies/kernel-dummies-test. Nothing
# asks for sudo, or changes this machine. A test whose device could not be
# made fails; LEFT_OUT, a comma-separated list of kinds (can, gpio, i2c, iio),
# lets those this kernel cannot make pass instead, as LEFT_OUT=iio for a
# distribution kernel built without the IIO dummy's buffer. The tests bind
# no fixed port, so they take no lock.
#
# The kernel booted is one of our own, built once by kernel-dummies-kernel
# below; KERNEL=host boots this machine's own instead, on which the IIO test
# cannot pass where it is a stock distribution kernel, and which Ubuntu
# installs readable by root alone.
#
# Ours is a recent long-term kernel from kernel.org. The SHA-256 is of
# linux-VERSION.tar.xz, from kernel.org's sha256sums.asc, whose signature by
# its checksum autosigner, key B8868C80BA62A1FF FAF5FDA9 632D3A06589DA6B1,
# was checked when it was pinned: a download that differs is refused. To
# move to a newer kernel, change both together.
KERNEL_DUMMIES_VERSION := 6.18.67
KERNEL_DUMMIES_SHA256 := \
	5101aecb9198c8153f6915b5f5186333b8e5f01b7f19ae465f39c14dc3a0a54c
KERNEL_DUMMIES_CACHE ?= $(HOME)/.cache/tcspecial/kernel-dummies
# Named for what it is built from, by tests/kernel-dummies/kernel-tree, so
# that worktrees with different configurations do not replace each other's
# build. Asked quietly here, since every make reads this; where it cannot
# say, the kernel's targets alone fail, by kernel-dummies-unnamed below,
# which asks again aloud.
KERNEL_DUMMIES_TREE := $(shell tests/kernel-dummies/kernel-tree \
	$(KERNEL_DUMMIES_VERSION) $(KERNEL_DUMMIES_CACHE) 2> /dev/null)
ifeq ($(KERNEL_DUMMIES_TREE),)
KERNEL_DUMMIES_BUILD := kernel-dummies-unnamed
else
KERNEL_DUMMIES_BUILD := $(KERNEL_DUMMIES_TREE)/vmlinux
endif
LEFT_OUT ?=
KERNEL ?= built
ifeq ($(KERNEL),host)
KERNEL_DUMMIES_BOOT := host
KERNEL_DUMMIES_NEEDS :=
else ifeq ($(KERNEL),built)
KERNEL_DUMMIES_BOOT := $(KERNEL_DUMMIES_TREE)
KERNEL_DUMMIES_NEEDS := $(KERNEL_DUMMIES_BUILD)
else
$(error KERNEL is "$(KERNEL)", and is either built, the default, or host)
endif
.PHONY: kernel-dummies-test
kernel-dummies-test: tcs-helpers $(KERNEL_DUMMIES_NEEDS)
	cd $(RUST) && tests/kernel-dummies/kernel-dummies-test \
		$(TCS_HELPERS) $(KERNEL_DUMMIES_BOOT) '$(LEFT_OUT)'

# The kernel kernel-dummies-test boots, with what
# tests/kernel-dummies/kernel.config adds -- the IIO dummy's buffer above
# all, which stock distribution kernels leave out -- built by
# tests/kernel-dummies/build-kernel in ~/.cache/tcspecial, as the user, with
# no root. Built once, and again when the version, the configuration or the
# script changes, each in a directory of its own; it takes some minutes and
# some gigabytes each.
$(KERNEL_DUMMIES_TREE)/vmlinux: tests/kernel-dummies/kernel.config \
		tests/kernel-dummies/build-kernel tests/kernel-dummies/kernel-tree
	tests/kernel-dummies/build-kernel $(KERNEL_DUMMIES_VERSION) \
		$(KERNEL_DUMMIES_SHA256) $(KERNEL_DUMMIES_CACHE)

.PHONY: kernel-dummies-kernel
kernel-dummies-kernel: $(KERNEL_DUMMIES_BUILD)

# Where kernel-tree could not name the kernel's build, what needs the
# kernel needs this instead, which asks it again aloud, so that it says
# why, and fails.
.PHONY: kernel-dummies-unnamed
kernel-dummies-unnamed:
	tests/kernel-dummies/kernel-tree $(KERNEL_DUMMIES_VERSION) \
		$(KERNEL_DUMMIES_CACHE)

# Format code
.PHONY: format
format:
	cd $(RUST) && cargo fmt

# Create release build
.PHONY: release
release: test
	@echo "Creating release build..."
	cd $(RUST) && cargo build --release
	@echo "✓ Release binary: target/release/$(PROJECT_NAME)"

# Generate HTML files
.PHONY: docs
docs:
	make -C $(DOCS_DIR)

# Make the tcs-sim manual's screenshots, docs/shots/tcs-sim-*.png, again: its
# window, built by its own code on the thermostat example and drawn in memory
# by Slint's software renderer, so that no window opens and nothing is bound
# or sent. An ignored test, run alone because Slint takes one platform per
# process; never part of make test, make check or make html-check.
.PHONY: screenshots-tcs-sim
screenshots-tcs-sim:
	cd $(RUST) && cargo test -p tcs-sim --lib -- --ignored --exact \
		shots::screenshots

# Make the tcs-cfge manual's screenshots, docs/shots/tcs-cfge-*.png, again: its
# windows, opened by its own code on copies of the battery example, driven
# through the presses and callbacks a person's gestures reach, and drawn in
# memory by Slint's software renderer, so that no window opens and nothing
# under examples is written. An ignored test, run alone because Slint takes
# one platform per process; never part of make test, make check or make
# html-check, the fonts differing between machines.
.PHONY: screenshots-tcs-cfge
screenshots-tcs-cfge:
	cd $(RUST) && cargo test -p tcs-cfge --bin tcs-cfge -- --ignored \
		--exact shots::screenshots

# Make the tcs-moc manual's screenshots, docs/shots/tcs-moc-*.png, again: its
# windows, on the thermostat and ping examples, wired as it wires them, fed
# real beacons, command answers and data by a simulated vehicle on loopback
# ports of the test's own choosing, and drawn in memory by Slint's software
# renderer, so that no window opens and no other program's ports are
# touched. An ignored test, run alone because Slint takes one platform per
# thread and one event-loop queue per process; about two minutes, most of
# it the beacon indicator ageing. Never part of make test, make check or
# make html-check.
.PHONY: screenshots-tcs-moc
screenshots-tcs-moc:
	cd $(RUST) && cargo test -p tcs-moc --lib -- --ignored --exact \
		vehicle::screenshots::screenshots

# Xmas Lander's sounds as WAV files to listen to, in target/xmas-sounds:
# each clip, and a reindeer's whole crossing, its bells panned as it flies.
.PHONY: sounds-xmas
sounds-xmas:
	cd $(RUST) && cargo test -p tcs-sim --lib -- --ignored --exact \
		sound::tests::sounds_to_listen_to

# Make the lander design's screenshots, docs/shots/lander-*.png and
# xmas-lander-*.png, again:
# tcs-sim's lander pane and the lander example's Rust ground station's
# window, each built by its own code and drawn in memory by Slint's software
# renderer, the lander example's lander flown against its own physical model
# (see tcs-sim's lander_flight), so that no window opens and no world runs.
# Three ignored tests, each run alone because Slint takes one platform per
# process; never part of make test, make check or make html-check.
.PHONY: screenshots-lander
screenshots-lander:
	cd $(RUST) && cargo test -p tcs-sim --lib -- --ignored --exact \
		shots::lander_screenshots
	cd $(RUST) && cargo test -p tcs-sim --lib -- --ignored --exact \
		shots::xmas_lander_screenshots
	cd $(RUST) && cargo test -p lander-example --lib -- --ignored \
		--exact window::shots::screenshots

# Print every example's configuration to a PDF beside it,
# examples/NAME/NAME.pdf: every page, the top page and each subdiagram's, as
# tcs-cfge's File > Print prints them, by tcs-cfge --print, which draws in
# memory with Slint's software renderer and the panes divided as they are
# until somebody moves them, so that no window opens and nothing but the PDFs
# is written. An example is a directory with a configuration of its own name,
# printed with its simulator file where it has one. Each PDF records a digest
# of the files it was printed from -- the configuration in both spellings,
# each file it includes, the simulator file -- and only one whose files have
# changed since is printed again, so that the fonts of the machine running
# this change no picture that is current. A test in tcs-cfge fails while any
# example's PDF is out of date, saying to run this.
.PHONY: example-pdfs
example-pdfs:
	cd $(RUST) && cargo build -q --bin tcs-cfge
	cd $(RUST) && for top in $$(git ls-files 'examples/*/*.ytcs'); do \
		dir=$${top%/*}; name=$${dir##*/}; \
		[ "$$top" = "$$dir/$$name.ytcs" ] || continue; \
		sim=$$dir/$$name-sim.yaml; [ -e "$$sim" ] || sim=; \
		flag=; case " $(PROVISIONAL_EXAMPLES) " in \
		*" $$name "*) flag=--provisional-physical ;; esac; \
		cargo run -q --bin tcs-cfge -- $$flag \
			--print "$$dir/$$name.pdf" --if-changed "$$top" $$sim \
			|| exit 1; \
	done

# Make every manual's screenshots again, one program after another, each in
# a process of its own; the pages that show them are made again by the
# pre-commit hook when they are committed.
.PHONY: screenshots
screenshots: screenshots-tcs-cfge screenshots-tcs-moc screenshots-tcs-sim \
	screenshots-lander

# Every directory whose HTML pages are made from its markdown or
# reStructuredText and committed beside it, which make in each builds.
HTML_DIRS = . $(DOCS_DIR) examples examples/echo-callbacks examples/echo-tree \
	tcsmoc tcsmoc-c tcsprotocol container python \
	tcsos tcsapp tcsverify tcs-diagram tcs-ui tcs-ui/python tcs-verify \
	tcs-conflict tcs-cfge tcs-moc tcs-sim

# The top page, index.html, made from README.md: what the project's site
# gives at its top, which GitHub Pages serves from this directory. Here the
# html target makes only this page, each directory's Makefile making its
# own, since html-pages check makes a directory's pages with its html
# target, and this Makefile's default target builds everything.
.PHONY: html
html: index.html

index.html: README.md $(PANDOC_HEAD)
	$(call pandoc_page,tcspecial)

# Fail where a committed page has fallen behind its source, naming it, having
# made every page again in place: tcs-helpers' html-pages check, which also
# compares the figures a page is drawn from.
.PHONY: html-check
html-check: tcs-helpers
	"$(TCS_HELPERS)/bin/html-pages" check $(HTML_DIRS)
	$(MAKE) --no-print-directory link-check

# Fail where a link in the docs pages leads to no file, or to no anchor in
# one: manual.html links the other TCS projects' documents, in their
# checkouts beside this one, which are checked when they are there.
.PHONY: link-check
link-check:
	python3 $(DOCS_DIR)/check_links.py $(DOCS_DIR)/*.html

# Have git run tcs-helpers' pre-commit hook in this checkout, which remakes
# the page of each document a commit changes and adds it to the commit.
.PHONY: hooks
hooks: tcs-helpers
	git config core.hooksPath "$(TCS_HELPERS)/githooks"

# What make does of make hooks: the same where the tcs-helpers checkout is
# there and new enough, and only a note where it is not, so that building
# never needs it.
.PHONY: hooks-if-there
hooks-if-there:
	@if "$(TCS_HELPERS)/bin/tcs-helpers" --require \
	        $(TCS_HELPERS_REQUIRED) > /dev/null 2>&1; then \
	    git config core.hooksPath "$(TCS_HELPERS)/githooks"; \
	else \
	    echo "note: no tcs-helpers $(TCS_HELPERS_REQUIRED) at" \
	        "$(TCS_HELPERS), so no pre-commit hook: see make hooks"; \
	fi
