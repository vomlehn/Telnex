//! A vehicle without `segsend` runs on, says so, and leaves its filled
//! segments for the next start that has it.
//!
//! tcspecial and tcsload are copied into a directory of their own, with no
//! `segsend` beside them, which is what a vehicle whose `segsend` was never
//! installed, or was removed, looks like. Its beacons' status flag says to
//! ask, QUERY_STATUS answers that `segsend` is not there, and the log
//! directory fills with segments renamed out of the log rather than handed
//! over.

use std::path::Path;
use tcsos::process::{Child, Command, Stdio};
use tcsos::time::Duration;

use tcsmoc::{command_links_of, CommandStatus, TcsClient};
use tcsprotocol::config_digest::digest_of_graph;
use tcsprotocol::graph::Graph;
use tcsprotocol::status::ErrorNumber;

mod common;
use common::free;

/// tcspecial, stopped however the test ends: a vehicle left running would
/// hold its ports into the next test.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // A child this test started.
        let _ = tcsos::process::terminate(self.0.id());
        let _ = self.0.wait();
    }
}

/// Copies one of the programs this crate builds into `dir`.
///
/// # Arguments
///
/// * `program` - Its path, as Cargo gives it.
/// * `dir`     - Where the copy goes, under the same name.
///
/// # Returns
///
/// The copy's path.
///
/// # Panics
///
/// If it cannot be copied.
fn copied(program: &str, dir: &Path) -> std::path::PathBuf {
    let from = Path::new(program);
    let to = dir.join(from.file_name().expect("a program's name"));
    tcsos::fs::copy(from, &to).expect("the program is copied");
    to
}

#[test]
fn a_vehicle_without_segsend_runs_on_and_says_so() {
    // Under Cargo's target directory, on disk: the copies are large.
    let dir =
        tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a directory");
    let tcspecial = copied(env!("CARGO_BIN_EXE_tcspecial"), dir.path());
    copied(env!("CARGO_BIN_EXE_tcsload"), dir.path());
    assert!(tcsos::fs::metadata(dir.path().join("segsend")).is_err());

    let logs = dir.path().join("telemetry");
    tcsos::fs::create_dir(&logs).expect("the log directory");
    let configuration = dir.path().join("vehicle.ytcs");
    let state = dir.path().join("tcspecial.state").display().to_string();
    let at = || format!("127.0.0.1:{}", free());
    tcsos::fs::write(
        &configuration,
        format!(
            "tcspecial:
  gateway: radio
  interface: \"f15fb48a4356b5fb0a946594c2429773\"
  beacon: {{ default_interval: \"5 ms\", reset_interval: \"5 ms\", \
  recv: \"{}\", send: \"{}\" }}
  log: {{ directory: \"{}\", segment_size: \"512\" }}
  device_command: {{ dest_base: \"{}\", source_base: \"{}\" }}
  device_telemetry: {{ dest_base: \"{}\", source_base: \"{}\" }}
  state_file: \"{state}\"
  max_consolidator_inputs: \"32\"
  tcs_cmd: {{ recv: \"{}\", send: \"{}\" }}
",
            at(),
            at(),
            logs.display(),
            at(),
            at(),
            at(),
            at(),
            at(),
            at()
        ),
    )
    .expect("written");
    let graph = Graph::load(&configuration).expect("it reads");
    let digest = digest_of_graph(&graph).expect("a digest");

    let mut vehicle = Running(
        Command::new(&tcspecial)
            .arg(&configuration)
            .arg("--quiet")
            .env(
                "DEVICE_SIM_YAML",
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/simulate/all-sim.yaml"
                ),
            )
            .env_remove("RUST_LOG")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("tcspecial runs"),
    );

    // The beacon watch, keeping the match its commands wait for.
    let watch = common::beacons::Watch::start(&graph, digest);
    let matched = watch.matched.clone();
    watch.until("to ask the vehicle's status", |said| said.ask_status);

    // CONNECT, and then QUERY_STATUS, which only a matched station sends.
    let links = command_links_of(&graph)
        .expect("the links read")
        .expect("the configuration states them");
    let mut client =
        TcsClient::open(&links, matched.clone()).expect("the client opens");
    client.set_timeout(Duration::from_millis(500));
    let mut answered = None;
    for _ in 0..20 {
        if let Ok(read) = client.connect(digest) {
            answered = Some(read);
            break;
        }
    }
    answered.expect("the CONNECT is answered");
    watch.until("the station matched for commanding", |said| {
        said.for_commanding
    });
    let (status, said) = client.query_status().expect("the status is asked");
    assert_eq!(status, CommandStatus::Success);
    assert_eq!(said.segsend, ErrorNumber::NotFound);

    // Long enough for a few dozen segments, which are left in the
    // directory, renamed out of the log, for the next start with segsend.
    // Counted again each time the directory changes.
    let mut left = 0;
    tcsos::fs::DirWatch::new(&[logs.as_path()], tcsos::fs::Changes::Contents)
        .expect("the log directory watched")
        .until(Duration::from_secs(2), || {
            left = tcsos::fs::read_dir(&logs)
                .expect("the log directory")
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .ends_with(tcspecial::segsend::PENDING_SUFFIX)
                })
                .count();
            (left > 3).then_some(())
        })
        .expect("it waits");
    assert!(left > 3, "filled segments are left in {}", logs.display());
    assert!(
        matches!(vehicle.0.try_wait(), Ok(None)),
        "tcspecial runs on without segsend"
    );
}
