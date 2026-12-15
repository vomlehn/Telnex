//! What one tcspecial maps running one configuration, part by part and
//! node by node: asked of a tcspecial this starts, or read from an answer
//! saved from Yamcs.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tcsmoc::memory::{Breakdown, Part};
use tcsprotocol::graph::Graph;
use tcsprotocol::{NodeId, ProcessMemory, ThreadRole, ThreadStack};

/// What one tcspecial maps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measurement {
    /// Everything mapped, in bytes: what a lock of everything is held to.
    pub mapped: u64,
    /// Each part's size, in bytes, by its name, in the order of
    /// `tcsmoc::memory::Part::ALL`.
    pub parts: Vec<(String, u64)>,
    /// What of the heap each node built, in bytes, by what its thread is
    /// called: `node NAME` or `ground link NAME`, in that name's order.
    pub built: Vec<(String, u64)>,
    /// The deepest any node's thread has been into its stack, in bytes,
    /// which `thread_stack` is set from.
    pub deepest_node: u64,
    /// The stack each node's thread was given, in bytes.
    pub node_stack: u64,
}

impl Measurement {
    /// What an answer to QUERY_THREADS says, the nodes named by the
    /// configuration it was answered under.
    ///
    /// # Arguments
    ///
    /// * `memory`  - The process's memory.
    /// * `threads` - Every thread.
    /// * `graph`   - The configuration, which names the nodes.
    ///
    /// # Returns
    ///
    /// The measurement; a node the configuration has no name for is named
    /// by its id.
    pub fn of(
        memory: &ProcessMemory,
        threads: &[ThreadStack],
        graph: &Graph,
    ) -> Measurement {
        let ids = tcsprotocol::graph::telemetry::ids(graph);
        let name_of = |node: NodeId| {
            ids.iter()
                .find(|(_, id)| **id == node.0 as usize)
                .map_or_else(|| format!("#{}", node.0), |(n, _)| n.clone())
        };
        let breakdown = Breakdown::of(memory, threads);
        let mut built: Vec<(String, u64)> = breakdown
            .built
            .iter()
            .map(|b| (format!("{} {}", b.role, name_of(b.node)), b.bytes))
            .collect();
        // By name, so that a baseline written from one is the same file
        // however the threads happened to start.
        built.sort();
        let nodes = threads.iter().filter(|t| t.role == ThreadRole::Node);
        Measurement {
            mapped: breakdown.mapped,
            parts: Part::ALL
                .into_iter()
                .map(|part| (part.name().to_string(), breakdown.part(part)))
                .collect(),
            built,
            deepest_node: nodes
                .clone()
                .map(|t| u64::from(t.deepest))
                .max()
                .unwrap_or(0),
            node_stack: nodes.map(|t| u64::from(t.stack)).max().unwrap_or(0),
        }
    }
}

/// tcspecial, stopped however measuring it ends: one left running would
/// hold its ports into the next measurement.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // A child this started, which SIGTERM stops with its own child.
        let _ = tcsos::process::terminate(self.0.id());
        let _ = self.0.wait();
    }
}

