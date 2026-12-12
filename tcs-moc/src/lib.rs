//! TCSpecial Mission Operations Center (tcs-moc)
//!
//! A GUI application for testing and visualizing tcspecial operation.

use slint::{LogicalSize, Model, SharedString, VecModel};
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;
use tcsos::env;
use tcsos::process::{exit, Child, Command};
use tcsos::sync::{Arc, Mutex};
use tcsos::thread;
use tcsos::time::Duration;

use tcs_verify::startup::Startup;
use tcsprotocol::config::device_path_from_args;
use tcsprotocol::{Edge, NO_TRANSFER_TIME};

use crate::oc_link::Arrivals;

slint::include_modules!();

mod beacon_receive;
mod ci_link;
mod config;
mod oc_link;
mod plot;
// Relays for a ground with no link of its own to simulate a delay or bit
// errors in: the tcs-relay program. See relay.
pub mod relay;
mod vehicle;

/// What the window's status line says about the link to the command
/// interpreter.
///
/// `ui/main.slint` compares the status against "Connected" to choose the
/// colour it is shown in, and defaults it to "Disconnected"; these are the
/// same strings, named here so the two files can be checked against each
/// other.
pub(crate) const CONNECTED_STATUS: &str = "Connected";
pub(crate) const DISCONNECTED_STATUS: &str = "Disconnected";
pub(crate) const ERROR_STATUS: &str = "Error";

/// The programs the MOC starts.
///
/// Each takes its tcspecial configuration file as an argument, as the MOC does,
/// so the MOC passes on the file it was given. It used to set each child's own
/// environment variable instead; an argument says the same thing without a
/// name that reaches further than intended, and all three programs now read
/// their file the same way.
///
/// The simulator file is not passed on: each finds it as the MOC does, from
/// `DEVICE_SIM_YAML`, inherited from the MOC's environment like any other
/// variable, or beside the configuration, and so is looking at the file the
/// MOC was pointed at -- and reads the run's simulation mode there, as the
/// MOC does. See `tcsprotocol::simulate::run_for`.
const CHILDREN: [&str; 2] = ["tcspecial", "tcs-sim"];
/// What one column of the grid takes, and the height of everything above and
/// below the grid.
///
/// The sizes the window is built from, as the markup reports them.
///
/// Asked for rather than declared here as well. `ui/main.slint` lays out a
/// panel of its own and hands over what it came to, and states the gap between
/// panels and what the window spends around the grid. This module does
/// arithmetic on those four and keeps no copy of them.
///
/// It kept copies until recently, and every one of them was wrong: a panel was
/// called 180 tall where its rows want 162 and 256 wide where they take 255,
/// and the margin round the grid was called 30 where it is 36 -- and the gaps
/// between columns were left out of the window's width altogether, so a
/// three-column grid stood twenty-six pixels wider than the area it scrolled
/// in and the rightmost column was cut off.
///
/// What is measured and what is merely stated differs between them, and the
/// markup says which: a panel is measured, the chrome cannot be.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sizes {
    panel_width: f32,
    panel_height: f32,
    grid_spacing: f32,
    chrome_width: f32,
    chrome_height: f32,
}

impl Sizes {
    /// What the window says about itself.
    ///
    /// Read before the window is sized, which works because a preferred size
    /// is a layout question: what a panel wants is known without laying the
    /// window out, where what it got is not. Also tells the window the
    /// panel size, which it lays the grid out by.
    ///
    /// # Arguments
    ///
    /// * `ui` - The window, which reports its own spacing and chrome.
    ///
    /// # Returns
    ///
    /// The panel size, the grid's spacing and the window's chrome.
    ///
    /// # Panics
    ///
    /// If the window a panel is measured in cannot be made.
    fn of(ui: &MainWindow) -> Self {
        // A panel's size comes from a window of its own -- see PanelProbe in
        // ui/main.slint -- built, read and dropped here and never shown. The
        // rest comes from the real window, which knows its own padding.
        let probe = PanelProbe::new().expect("a window to measure a panel in");
        let sizes = Self {
            panel_width: probe.get_panel_width(),
            panel_height: probe.get_panel_height(),
            grid_spacing: ui.get_grid_spacing(),
            chrome_width: ui.get_chrome_width(),
            chrome_height: ui.get_chrome_height(),
        };

        // What the window lays the grid out by, so the cells are the size the
        // measurement says.
        ui.set_panel_width(sizes.panel_width);
        ui.set_panel_height(sizes.panel_height);
        sizes
    }

    /// Measure a panel and tell the window what it came to.
    ///
    /// Every window needs this before it lays anything out: the grid's cells
    /// are the panel size, so one that was never told comes up with cells of
    /// nought and builds no panels at all.
    fn settle(ui: &MainWindow) -> Self {
        Self::of(ui)
    }

    /// The sizes the shipped window reports, for tests with no window to ask.
    ///
    /// The shape rule does not depend on what a panel comes to, so a test of
    /// that rule needs numbers rather than the numbers.
    /// `the_markup_reports_the_sizes_the_tests_assume` keeps these from
    /// drifting away from the markup they were read off.
    ///
    /// # Returns
    ///
    /// The sizes the shipped markup reports.
    #[cfg(test)]
    fn for_tests() -> Self {
        Self {
            panel_width: 307.0,
            panel_height: 178.0,
            grid_spacing: 10.0,
            chrome_width: 36.0,
            chrome_height: 502.0,
        }
    }

    /// How wide a window holding `columns` columns of panels is, gaps and all.
    ///
    /// # Arguments
    ///
    /// * `columns` - How many columns of panels; none is taken as one.
    ///
    /// # Returns
    ///
    /// The window's width, in logical pixels.
    fn width_for_columns(&self, columns: usize) -> f32 {
        let columns = columns.max(1);
        columns as f32 * self.panel_width
            + (columns - 1) as f32 * self.grid_spacing
            + self.chrome_width
    }
}

/// How many rows of panels the window looks ahead for.
///
/// Asked for rather than worked out: a window with room for only the rows a
/// particular tcspecial configuration happens to have is one that has to be
/// resized before a larger file can be watched, and three rows is the room that
/// was wanted. It is not a floor, though -- see `rows_of_room`.
const MIN_PANEL_ROWS: usize = 3;

/// How many rows of panels the window opens with room for.
///
/// Never fewer than the grid has, so that nothing is cut off; never more than
/// [`MIN_PANEL_ROWS`], which is as far ahead as the window looks; and never
/// more rows than there are panels to put in them, so a file of one or two
/// handlers opens only as tall as those need rather than keeping room it
/// could not fill.
fn rows_of_room(rows: usize, panels: usize) -> usize {
    rows.max(MIN_PANEL_ROWS.min(panels.max(1)))
}

/// How tall a window with room for `rows` rows of panels is.
///
/// One row of them is the window's `min-height`, the least it is ever opened
/// at; `rows_of_room` says how many rows a particular tcspecial configuration
/// opens with.
///
/// # Arguments
///
/// * `sizes` - What the window says a panel, a gap and its chrome come to.
/// * `rows`  - How many rows of panels; none is taken as one.
///
/// # Returns
///
/// The window's height, in logical pixels.
fn height_for_rows(sizes: &Sizes, rows: usize) -> f32 {
    let rows = rows.max(1);
    rows as f32 * sizes.panel_height
        + (rows - 1) as f32 * sizes.grid_spacing
        + sizes.chrome_height
}

/// The size the window opens at for a grid of `shape` holding `panels`.
///
/// # Arguments
///
/// * `sizes`  - What the window says a panel, a gap and its chrome come to.
/// * `shape`  - The grid the panels are laid out in.
/// * `panels` - How many panels there are.
///
/// # Returns
///
/// The grid's width, and the height of the rows `rows_of_room` keeps room
/// for.
fn window_size(sizes: &Sizes, shape: &GridShape, panels: usize) -> LogicalSize {
    LogicalSize::new(
        shape.width,
        height_for_rows(sizes, rows_of_room(shape.rows, panels)),
    )
}

/// The narrowest the window may open, matching `min-width` in the window
/// itself.
///
/// What this is for has changed. The command interpreter's controls used to
/// be a row that stopped fitting below 640; stacked in their box they want
/// far less than that, and what the floor holds up instead is the shape of
/// the grid, which cannot be separated from it: four handlers in two columns
/// stand 680 tall, and a window that may be narrower than that is taller
/// than wide, which puts the shape out of the running altogether --
/// `grid_shape` does not consider such shapes at all, so four panels would
/// open in a 3x2 grid with two cells empty. At 700 every panel count keeps the
/// shape it has. (Two panels used to be the other half of this argument: they
/// stacked, and a narrower window would have put them side by side. They are
/// side by side at any width now -- a grid is never taller in panels than it is
/// wide -- so the four-panel case is what the floor holds up.) Anything that
/// changes the panel or chrome heights has to be weighed the same way, against
/// `the_shipped_device_config_opens_a_nearly_square_window`.
const CONTROLS_WIDTH: f32 = 700.0;

/// The least the window is ever opened at, across.
///
/// Two halves of one floor. [`CONTROLS_WIDTH`] is what the command
/// interpreter's own controls need; the other half is the shape of the grid,
/// which must be wider than it is tall while it fits two rows -- panels read
/// across the window, and a window taller than wide invites a column of them.
///
/// Written as that rule rather than as the number it comes to, so that a
/// panel which grows widens the window instead of breaking the rule. The line
/// saying what the ground itself received took two rows from 680 to 716, and
/// a floor fixed at 700 would have left the shipped four-panel set taller
/// than wide.
fn min_window_width(sizes: &Sizes) -> f32 {
    CONTROLS_WIDTH.max(height_for_rows(sizes, 2))
}

/// How the grid of data handler panels is shaped, and the window size that
/// shape asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GridShape {
    columns: usize,
    rows: usize,
    width: f32,
    height: f32,
}

/// The most panels tcs-moc puts in a row.
///
/// Three of them is 960 pixels of panel, which is a window most screens have
/// the width for and a row an eye can take in at once. A fourth column would
/// widen the window past 1280 before the grid had earned it.
const MAX_COLUMNS: usize = 3;

/// How many columns `panels` handlers are laid out in.
///
/// A row is filled before another is started under it, up to [`MAX_COLUMNS`]
/// across. The window works the same count back out of the width it was
/// given, so that resizing reflows the grid; see `columns` in
/// `ui/main.slint`.
fn columns_for(panels: usize) -> usize {
    panels.clamp(1, MAX_COLUMNS)
}

/// Choose the grid shape for `panels` data handlers.
///
/// A row is filled before another is started under it, up to [`MAX_COLUMNS`]
/// across. So the shape is settled by the count alone: three panels go in one
/// row of three, four in a row of three and a row of one.
///
/// This replaced a rule that chose the shape nearest square among those at
/// least as wide as they were tall. That rule read well and laid the panels
/// out badly: two panels came out as one column of two, because a 700x680
/// window is squarer than a 700x508 one, so the set the Makefile runs went
/// down the window instead of across it. Squareness was never the thing
/// wanted -- it was a proxy for a window that fits a screen, and a column
/// count says that directly.
///
/// The window is no longer always wider than it is tall: ten panels or more
/// are four rows of a three-wide grid, which is taller than 960. They scroll,
/// as too many panels always have.
///
/// # Arguments
///
/// * `sizes`  - What the window says a panel, a gap and its chrome come to.
/// * `panels` - How many data handler panels there are; none is taken as
///              one.
///
/// # Returns
///
/// The grid's columns and rows, and the window size they ask for.
fn grid_shape(sizes: &Sizes, panels: usize) -> GridShape {
    // An empty configuration still has to produce a window.
    let panels = panels.max(1);
    let columns = columns_for(panels);
    let rows = panels.div_ceil(columns);

    GridShape {
        columns,
        rows,
        // The floor is a floor rather than the width of one column:
        // what the command interpreter's controls need is wider than a single
        // panel, so one and two panels both open at it.
        //
        // The chrome and the column gaps are both in it: the grid sits in a
        // scrolling area with padding of its own and keeps a gap between one
        // panel and the next, and a window as wide as its panels alone put the
        // last column's buttons over the edge -- thirty pixels for the padding
        // that was allowed for, and twenty more for two gaps that were not.
        width: sizes
            .width_for_columns(columns)
            .max(min_window_width(sizes)),
        height: height_for_rows(sizes, rows),
    }
}

