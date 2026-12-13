//! The beacon watch, on a thread of its own as a station runs it, keeping
//! the match a station's commands wait for, and telling the test of each
//! beacon so that the test sleeps until the one it waits for.

// Each test binary builds every module of `common` and uses some of it, as
// `flown` says.
#![allow(dead_code)]

use std::sync::mpsc::{self, Receiver};
use tcsmoc::beacon::{self, Arrived, Schedule};
use tcsmoc::matched::Matched;
use tcsos::time::{Duration, Instant};
use tcsprotocol::config_digest::ConfigDigest;
use tcsprotocol::graph::Graph;

/// What a beacon said, as the test is told of it.
#[derive(Debug, Clone, Copy)]
pub struct Said {
    /// Whether it said to ask the vehicle's status.
    pub ask_status: bool,
    /// Whether the station was matched for commanding once it was heard.
    pub for_commanding: bool,
}

/// The watch: the match it keeps, and what it tells the test.
pub struct Watch {
    /// The match, which the station's client is opened with.
    pub matched: Matched,
    /// Each beacon, as it is heard.
    said: Receiver<Said>,
}

impl Watch {
    /// Starts watching for the beacons of the configuration `graph` is,
    /// whose checksum is `digest`.
    ///
    /// # Arguments
    ///
    /// * `graph`  - The configuration.
    /// * `digest` - Its checksum.
    ///
    /// # Returns
    ///
    /// The watch, its thread running until the test stops listening.
    ///
    /// # Panics
    ///
    /// If the beacons cannot be received, or the configuration sends none.
    pub fn start(graph: &Graph, digest: ConfigDigest) -> Watch {
        let matched = Matched::for_configuration(digest);
        let mut beacons =
            beacon::open(graph, Schedule::standard(), Some(digest))
                .expect("beacons can be received")
                .expect("the configuration sends beacons");
        let (told, said) = mpsc::channel::<Said>();
        let keeping = matched.clone();
        tcsos::thread::spawn(move || loop {
            let pass = beacons.pass();
            keeping.heard(pass);
            if pass.arrived == Arrived::Beacon {
                let heard = Said {
                    ask_status: pass.ask_status,
                    for_commanding: keeping.for_commanding(),
                };
                if told.send(heard).is_err() {
                    return;
                }
            }
        });
        Watch { matched, said }
    }

    /// Sleeps until a beacon is heard that `wanted` says is the one, for 20
    /// seconds at most.
    ///
    /// # Arguments
    ///
    /// * `what`   - What is waited for, as a failure says it.
    /// * `wanted` - Whether a beacon's saying is the one.
    ///
    /// # Panics
    ///
    /// If none is heard in that time.
    pub fn until(&self, what: &str, wanted: impl Fn(Said) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.said.recv_timeout(left) {
                Ok(said) if wanted(said) => return,
                Ok(_) => {}
                Err(_) => panic!("no beacon said {what} within 20 s"),
            }
        }
    }
}