/// Starts tcspecial on a configuration, asks it QUERY_THREADS once it
/// answers, and stops it.
///
/// tcspecial is run with `--no-memlock`, so that a desk whose limit on
/// locked memory is smaller than what it maps can measure it: what is
/// mapped is the same locked or not. Its simulator file is the one beside
/// the configuration, as when it is run by hand.
///
/// # Arguments
///
/// * `tcspecial`     - The program.
/// * `configuration` - The configuration.
/// * `patience`      - How long to wait for it to answer.
///
/// # Returns
///
/// What it maps.
///
/// # Errors
///
/// What is wrong, to print: a configuration that does not load or has no
/// command link, a tcspecial that will not start or stops, with what it
/// said, or one that does not answer.
pub fn measure(
    tcspecial: &Path,
    configuration: &Path,
    patience: Duration,
) -> Result<Measurement, String> {
    let shown = configuration.display();
    let graph =
        Graph::load(configuration).map_err(|e| format!("{shown}: {e}"))?;
    let digest = tcsprotocol::digest_of_graph(&graph)
        .map_err(|e| format!("{shown}: {e}"))?;
    let links = tcsmoc::command_links_of(&graph)
        .map_err(|e| format!("{shown}: {e}"))?
        .ok_or_else(|| {
            format!("{shown}: has no tcspecial section, so nothing to ask")
        })?;

    if links.framing.is_some() {
        return Err(format!(
            "{shown}: answers to Yamcs, in CCSDS Space Packets, whose beacons \
             a station of tcsmoc's cannot read: measure it through Yamcs, \
             with the memusage example's --save, and give tcs-memory what it \
             saved with --answer"
        ));
    }
    // The telemetry log's directory, which tcspecial refuses to start
    // without and an example names under /tmp, made as running the
    // example by hand makes it.
    if let Some(dir) =
        log_directory_of(&graph).map_err(|e| format!("{shown}: {e}"))?
    {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("{shown}: its log directory, {dir}: {e}"))?;
    }
    // The station's beacon watch, listening before tcspecial starts so
    // that its first beacon is heard: what the station is matched by, and
    // tcspecial answers QUERY_THREADS only to a station matched with it.
    let interval = tcsprotocol::graph::parameters::beacon_interval_of(&graph)
        .map_err(|e| format!("{shown}: {e}"))?
        .unwrap_or(tcsmoc::beacon::STANDARD_INTERVAL);
    let mut beacons = tcsmoc::beacon::open(
        &graph,
        tcsmoc::beacon::Schedule::for_interval(interval),
        Some(digest),
    )
    .map_err(|e| format!("{shown}: {e}"))?
    .ok_or_else(|| format!("{shown}: sends no beacons, so nothing to ask"))?;

    let mut child = Command::new(tcspecial)
        .arg(configuration)
        .arg("--no-memlock")
        .arg("--quiet")
        .env_remove("RUST_LOG")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: will not start: {e}", tcspecial.display()))?;
    // What it says is read as it says it, so that a full pipe never stops
    // it, and shown only where it stops.
    let said = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = err.read_to_string(&mut text);
            text
        })
    });
    // Its end wakes the beacon watch, so that a tcspecial that stops
    // before its first beacon is seen to have stopped: the watch, having
    // heard nothing, would otherwise wait for ever for a beacon or a change
    // of stage that never comes. The thread sleeps on the child's pidfd and
    // ends with the child, which Running stops however this ends.
    let mut running = Running(child);
    let ending = tcsos::process::EndWatch::of(&running.0)
        .map_err(|e| format!("{shown}: cannot watch tcspecial: {e}"))?;
    let waker = beacons
        .waker()
        .map_err(|e| format!("{shown}: cannot watch tcspecial: {e}"))?;
    std::thread::spawn(move || {
        if ending.wait(None).unwrap_or(false) {
            let _ = waker.wake();
        }
    });
    let stopped = |running: &mut Running| -> Option<String> {
        match running.0.try_wait() {
            Ok(Some(status)) => Some(format!(
                "{}: tcspecial stopped ({status}) before it answered",
                shown
            )),
            _ => None,
        }
    };

    let matched = tcsmoc::matched::Matched::for_configuration(digest);
    let mut client = tcsmoc::TcsClient::open(&links, matched.clone())
        .map_err(|e| format!("{shown}: the command link: {e}"))?;
    let by = Instant::now() + patience;
    // Each pass waits for a beacon, or for the moment the watch's stage
    // would change: what is waited on is tcspecial, never a clock. A
    // beacon heard is answered with a CONNECT, as a station does, and the
    // next beacon, its restart flag cleared by it, matches the station.
    let answered = loop {
        if let Some(why) = stopped(&mut running) {
            break Err(why);
        }
        if Instant::now() >= by {
            break Err(format!(
                "{shown}: tcspecial was not matched with in {} s",
                patience.as_secs()
            ));
        }
        let found = beacons.pass();
        matched.heard(found);
        if matched.for_commanding() {
            break client.threads().map_err(|e| format!("{shown}: {e}"));
        }
        if found.at.is_some() {
            // Refused or unanswered is tried again at the next beacon.
            let _ = client.connect(digest);
        }
    };
    let _ = client.close();
    match answered {
        Ok((threads, memory)) => Ok(Measurement::of(&memory, &threads, &graph)),
        Err(why) => {
            drop(running);
            let text = said.and_then(|t| t.join().ok()).unwrap_or_default();
            let text = text.trim();
            if text.is_empty() {
                Err(why)
            } else {
                Err(format!("{why}; it said:\n{text}"))
            }
        }
    }
}

/// The directory a configuration's telemetry log is written to.
///
/// # Arguments
///
/// * `graph` - The configuration.
///
/// # Returns
///
/// The directory; `None` where it keeps no log.
///
/// # Errors
///
/// What is wrong with its tcspecial section.
fn log_directory_of(graph: &Graph) -> Result<Option<String>, String> {
    use tcsprotocol::graph::parameters::{ci_config_of, flatten};
    let Some(section) = graph.tcspecial.as_ref() else {
        return Ok(None);
    };
    Ok(ci_config_of(&flatten(section))?.to_ci_config()?.log_dir)
}

/// An answer to QUERY_THREADS as `tcsmoc.yamcs_ground.query_threads` gives
/// one and the memusage example saves it, every thread in it.
#[derive(Debug, serde::Deserialize)]
struct Saved {
    /// Everything mapped.
    mapped: u64,
    /// The program's own file.
    code: u64,
    /// Every other file.
    libraries: u64,
    /// The first thread's stack.
    main_stack: u64,
    /// The heap handed out.
    heap_in_use: u64,
    /// The heap free.
    heap_free: u64,
    /// The blocks mapped one by one.
    large_blocks: u64,
    /// Every thread.
    threads: Vec<SavedThread>,
}