/// Says what was found as tcs-moc started, in the start-up window, and
/// waits for it to be closed: see [`tcs_ui::startup::present`].
///
/// The window is closed by a stop as the MOC's other windows are: otherwise
/// a stop that came while it was being read closed the others and left this
/// one, and the MOC, waiting.
///
/// # Arguments
///
/// * `startup` - What was found: each problem and remark, and whether any
///               of it stops tcs-moc.
fn present(startup: &Startup) {
    tcs_ui::startup::present("tcs-moc", startup, |window| {
        remember_to_close(window)
    });
}

/// Say what was found and stop, where any of it stops tcs-moc.
fn present_and_stop_if_fatal(startup: &Startup) {
    if startup.fatal() {
        stop(startup);
    }
}

/// Say what was found, and stop.
fn stop(startup: &Startup) -> ! {
    present(startup);
    exit(1);
}

/// A time as the window shows it, or the placeholder if there is none.
///
/// The same placeholder every other time in the window uses, so a reading
/// that has not happened looks the same wherever it is.
///
/// # Arguments
///
/// * `at` - The time, or `None` for a reading that has not happened.
///
/// # Returns
///
/// The time of day, or the placeholder.
pub(crate) fn shown_time(at: Option<tcsprotocol::Timestamp>) -> String {
    match at {
        Some(at) => at.time_of_day(),
        None => NO_TRANSFER_TIME.to_string(),
    }
}

/// Puts what the ground received into the panels.
///
/// What no command asked for: the listeners in [`oc_link`] put it where this
/// can pick it up, on the panel refresh timer. Read every pass rather than
/// taken, because it is the last thing that arrived rather than a queue of
/// events -- a panel shows the latest, as it does for the times beside it.
///
/// All three of a panel's readings of its device come from here, and that is
/// the point of them coming from one place: when the data arrived, what it
/// was, and how much of it there has been are one account, kept by the end
/// that received it.
///
/// # Arguments
///
/// * `dh_model` - The panels' model, one row per data handler.
/// * `arrivals` - What arrived last for each panel, by row; a row with
///                nothing yet is left alone.
fn show_arrivals(dh_model: &Rc<VecModel<DHInfo>>, arrivals: &Arrivals) {
    let Ok(slots) = arrivals.lock() else { return };

    for (row, arrival) in slots.iter().enumerate() {
        let Some(arrival) = arrival else { continue };

        let (time, data) = arrival.panel_lines();
        let packets = i32::try_from(arrival.packets).unwrap_or(i32::MAX);
        update_row(dh_model, row, |info| {
            info.oc_time = SharedString::from(time.clone());
            info.oc_data = SharedString::from(data.clone());
            info.members = SharedString::from(arrival.members.as_str());
            info.packets_recv = packets;
        });
    }
}

/// Changes one panel's contents, leaving the rest of it alone.
///
/// A Slint model row is a value rather than a place, so a field is changed by
/// reading the row, changing it, and putting it back.
///
/// # Arguments
///
/// * `model` - The panels' model.
/// * `row`   - The panel's row; one past the end changes nothing.
/// * `f`     - Changes the row's contents in place.
fn update_row(
    model: &Rc<VecModel<DHInfo>>,
    row: usize,
    f: impl FnOnce(&mut DHInfo),
) {
    if let Some(mut info) = model.row_data(row) {
        f(&mut info);
        model.set_row_data(row, info);
    }
}

/// The command that starts one of the MOC's children.
///
/// The child is told which tcspecial configuration to read, as an argument.
/// Tcs-moc builds its panels from that file, so a child reading a different one
/// would serve or simulate devices the panels do not describe -- handlers that
/// never connect, with nothing on screen to say why. An argument also beats
/// anything the child would have taken from the environment, so for the run of
/// a device set the MOC's own file is the one that counts.
///
/// The tcspecial configuration is the whole of what a child is told. Where
/// tcspecial takes commands and where it sends beacons are both in its own
/// configuration file, so neither is the MOC's to hand over -- which means the
/// MOC and a tcspecial it starts agree about the command address only by
/// reading the same default, and a tcspecial whose file moves it is one this
/// MOC will not reach. The exchange on connecting is what reports a mismatch of
/// configuration; an address is not part of it.
///
/// The command is built rather than run so that a test can read what a child
/// would be started with, without starting it. The children open windows and
/// bind fixed ports, so a test that spawned them would not be a test anyone
/// could run twice at once, or alongside a real session.
///
/// With the MOC's own simulation mode, so that the two cannot disagree in a
/// run the MOC started: see `tcsprotocol::simulate`.
///
/// Which program is run depends on where the MOC is. An installed MOC --
/// `/opt/tcs/bin/tcs-moc` -- runs the child installed beside it, from the same
/// install, so that a ground station with no source tree and no cargo can
/// start a vehicle; see [`child_program`]. One run out of a source tree runs
/// the child with `cargo run`, which builds it first, so that a child is never
/// a build older than the source the MOC was built from. See
/// [`installed_directory`].
///
/// # Arguments
///
/// * `name`        - The binary to run, `tcspecial` or `tcs-sim`.
/// * `device_path` - The tcspecial configuration the child is to read.
/// * `installed`   - The directory an installed MOC is in, or `None` for
///                   one run out of a source tree.
///
/// # Returns
///
/// The program in `installed`, or a `cargo run` of that binary where there is
/// no `installed`; not yet started.
///
/// # Errors
///
/// What [`child_program`] says, where an installed MOC's child is not beside
/// it.
fn child_command(
    name: &str,
    device_path: &str,
    installed: Option<&Path>,
) -> Result<Command, String> {
    let args = child_args(
        name,
        device_path,
        NO_MEMLOCK.get().copied().unwrap_or(false),
    );
    if let Some(program) = child_program(name, installed)? {
        let mut command = Command::new(program);
        command.args(&args);
        dies_with_the_moc(&mut command);
        return Ok(command);
    }
    let mut command = Command::new("cargo");
    command.args(["run", "--bin", name, "--"]).args(&args);
    dies_with_the_moc(&mut command);
    Ok(command)
}

/// Whether the MOC was given `--no-memlock`, which it passes on to the
/// tcspecial it starts: set once, as the MOC reads its command line.
static NO_MEMLOCK: tcsos::sync::OnceLock<bool> = tcsos::sync::OnceLock::new();

/// The arguments a child is started with. Not the simulation mode, which
/// the child reads from the simulator file it finds as the MOC found it.
///
/// # Arguments
///
/// * `name`        - The binary, `tcspecial` or `tcs-sim`.
/// * `device_path` - The tcspecial configuration it is to read.
/// * `no_memlock`  - Whether tcspecial is to run without locking its
///                   memory; tcs-sim locks nothing, and is not told.
///
/// # Returns
///
/// The arguments, the configuration last.
fn child_args(name: &str, device_path: &str, no_memlock: bool) -> Vec<String> {
    let mut args = Vec::new();
    if name == "tcspecial" {
        // Its startup summary and its log's chatter are for somebody
        // watching a vehicle start, and this window says what matters of
        // the start itself; what stops a start is said whatever this says.
        args.push("--quiet".to_string());
        if no_memlock {
            args.push("--no-memlock".to_string());
        }
    }
    if name == "tcs-sim" {
        // What tcs-sim finds as it starts is what this finds, by the same
        // tcs-verify, and this window says it: tcs-sim says it on stderr,
        // where this keeps it, and waits for nobody before it is ready.
        args.push(tcsmoc::simulator::NO_STARTUP_WINDOW.to_string());
        if tcsprotocol::node::physical::provisional::allowed() {
            args.push(
                tcsprotocol::node::physical::provisional::FLAG.to_string(),
            );
        }
    }
    args.push(device_path.to_string());
    args
}

/// Has the kernel stop a child when the MOC ends, however it ends.
///
/// Quit, the close box and a signal stop the children already, but a MOC
/// that ends without running that code -- killed with SIGKILL, or a panic on
/// a thread of its own -- left tcspecial and tcs-sim running, holding the
/// command ports, the beacon socket and every device's port, which the next
/// MOC on that configuration then failed to bind. The kernel's parent-death
/// signal stops them whatever happened to the MOC.
///
/// SIGTERM rather than SIGKILL, so that tcspecial ends as it ends when told
/// to by a person. It reaches the program itself under `cargo run` as well,
/// cargo replacing itself with the program it ran, and the signal surviving
/// that exec.
///
/// The signal is sent when the thread that started the child ends, not the
/// process: so children are started from the MOC's main thread, which lasts
/// as long as the MOC does. A MOC that ended between the fork and the prctl
/// would never send it, so the child checks that its parent is still the
/// MOC and does not start where it is not.
///
/// # Arguments
///
/// * `command` - The child's command, not yet started.
fn dies_with_the_moc(command: &mut Command) {
    tcsos::child::dies_with_parent(
        command,
        tcsos::child::Ending::Terminate,
        "the MOC that started it has already ended",
    );
}

/// Where an installed MOC's child is: beside the MOC.
///
/// An installed MOC never falls back to `cargo run`, or to a program of the
/// same name somewhere on `PATH`. A ground station with no cargo would be told
/// that cargo could not be started, which says nothing about what is wrong,
/// and a program found elsewhere would be one from another install, at
/// another version, serving a vehicle this MOC was not built to talk to. So
/// a child missing from the install is refused, by name, with where it was
/// looked for and which package puts it there.
///
/// # Arguments
///
/// * `name`      - The binary, `tcspecial` or `tcs-sim`.
/// * `installed` - The directory an installed MOC is in, or `None` for one
///                 run out of a source tree.
///
/// # Returns
///
/// The program's path, or `None` for a MOC run out of a source tree, which
/// runs its children with `cargo run`.
///
/// # Errors
///
/// A sentence saying which program is missing, the path it was looked for
/// at, and which package to install, where `installed` has no file `name`.
fn child_program(
    name: &str,
    installed: Option<&Path>,
) -> Result<Option<std::path::PathBuf>, String> {
    let Some(dir) = installed else {
        return Ok(None);
    };
    let program = dir.join(name);
    if tcsos::fs::is_file(&program) {
        return Ok(Some(program));
    }
    // The packages are cut by the Makefile's lists: tcspecial is the flight
    // package's, and tcs-sim is in tcspecial-test with tcs-moc itself.
    let package = if name == "tcs-sim" {
        "tcspecial-test"
    } else {
        "tcspecial"
    };
    Err(format!(
        "tcs-moc starts {name}, and there is no {name} beside it at {}: \
         install the {package} package, which puts it there",
        program.display()
    ))
}

/// The directory this MOC is installed in, or `None` where it was built and
/// is being run out of a source tree.
///
/// Told apart by what is beside the program rather than by anything in the
/// environment: cargo puts every program it builds in a profile directory
/// that holds its `deps`, and an install directory such as `/opt/tcs/bin`
/// has none. Out of a source tree the children are run with `cargo run`, as
/// they always were, because a `tcspecial` that happens to be beside a
/// freshly built MOC may be a build of older source.
///
/// # Returns
///
/// The directory the MOC's own executable is in, its links resolved, where
/// that has no `deps` beside the program; `None` otherwise, or where the
/// executable's path cannot be found.
fn installed_directory() -> Option<std::path::PathBuf> {
    let program = tcsos::fs::canonicalize(env::current_exe().ok()?).ok()?;
    let dir = program.parent()?;
    if tcsos::fs::is_dir(dir.join("deps")) {
        return None;
    }
    Some(dir.to_path_buf())
}

/// The most lines a child has said in its own name that are kept: the
/// last of them, which is where why it stopped is.
const SAID_KEPT: usize = 64;

