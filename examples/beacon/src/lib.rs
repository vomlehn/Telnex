//! The example's window, and the one thing this program does to it.
//!
//! A library beside the binary so that the window can be opened by a test as
//! well as by a person: what the test checks is the wiring below, which is the
//! whole of what this example adds to the two halves it is made of -- see
//! [`program`], which `src/bin/beacon.rs` runs, as a web page does.

pub mod program;

use slint::ComponentHandle;
use tcs_ui::Shown;

/// What Slint generated from the windows' `.slint` files, whose reference
/// those files are, so that the program documentation leaves it out.
mod windows {
    slint::include_modules!();
}
#[doc(hidden)]
pub use windows::*;

/// Every shape a beacon's message takes at its widest: tcspecial at version
/// 255.255.255, each part being a byte, and a SHA-256 digest written in one
/// hex digit throughout, once for each digit -- which digit is widest is the
/// font's to say, so the window measures them all -- followed by what a
/// beacon from a tcspecial not yet connected to says it is, as the first
/// beacons of every run do; and what the panel says before any beacon has
/// arrived. The panel's message line is as wide as the
/// widest of these, so that the window opens at the width a beacon will want
/// and keeps it.
///
/// Written by [`tcsmoc::beacon::what_it_read`], which writes every beacon's
/// message, so a change to the format changes the width with it.
///
/// # Returns
///
/// The sixteen widest beacon messages, one for each hex digit, each with the
/// longer flight check's words, the memory and status flags' and the
/// restart flag's, and the message shown before any beacon.
///
/// # Panics
///
/// Never in practice: only if `255.255.255` were not a version.
pub fn widest_messages() -> Vec<String> {
    use tcsprotocol::config_digest::{ConfigDigest, ConfigVersion};
    use tcsprotocol::FlightCheck;

    let version = ConfigVersion::of_text("255.255.255")
        .expect("255.255.255 is a version");
    let mut messages: Vec<String> = (0..16u8)
        .map(|digit| {
            tcsmoc::beacon::what_it_read(
                version,
                ConfigDigest([digit * 0x11; 32]),
            ) + tcsmoc::beacon::flight_check_said(FlightCheck::Flight)
                + tcsmoc::beacon::UNLOCKED_SAID
                + tcsmoc::beacon::ASK_STATUS_SAID
                + tcsmoc::beacon::RESTART_FLAG_SAID
        })
        .collect();
    messages.push(tcsmoc::beacon::NO_BEACON_MESSAGE.to_string());
    messages
}

/// Make the window ready to watch: sized for a beacon's message, as though
/// one had arrived. See [`widest_messages`].
pub fn prepare(window: &WatchWindow) {
    window.set_messages(widest_messages().join("\n").into());
}

/// Put what the beacon loop reported into the window.
///
/// All four at once, from the one reading: an indicator that said beacons
/// were arriving beside a time that said none had would be two answers to one
/// question. The window passes them down to the panel, which is `tcs-ui`'s.
///
/// # Arguments
///
/// * `window` - The window.
/// * `shown`  - What the pass reported: the indicator's colour, when the last
///              beacon arrived, what it said and its stage.
pub fn show(window: &WatchWindow, shown: &Shown) {
    window.set_indicator_color(shown.indicator);
    window.set_last_received(shown.received.clone().into());
    window.set_last_message(shown.message.clone().into());
    window.set_stage(shown.stage.clone().into());
}

/// And the same for a window this does not own, which is what a background
/// thread has: [`show`], run on the window's event loop.
///
/// Nothing happens if the event loop or the window has gone.
///
/// # Arguments
///
/// * `window` - A weak handle on the window.
/// * `shown`  - What the pass reported.
pub fn show_on(window: &slint::Weak<WatchWindow>, shown: Shown) {
    let window = window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(window) = window.upgrade() {
            show(&window, &shown);
        }
    });
}

/// What the button says while tcspecial is not running, which is how the
/// window opens.
pub const START: &str = "Start tcspecial";

/// And while it is.
pub const STOP: &str = "Stop tcspecial";

/// The vehicle, as a program this window starts and stops.
///
/// The beacon is what the vehicle sends of its own accord, so a button that
/// starts it and stops it is the whole of what there is to watch: the
/// indicator goes out a little after the vehicle stops, and comes back with
/// its first beacon.
///
/// The program is run itself and not through `cargo run`. Stopping is
/// `Child::kill`, and killing cargo would leave the tcspecial it started
/// running, holding the beacon port, with nothing left that knows it is
/// there.
pub struct Vehicle {
    program: std::path::PathBuf,
    args: Vec<String>,
    running: Option<tcsos::process::Child>,
}

