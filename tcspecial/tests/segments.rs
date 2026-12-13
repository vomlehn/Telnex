//! Every filled telemetry log segment is handed to `segsend`, so the log
//! directory does not fill as the vehicle runs.
//!
//! Through tcspecial itself and the `segsend` built beside it, which deletes
//! what it is given: beacons a few milliseconds apart into segments a few
//! hundred bytes long fill a segment every handful of beacons, and the
//! directory should hold no more than the segment being written and the
//! one, perhaps, that `segsend` is dealing with.

use tcsos::process::{Child, Command, Stdio};
use tcsos::time::Duration;

/// A port nothing holds, for a program to bind, never given twice in this
/// test's process: see `tcs_testing`, which says why a port let go is not
/// enough.
fn free() -> u16 {
    tcs_testing::free()
}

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

#[test]
fn filled_segments_are_handed_to_segsend_and_leave_the_directory() {
    let dir = tempfile::tempdir().expect("a directory");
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

    let mut vehicle = Running(
        Command::new(env!("CARGO_BIN_EXE_tcspecial"))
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
            .spawn()
            .expect("tcspecial runs"),
    );

    // Long enough for a few hundred beacons, a few dozen segments: a
    // directory that kept them would hold that many.
    // Counted again each time the directory changes, for the whole time.
    let mut most = 0;
    tcsos::fs::DirWatch::new(&[logs.as_path()], tcsos::fs::Changes::Contents)
        .expect("the log directory watched")
        .until(Duration::from_secs(2), || {
            let here = tcsos::fs::read_dir(&logs)
                .expect("the log directory")
                .count();
            most = most.max(here);
            None::<()>
        })
        .expect("it waits");
    assert!(most > 0, "nothing was ever written to {}", logs.display());
    // Still running: a directory left small by a vehicle that died filling
    // its first segments -- a thread whose stack was too small for rolling
    // the log over, say -- is no directory kept small.
    assert!(
        matches!(vehicle.0.try_wait(), Ok(None)),
        "tcspecial stopped while writing its log: see what it said above"
    );
    let here: Vec<String> = tcsos::fs::read_dir(&logs)
        .expect("the log directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert!(
        here.len() <= 3,
        "filled segments are being kept rather than handed over: {here:?}"
    );
}