/// What a child has said on stderr in its own name -- each line that
/// begins with its name and a colon, as tcs-sim and tcspecial say what is
/// wrong -- the last [`SAID_KEPT`] of them.
type Said = Arc<Mutex<VecDeque<String>>>;

/// Starts a child of the MOC's, tcs-sim or tcspecial, and keeps it: whether
/// it has ended, what it said, and stopping it.
struct ProcessManager {
    /// The child, once started; `None` before, and once killed.
    child: Arc<Mutex<Option<Child>>>,
    /// What it has said in its own name, kept for the MOC to say where it
    /// stops: a window of its own is not opened to say it -- see
    /// `tcsmoc::simulator::NO_STARTUP_WINDOW` -- so the MOC's says it.
    said: Said,
    /// The thread reading what it says, which ends at the end of it, when
    /// the child does: joined before what it kept is read, so that nothing
    /// said before the end is missed. `None` where nothing is read, in a
    /// web page.
    reading: Mutex<Option<thread::JoinHandle<()>>>,
}

impl ProcessManager {
    /// Makes a manager that has started nothing yet.
    ///
    /// # Returns
    ///
    /// The manager, with no child and no name.
    fn new() -> Self {
        Self {
            child: Arc::new(Mutex::new(None)),
            said: Arc::new(Mutex::new(VecDeque::with_capacity(SAID_KEPT))),
            reading: Mutex::new(None),
        }
    }

    /// What the child said in its own name, once it has ended: each line
    /// it said, up to the last [`SAID_KEPT`].
    ///
    /// Waits for the thread reading it to reach the end of what it said,
    /// which is there once the child has ended, so that its last words are
    /// not missed.
    ///
    /// # Returns
    ///
    /// The lines, oldest first; none where it said nothing in its own name,
    /// or nothing was read.
    fn said(&self) -> Vec<String> {
        let reading = self.reading.lock().ok().and_then(|mut r| r.take());
        if let Some(reading) = reading {
            let _ = reading.join();
        }
        self.said
            .lock()
            .map(|said| said.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Starts a child, and a thread that asks the MOC to stop when it ends.
    ///
    /// Asks rather than exits: a child that ends on its own -- a tcs-sim whose
    /// window was closed, a tcspecial that could not bind its ports -- left
    /// the other one running when this exited here, holding the ports the
    /// next MOC on that configuration then fails to bind. Asking is what a
    /// signal does, so the timer that notices a signal closes the windows,
    /// and the MOC then stops what it started, the one that ended included,
    /// and exits: see `stop_if_asked`.
    ///
    /// # Arguments
    ///
    /// * `name`        - The binary to start, `tcspecial` or `tcs-sim`.
    /// * `device_path` - The tcspecial configuration the child is to read.
    ///
    /// # Panics
    ///
    /// If the child cannot be started, or a lock on it is poisoned.
    fn start_child(&self, name: &str, device_path: &str) {
        let installed = installed_directory();
        let mut command =
            child_command(name, device_path, installed.as_deref())
                .unwrap_or_else(|e| panic!("{e}"));
        // What it says is read here, and passed on, so that what it says in
        // its own name can be said again where it stops: see `said`.
        #[cfg(not(target_arch = "wasm32"))]
        command.stderr(tcsos::process::Stdio::piped());
        #[allow(unused_mut)]
        let mut child = command
            .spawn()
            .unwrap_or_else(|e| panic!("Failed to start {name}: {e}"));
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(stderr) = child.stderr.take() {
            let said = self.said.clone();
            let prefix = format!("{name}: ");
            if let Ok(mut reading) = self.reading.lock() {
                *reading = Some(thread::spawn(move || {
                    keep_what_it_says(&prefix, stderr, &said)
                }));
            }
        }

        *self.child.lock().unwrap() = Some(child);

        let child_handle = self.child.clone();
        let name_clone = name.to_string();

        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_millis(100));
                let mut guard = child_handle.lock().unwrap();
                if let Some(ref mut child) = *guard {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            // A child that ended well ended because it was
                            // asked to; only one that failed has anything to
                            // say about why the MOC is stopping.
                            if !status.success() {
                                eprintln!("{name_clone} failed: {status}");
                            }
                            ask_to_stop();
                            break;
                        }
                        Ok(None) => {
                            // Still running
                        }
                        Err(e) => {
                            println!("Error waiting for {}: {}", name_clone, e);
                            ask_to_stop();
                            break;
                        }
                    }
                } else {
                    // Process handle was taken (killed), exit thread
                    break;
                }
            }
        });
    }

    /// Whether the child this started has ended. False where it started
    /// none.
    ///
    /// # Returns
    ///
    /// True if the child has exited, or asking whether it has failed;
    /// false while it runs, where none was started, or where the lock on it
    /// is poisoned.
    fn has_exited(&self) -> bool {
        match self.child.lock() {
            Ok(mut guard) => match guard.as_mut() {
                Some(child) => !matches!(child.try_wait(), Ok(None)),
                None => false,
            },
            Err(_) => false,
        }
    }

    /// Kills the child this started, if any, and waits for it to end.
    ///
    /// # Panics
    ///
    /// If the lock on the child is poisoned.
    fn kill(&self) {
        let mut guard = self.child.lock().unwrap();
        if let Some(ref mut child) = *guard {
            let _ = child.kill();
            let _ = child.wait();
        }
        *guard = None;
    }
}

/// Passes on what a child says on stderr, as it says it, and keeps the
/// lines it says in its own name: see [`Said`].
///
/// Ends at the end of what it says, which comes when it ends. Each line is
/// read into a buffer reused for the next, and each kept is a copy, the
/// oldest dropped once [`SAID_KEPT`] are: allocation on a thread beside the
/// event loop, in a tool and not in flight software, and bounded by what is
/// kept.
///
/// # Arguments
///
/// * `prefix` - How a line it says in its own name begins: its name, a
///              colon and a space.
/// * `from`   - What it says.
/// * `said`   - Where the lines kept go.
#[cfg(not(target_arch = "wasm32"))]
fn keep_what_it_says(prefix: &str, from: impl std::io::Read, said: &Said) {
    use std::io::BufRead;

    let mut from = std::io::BufReader::new(from);
    let mut line = Vec::new();
    loop {
        line.clear();
        match from.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&line);
        eprint!("{text}");
        let text = text.trim_end();
        if text.starts_with(prefix) {
            if let Ok(mut said) = said.lock() {
                if said.len() == SAID_KEPT {
                    said.pop_front();
                }
                said.push_back(text.to_string());
            }
        }
    }
}

/// What `--help` prints.
const USAGE: &str = "\
usage: tcs-moc [options] configuration

  configuration      the .ytcs or .xtcs file of the vehicle to command; the
                     simulator file DEVICE_SIM_YAML names, or else the one
                     beside it, NAME-sim.yaml, is read too
  --no-memlock       have the tcspecial it starts run without locking its
                     memory into RAM
  --provisional-physical
                     allow the simulator file's world to use the
                     experimental and provisional parts of the physical
                     model, which may change or become unsupported, and
                     have the tcs-sim it starts allow them too; read \"The
                     vehicle in its surroundings\" in
                     docs/tcs-sim-design.rst first
  -h, --help         print this, and exit

The simulation mode is the simulator file's, simulate: none, some or all in
its tcspecial section, which the tcspecial and tcs-sim it starts read too.
With no file, or none stated, the run is none, the flight setting.
";

/// Reads the tcspecial configuration from the command line and the
/// simulation mode from its simulator file, says what is wrong with the
/// configuration, and runs the window.
///
/// Exits with status 1 on a bad command line or a configuration that stops
/// the MOC.
pub fn main() {
    // How it is run, before anything is read or started: a flag it does
    // not know would otherwise be taken for the name of a configuration.
    if env::args()
        .skip(1)
        .any(|arg| arg == "-h" || arg == "--help")
    {
        print!("{USAGE}");
        return;
    }
    eprintln!("Tcs-moc running");
    // The person's theme, before a window is opened in it.
    tcs_ui::settings::load_or_exit("tcs-moc");

    // Read the device configuration before anything else, so a file the MOC
    // cannot read is reported before subprocesses are started and a window
    // appears. The window is built from what this file says: the number of
    // panels, the grid they sit in, and the size the window opens at all follow
    // from how many data handlers it describes. No variable of its own: the MOC
    // starts the other two and they inherit its environment, so a variable here
    // would name their file as well. The flag the mode was once given by
    // is refused: the mode is the simulator file's.
    let args: Vec<String> = env::args().collect();
    if let Err(e) = tcsprotocol::simulate::refuse_flag(&args) {
        eprintln!("tcs-moc: {e}");
        exit(1);
    }
    // Passed on to the tcspecial this starts, under any mode: a desk that
    // will not let tcspecial lock its memory runs it without the lock.
    let (no_memlock, args): (Vec<String>, Vec<String>) =
        args.into_iter().partition(|arg| arg == "--no-memlock");
    // Passed on to the tcs-sim this starts, which reads the world, and
    // allowed here, where the world is checked before it starts.
    let args = tcsprotocol::node::physical::provisional::take(args);
    let _ = NO_MEMLOCK.set(!no_memlock.is_empty());
    let device_path = match device_path_from_args(args.into_iter(), None) {
        Ok(device_path) => device_path,
        Err(e) => {
            eprintln!("{}", e);
            exit(1);
        }
    };

    // The run's simulator file and the mode it states, which the tcspecial
    // and tcs-sim this starts find and read the same way: see
    // `tcsprotocol::simulate`. Under the flight setting, which is what a run
    // without a simulator file gets, tcs-sim is not started at all.
    let run = match tcsprotocol::simulate::run_for(&device_path) {
        Ok(run) => run,
        Err(e) => {
            eprintln!("tcs-moc: {e}");
            exit(1);
        }
    };
    let mode = run.mode;
    eprintln!("simulation mode: {mode}");
    // Bit errors on the link, where the simulator file asks for them:
    // simulation done here, on the ground, and refused in a flight run.
    // See tcsmoc::loss.
    match tcsmoc::loss::arm_for(run.sim.as_deref(), mode) {
        Ok(Some(armed)) => eprintln!("{armed}"),
        Ok(None) => {}
        Err(e) => {
            eprintln!("tcs-moc: {e}");
            exit(1);
        }
    }

    // Everything wrong with the device set, in tcs-verify's words: every
    // problem at once, each with its file and line, which is what tcs-verify,
    // tcspecial, tcs-sim and tcs-cfge say about the same files. The simulator
    // file is read loosely, as it is below: what is wrong with it is said,
    // and costs the panels the simulator half of what they show.
    //
    // All of what this finds, and what the MOC finds for itself below, is
    // shown before the main window is -- and the window is not shown at all
    // where any of it stops the MOC.
    let sim_path = run.sim;
    let mut startup = Startup::default();
    startup.report_loosely(
        &tcsverify::verify(
            Path::new(&device_path),
            sim_path.as_deref().map(Path::new),
            tcsverify::Limits::EVERYTHING,
        ),
        // Where a set has no simulator file, the configuration itself is what
        // every problem is reported against: there is no second file for one
        // to belong to.
        Path::new(sim_path.as_deref().unwrap_or(&device_path)),
    );
    present_and_stop_if_fatal(&startup);

    vehicle::run(&device_path, sim_path.as_deref(), mode, startup);
}

/// Asks for this window to be put against one edge of the display.
///
/// Asked once the event loop is running, because that is when the window has
/// a size: before it is shown, what it reports is what was requested rather
/// than what it was given, and the bottom of the display is the display's
/// height less the window's.
///
/// A request, and not a thing to report on: see `tcsprotocol::display`.
///
/// # Arguments
///
/// * `ui`   - The window.
/// * `edge` - The display's edge to put it against.
fn ask_for_the_edge(ui: &MainWindow, edge: Edge) {
    let ui_weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        tcsos::time::Duration::ZERO,
        move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let window = ui.window();
            if let Some(y) = tcsprotocol::display::top_of(
                edge,
                tcsprotocol::screen_height(),
                window.size().height,
            ) {
                window.set_position(slint::PhysicalPosition::new(0, y));
            }
        },
    );
    // The timer fires once and is done; dropping it here would cancel it
    // before the loop had a chance to run it.
    std::mem::forget(timer);
}