impl Vehicle {
    /// A vehicle that is this program with these arguments, not running yet.
    ///
    /// # Arguments
    ///
    /// * `program` - The program to run.
    /// * `args`    - Its arguments.
    ///
    /// # Returns
    ///
    /// The vehicle, stopped.
    pub fn new(
        program: impl Into<std::path::PathBuf>,
        args: &[&str],
    ) -> Vehicle {
        Vehicle {
            program: program.into(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
            running: None,
        }
    }

    /// tcspecial on this configuration, being the `tcspecial` beside this
    /// program: `cargo build` puts the two in one directory.
    ///
    /// Told `--quiet` unless `verbose`, so that the console is this
    /// program's: tcspecial's startup summary is for somebody watching the
    /// vehicle start, and what stops it starting it says either way. Its
    /// mode is the one the example's simulator file, beside the
    /// configuration, states: `all`, as every example's is. The example's
    /// device is a network node, a real device the mode does not count, so
    /// nothing the mode counts is real and `all` refuses nothing.
    ///
    /// # Arguments
    ///
    /// * `configuration` - The configuration file tcspecial is to read.
    /// * `verbose`       - Whether to let tcspecial print its startup
    ///                     summary.
    /// * `memlock`       - Whether tcspecial is to lock its memory into
    ///                     RAM, as it does unless given `--no-memlock`.
    ///
    /// # Returns
    ///
    /// The vehicle, not running yet.
    ///
    /// # Errors
    ///
    /// A message saying where this program is cannot be told, or that there
    /// is no tcspecial beside it and how to build one.
    pub fn beside_this_program(
        configuration: &str,
        verbose: bool,
        memlock: bool,
    ) -> Result<Vehicle, String> {
        let here = tcsos::env::current_exe().map_err(|e| {
            format!("cannot tell where this program is, to find tcspecial: {e}")
        })?;
        let program = here.with_file_name("tcspecial");
        if !tcsos::fs::is_file(&program) {
            return Err(format!(
                "there is no tcspecial at {}: build it with \
                 `cargo build --bin tcspecial --bin tcsload`",
                program.display()
            ));
        }
        let mut args = Vec::new();
        if !verbose {
            args.push("--quiet");
        }
        if !memlock {
            args.push("--no-memlock");
        }
        args.push(configuration);
        Ok(Vehicle::new(program, &args))
    }

    /// Whether it is running, as far as this window knows.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The process id of the vehicle while it is running.
    pub fn id(&self) -> Option<u32> {
        self.running.as_ref().map(|child| child.id())
    }

    /// What the button says now.
    ///
    /// # Returns
    ///
    /// [`STOP`] while the vehicle is running, [`START`] while it is not.
    pub fn label(&self) -> &'static str {
        if self.is_running() {
            STOP
        } else {
            START
        }
    }

    /// What a click does: start it if it is not running, and stop it if it
    /// is.
    ///
    /// # Errors
    ///
    /// What [`Vehicle::start`] or [`Vehicle::stop`] says went wrong.
    pub fn toggle(&mut self) -> Result<(), String> {
        if self.is_running() {
            self.stop()
        } else {
            self.start()
        }
    }

    /// Start it.
    ///
    /// Told to die with this program, by the kernel: a window closed is
    /// stopped by [`Drop`], but one killed or crashed runs no code at all,
    /// and the vehicle it left would go on beaconing with no button to stop
    /// it. A vehicle already running is left as it is.
    ///
    /// # Errors
    ///
    /// A message saying the program cannot be started, and why.
    pub fn start(&mut self) -> Result<(), String> {
        if self.is_running() {
            return Ok(());
        }
        let mut command = tcsos::process::Command::new(&self.program);
        command.args(&self.args);
        // Killed when this window goes, so that a vehicle is never left
        // beaconing with no button to stop it.
        tcsos::child::dies_with_parent(
            &mut command,
            tcsos::child::Ending::Kill,
            "the window that started it has already gone",
        );
        let child = command.spawn().map_err(|e| {
            format!("{} cannot be started: {e}", self.program.display())
        })?;
        self.running = Some(child);
        Ok(())
    }