/// One thread of a [`Saved`] answer.
#[derive(Debug, serde::Deserialize)]
struct SavedThread {
    /// Its role, as the mission database labels it: `Node`, `GroundLink`.
    role: String,
    /// Its node's id.
    node: u32,
    /// Its stack.
    stack: u32,
    /// The deepest it has been into it.
    deepest: u32,
    /// What its node built.
    built: u32,
}

/// What an answer saved from Yamcs says, as a vehicle's is measured.
///
/// # Arguments
///
/// * `text`  - The answer, as JSON: see the memusage example's `--save`.
/// * `graph` - The configuration it was answered under.
///
/// # Returns
///
/// The measurement.
///
/// # Errors
///
/// What is wrong with the text, or a role the mission database has not got.
pub fn of_answer(text: &str, graph: &Graph) -> Result<Measurement, String> {
    let saved: Saved = serde_json::from_str(text)
        .map_err(|e| format!("not an answer to QUERY_THREADS: {e}"))?;
    let memory = ProcessMemory {
        mapped: saved.mapped,
        code: saved.code,
        libraries: saved.libraries,
        main_stack: saved.main_stack,
        heap_in_use: saved.heap_in_use,
        heap_free: saved.heap_free,
        large_blocks: saved.large_blocks,
        ..ProcessMemory::default()
    };
    let threads = saved
        .threads
        .iter()
        .map(|t| {
            let role = ThreadRole::of_label(&t.role).ok_or_else(|| {
                format!("no thread role is labelled {:?}", t.role)
            })?;
            Ok(ThreadStack {
                role,
                node: NodeId(t.node),
                stack: t.stack,
                deepest: t.deepest,
                built: t.built,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Measurement::of(&memory, &threads, graph))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tcspecial that stops before its first beacon is said to have
    /// stopped. Before, the beacon watch, having heard nothing, waited for
    /// ever and the measurement never ended; the bound on the wait here
    /// only turns that hang into a failure.
    #[test]
    fn a_tcspecial_that_stops_at_once_is_said_to_have_stopped() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(measure(
                Path::new("/bin/false"),
                Path::new(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../examples/ping/ping.ytcs"
                )),
                Duration::from_secs(3600),
            ));
        });
        let said = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("the measurement ended")
            .expect_err("nothing was measured");
        assert!(said.contains("tcspecial stopped"), "{said}");
    }

    /// The ping example's configuration, which names two nodes.
    ///
    /// # Returns
    ///
    /// The configuration, loaded.
    fn ping() -> Graph {
        Graph::load(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/ping/ping.ytcs"
        ))
        .expect("the ping example loads")
    }

    /// An answer saved from Yamcs is read as one asked of tcspecial is,
    /// its nodes named by the configuration, and the deepest node thread
    /// found among them.
    #[test]
    fn an_answer_saved_from_yamcs_is_measured() {
        let graph = ping();
        let ids = tcsprotocol::graph::telemetry::ids(&graph);
        let (name, id) = ids.iter().next().expect("a node");
        let text = format!(
            r#"{{"mapped": 9000000, "code": 3000000, "libraries": 2000000,
            "main_stack": 270000, "heap_in_use": 1000000, "heap_free": 1000,
            "large_blocks": 0, "resident": 1, "status": "Success",
            "threads": [
              {{"role": "Main", "node": 4294967295, "stack": 8000000,
                "deepest": 40000, "built": 0}},
              {{"role": "Node", "node": {id}, "stack": 65536,
                "deepest": 9000, "built": 20000}},
              {{"role": "GroundLink", "node": {id}, "stack": 65536,
                "deepest": 7000, "built": 140000}}]}}"#
        );
        let m = of_answer(&text, &graph).expect("measured");
        assert_eq!(m.mapped, 9_000_000);
        assert_eq!(m.parts[0], ("code".to_string(), 3_000_000));
        assert_eq!(m.parts.iter().map(|(_, b)| b).sum::<u64>(), 9_000_000);
        // By name: "ground link" sorts before "node".
        assert_eq!(m.built[0], (format!("ground link {name}"), 140_000));
        assert_eq!(m.built[1], (format!("node {name}"), 20_000));
        assert_eq!((m.deepest_node, m.node_stack), (9_000, 65_536));
    }

    /// What is not an answer, or names a role there is none of, is refused
    /// saying so.
    #[test]
    fn what_is_not_an_answer_is_refused() {
        let graph = ping();
        let e = of_answer("{}", &graph).expect_err("refused");
        assert!(e.contains("not an answer"), "{e}");
        let e = of_answer(
            r#"{"mapped": 1, "code": 0, "libraries": 0, "main_stack": 0,
            "heap_in_use": 0, "heap_free": 0, "large_blocks": 0,
            "threads": [{"role": "Watcher", "node": 0, "stack": 1,
            "deepest": 0, "built": 0}]}"#,
            &graph,
        )
        .expect_err("refused");
        assert!(e.contains("Watcher"), "{e}");
    }
}