/// How often the panels are repainted from what has arrived.
///
/// Nothing is sent to the spacecraft on this timer: what a panel shows is
/// what has arrived, which the ground has without asking anybody.
const PANEL_REFRESH_INTERVAL: Duration = Duration::from_millis(1000);

/// Which devices the operator has turned off, one flag per panel.
///
/// Set when Disable is pressed and cleared when Enable is, so it says
/// whether the operator's last word about that device was to stop it. What
/// reads it is the asking done when contact returns: a device somebody
/// stopped is not a device to go asking the spacecraft about.
pub type Declined = Arc<Mutex<Vec<bool>>>;

/// Closes the MOC's windows when its Quit button is pressed, which ends
/// the run: see [`close_windows`].
///
/// # Arguments
///
/// * `ui` - The window.
fn handle_quit(ui: &MainWindow) {
    ui.on_quit_clicked(close_windows);
}

/// Closes the MOC's other windows with the main one, when its close box is
/// pressed, which ends the run: see [`close_windows`].
///
/// # Arguments
///
/// * `ui` - The window.
fn handle_close(ui: &MainWindow) {
    ui.window().on_close_requested(|| {
        close_windows();
        slint::CloseRequestResponse::HideWindow
    });
}

/// What to do when tcspecial's beacons disagree with this MOC -- another
/// configuration than the one it read, the same one worked out otherwise,
/// or another interface: ask the operator whether to continue anyway.
///
/// Continue closes the question and leaves everything running; Quit closes
/// the windows, which ends the run as the Quit button does. Asked inside
/// the main window, in front of its panels, so it cannot be lost behind
/// them: see DiffersPanel in the markup. Asked from the beacon thread, so
/// the window is touched on the event loop.
///
/// # Returns
///
/// The question, to be asked with what differs.
fn ask_whether_to_continue() -> beacon_receive::Ask {
    Arc::new(move |heading: &'static str, why: String| {
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = main_window() else {
                return;
            };
            ui.set_differs_heading(SharedString::from(heading));
            ui.set_differs_message(SharedString::from(why));
            // The panels take no presses until it is answered: nothing is
            // commanded behind a question about whether to go on at all.
            ui.set_inert(true);
            ui.on_differs_continue_anyway(move || {
                if let Some(ui) = main_window() {
                    ui.set_differs_up(false);
                    ui.set_inert(false);
                }
            });
            ui.on_differs_quit(close_windows);
            ui.set_differs_up(true);
        });
    })
}

thread_local! {
    /// The main window, for a question to be asked in it, and to make it
    /// inert while it waits: see `ask_whether_to_continue`. Weak, so the
    /// window is not kept alive by being remembered. On the event loop's
    /// thread, which is the only one a window may be touched from.
    static MAIN_WINDOW: std::cell::RefCell<Option<slint::Weak<MainWindow>>> =
        const { std::cell::RefCell::new(None) };
}

/// Remember the main window, so a question can be asked in it. Called where
/// each run makes its window.
fn remember_main_window(ui: &MainWindow) {
    MAIN_WINDOW.with(|main| *main.borrow_mut() = Some(ui.as_weak()));
}

/// The main window, while it is there.
fn main_window() -> Option<MainWindow> {
    MAIN_WINDOW
        .with(|main| main.borrow().as_ref().and_then(|weak| weak.upgrade()))
}

thread_local! {
    /// What hides each of the MOC's windows, for [`close_windows`]: on the
    /// event loop's thread, which is the only one a window may be touched
    /// from.
    static WINDOWS: std::cell::RefCell<Vec<Box<dyn Fn()>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Remember a window, to be closed with the rest when the run ends: the
/// main window, the ping window and the plot window.
///
/// # Arguments
///
/// * `window` - The window. Remembered weakly, so that it is not kept alive
///              by being remembered.
fn remember_to_close<C: slint::ComponentHandle + 'static>(window: &C) {
    let weak = window.as_weak();
    WINDOWS.with(|windows| {
        windows.borrow_mut().push(Box::new(move || {
            if let Some(window) = weak.upgrade() {
                let _ = tcs_ui::windows::hide(&window);
            }
        }))
    });
}

/// Closes every window of the MOC's, which ends its run: once its event
/// loop has nothing to show, the MOC stops what it started, and exits --
/// see `vehicle::run`.
///
/// Stopped there rather than here, on the event loop: in a web page the
/// children's own windows are closed on this thread, so a child waited
/// for here would never end.
fn close_windows() {
    let windows = WINDOWS.with(|windows| windows.take());
    for hide in &windows {
        hide();
    }
}

/// Whether something has asked this MOC to stop.
static STOPPING: tcsos::sync::atomic::AtomicBool =
    tcsos::sync::atomic::AtomicBool::new(false);

/// Ask the kernel to tell us about an interrupt and a termination.
///
/// Quit and the close box stop what the MOC started; a signal did not, so a
/// MOC killed from a terminal or by a service manager left its tcspecial and
/// its tcs-sim running -- holding the command ports, the beacon socket and
/// every device's telemetry port, which is what the next MOC on that
/// configuration then fails to bind.
///
/// Both signals, because the two ways a program is stopped are a person at a
/// console and a service manager: one that answered only one of them would be
/// killed outright by the other.
///
/// A signal sets a flag and nothing else, which is the rule for a signal
/// handler. Killing the children and exiting are not things to do there --
/// `exit` runs whatever the process registered to run at exit, and a
/// window's event loop is not a thing to unwind from a handler -- so the
/// timer that repaints the panels notices within a second and does it from
/// the event loop.
pub(crate) fn listen_for_stop() {
    tcsos::signals::set_flag_on_stop(&STOPPING);
}

/// Whether something has asked this MOC to stop: once it has, nothing
/// more is shown, since a window shown then would be one no stop closes.
///
/// # Returns
///
/// Whether a signal, or a stop in a web page, has come.
pub(crate) fn stopping() -> bool {
    STOPPING.load(tcsos::sync::atomic::Ordering::Relaxed)
}

/// Ask the MOC to stop, as a signal does: see `stop_if_asked`.
fn ask_to_stop() {
    STOPPING.store(true, tcsos::sync::atomic::Ordering::Relaxed);
}