    /// Something to sleep on until the running vehicle ends.
    ///
    /// # Returns
    ///
    /// The watch, or `None` where none is running or the system will not
    /// watch it.
    pub fn end_watch(&self) -> Option<tcsos::process::EndWatch> {
        self.running
            .as_ref()
            .and_then(|child| tcsos::process::EndWatch::of(child).ok())
    }

    /// Stop it, with `kill()`, and wait for it to be gone.
    ///
    /// Waited for, so that it is reaped rather than left a zombie, and so
    /// that the beacon port is free by the time the button offers to start it
    /// again. A vehicle not running is left as it is.
    ///
    /// # Errors
    ///
    /// A message saying it cannot be killed, or was killed and cannot be
    /// waited for.
    pub fn stop(&mut self) -> Result<(), String> {
        let Some(mut child) = self.running.take() else {
            return Ok(());
        };
        let killed = child.kill();
        let waited = child.wait();
        killed.map_err(|e| format!("tcspecial cannot be stopped: {e}"))?;
        waited.map_err(|e| {
            format!("tcspecial was stopped and cannot be waited for: {e}")
        })?;
        Ok(())
    }

    /// Whether it stopped of its own accord, and how, where it did.
    ///
    /// A vehicle that exits by itself -- a configuration it refuses, a port
    /// already taken -- leaves this as it was before it was started, so the
    /// button does not go on offering to stop something that is not there.
    ///
    /// # Returns
    ///
    /// `None` while it is running or was never started. Otherwise `Ok` is the
    /// vehicle having stopped, with how, which is news; `Err` is its state
    /// being unknowable, which is a fault, and it is then stopped, so that a
    /// quiet program can still say the one and not the other.
    pub fn exited(&mut self) -> Option<Result<String, String>> {
        let child = self.running.as_mut()?;
        match child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => {
                self.running = None;
                Some(Ok(format!("tcspecial stopped by itself: {status}")))
            }
            Err(e) => {
                let _ = self.stop();
                Some(Err(format!(
                    "tcspecial could not be asked whether it is running, so \
                     it was stopped: {e}"
                )))
            }
        }
    }
}

impl Drop for Vehicle {
    /// A window that closes stops the vehicle it started.
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Join the window's button to a vehicle: a click starts or stops it and the
/// button says what the next click will do. A vehicle it starts is watched,
/// on a thread that sleeps until it ends, and its end calls the window's
/// `vehicle-ended`.
///
/// Here rather than in the program so that a test can press the button.
/// Something that cannot be done is said on stderr, and the button says
/// what is true afterwards whichever way it went.
///
/// # Arguments
///
/// * `window`  - The window whose button is joined.
/// * `vehicle` - The vehicle the button starts and stops, shared with the
///               rest of the program.
pub fn wire(
    window: &WatchWindow,
    vehicle: std::rc::Rc<std::cell::RefCell<Vehicle>>,
) {
    window.set_start_label(START.into());
    window.set_stop_label(STOP.into());
    window.set_tcspecial_label(vehicle.borrow().label().into());
    let weak = window.as_weak();
    window.on_tcspecial_clicked(move || {
        let mut vehicle = vehicle.borrow_mut();
        if let Err(why) = vehicle.toggle() {
            eprintln!("{why}");
        }
        if let Some(ending) = vehicle.end_watch() {
            let told = weak.clone();
            tcsos::thread::spawn(move || {
                if ending.wait(None).is_ok() {
                    // Where the window has gone, nobody is to be told.
                    let _ = told.upgrade_in_event_loop(|window| {
                        window.invoke_vehicle_ended()
                    });
                }
            });
        }
        if let Some(window) = weak.upgrade() {
            window.set_tcspecial_label(vehicle.label().into());
        }
    });
}

/// Look whether the vehicle has stopped of its own accord, and put the
/// button back if it has.
///
/// That it stopped is said only when `verbose`: the button already says so,
/// and tcspecial says why on its own stderr. That it could not be asked is
/// said always, being a fault.
///
/// # Arguments
///
/// * `window`  - The window whose button is put back.
/// * `vehicle` - The vehicle to look at.
/// * `verbose` - Whether to say that it stopped.
pub fn notice_exit(window: &WatchWindow, vehicle: &mut Vehicle, verbose: bool) {
    if let Some(how) = vehicle.exited() {
        match how {
            Ok(stopped) if verbose => eprintln!("{stopped}"),
            Ok(_) => {}
            Err(fault) => eprintln!("{fault}"),
        }
        window.set_tcspecial_label(vehicle.label().into());
    }
}