/// Closes the MOC's windows, which ends its run, if a signal has asked
/// for it.
///
/// Called from the timer that repaints the panels, which is the one thing
/// that keeps running on the event loop whatever else the window is doing. A
/// second is late enough to be unnoticed by a person and soon enough that
/// nothing else is waiting on the ports.
pub(crate) fn stop_if_asked() {
    if STOPPING.load(tcsos::sync::atomic::Ordering::Relaxed) {
        close_windows();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::ModelRc;

    /// What a child says in its own name is kept, the last [`SAID_KEPT`]
    /// lines of it and its last line though it has no end, and nothing
    /// else it says is.
    #[test]
    fn what_a_child_says_in_its_own_name_is_kept() {
        let mut text =
            String::from("   Compiling tcs-sim\ntcs-simulated: not this\n");
        for i in 0..SAID_KEPT + 3 {
            text.push_str(&format!("tcs-sim: line {i}\n"));
        }
        text.push_str("tcs-sim: the last, unended");
        let said: Said = Arc::new(Mutex::new(VecDeque::new()));
        keep_what_it_says("tcs-sim: ", text.as_bytes(), &said);
        let kept: Vec<String> =
            said.lock().expect("kept").iter().cloned().collect();
        assert_eq!(kept.len(), SAID_KEPT);
        assert_eq!(kept[0], "tcs-sim: line 4");
        assert_eq!(kept[SAID_KEPT - 1], "tcs-sim: the last, unended");
    }

    /// A child is sent SIGTERM when what started it ends, however it ends.
    /// The kernel sends it when the starting thread ends, so a thread that
    /// starts a child and returns stands in for a MOC killed outright.
    #[test]
    fn a_child_is_stopped_when_what_started_it_ends() {
        use tcsos::time::Instant;

        let mut child = thread::spawn(|| {
            let mut command = Command::new("sleep");
            command.arg("30");
            dies_with_the_moc(&mut command);
            command.spawn().expect("sleep starts")
        })
        .join()
        .expect("the starting thread ends");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = child.try_wait().expect("waited on") {
                assert_eq!(
                    tcsos::process::ended_by(&status),
                    Some(tcsos::signals::TERMINATE),
                    "{status}"
                );
                return;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the child outlived what started it");
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    use std::ffi::OsStr;
    use std::path::Path;
    use tcsprotocol::config::DEFAULT_DEVICE_CONFIG_PATH;

    /// A panel for a source called `name`, in row `row`.
    ///
    /// Made here rather than from a configuration, because these tests are
    /// about the window: where a panel lands, how wide it is, what text it
    /// shows. What a panel is made *of* is `vehicle::panels`' business and
    /// is tested there, against the shipped examples.
    ///
    /// # Arguments
    ///
    /// * `row`  - The panel's row, which is also its node id.
    /// * `name` - The source's name.
    ///
    /// # Returns
    ///
    /// The panel, with nothing yet received.
    fn a_panel(row: usize, name: &str) -> DHInfo {
        DHInfo {
            name: SharedString::from(name),
            role: SharedString::new(),
            dev_id: i32::try_from(row).unwrap_or(i32::MAX),
            config: SharedString::from(format!(
                "to gateway, at 127.0.0.1:{}",
                5100 + row
            )),
            packet_size: SharedString::from("2 bytes"),
            status: SharedString::from(crate::vehicle::UNKNOWN_STATUS),
            oc_time: SharedString::from(NO_TRANSFER_TIME),
            oc_data: SharedString::new(),
            packets_recv: 0,
            parameters: SharedString::from(format!("{name} (node id {row})")),
            settable: SharedString::new(),
            setting: SharedString::new(),
            inputs: SharedString::new(),
            members: SharedString::new(),
        }
    }

    /// Arguments as the program really receives them, the program's own name
    /// first.
    fn args(rest: &[&str]) -> std::vec::IntoIter<String> {
        let mut all = vec!["tcs-moc".to_string()];
        all.extend(rest.iter().map(|s| s.to_string()));
        all.into_iter()
    }

    /// The room the window opens with, which is a rule rather than a floor.
    ///
    /// Three rows are looked ahead for, so a file that grows a row can be
    /// watched without resizing the window; but a file with fewer panels than
    /// that opens only as tall as the panels it has, rather than with room
    /// below that nothing could fill. A grid taller than three rows is given
    /// all of them.
    #[test]
    fn the_window_keeps_room_for_the_rows_there_are_to_fill() {
        // One and two handlers: as tall as they need and no taller.
        assert_eq!(rows_of_room(1, 1), 1);
        assert_eq!(rows_of_room(2, 2), 2);

        // Three or more: three rows of room, whatever the grid came to.
        assert_eq!(rows_of_room(1, 3), 3);
        assert_eq!(rows_of_room(2, 4), 3);
        assert_eq!(rows_of_room(3, 9), 3);

        // And never fewer rows than the grid actually has.
        assert_eq!(rows_of_room(4, 16), 4);
        assert_eq!(rows_of_room(8, 64), 8);

        // An empty tcspecial configuration still opens a window.
        assert_eq!(rows_of_room(1, 0), 1);
    }

    /// Every panel, and each of the three rows of data it ends with, is
    /// inside the window the MOC opens for the shipped configuration.
    ///
    /// This is the test for the panels running off the bottom of the window,
    /// and it is also where `PANEL_HEIGHT` and `CHROME_HEIGHT` come from.
    /// They used to be estimates, and were 49 and 74 pixels short: each panel
    /// was given 210 of the 260 its contents take, the window was opened for
    /// a chrome of 272 that really wants 346, and what fell off the bottom
    /// was the last rows of the lowest panels -- the two sample lines and the
    /// byte counters, which is to say the data.
    ///
    /// The window is opened here as main() opens it, through Slint's testing
    /// backend: no display and no event loop, but a real layout with real
    /// font metrics, so what this measures is what the window does. A panel
    /// that is scrolled out of sight is not merely off-screen, it is never
    /// built, so the count of panels found is itself part of the check.
    /// Every panel of a row is the same width, whatever its device is.
    ///
    /// Measured, because it was not: the three texts of the sent line used to
    /// be behind `if triggered`, a layout whose children come and go is
    /// measured differently from one whose children are always there, and the
    /// two devices of set 2 came out 196 and 458 wide -- the triggered one
    /// taking every pixel of slack in the row. The widths are the one thing a
    /// panel's kind must not change.
    ///
    /// Not a test of its own: one test per binary may start the testing
    /// backend, and its windows belong to the thread that made them.
    fn every_panel_in_a_row_is_the_same_width() {
        use i_slint_backend_testing::ElementHandle;

        // A row of two and a row of three, which are the rows a window has:
        // the rule is about the width every panel of a row is given, so it
        // has to hold whatever the row holds.
        //
        // The panels need not differ in kind: a panel has one shape, there
        // being nothing in a node that adds a line to it.
        for (what, names) in [
            ("a row of two", vec!["k_1", "k_2"]),
            ("a row of three", vec!["k_1", "k_2", "zone_temp"]),
        ] {
            let rows: Vec<DHInfo> = names
                .iter()
                .enumerate()
                .map(|(row, name)| a_panel(row, name))
                .collect();
            let panels = rows.len();

            let ui = MainWindow::new().unwrap();

            let _ = Sizes::settle(&ui);
            ui.set_dh_model(ModelRc::from(Rc::new(VecModel::from(rows))));
            let sizes = Sizes::of(&ui);
            let shape = grid_shape(&sizes, panels);
            ui.window().set_size(window_size(&sizes, &shape, panels));
            ui.show().unwrap();

            let widths: Vec<f32> =
                ElementHandle::find_by_element_type_name(&ui, "DHPanel")
                    .map(|panel| panel.size().width)
                    .collect();
            assert_eq!(
                widths.len(),
                panels,
                "{what}: {} panels found",
                widths.len()
            );
            assert!(
                widths.iter().all(|w| *w == widths[0]),
                "{what}: the panels are {widths:?} wide"
            );
        }
    }

    /// The panels are laid out across the window before they are laid out
    /// down it.
    ///
    /// Measured in a real layout rather than read off the grid arithmetic,
    /// because the arithmetic was never the part that was wrong: the row and
    /// column each panel is given have always been row-major, and what sent
    /// two panels down the window instead of across it was the shape chosen
    /// for them -- one column of two, because that is the squarer window.
    /// Only a laid-out window shows the two together.
    ///
    /// Not a test of its own: one test per binary may start the testing
    /// backend, and its windows belong to the thread that made them.
    fn panels_fill_left_to_right() {
        use i_slint_backend_testing::ElementHandle;

        for panels in [2usize, 3, 4, 5] {
            let rows: Vec<DHInfo> =
                (0..panels).map(|i| a_panel(i, &format!("DH{i}"))).collect();

            let ui = MainWindow::new().unwrap();

            let _ = Sizes::settle(&ui);
            ui.set_dh_model(ModelRc::from(Rc::new(VecModel::from(rows))));
            let sizes = Sizes::of(&ui);
            let shape = grid_shape(&sizes, panels);
            ui.window().set_size(window_size(&sizes, &shape, panels));
            ui.show().unwrap();

            // One per panel, in the model's order: the name is the first text
            // of each panel and nothing else shows it.
            let mut placed: Vec<(String, f32, f32)> = Vec::new();
            for i in 0..panels {
                // As the panel writes it: the handler's name and its number,
                // which is its place in the configuration.
                let name = format!("DH{i} (id {i})");
                let handle =
                    ElementHandle::find_by_accessible_label(&ui, &name)
                        .next()
                        .unwrap_or_else(|| {
                            panic!("{panels} panels: no panel labelled {name}")
                        });
                let at = handle.absolute_position();
                placed.push((name, at.x, at.y));
            }

            // The second panel is beside the first and never under it,
            // which is the complaint this was written for. True of every
            // count: a grid with no more rows than columns and room for two
            // panels has at least two columns.
            assert!(
                placed[1].1 > placed[0].1 && placed[1].2 == placed[0].2,
                "{panels} panels in a {}x{} grid: {} at ({}, {}) is not beside \
                 {} at ({}, {})",
                shape.columns,
                shape.rows,
                placed[1].0,
                placed[1].1,
                placed[1].2,
                placed[0].0,
                placed[0].1,
                placed[0].2
            );

            // Across first: each panel but the first of a row is to the
            // right of the one before it and level with it, and each panel
            // that starts a row is back at the first column and below.
            for i in 1..panels {
                let (name, x, y) = &placed[i];
                let (before, before_x, before_y) = &placed[i - 1];
                let placement = format!(
                    "{panels} panels in a {}x{} grid: {name} at ({x}, {y}) \
                     after {before} at ({before_x}, {before_y})",
                    shape.columns, shape.rows
                );

                if i % shape.columns == 0 {
                    assert_eq!(
                        *x, placed[0].1,
                        "{placement}: a new row starts over"
                    );
                    assert!(y > before_y, "{placement}: a new row is below");
                } else {
                    assert!(
                        x > before_x,
                        "{placement}: the next panel is to the right"
                    );
                    assert_eq!(
                        y, before_y,
                        "{placement}: the same row is level"
                    );
                }
            }

            // And the first row is filled before there is a second at all.
            assert_eq!(
                shape.columns.min(panels),
                placed.iter().filter(|(_, _, y)| *y == placed[0].2).count(),
                "{panels} panels in a {}x{} grid: the first row is not full",
                shape.columns,
                shape.rows
            );
        }
    }

    #[test]
    fn every_panels_data_is_inside_the_window() {
        use i_slint_backend_testing as testing;
        use testing::ElementHandle;

        testing::init_integration_test_with_system_time();

        // The shipped fixture, through the builder the window really uses:
        // see `vehicle::panels`. A panel's height is what this measures, so
        // the panels have to be real ones.
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(DEFAULT_DEVICE_CONFIG_PATH);
        let graph =
            tcsprotocol::graph::Graph::load(&path).unwrap_or_else(|e| {
                panic!("{} failed to load: {e}", path.display())
            });
        let links = tcsprotocol::graph::telemetry::of(&graph)
            .expect("its links to the ground");
        let shipped = crate::vehicle::panels(
            &graph,
            &links,
            &crate::vehicle::settable_of(&graph),
        );
        assert!(!shipped.is_empty(), "{} has no panels", path.display());

        // More handlers than the three-row floor covers, as well as the
        // shipped file. Both are needed: the floor leaves the shipped four
        // rows to spare, so only a grid taller than the floor can show
        // whether the panel and chrome heights are right.
        let crowded: Vec<DHInfo> =
            std::iter::repeat_with(|| shipped[0].clone())
                .take(16)
                .collect();

        for (what, rows) in [
            (format!("{}", path.display()), shipped),
            ("sixteen handlers".to_string(), crowded),
        ] {
            let panels = rows.len();

            let ui = MainWindow::new().unwrap();

            let _ = Sizes::settle(&ui);
            ui.set_dh_model(ModelRc::from(Rc::new(VecModel::from(rows))));
            // A beacon as long as one is, which is the longest line above the
            // grid and wraps where the window is narrow: the chrome has to
            // have room for it, and not only for the `<none>` the window
            // opens with.
            ui.set_beacon_last_msg(SharedString::from(format!(
                "tcspecial v0.1.0 md5 {}",
                "e".repeat(32)
            )));

            // Opened as main() opens it, room rule and all.
            let sizes = Sizes::of(&ui);
            let shape = grid_shape(&sizes, panels);
            ui.window().set_size(window_size(&sizes, &shape, panels));
            ui.show().unwrap();

            let window = ui.window().size().to_logical(1.0);
            let window_height = window.height;

            // Every button is inside the window across, which is what keeps a
            // label from running off the side of its panel: a Button reports
            // the width it was given, where a Text that does not fit is
            // clipped and reports the width it had.
            for button in
                ElementHandle::find_by_element_type_name(&ui, "Button")
            {
                let right = button.absolute_position().x + button.size().width;
                assert!(
                    right <= window.width,
                    "{what}: the {:?} button reaches {right}, past the {} the \
                     window is wide",
                    button.accessible_label(),
                    window.width
                );
            }

            // And inside the panel it belongs to, which is the stricter half
            // of the same thing: a row of buttons wider than PANEL_WIDTH
            // keeps its buttons at their own width and hangs them over the
            // panel's edge, where they land on the panel beside it. The
            // window is wide enough for that to happen with nothing running
            // off its own edge, so this is what notices -- spelling Config
            // out as Configuration wanted 41 pixels the panel had not got.
            // Across and down both, which it did not used to be. A button
            // was matched to a panel by its left edge alone, and the Quit
            // button -- which is in no panel, below the grid -- sat in the
            // column of the last one: it passed while the window happened to
            // be narrow enough for its right edge to fall inside that column,
            // and failed the moment the window got wider.
            let panel_rects: Vec<(f32, f32, f32, f32)> =
                ElementHandle::find_by_element_type_name(&ui, "DHPanel")
                    .map(|panel| {
                        let left = panel.absolute_position().x;
                        let top = panel.absolute_position().y;
                        (
                            left,
                            left + panel.size().width,
                            top,
                            top + panel.size().height,
                        )
                    })
                    .collect();
            for button in
                ElementHandle::find_by_element_type_name(&ui, "Button")
            {
                let left = button.absolute_position().x;
                let right = left + button.size().width;
                let top = button.absolute_position().y;
                // The command interpreter's own buttons, and Quit, are in no
                // panel.
                let Some(&(panel_left, panel_right, _, _)) = panel_rects
                    .iter()
                    .find(|(left_edge, right_edge, top_edge, bottom_edge)| {
                        left >= *left_edge
                            && left < *right_edge
                            && top >= *top_edge
                            && top < *bottom_edge
                    })
                else {
                    continue;
                };
                assert!(
                    right <= panel_right,
                    "{what}: the {:?} button runs from {left} to {right}, past \
                     the panel that holds it, which ends at {panel_right} \
                     having started at {panel_left}",
                    button.accessible_label(),
                );
            }

            // The grid sits at the top of the area it is given and fits
            // inside it. Both halves matter: a grid shorter than its area is
            // centred in it, which is where the gap under the Data Handlers
            // heading came from, and a grid taller than its area is one whose
            // lowest panels are below the window.
            let area =
                ElementHandle::find_by_element_id(&ui, "MainWindow::scroll")
                    .next()
                    .expect("the window has a scrolling area for the panels");
            let grid =
                ElementHandle::find_by_element_id(&ui, "MainWindow::grid")
                    .next()
                    .expect("the window has a grid of panels");
            assert_eq!(
                grid.absolute_position().y,
                area.absolute_position().y,
                "{what}: the grid does not start at the top of its area"
            );
            assert!(
                grid.size().height <= area.size().height,
                "{what}: the grid is {} tall in an area {} tall",
                grid.size().height,
                area.size().height
            );
            // And across, which was never checked and was wrong: the window's
            // width allowed for the padding round the grid but not for the
            // gaps between its columns, so a three-column grid stood
            // twenty-six pixels wider than the area it scrolled in and the
            // rightmost column was cut off along its edge.
            assert!(
                grid.size().width <= area.size().width,
                "{what}: the grid is {} wide in an area {} wide",
                grid.size().width,
                area.size().width
            );

            // The fixture the shape tests reason about is the window's own.
            the_markup_reports_the_sizes_the_tests_assume(&ui);

            // A panel is the size it asked for, and its rows are the sizes
            // they asked for.
            //
            // This is the fault the sizes being written down twice produced
            // here. Every row of a panel states a floor rather than a height,
            // and the grid took the whole of the scrolling area and stretched
            // its rows to fill it: a panel came out 275 tall where it wants
            // 162, and the rows shared out the surplus until a Button stood
            // fifty pixels tall. tcs-sim had the same disease the other way
            // round -- its rows state heights, so the surplus could only
            // gather at the bottom, which showed as a band under the packet
            // count.
            for (n, panel) in
                ElementHandle::find_by_element_type_name(&ui, "DHPanel")
                    .enumerate()
            {
                assert!(
                    (panel.size().height - sizes.panel_height).abs() <= 1.0,
                    "{what}: panel {n} is {} tall where a panel wants {}",
                    panel.size().height,
                    sizes.panel_height
                );
            }
            for button in
                ElementHandle::find_by_element_type_name(&ui, "Button")
            {
                assert!(
                    button.size().height <= 40.0,
                    "{what}: the {:?} button is {} tall, which is a stretched \
                     row rather than a button",
                    button.accessible_label(),
                    button.size().height
                );
            }

            // The grid opens with the columns asked for, and reflows when
            // the window is resized.
            //
            // The count is the window's own, worked out from the width it has
            // rather than handed over once at startup, so a window dragged
            // wider fits another column and uses it. Counted by how many
            // panels share the top row.
            //
            // Last in the case, because it leaves the window a different size
            // than it was opened at.
            let columns_now = |ui: &MainWindow| -> usize {
                let tops: Vec<f32> =
                    ElementHandle::find_by_element_type_name(ui, "DHPanel")
                        .map(|e| e.absolute_position().y)
                        .collect();
                let first = tops.iter().copied().fold(f32::MAX, f32::min);
                tops.iter().filter(|y| (**y - first).abs() < 1.0).count()
            };

            let opened = columns_now(&ui);
            assert_eq!(
                opened,
                columns_for(panels),
                "{what}: opened with {opened} columns where {} were asked for",
                columns_for(panels)
            );

            if panels >= 2 {
                let narrow = sizes.width_for_columns(1);
                ui.window()
                    .set_size(LogicalSize::new(narrow, window_height));
                assert_eq!(
                    columns_now(&ui),
                    1,
                    "{what}: a window one panel wide did not come down to one \
                     column"
                );

                let wide = sizes.width_for_columns(panels);
                ui.window().set_size(LogicalSize::new(wide, window_height));
                assert_eq!(
                    columns_now(&ui),
                    panels,
                    "{what}: a window {panels} panels wide did not use the room"
                );
            }

            // Room for as many rows as the rule says, and no more than
            // that: a configuration of fewer panels than the window looks
            // ahead for opens only as tall as those panels need.
            let rows = rows_of_room(shape.rows, panels);
            let wanted = height_for_rows(&sizes, rows) - sizes.chrome_height;
            assert!(
                area.size().height >= wanted,
                "{what}: the panels have {} of the {wanted} that {rows} rows \
                 need",
                area.size().height
            );
            assert!(
                area.size().height < wanted + sizes.panel_height,
                "{what}: the panels have {}, room for a row more than the \
                 {rows} wanted",
                area.size().height
            );

            // Every panel, then its buttons and the rows of data it ends
            // with: those are what go off the bottom of a panel given less
            // height than it needs.
            for found_what in [
                "DHPanel",
                "DHPanel::commands-row",
                "DHPanel::last-recv-row",
                "DHPanel::counters-row",
            ] {
                let found: Vec<_> = if found_what.contains("::") {
                    ElementHandle::find_by_element_id(&ui, found_what).collect()
                } else {
                    ElementHandle::find_by_element_type_name(&ui, found_what)
                        .collect()
                };

                assert_eq!(
                    found.len(),
                    panels,
                    "{what}: {} of {panels} {found_what} were built, so the \
                     rest are out of sight",
                    found.len()
                );

                // Against the bottom of the area the panels live in,
                // which is where they are cut off, rather than the bottom of
                // the window: below the area is the row with Quit in it.
                let area_bottom =
                    area.absolute_position().y + area.size().height;
                for (n, element) in found.iter().enumerate() {
                    let bottom =
                        element.absolute_position().y + element.size().height;
                    assert!(
                        bottom <= area_bottom && bottom <= window_height,
                        "{what}: {found_what} {n} ends {bottom} down, past the \
                         {area_bottom} the panels have in a window \
                         {window_height} tall"
                    );
                }
            }
            // Last, because it leaves the window taller above the panels
            // than it opens: a Last Response as long as the answers of many
            // nodes are, and a count of packets in the millions. Both are
            // wrapped rather than run off the window's edge, which pushed
            // every control in the group above the panels off it with them.
            ui.set_last_response(SharedString::from(
                (0..12)
                    .map(|n| format!("consensus_temp_{n}: Active"))
                    .collect::<Vec<_>>()
                    .join("; "),
            ));
            ui.set_vehicle_packets(SharedString::from(
                "Packets: 12345678 received = 12345678 processed + 0 \
                 malformed + 0 mismatched",
            ));

            let window = ui.window().size().to_logical(1.0);
            // A Text that does not fit reports the width it took rather
            // than the one it was given, so it is held to the window too.
            for id in [
                "MainWindow::last-response-text",
                "MainWindow::vehicle-packets-text",
            ] {
                let line = ElementHandle::find_by_element_id(&ui, id)
                    .next()
                    .unwrap_or_else(|| panic!("the window has {id}"));
                let right = line.absolute_position().x + line.size().width;
                assert!(
                    right <= window.width,
                    "{what}: {id} reaches {right}, past the {} the window is \
                     wide",
                    window.width
                );
            }

            for button in
                ElementHandle::find_by_element_type_name(&ui, "Button")
            {
                let right = button.absolute_position().x + button.size().width;
                assert!(
                    right <= window.width,
                    "{what}: with a long Last Response, the {:?} button \
                     reaches {right}, past the {} the window is wide",
                    button.accessible_label(),
                    window.width
                );
            }
        }

        // The backend is up and this thread owns its windows, so the other
        // checks that need one run from here.
        the_window_shows_when_the_last_beacon_arrived();
        every_panel_shows_what_arrived_from_its_device();
        panels_fill_left_to_right();
        every_panel_in_a_row_is_the_same_width();
        the_question_is_asked_in_front_of_the_greyed_panels();
        crate::plot::tests::the_band_is_said_in_words_in_the_window();
        use crate::vehicle::tests as vehicle;
        vehicle::pressing_connect_and_enable_commands_the_vehicle();
        vehicle::pressing_send_ping_pings_the_node_and_times_its_answer();
        vehicle::the_restart_controls_go_onto_the_restart_target();
        vehicle::a_command_pressed_unmatched_is_said_in_a_pop_up();
        // Last: it sets the process's stop for a moment.
        vehicle::the_plot_window_opens_after_the_notice_and_not_after_a_stop();
    }

    /// The question about a configuration that differs is asked inside the
    /// main window, in front of a veil that greys the panels, and answering
    /// it takes both away.
    ///
    /// Inside rather than in a window of its own, because a window of its own
    /// cannot be kept in front of the main one on Wayland, and a question
    /// behind the window waiting for it leaves nothing anybody can press.
    ///
    /// Not a test of its own: one test per binary may start the testing
    /// backend, and its windows belong to the thread that made them.
    fn the_question_is_asked_in_front_of_the_greyed_panels() {
        use i_slint_backend_testing::{ElementHandle, ElementQuery};

        let ui = MainWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(900.0, 600.0));
        ui.show().unwrap();
        remember_main_window(&ui);

        // As `ask_whether_to_continue` asks it, without the processes it
        // would stop on Quit.
        ui.set_differs_heading(
            "tcspecial is serving a different configuration".into(),
        );
        ui.set_differs_message("tcspecial md5 aaaa, this MOC md5 bbbb".into());
        ui.set_inert(true);
        ui.on_differs_continue_anyway(|| {
            if let Some(ui) = main_window() {
                ui.set_differs_up(false);
                ui.set_inert(false);
            }
        });
        ui.set_differs_up(true);

        // The question is there, in front of the veil and inside the window.
        let panel = ElementQuery::from_root(&ui)
            .match_inherits("DiffersPanel")
            .find_first()
            .expect("the question is in the main window");
        let at = panel.absolute_position();
        let size = panel.size();
        let window = ui.window().size().to_logical(ui.window().scale_factor());
        assert!(
            at.x >= 0.0
                && at.y >= 0.0
                && at.x + size.width <= window.width
                && at.y + size.height <= window.height,
            "the question at {at:?}, {size:?} is not inside a window {window:?}"
        );
        let veil = ElementHandle::find_by_element_type_name(&ui, "Rectangle")
            .find(|e| {
                e.size().width == window.width
                    && e.size().height == window.height
            })
            .expect("a veil over the whole window");
        assert!(veil.is_valid());

        // Continue anyway takes the question and the veil away.
        ElementQuery::from_root(&ui)
            .match_inherits("DiffersPanel")
            .match_descendants()
            .match_predicate(|e| {
                e.accessible_label().as_deref() == Some("Continue anyway")
            })
            .find_first()
            .expect("the question has Continue anyway")
            .invoke_accessible_default_action();
        assert!(!ui.get_differs_up(), "the question has gone");
        assert!(!ui.get_inert(), "and the panels take presses again");
        let _ = ui.hide();
    }

    /// The MOC listens where tcspecial sends, by reading the same files.
    ///
    /// Checked against the shipped configurations rather than a contrived
    /// pair, because what matters is that the two programs resolve one pair of
    /// addresses out of the files as shipped: the MOC binds the one beacons
    /// are received on and tcspecial sends to it. A listener that assumed an
    /// address would go deaf the moment a mission moved the beacon, and the
    /// only symptom would be an indicator saying nothing had arrived.
    #[test]
    fn the_moc_listens_where_tcspecial_sends() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let device_path = root.join(DEFAULT_DEVICE_CONFIG_PATH);

        // One file says it, and one function reads it, which is what both
        // ends call: tcspecial resolves the pair the same way.
        let graph = tcsprotocol::graph::Graph::load(&device_path)
            .unwrap_or_else(|e| {
                panic!("{} failed to load: {e}", device_path.display())
            });
        let mine = tcsprotocol::graph::parameters::beacon_of(&graph)
            .expect("its tcspecial section reads")
            .expect("the shipped fixture states a beacon");

        // What the file itself says, in its own words.
        let section = graph.tcspecial.as_ref().expect("a tcspecial section");
        let said = tcsprotocol::graph::parameters::ci_config_of(
            &tcsprotocol::graph::parameters::flatten(section),
        )
        .expect("the section reads");
        assert_eq!(Some(mine.send.to_string()), said.beacon.send);
        assert_eq!(Some(mine.recv.to_string()), said.beacon.recv);

        // And the two ends are two sockets. One address for both would be a
        // sender bound where the listener is, which is the listener's port
        // taken from it at startup.
        assert_ne!(
            mine.send, mine.recv,
            "the two ends of the beacon link are one"
        );
    }

    /// Every panel shows what arrived from its device, and nothing the
    /// spacecraft merely claims.
    ///
    /// Two lines, read for two things: whether anything is still coming, and
    /// what it was. The spacecraft's own account of what it last sent and
    /// last received was shown above them and is gone -- a panel is watched
    /// for the data that reached the ground.
    ///
    /// Not a test of its own: one test per binary may start the testing
    /// backend, and its windows belong to the thread that made them.
    fn every_panel_shows_what_arrived_from_its_device() {
        use i_slint_backend_testing::ElementHandle;

        let shown = |info: DHInfo| {
            let ui = MainWindow::new().unwrap();
            let _ = Sizes::settle(&ui);
            ui.set_dh_model(ModelRc::from(Rc::new(VecModel::from(vec![info]))));
            ui.show().unwrap();
            ElementHandle::find_by_element_type_name(&ui, "Text")
                .filter_map(|e| e.accessible_label())
                .map(|label| label.to_string())
                .collect::<Vec<_>>()
        };

        // One panel, which is every panel: a panel has one shape, there
        // being nothing in a graph that adds a line to a panel.
        {
            let kind = "sends to the ground";
            let lines = shown(a_panel(0, "DH0"));
            let count = |label: &str| {
                lines.iter().filter(|shown| *shown == label).count()
            };

            // The one panel's reading of what arrived, when and what on one
            // line; the line that said what alone is gone.
            assert_eq!(
                count("Last recv:"),
                1,
                "a device that {kind} has no Last recv: line: {lines:?}"
            );
            assert_eq!(
                count("From device:"),
                0,
                "a device that {kind} still has a From device: line: \
                 {lines:?}"
            );

            // And the spacecraft's own account of what it last sent and
            // received, which the panels showed and do not any more. The
            // window has a line of its own saying when the last command went
            // out and when its answer came back, so these two labels appear
            // once each in the window and never in a panel: with one panel
            // on screen, one of each is the window's. The beacon's box says
            // Last rcvd: too, of the last beacon, which makes two of that one.
            for (elsewhere, outside) in [("Last sent:", 1), ("Last rcvd:", 2)] {
                assert_eq!(
                    count(elsewhere),
                    outside,
                    "a device that {kind} shows {elsewhere} in its panel, or \
                     the window has lost its own: {lines:?}"
                );
            }

            // The count beside them, which is how many packets arrived
            // rather than how many bytes the spacecraft read from the ground:
            // that was the other direction, and read nought for every
            // device nobody sends to.
            let mut counted = a_panel(0, "DH0");
            counted.packets_recv = 3;
            let shown_counted = shown(counted);
            assert!(
                shown_counted.iter().any(|line| line == "Recv: 3 recv"),
                "a device that {kind} does not show what arrived: \
                 {shown_counted:?}"
            );
            assert!(
                !shown_counted
                    .iter()
                    .any(|line| line.starts_with("Recv: ")
                        && line.contains("bytes")),
                "a panel still counts bytes where packets are counted: \
                 {shown_counted:?}"
            );

            // And a panel that has heard nothing says nought rather than
            // nothing: the count is a count from the moment the MOC started.
            assert!(
                lines.iter().any(|line| line == "Recv: 0 recv"),
                "a device that {kind} has no count at all: {lines:?}"
            );
        }
    }

    /// The window shows the beacon's last-received time where it says it
    /// does, and says the same thing about nothing received as the panels do.
    ///
    /// The line existed and nothing ever set it. Checking the formatting
    /// alone would not have caught that, and would not catch the next way of
    /// losing it either: the property is set by a background thread through
    /// the event loop, so nothing in Rust fails if the window stops showing
    /// it.
    ///
    /// Not a test of its own: one test per binary may start the testing
    /// backend, and its windows belong to the thread that made them.
    fn the_window_shows_when_the_last_beacon_arrived() {
        use i_slint_backend_testing::ElementHandle;

        let ui = MainWindow::new().unwrap();

        let _ = Sizes::settle(&ui);
        ui.show().unwrap();

        let on_screen = |ui: &MainWindow| -> Vec<String> {
            ElementHandle::find_by_element_type_name(ui, "Text")
                .filter_map(|e| e.accessible_label())
                .map(|label| label.to_string())
                .collect()
        };

        // Before a beacon: the placeholder every other time line uses, so the
        // window says one thing about having received nothing, and the
        // message line saying nothing has been said.
        let shown = on_screen(&ui);
        assert!(
            shown.iter().any(|line| line == NO_TRANSFER_TIME),
            "the beacon box does not say that nothing has arrived: {shown:?}"
        );
        assert!(
            shown
                .iter()
                .any(|line| line == tcsmoc::beacon::NO_BEACON_MESSAGE),
            "the beacon box does not say that nothing has been said: {shown:?}"
        );

        // And after one, the time it arrived and what it said. What to show
        // is tcs-ui's to work out, from what the beacon loop reports; what
        // is checked here is that this window shows it.
        beacon_receive::show_beacon(
            &ui,
            &tcs_ui::Shown::at(
                &tcsmoc::beacon::Schedule::standard().at(Duration::ZERO),
                Some(tcsos::time::UNIX_EPOCH + Duration::from_secs(7322)),
                "tcspecial v0.1.0 md5 0123456789abcdef",
            ),
        );
        let shown = on_screen(&ui);
        assert!(
            shown.iter().any(|line| line == "02:02:02"),
            "the beacon's arrival time is not on screen: {shown:?}"
        );
        assert!(
            shown
                .iter()
                .any(|line| line == "tcspecial v0.1.0 md5 0123456789abcdef"),
            "what the beacon said is not on screen: {shown:?}"
        );
        assert!(
            !shown.iter().any(|line| line == tcs_ui::RESTARTED_CONNECT),
            "no restart said of a beacon without the flag: {shown:?}"
        );

        // A beacon carrying the restart flag says, beside the
        // indicator, to connect; the next without it clears that.
        let restarted = tcs_ui::Shown {
            restart: tcs_ui::restart_of(true),
            ..tcs_ui::Shown::at(
                &tcsmoc::beacon::Schedule::standard().at(Duration::ZERO),
                None,
                "",
            )
        };
        beacon_receive::show_beacon(&ui, &restarted);
        assert!(
            on_screen(&ui)
                .iter()
                .any(|line| line == tcs_ui::RESTARTED_CONNECT),
            "the restart field does not say to connect"
        );
        beacon_receive::show_beacon(
            &ui,
            &tcs_ui::Shown {
                restart: tcs_ui::restart_of(false),
                ..restarted
            },
        );
        assert!(
            !on_screen(&ui)
                .iter()
                .any(|line| line == tcs_ui::RESTARTED_CONNECT),
            "the restart field was not cleared"
        );
    }

    /// The window size the design document states is the one the rule gives.
    ///
    /// It once said 640x630 while the program opened at 700x852: the number
    /// went stale when the window gained its three-row floor and the width
    /// floor the command interpreter's controls need, and nothing noticed
    /// because nothing read it. What the program opens at now is whatever the
    /// rule gives, and this is what makes the document say the same.
    #[test]
    fn the_design_document_states_the_size_the_window_opens_at() {
        let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("docs/tcs-moc-design.rst");
        let text = tcsos::fs::read_to_string(&doc).unwrap();

        // The four handlers of tcspecial1.ytcs, which is the set the document
        // describes.
        let shape = grid_shape(&Sizes::for_tests(), 4);
        let size = window_size(&Sizes::for_tests(), &shape, 4);
        let said = format!("{}x{}", size.width, size.height);

        assert_eq!(
            (shape.columns, shape.rows),
            (3, 2),
            "the document describes a three-by-two grid"
        );
        assert!(
            text.contains(&said),
            "{} does not say the window opens at {said}",
            doc.display()
        );
    }

    /// The markup reports the sizes the tests do their arithmetic on.
    ///
    /// There used to be a test here comparing three numbers in
    /// `ui/main.slint` against three constants in this file, by reading the
    /// markup as text and looking for "panel-height: 180px;". It was the right
    /// idea and it could only ever catch the copies going out of step, not
    /// their being wrong together -- which they were: a panel is 162 tall and
    /// 255 wide, and both files said otherwise in the same words.
    ///
    /// There is nothing to compare now. The markup measures a panel and states
    /// the chrome, Rust reads both, and the only number written twice is the
    /// fixture the tests below do arithmetic on. This is what keeps that
    /// honest. A panel that gains a row is meant to fail here.
    ///
    /// Not a test of its own: the Slint backend belongs to one thread, so the
    /// checks that need a window run from the one that starts it.
    ///
    /// # Arguments
    ///
    /// * `ui` - The window, opened on the testing backend.
    ///
    /// # Panics
    ///
    /// If the window reports other sizes than `Sizes::for_tests`.
    fn the_markup_reports_the_sizes_the_tests_assume(ui: &MainWindow) {
        assert_eq!(
            Sizes::of(ui),
            Sizes::for_tests(),
            "the window reports sizes the tests were written against other \
             numbers for"
        );
    }

    /// The status line in the window and the strings Rust sets it to.
    ///
    /// Slint does the comparison that colours the line, so nothing in Rust
    /// fails if the two files drift apart: the line would quietly stop
    /// turning green on a connection, or come up saying something other than
    /// what no connection means. Checked against the window's own source
    /// rather than left to a comment.
    #[test]
    fn the_window_and_rust_agree_on_the_status_strings() {
        let window =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/main.slint");
        // Runs of whitespace are one space, so an expression the window
        // wraps over several lines is found as written here.
        let source = tcsos::fs::read_to_string(&window)
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        assert!(
            source.contains(&format!("ci-status: \"{}\"", DISCONNECTED_STATUS)),
            "{} does not come up saying {:?}",
            window.display(),
            DISCONNECTED_STATUS
        );
        assert!(
            source.contains(&format!("ci-status == \"{}\"", CONNECTED_STATUS)),
            "{} does not colour the line on {:?}",
            window.display(),
            CONNECTED_STATUS
        );

        // The one button offers the opposite of the status it reads, and a
        // button offering Connect on a link that is up would be read as a
        // link that is down.
        let offered = format!(
            "ci-status == \"{}\" ? \"Disconnect\" : \"Connect\"",
            CONNECTED_STATUS
        );
        assert!(
            source.contains(&offered),
            "{} does not label its link button {:?}",
            window.display(),
            offered
        );
    }

    /// What a panel's two buttons say, and what each sends.
    ///
    /// Here rather than beside the statuses because the window owns its
    /// labels: Slint builds the strings, and these are what the test below
    /// holds them to.
    const ENABLE_LABEL: &str = "Enable";
    const DISABLE_LABEL: &str = "Disable";

    /// Each panel has a button per command, each saying what it sends.
    ///
    /// There was one button whose label followed the status -- the one thing
    /// worth doing next -- so a press had to be decided by reading that
    /// status back, and Slint's label and Rust's choice had to be held to one
    /// rule or they would drift into offering one thing and doing the other.
    /// Two buttons have nothing to drift: a press is the command on the
    /// label. What this holds is that the window still has both, with Enable
    /// first, and that each is wired to its own callback.
    #[test]
    fn a_panel_has_a_button_for_each_command() {
        let window =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/main.slint");
        let source = tcsos::fs::read_to_string(&window).unwrap();

        for (label, callback) in [
            (ENABLE_LABEL, "enable-clicked()"),
            (DISABLE_LABEL, "disable-clicked()"),
        ] {
            let button = format!("text: \"{label}\";");
            assert!(
                source.contains(&button),
                "{} has no button saying {label}",
                window.display()
            );
            assert!(
                source.contains(callback),
                "{} does not wire {label} to {callback}",
                window.display()
            );
        }

        // Enable before Disable, which is the order a panel is read in: the
        // press a panel is opened to make comes first.
        let enable =
            source.find(&format!("text: \"{ENABLE_LABEL}\";")).unwrap();
        let disable =
            source.find(&format!("text: \"{DISABLE_LABEL}\";")).unwrap();
        assert!(enable < disable, "Disable is offered before Enable");

        // And the one button they replaced is gone, label and callback both.
        for gone in ["\"Receive\"", "\"Discard\"", "transfer-clicked"] {
            assert!(
                !source.contains(gone),
                "{} still has the one-button wiring: {gone}",
                window.display()
            );
        }
    }

    /// shown as having brought nothing.
    #[test]
    fn a_panel_counts_what_arrived_at_the_ground() {
        use crate::oc_link::Arrival;
        use tcsprotocol::{DHSample, Timestamp};
        let model: Rc<VecModel<DHInfo>> =
            Rc::new(VecModel::from(vec![a_panel(0, "DH0"), a_panel(1, "DH1")]));

        let mut data = DHSample::new();
        data.record(&[0xDE, 0xAD]);
        let arrival = Arrival {
            at: Timestamp::at(
                tcsos::time::SystemTime::UNIX_EPOCH + Duration::from_secs(3661),
            ),
            data,
            packets: 5,
            unit: None,
            members: String::new(),
            said: String::new(),
        };
        let arrivals: Arrivals =
            Arc::new(Mutex::new(vec![None, Some(arrival)]));

        show_arrivals(&model, &arrivals);

        let shown = model.row_data(1).unwrap();
        assert_eq!(shown.packets_recv, 5, "the count the ground kept");
        assert_eq!(shown.oc_time, SharedString::from("01:01:01"));
        assert!(
            shown.oc_data.contains("DE") && shown.oc_data.contains("AD"),
            "what arrived: {}",
            shown.oc_data
        );

        // The device nothing has arrived from keeps its placeholders and its
        // nought: a slot with nothing in it is a device that has sent
        // nothing, not a reading to be guessed at.
        let quiet = model.row_data(0).unwrap();
        assert_eq!(quiet.packets_recv, 0);
        assert_eq!(quiet.oc_time, SharedString::from(NO_TRANSFER_TIME));
    }

    /// A fresh panel says nothing has arrived from its device yet.
    ///
    /// The placeholder every other time in the window uses, so a panel that
    /// has heard nothing and one whose clock read zero do not look alike.
    #[test]
    fn a_fresh_panel_has_heard_nothing_from_its_device() {
        let info = a_panel(0, "DH0");
        assert_eq!(info.oc_time, SharedString::from(NO_TRANSFER_TIME));
        assert!(info.oc_data.is_empty());
    }

    /// What a child's command line ends with after `before`: tcspecial
    /// told to be quiet, its startup summary being for somebody watching a
    /// vehicle start, tcs-sim told to open no window for what it finds as it
    /// starts, which the MOC shows, and then the configuration.
    ///
    /// # Arguments
    ///
    /// * `name`   - The child.
    /// * `before` - What comes first.
    ///
    /// # Returns
    ///
    /// The whole command line.
    fn quiet<'a>(name: &str, before: &[&'a str]) -> Vec<&'a str> {
        let mut args = before.to_vec();
        if name == "tcspecial" {
            args.push("--quiet");
        }
        if name == "tcs-sim" {
            args.push(tcsmoc::simulator::NO_STARTUP_WINDOW);
        }
        args.push("tcspecial2.ytcs");
        args
    }

    /// Each child is started on the tcspecial configuration the MOC read, and
    /// told so by argument.
    ///
    /// This is what was previously only ever confirmed by running the MOC and
    /// reading what its children printed.
    #[test]
    fn each_child_is_started_on_the_mocs_device_file() {
        for name in CHILDREN {
            let command = child_command(name, "tcspecial2.ytcs", None).unwrap();

            assert_eq!(command.get_program(), "cargo", "{name}");
            let args: Vec<&OsStr> = command.get_args().collect();
            assert_eq!(
                args,
                quiet(name, &["run", "--bin", name, "--"]),
                "{name}: no mode, which the child reads for itself, and \
                 tcspecial quiet"
            );

            // Nothing is put in the child's environment: the argument says it
            // all, and a variable set here would reach whatever that child
            // starts in turn.
            let envs: Vec<(&OsStr, Option<&OsStr>)> =
                command.get_envs().collect();
            assert!(envs.is_empty(), "{name} was given {envs:?}");
        }
    }

    /// What `--help` prints names every option the MOC takes.
    #[test]
    fn the_usage_names_every_option() {
        for option in ["simulate: none, some or all", "--no-memlock", "--help"]
        {
            assert!(USAGE.contains(option), "{option}");
        }
    }

    /// `--no-memlock` reaches tcspecial, and only tcspecial, before the
    /// configuration.
    #[test]
    fn no_memlock_is_passed_on_to_tcspecial_alone() {
        assert_eq!(
            child_args("tcspecial", "v.ytcs", true),
            ["--quiet", "--no-memlock", "v.ytcs"]
        );
        assert_eq!(
            child_args("tcs-sim", "v.ytcs", true),
            [tcsmoc::simulator::NO_STARTUP_WINDOW, "v.ytcs"]
        );
        assert_eq!(
            child_args("tcspecial", "v.ytcs", false),
            ["--quiet", "v.ytcs"]
        );
    }

    /// The file a child is started on is the one named on the MOC's own
    /// command line.
    #[test]
    fn the_children_get_the_file_the_command_line_named() {
        let device_path =
            device_path_from_args(args(&["tcspecial2.ytcs"]), None).unwrap();

        for name in CHILDREN {
            let command = child_command(name, &device_path, None).unwrap();
            let args: Vec<&OsStr> = command.get_args().collect();
            assert_eq!(
                args.last(),
                Some(&OsStr::new("tcspecial2.ytcs")),
                "{name} was not given the file the command line named"
            );
        }
    }

    /// With no argument, the children are started on the same default the MOC
    /// itself reads, so an unconfigured run has all three on one device set.
    #[test]
    fn with_no_argument_every_program_is_on_the_same_default() {
        let device_path = device_path_from_args(args(&[]), None).unwrap();
        assert_eq!(device_path, DEFAULT_DEVICE_CONFIG_PATH);

        for name in CHILDREN {
            let command = child_command(name, &device_path, None).unwrap();
            let args: Vec<&OsStr> = command.get_args().collect();
            assert_eq!(
                args.last(),
                Some(&OsStr::new(DEFAULT_DEVICE_CONFIG_PATH)),
                "{name}"
            );
        }
    }

    /// An installed MOC runs the children installed beside it, on the same
    /// command line that `cargo run` would have given them.
    #[test]
    fn an_installed_moc_runs_the_children_beside_it() {
        let installed = tempfile::tempdir().expect("a directory");
        for name in CHILDREN {
            tcsos::fs::write(installed.path().join(name), "").expect("written");
            let command =
                child_command(name, "tcspecial2.ytcs", Some(installed.path()))
                    .expect("the child is beside the MOC");

            assert_eq!(
                command.get_program(),
                installed.path().join(name).as_os_str(),
                "{name}"
            );
            let args: Vec<&OsStr> = command.get_args().collect();
            assert_eq!(args, quiet(name, &[]), "{name}");
        }
    }

    /// An installed MOC with a child missing from beside it refuses to start
    /// it, naming the program, where it looked and the package that has it,
    /// rather than falling back to `cargo run`.
    #[test]
    fn a_child_missing_from_the_install_is_refused_by_name() {
        let installed = tempfile::tempdir().expect("a directory");
        for (name, package) in [
            ("tcspecial", "tcspecial package"),
            ("tcs-sim", "tcspecial-test"),
        ] {
            let refused =
                child_command(name, "tcspecial2.ytcs", Some(installed.path()))
                    .expect_err("a missing child is refused");
            let looked = installed.path().join(name);
            assert!(
                refused.contains(&format!("no {name} beside it")),
                "{refused}"
            );
            assert!(
                refused.contains(&looked.display().to_string()),
                "{refused}"
            );
            assert!(refused.contains(package), "{refused}");
        }
    }

    /// Run out of a source tree, a child is run with `cargo run` whatever is
    /// beside the MOC.
    #[test]
    fn out_of_a_source_tree_a_child_is_run_with_cargo() {
        assert_eq!(child_program("tcs-sim", None), Ok(None));
    }

    /// The MOC starts the two programs it is meant to.
    ///
    /// Named here rather than read back out of `CHILDREN`, because every other
    /// test in this file iterates that list and so would agree with it however
    /// it were wrong.
    #[test]
    fn the_moc_starts_tcspecial_and_tcs_sim() {
        assert_eq!(CHILDREN, ["tcspecial", "tcs-sim"]);
    }

    /// The panels and the sources line up by index, which is what lets a
    /// panel's row number name the node it is about.
    #[test]
    fn a_panel_row_names_the_source_at_that_index() {
        // The shipped fixture, through the builder the window uses: the
        // panels are its sources in node id order, which is what the rows
        // are counted by.
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(DEFAULT_DEVICE_CONFIG_PATH);
        let graph =
            tcsprotocol::graph::Graph::load(&path).unwrap_or_else(|e| {
                panic!("{} failed to load: {e}", path.display())
            });
        let links = tcsprotocol::graph::telemetry::of(&graph)
            .expect("its links to the ground");
        let model = crate::vehicle::panels(
            &graph,
            &links,
            &crate::vehicle::settable_of(&graph),
        );

        assert!(model.len() > 1, "the fixture has {} panels", model.len());

        // Row 1 is the second source, whatever it is called, and the number
        // beside it is the node's own node id rather than the row: a
        // command names the id, and a panel that showed the row would name
        // the wrong node the moment a source was left out of the window.
        let mut ids: Vec<usize> = links.iter().map(|link| link.id).collect();
        ids.sort_unstable();
        let second = *ids.get(1).expect("at least two links");
        assert_eq!(model[1].dev_id, i32::try_from(second).unwrap());
        assert_eq!(
            model[1].name,
            SharedString::from(
                links
                    .iter()
                    .find(|link| link.id == second)
                    .expect("the second source")
                    .source
                    .clone()
            )
        );
    }

    /// How many panel counts to check the grid rules against. Well past any
    /// plausible device configuration, so a rule that holds only for small
    /// counts does not pass.
    const COUNTS: usize = 64;

    /// A row holds up to three panels, and the next row starts under it.
    ///
    /// Checked for every panel count rather than for the shipped one: a
    /// handler added to the configuration file must not change the shape of
    /// the rows above it.
    #[test]
    fn a_row_holds_up_to_three_panels() {
        for panels in 1..=COUNTS {
            // The shape rule and not the sizes, so there is no window
            // to ask: how many columns a count gets does not depend on
            // what a panel comes to.
            let shape = grid_shape(&Sizes::for_tests(), panels);

            assert_eq!(
                shape.columns,
                panels.min(MAX_COLUMNS),
                "{panels} panels went into {} columns",
                shape.columns
            );
            assert_eq!(
                shape.rows,
                panels.div_ceil(shape.columns),
                "{panels} panels in {} columns went into {} rows",
                shape.columns,
                shape.rows
            );
        }
    }

    /// The grid is wider than it is tall while it fits two rows.
    ///
    /// Six panels, which is every shipped set and then some. A third row is
    /// 852 against a 700-wide window, so past six the grid is taller than wide
    /// and the panels scroll -- as too many panels always have. The window the
    /// MOC *opens* has been taller than wide since it gained its three-row
    /// floor, which is a different thing: the floor is room to grow into.
    #[test]
    fn the_grid_is_wider_than_tall_while_it_fits_two_rows() {
        for panels in 1..=(MAX_COLUMNS * 2) {
            // The shape rule and not the sizes, so there is no window
            // to ask: how many columns a count gets does not depend on
            // what a panel comes to.
            let shape = grid_shape(&Sizes::for_tests(), panels);
            assert!(
                shape.width >= shape.height,
                "{panels} panels gives {}x{}, taller than wide",
                shape.width,
                shape.height
            );
        }
    }

    /// Every panel has a cell, and the grid has no row to spare.
    #[test]
    fn the_grid_holds_every_panel_and_no_empty_row() {
        for panels in 1..=COUNTS {
            // The shape rule and not the sizes, so there is no window
            // to ask: how many columns a count gets does not depend on
            // what a panel comes to.
            let shape = grid_shape(&Sizes::for_tests(), panels);
            assert!(
                shape.columns * shape.rows >= panels,
                "{panels} panels do not fit in {}x{}",
                shape.columns,
                shape.rows
            );
            assert!(
                shape.columns * (shape.rows - 1) < panels,
                "{panels} panels in {}x{} leaves an empty row",
                shape.columns,
                shape.rows
            );
        }
    }

    /// An unreadable or empty configuration still produces a window.
    #[test]
    fn no_panels_still_has_a_shape() {
        let shape = grid_shape(&Sizes::for_tests(), 0);
        assert_eq!(shape.columns, 1);
        assert_eq!(shape.rows, 1);
        assert!(shape.width >= shape.height);
    }
}
