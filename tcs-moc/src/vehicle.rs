//! The MOC's view of the vehicle: running a configuration.
//!
//! A vehicle is a graph of nodes, and what the window shows is that graph: each
//! node drawn into a gateway node sends to the gateway node's `ground_base`
//! plus its node id, and each device nothing touches sends over
//! `device_telemetry` -- see `tcsprotocol::graph::telemetry`. So there is
//! one panel per source, filled through `tcsmoc::gateway`, the same
//! function call any ground software uses.
//!
//! # What the buttons send
//!
//! The vehicle takes commands on two links, and binds the second once for
//! every node, the node's id in the message saying which -- see
//! `tcsprotocol::NodeId`. So Enable and Disable on a panel are START_NODE
//! and STOP_NODE about the node that panel is for, by the node id the panel
//! already shows.
//!
//! The unit is a node and not a device, which is what makes this worth
//! having: a computation, a log and a sensor are each something the operator
//! can stop. A STOP_NODE is answered once the node has stopped *and* given up
//! what it held, so a success means its device, bus address or socket is free.
//!
//! # Why the digests have to agree first
//!
//! A node id means a position in the configuration the two ends read. What
//! makes them mean the same node by one id is the digest, which is computed
//! over the configuration including the order the nodes appear in -- so two
//! ends whose digests agree cannot disagree about which node an id names, and
//! two whose digests differ almost certainly do. A command sent under that
//! misunderstanding would stop something nobody chose.
//!
//! CONNECT is where the two digests are compared, and it is sent as soon as
//! the link comes up. Until it has agreed, the panels' buttons refuse: see
//! [`Agreed`].
//!
//! What stays the same is everything else the window does: the panels, the
//! grid they sit in, tcspecial and tcs-sim started on the same file, and Quit.

use std::collections::BTreeMap;
use std::rc::Rc;
use tcsos::sync::atomic::{AtomicBool, Ordering};
use tcsos::sync::{Arc, Mutex};
use tcsos::thread;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use tcs_ui::PingShown;
use tcs_verify::startup::Startup;
use tcsmoc::gateway::GatewayReceiver;
use tcsmoc::gateway::DATUM_BYTES;
use tcsmoc::matched::Matched;
use tcsmoc::ping::{Pinger, Uplink};
use tcsmoc::simulator;
use tcsprotocol::consolidation::Layout;
use tcsprotocol::graph::reach::reach_of;
use tcsprotocol::graph::telemetry::{self, Reaches, Telemetered, Via};
use tcsprotocol::graph::Graph;
use tcsprotocol::link_type::LinkType;
use tcsprotocol::node::physical::terminal::{Direction, Kind, Said, Terminal};
use tcsprotocol::ready::SetUpFor;
use tcsprotocol::sim_config::SimConfigFile;
use tcsprotocol::simulate::Mode;
use tcsprotocol::unit::Unit;
use tcsprotocol::{DHSample, Timestamp};

use crate::beacon_receive::BeaconReceive;
use crate::ci_link::{CiLink, Commanded};
use crate::oc_link::{Arrival, Arrivals};
use crate::plot::{self, Plot, Plotted};
use crate::{
    ask_for_the_edge, child_program, grid_shape, handle_close, handle_quit,
    installed_directory, present, show_arrivals, stop, window_size, Colors,
    DHInfo, Edge, MainWindow, MenuAction, PingWindow, PlotWindow,
    ProcessManager, Sizes, Theme, CHILDREN, CONNECTED_STATUS,
    DISCONNECTED_STATUS, ERROR_STATUS, NO_TRANSFER_TIME,
    PANEL_REFRESH_INTERVAL,
};

/// What the window says of ARM Restart and Initiate restart pressed where
/// its configuration could not be digested: they name the configuration to
/// restart onto by its checksum, and there is none to name.
const NO_TARGET: &str = "this window's configuration could not be digested, \
                         so there is no checksum to restart onto: name a \
                         configuration file or a checksum as the restart \
                         target";

/// What ARM Restart and Initiate restart restart onto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RestartTarget {
    /// The configuration's checksum, which the two commands carry.
    pub(crate) digest: tcsprotocol::ConfigDigest,
    /// The file it was read from, where the operator named one.
    pub(crate) file: Option<std::path::PathBuf>,
    /// Whether it is this window's own configuration.
    pub(crate) own: bool,
}

impl RestartTarget {
    /// Says what the target is, for the operator: its checksum, and its
    /// file or that it is this window's own.
    ///
    /// # Returns
    ///
    /// The words.
    pub(crate) fn said(&self) -> String {
        match (&self.file, self.own) {
            (_, true) => {
                format!("md5 {}, this window's configuration", self.digest)
            }
            (Some(file), false) => {
                format!("md5 {}, {}", self.digest, file.display())
            }
            (None, false) => format!("md5 {}", self.digest),
        }
    }
}

/// Reads the restart target the operator typed.
///
/// Nothing is this window's own configuration. 32 lower-case hex digits are
/// a checksum, taken as it is: the vehicle refuses one it does not hold.
/// Anything else is a configuration file, checked as tcs-verify checks one --
/// the checks tcspecial runs as it loads it -- and refused with the problems
/// found, so that the operator does not arm a restart onto a configuration
/// the vehicle would refuse; its checksum is then computed from it.
///
/// # Arguments
///
/// * `said` - What the target field holds.
/// * `ours` - This window's configuration's checksum, where it has one.
///
/// # Returns
///
/// The target.
///
/// # Errors
///
/// Why it is not one: no checksum of this window's to default to, a file
/// that cannot be read, or the problems the checks found.
pub(crate) fn restart_target_of(
    said: &str,
    ours: Option<tcsprotocol::ConfigDigest>,
) -> Result<RestartTarget, String> {
    let said = said.trim();
    if said.is_empty() {
        return ours
            .map(|digest| RestartTarget {
                digest,
                file: None,
                own: true,
            })
            .ok_or_else(|| NO_TARGET.to_string());
    }
    if let Some(digest) = tcsprotocol::ConfigDigest::of_hex(said) {
        return Ok(RestartTarget {
            digest,
            file: None,
            own: Some(digest) == ours,
        });
    }
    let path = std::path::Path::new(said);
    if !tcsos::fs::is_file(path) {
        return Err(format!(
            "{said} is neither a configuration file nor a checksum of 32 \
             lower-case hex digits"
        ));
    }
    let report = tcsverify::verify(path, None, tcsverify::Limits::EVERYTHING);
    if report.found_errors() {
        let problems: Vec<String> = report
            .lines()
            .into_iter()
            .filter(|(error, _)| *error)
            .map(|(_, line)| line)
            .collect();
        return Err(format!(
            "{said} is not a configuration the vehicle could run: {}",
            problems.join("; ")
        ));
    }
    let digest = tcsprotocol::config_digest::digest_of_file(path)
        .map_err(|e| format!("{said}: {e}"))?;
    Ok(RestartTarget {
        digest,
        file: Some(path.to_path_buf()),
        own: Some(digest) == ours,
    })
}

/// Says what the restart target field comes to, for the line beside it.
///
/// # Arguments
///
/// * `said` - What the field holds.
/// * `ours` - This window's configuration's checksum, where it has one.
///
/// # Returns
///
/// The target, or why what is typed is not one.
fn restart_target_shown(
    said: &str,
    ours: Option<tcsprotocol::ConfigDigest>,
) -> String {
    match restart_target_of(said, ours) {
        Ok(target) => target.said(),
        Err(why) => format!("not a target: {why}"),
    }
}

/// What a panel's status says of a node the spacecraft says is running.
pub const ACTIVE_STATUS: &str = "Active";

/// What a panel's status says of a node the spacecraft says is stopped.
pub const STOPPED_STATUS: &str = "Stopped";

/// What a panel's status says of a node the spacecraft left stopped
/// because its thread could not be started: an error to put right, shown
/// apart from a node an operator stopped. Enable tries the thread again.
pub const NO_THREAD_STATUS: &str = "No thread";

/// What a panel's status says where nobody can speak for its node.
///
/// Where every panel starts: a MOC that has just come up has been told
/// nothing, and the tcspecial it attached to may have been running nodes for
/// hours. And what a panel says when the spacecraft answers that it has no
/// such node, which is a MOC attached to a tcspecial flying another
/// configuration.
pub const UNKNOWN_STATUS: &str = "Unknown";

/// What a panel's status says once contact with the spacecraft is lost.
///
/// Whatever it said before was what the spacecraft answered while it was
/// being heard from: a node since stopped, or gone with a process that
/// restarted, would go on looking as it last did. Stale says that the status
/// is the last one known and is not known to be true now.
pub const STALE_STATUS: &str = "Stale";

/// What a node does when contact with the spacecraft is lost: its status is
/// stale.
///
/// One node's, so that the response to a loss is said once for a node and
/// [`every_node_lost_contact`] is only the asking of each.
pub fn node_lost_contact(info: &mut DHInfo) {
    info.status = SharedString::from(STALE_STATUS);
}

/// Tells every node in the window that contact with the spacecraft is lost.
///
/// # Arguments
///
/// * `model` - The panels' model, each of whose rows is made stale.
pub fn every_node_lost_contact(model: &ModelRc<DHInfo>) {
    for row in 0..model.row_count() {
        if let Some(mut info) = model.row_data(row) {
            node_lost_contact(&mut info);
            model.set_row_data(row, info);
        }
    }
}

/// Which panels' nodes the operator has stopped, one flag per panel: see
/// [`crate::Declined`]. Set by Disable and cleared by Enable, from the
/// spacecraft's answer, so that it says what the operator's last word about
/// each node was.
fn declined_for(rows: usize) -> crate::Declined {
    Arc::new(Mutex::new(vec![false; rows]))
}

/// Whether the operator's last word about the node of panel `row` was to
/// stop it.
///
/// # Arguments
///
/// * `declined` - The flags Disable sets and Enable clears.
/// * `row`      - The panel's row.
///
/// # Returns
///
/// The panel's flag; false for a row with none, or where the lock is
/// poisoned.
fn was_declined(declined: &crate::Declined, row: usize) -> bool {
    declined
        .lock()
        .ok()
        .and_then(|flags| flags.get(row).copied())
        .unwrap_or(false)
}

/// What a node command says when the two ends have not agreed what they read.
pub const NOT_AGREED: &str = "The vehicle has not agreed which configuration \
                              it is flying, so a node id means nothing yet: \
                              press Connect, which sends CONNECT and \
                              compares the digests.";

/// Whether the vehicle has agreed that it is flying the configuration this
/// window read.
///
/// `None` until a CONNECT has been answered, `Some(false)` where the answer
/// disagreed. Shared between the Connect button, which sets it, and the
/// panels' buttons, which will not send a node id without it: a node id is a
/// position in the configuration, so an id sent to a vehicle flying another
/// one names whatever happens to be in that position.
pub type Agreed = Arc<Mutex<Option<bool>>>;

/// Whether a node command may be sent.
fn may_command_nodes(agreed: &Agreed) -> bool {
    matches!(agreed.lock().as_deref(), Ok(Some(true)))
}

/// The heading of the pop-up a command refused unmatched is said in.
///
/// One wording for every command, as `NOT_CONNECTED` is, because the reason
/// is the same whichever was pressed; what follows it is the client's own
/// refusal, `TcsError::Unmatched`, so that the window and the library say one
/// thing.
const UNMATCHED_HEADING: &str = "Not sent: the match between the ground's \
                                 and the vehicle's configurations is still \
                                 in progress";

/// The heading of that pop-up where the two checksums agree, and what was
/// lost is the match for commanding: the beacons went overdue, or tcspecial
/// started again, since this station's last Connect. Nothing is in progress
/// then, and nothing about the checksums is to be checked.
const MATCH_LOST_HEADING: &str = "Not sent: the match for commanding was \
                                  lost";

/// What a command refused unmatched comes to: the pop-up's heading and
/// text, and what `Last Response` says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Refusal {
    /// The pop-up's heading.
    heading: &'static str,
    /// What `Last Response` says: the reason, in one sentence.
    response: String,
    /// What the pop-up says: the reason, and the checksums it rests on.
    message: String,
}

/// What the window knows of the match when a command is refused for want
/// of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MatchSeen<'a> {
    /// The checksum the vehicle's last beacon carried, as the window shows
    /// it; empty where no beacon has been heard.
    theirs: &'a str,
    /// This station's configuration's checksum, where it has one.
    ours: Option<tcsprotocol::ConfigDigest>,
    /// Whether the station is matched for listening: the last beacon is
    /// recent, has its restart flag clear, and carries `ours`.
    listening: bool,
    /// Whether the last beacon's restart flag was set.
    flagged: bool,
}

/// Says why a command was refused unmatched, in words that fit the case.
///
/// Where the vehicle's beacon carries this station's checksum, nothing is to
/// be compared and nothing is in progress: the match for commanding was had
/// and lost, to beacons that went overdue or to a start of tcspecial. Lost to
/// an outage, it is made again without a press when the beacons return (see
/// [`Asking`]), and the operator is told so. Otherwise what brings it back is
/// a Connect; the link is up -- a refusal is only made on a link that is up
/// -- so its button reads Disconnect, and the press is Disconnect and then
/// Connect. Saying, as the library does, to
/// check that the checksums agree, beside two that plainly do, sends the
/// operator looking for a fault that is not there. Elsewhere the library's
/// own refusal is said, which is what the window and every other station
/// built on it say alike.
///
/// # Arguments
///
/// * `kind`    - What kind of command was refused.
/// * `refused` - The library's refusal, `TcsError::Unmatched`, in words.
/// * `seen`    - What the window knows of the match.
///
/// # Returns
///
/// The heading, `Last Response` and the pop-up's text.
fn unmatched_refusal(
    kind: tcsprotocol::CommandType,
    refused: &str,
    seen: MatchSeen<'_>,
) -> Refusal {
    let agreed = seen.ours.is_some_and(|ours| {
        !seen.theirs.is_empty() && seen.theirs == ours.to_string()
    });
    if !agreed {
        return Refusal {
            heading: UNMATCHED_HEADING,
            response: refused.to_string(),
            message: format!(
                "{refused}.{}",
                checksums_of(seen.theirs, seen.ours)
            ),
        };
    }
    let (why, then) = if seen.flagged {
        (
            "tcspecial has started again since this station's Connect",
            "press Disconnect, then Connect",
        )
    } else if !seen.listening {
        (
            "the vehicle's beacons are overdue, so the match for commanding \
             was lost",
            "nothing need be pressed: when the beacons arrive again, this \
             window sends CONNECT itself and asks what each node is doing",
        )
    } else {
        (
            "the match for commanding was lost while the vehicle was not \
             heard from, and has not been made again",
            "press Disconnect, then Connect",
        )
    };
    let response =
        format!("{kind:?} not sent: {why}. The checksums agree, so {then}");
    let message = format!(
        "{response}. The vehicle's beacon carries md5 {}, which is this \
         station's configuration's.",
        seen.theirs
    );
    Refusal {
        heading: MATCH_LOST_HEADING,
        response,
        message,
    }
}

/// The heading of the pop-up a restart pressed before a CONNECT has been
/// answered asks in.
const UNANSWERED_HEADING: &str = "No CONNECT has been answered yet";

/// Names the two checksums the operator is to compare, where the window
/// knows them: the one the vehicle's last beacon carried, and this
/// station's.
///
/// # Arguments
///
/// * `ui`   - The window, which keeps the beacon's.
/// * `ours` - This station's configuration's checksum, where it has one.
///
/// # Returns
///
/// A sentence to follow what a pop-up says, with a space before it, or
/// nothing where neither is known.
fn checksums_said(
    ui: &MainWindow,
    ours: Option<tcsprotocol::ConfigDigest>,
) -> String {
    checksums_of(&ui.get_beacon_checksum(), ours)
}

/// [`checksums_said`], from the two checksums.
///
/// # Arguments
///
/// * `theirs` - The checksum the vehicle's last beacon carried; empty where
///              no beacon has been heard.
/// * `ours`   - This station's configuration's checksum, where it has one.
///
/// # Returns
///
/// A sentence to follow what a pop-up says, with a space before it, or
/// nothing where neither is known.
fn checksums_of(
    theirs: &str,
    ours: Option<tcsprotocol::ConfigDigest>,
) -> String {
    match (theirs.is_empty(), ours) {
        (false, Some(ours)) => format!(
            " The vehicle's beacon carries md5 {theirs}; this station's \
             configuration is md5 {ours}."
        ),
        (false, None) => format!(
            " The vehicle's beacon carries md5 {theirs}; this station's \
             configuration has no checksum."
        ),
        (true, Some(ours)) => format!(
            " No beacon has been heard yet; this station's configuration is \
             md5 {ours}."
        ),
        (true, None) => String::new(),
    }
}

/// Puts a notice in front of the panels: see `NoticePanel` in main.slint.
///
/// # Arguments
///
/// * `ui`      - The window.
/// * `heading` - What it is about.
/// * `message` - What it says.
/// * `asks`    - Whether it asks, with Go on and Cancel, rather than tells.
fn show_notice(ui: &MainWindow, heading: &str, message: &str, asks: bool) {
    ui.set_notice_heading(SharedString::from(heading));
    ui.set_notice_message(SharedString::from(message));
    ui.set_notice_asks(asks);
    ui.set_notice_up(true);
}

/// Refuses a command pressed while this station is not matched for
/// commanding, in a pop-up, and says whether it did.
///
/// Asked of the link's client, whose rule it is -- every command but
/// CONNECT, RESTART_ARM and RESTART waits for the match -- so that the
/// window cannot come to think otherwise than the client that would refuse
/// it. A link that is down refuses nothing here: what to press then is
/// Connect, which `NOT_CONNECTED` says where the command would have gone.
/// What the pop-up says goes in Last Response too, the record of what the
/// last press came to.
///
/// # Arguments
///
/// * `ui`   - The window.
/// * `link` - The link the command would go on.
/// * `kind` - What kind of command was pressed.
///
/// # Returns
///
/// True where the command is refused and nothing is to be sent.
///
/// # Panics
///
/// If the lock on the link is poisoned.
fn refused_unmatched(
    ui: &MainWindow,
    link: &Mutex<CiLink>,
    kind: tcsprotocol::CommandType,
) -> bool {
    let refused = {
        let mut guard = link.lock().unwrap();
        let ours = guard.matched().ours();
        let listening = guard.matched().for_listening();
        guard
            .client()
            .and_then(|client| client.may_go(kind).err())
            .map(|e| (e, ours, listening))
    };
    let Some((e, ours, listening)) = refused else {
        return false;
    };
    let theirs = ui.get_beacon_checksum();
    let refusal = unmatched_refusal(
        kind,
        &e.to_string(),
        MatchSeen {
            theirs: &theirs,
            ours,
            listening,
            flagged: ui.get_beacon_restart() == tcs_ui::RESTARTED_CONNECT,
        },
    );
    eprintln!("{}: {}", refusal.heading, refusal.message);
    ui.set_last_response(SharedString::from(refusal.response));
    show_notice(ui, refusal.heading, &refusal.message, false);
    true
}

/// Asks before ARM Restart or Initiate restart goes where no CONNECT has
/// been answered on this link, and says whether it asked.
///
/// They go unmatched, being how a vehicle that will not match is rescued,
/// so they are not refused. But until a CONNECT is answered nothing but the
/// beacon says which configuration the vehicle runs, and a restart is
/// usually wanted once that is known: the operator is asked to go on or
/// cancel. What Go on is to send is left in `pending`. A link that is down
/// asks nothing, the press then coming to `NOT_CONNECTED` as any other.
///
/// # Arguments
///
/// * `ui`      - The window.
/// * `link`    - The link the command would go on.
/// * `agreed`  - What the last CONNECT's answer said, `None` for none.
/// * `action`  - Which of the two was pressed.
/// * `pending` - Where the press waits for Go on.
///
/// # Returns
///
/// True where the operator was asked, and nothing is to be sent yet.
///
/// # Panics
///
/// If the lock on the link is poisoned.
fn advise_before_restart(
    ui: &MainWindow,
    link: &Mutex<CiLink>,
    agreed: &Agreed,
    action: MenuAction,
    pending: &Pending,
) -> bool {
    let (up, ours) = {
        let mut guard = link.lock().unwrap();
        let ours = guard.matched().ours();
        (guard.client().is_some(), ours)
    };
    let answered = !matches!(agreed.lock().as_deref(), Ok(None));
    if !up || answered {
        return false;
    }
    let what = match action {
        MenuAction::ArmRestart => "ARM Restart",
        _ => "Initiate restart",
    };
    let said = format!(
        "{what} is about to go before a CONNECT of this station's has been \
         answered, so nothing but the beacon says which configuration the \
         vehicle is running.{} A restart is usually sent once Connect has \
         said so; a vehicle that will not match is the reason to send one \
         without. Go on sends {what} as it is; Cancel sends nothing.",
        checksums_said(ui, ours)
    );
    *pending.borrow_mut() = Some(action);
    show_notice(ui, UNANSWERED_HEADING, &said, true);
    true
}

/// A restart pressed and waiting for the operator's Go on, or nothing.
type Pending = Rc<std::cell::RefCell<Option<MenuAction>>>;

/// What sends ARM Restart or Initiate restart, at the press or at Go on.
type SendRestart = Rc<dyn Fn(&MainWindow, MenuAction)>;

/// Which attributes of each node the configuration lets the ground set.
///
/// From the `commands` section, in the order it is written: `{ from: gateway,
/// sets: thermostat.setpoint }` puts `setpoint` under `thermostat`. A node no
/// binding names is absent, which is most of them.
///
/// Read here rather than asked of the spacecraft: what the ground may set is
/// written in the file both ends read, which is the whole point of writing it
/// there. A binding that names no attribute is left out -- the checking
/// refuses a configuration for one, and this is not the place to guess.
///
/// # Arguments
///
/// * `graph` - The configuration.
///
/// # Returns
///
/// Each node's settable attributes by the node's name, each attribute once,
/// in the order of their names: the order the bindings are written in means
/// nothing, so the attribute a panel starts with is the one that sorts first.
pub fn settable_of(graph: &Graph) -> BTreeMap<String, Vec<String>> {
    let mut settable: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for binding in &graph.commands {
        let target = binding.target();
        if let Some(attribute) = target.input {
            let theirs = settable.entry(target.node).or_default();
            // Once each: two bindings of one attribute, from two gateway nodes,
            // are one thing the ground may set.
            if !theirs.contains(&attribute) {
                theirs.push(attribute);
            }
        }
    }
    for theirs in settable.values_mut() {
        theirs.sort();
    }
    settable
}

/// What a panel says its packet size is where the configuration fixes none.
///
/// Words rather than nought, which was what every panel said once whatever
/// its node sent: a size of nought reads as a source that sends empty
/// packets, which none does.
pub const NO_PACKET_SIZE: &str = "not fixed";

/// How big each packet of a source's data is, as its panel says it.
///
/// From the configuration, which is what a panel is compared against: the
/// width of the type the source sends at its `world-out`, which is every
/// datum of a number, a boolean or a structure of them; and for a string or
/// bytes, whose length is each datum's own, the node's `read_size` where it
/// states one, which is as much as one read asks the part for. The count a
/// string or bytes is sent after is not counted: it is how the link carries
/// the datum, and not the datum.
///
/// # Arguments
///
/// * `graph` - The configuration.
/// * `link`  - The source's link to the ground.
///
/// # Returns
///
/// The size in bytes, such as `2 bytes`, or [`NO_PACKET_SIZE`] where the
/// configuration fixes none.
fn packet_size_of(graph: &Graph, link: &Telemetered) -> String {
    size_of(graph, &link.source, &link.carries)
}

/// [`packet_size_of`], of a source and the type it sends.
///
/// # Arguments
///
/// * `graph`   - The configuration.
/// * `source`  - The node that sends it.
/// * `carries` - The type it sends.
///
/// # Returns
///
/// As [`packet_size_of`].
fn size_of(graph: &Graph, source: &str, carries: &LinkType) -> String {
    let width = match carries {
        LinkType::Basic(basic) => basic.width(),
        LinkType::Structure(fields) => {
            fields.iter().map(|(_, basic)| basic.width()).sum()
        }
    };
    let read = || {
        let node = graph.node(source)?;
        let size = reach_of(node).ok()?.read_size?;
        usize::try_from(size).ok()
    };
    match width.or_else(read) {
        Some(1) => "1 byte".to_string(),
        Some(size) => format!("{size} bytes"),
        None => NO_PACKET_SIZE.to_string(),
    }
}

/// One panel per link to the ground, and one for each node the ground may
/// set that sends it nothing, in node id order.
///
/// `settable` is what [`settable_of`] found, so that each panel offers what
/// the configuration says may be set on its node and nothing else. A node a
/// command binding names has a panel even where it sends nothing to the
/// ground, as a thermostat that switches heaters does, or its setpoint
/// could not be set from here.
///
/// # Arguments
///
/// * `graph`    - The configuration the links are of.
/// * `links`    - Each source's link to the ground.
/// * `settable` - Each node's settable attributes, by the node's name.
///
/// # Returns
///
/// The panels, in node id order, with nothing yet received.
pub fn panels(
    graph: &Graph,
    links: &[Telemetered],
    settable: &BTreeMap<String, Vec<String>>,
) -> Vec<DHInfo> {
    let mut links: Vec<&Telemetered> = links.iter().collect();
    links.sort_by_key(|link| link.id);
    let mut panels: Vec<DHInfo> = links
        .iter()
        .map(|link| {
            let via = match &link.via {
                Via::Gateway(gateway) => format!("to {gateway}"),
                Via::DeviceTelemetry => "over device_telemetry".to_string(),
            };
            // Where the ground hears it: a socket, or a message ID on a
            // software bus.
            let at = match &link.reaches {
                Reaches::Socket { ground, .. } => {
                    format!("{}:{}", ground.address, ground.port)
                }
                Reaches::Bus(msgid) => format!("message ID {msgid:#06x}"),
            };
            DHInfo {
                name: SharedString::from(link.source.clone()),
                // A device as its links make it: see
                // tcsprotocol::graph::role. Nothing for any other node.
                role: SharedString::from(
                    graph
                        .role_of(&link.source)
                        .map_or("", |role| role.heading()),
                ),
                // The node's node id, which is what its port is counted on.
                dev_id: i32::try_from(link.id).unwrap_or(i32::MAX),
                config: SharedString::from(format!("{via}, at {at}")),
                packet_size: SharedString::from(packet_size_of(graph, link)),
                status: SharedString::from(UNKNOWN_STATUS),
                oc_time: SharedString::from(NO_TRANSFER_TIME),
                oc_data: SharedString::new(),
                packets_recv: 0,
                parameters: SharedString::from(format!(
                    "{} (node id {})\nsends {via}\nthe ground receives at \
                     {at}",
                    link.source, link.id
                )),
                // What the ground may set on this node: all of them for the
                // line that says so, and the first by name for the field to
                // start with.
                settable: SharedString::from(
                    settable
                        .get(&link.source)
                        .map(|theirs| theirs.join(", "))
                        .unwrap_or_default(),
                ),
                setting: SharedString::from(
                    settable
                        .get(&link.source)
                        .and_then(|theirs| theirs.first().cloned())
                        .unwrap_or_default(),
                ),
                inputs: SharedString::from(
                    layout_of(graph, &link.source)
                        .map(|layout| {
                            layout
                                .inputs
                                .iter()
                                .map(|input| input.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default(),
                ),
                // Filled as each datum arrives: see `show_arrivals`.
                members: SharedString::new(),
            }
        })
        .collect();

    let ids = telemetry::ids(graph);
    for (name, theirs) in settable {
        if links.iter().any(|link| &link.source == name) {
            continue;
        }
        let Some(&id) = ids.get(name) else {
            continue;
        };
        panels.push(DHInfo {
            name: SharedString::from(name.clone()),
            role: SharedString::from(
                graph.role_of(name).map_or("", |role| role.heading()),
            ),
            dev_id: i32::try_from(id).unwrap_or(i32::MAX),
            config: SharedString::from(SENDS_NOTHING),
            packet_size: SharedString::from(NO_PACKET_SIZE),
            status: SharedString::from(UNKNOWN_STATUS),
            oc_time: SharedString::from(NO_TRANSFER_TIME),
            oc_data: SharedString::new(),
            packets_recv: 0,
            parameters: SharedString::from(format!(
                "{name} (node id {id})\n{SENDS_NOTHING}, but its settings \
                 may be set from here"
            )),
            settable: SharedString::from(theirs.join(", ")),
            setting: SharedString::from(
                theirs.first().cloned().unwrap_or_default(),
            ),
            inputs: SharedString::new(),
            members: SharedString::new(),
        });
    }

    panels.sort_by_key(|panel| panel.dev_id);
    panels
}

/// What the panel of a node the ground may set, but that sends the ground
/// nothing, says of its link.
pub const SENDS_NOTHING: &str = "sends nothing to the ground";

/// How a node lays out its datum, where it is a consolidator.
///
/// # Arguments
///
/// * `graph`  - The configuration.
/// * `source` - The node's name.
///
/// # Returns
///
/// The layout, or `None` for a node that is not a consolidator or whose
/// layout does not work out, which the check says.
fn layout_of(graph: &Graph, source: &str) -> Option<Layout> {
    let node = graph.node(source)?;
    let (_, layout) = Layout::of_node(graph, node)?.ok()?;
    Some(layout)
}

/// Which nodes are consolidators, and how each one's datum is laid out,
/// worked out once, before anything is received: a panel then shows a
/// consolidation member by member, by the layout the vehicle packed it by.
///
/// # Arguments
///
/// * `graph` - The configuration.
///
/// # Returns
///
/// Each consolidator's layout, by its name.
pub(crate) fn consolidated_of(graph: &Graph) -> Arc<BTreeMap<String, Layout>> {
    Arc::new(
        graph
            .nodes
            .iter()
            .filter_map(|node| {
                Some((node.name.clone(), layout_of(graph, &node.name)?))
            })
            .collect(),
    )
}

/// Whether the simulator file names any device to simulate, so that tcs-sim
/// is started only when it has something to be.
///
/// `None` is a device set with no simulator file beside it, which simulates
/// nothing: there is no file to read, and no simulator to start.
///
/// # Arguments
///
/// * `graph`    - The configuration.
/// * `sim_path` - The simulator file's path, if the set has one.
///
/// # Returns
///
/// True if the simulator file reads and names at least one handler to
/// simulate; false otherwise, including where it cannot be read.
fn anything_simulated(graph: &Graph, sim_path: Option<&str>) -> bool {
    sim_path
        .and_then(|path| SimConfigFile::load(path).ok())
        .map(|sim| match graph.files.first() {
            // A shared file's other configurations' devices are theirs.
            Some(top) => sim.for_configuration(
                &tcsprotocol::sim_config::configuration_name(top),
            ),
            None => sim,
        })
        .and_then(|sim| {
            tcsprotocol::graph::simulated::handlers(graph, &sim).ok()
        })
        .is_some_and(|handlers| !handlers.is_empty())
}

/// The simulated world's ambient temperature, for the plot to draw the
/// zones' readings against: from the simulator file, the vehicle sending
/// nothing of it.
///
/// Only in a run that simulates something. Flown, the surroundings are
/// whatever they are, and a figure from a file drawn beside real readings
/// would be read as a measurement.
///
/// # Arguments
///
/// * `sim_path` - The simulator file's path, if the set has one.
/// * `mode`     - The run's simulation mode.
///
/// # Returns
///
/// The temperature in kelvin, or `None` where the run simulates nothing,
/// the set has no simulator file, or its world states none that reads: a
/// world that does not read is said by tcs-sim, which refuses it.
fn ambient_of(sim_path: Option<&str>, mode: Mode) -> Option<f64> {
    if mode == Mode::None {
        return None;
    }
    SimConfigFile::load(sim_path?)
        .ok()?
        .world
        .as_ref()?
        .ambient()
}

/// How long a simulator already running is given to answer before one is
/// started: a simulator that is there answers at once.
const ASK_FIRST: tcsos::time::Duration = tcsos::time::Duration::from_secs(1);

/// How long a simulator this starts is given to make its simulated devices.
/// Built by `cargo run` first, which is most of it.
const WAIT_FOR_SIMULATOR: tcsos::time::Duration =
    tcsos::time::Duration::from_secs(120);

/// Has a simulator ready for this run, where it has anything to simulate.
///
/// Under the flight setting, none: a run that is like a flight then looks
/// like one, with no simulator present to answer for a device that is
/// missing. Otherwise the simulator file's readiness address is asked first.
/// One that answers set up for this run is used and left running when this
/// exits, since this did not start it; one set up for another is refused,
/// saying what differs; and where nothing answers, tcs-sim is started and
/// waited for. See "Waiting for the Simulator" in docs/tcspecial-design.rst.
///
/// # Arguments
///
/// * `graph`       - The configuration.
/// * `device_path` - The configuration's path, for tcs-sim and for messages.
/// * `sim_path`    - The simulator file's path, if the set has one.
/// * `mode`        - The run's simulation mode.
/// * `pm_tcs_sim`  - What starts tcs-sim, and is asked whether it has
///                   exited.
///
/// # Errors
///
/// A message naming the file at fault where the simulator file or the
/// configuration's digest cannot be read; where the simulator answering is
/// set up for another run, saying what differs; where tcs-sim stops before
/// it is ready; and where none is ready within `WAIT_FOR_SIMULATOR`.
fn simulator_for(
    graph: &Graph,
    device_path: &str,
    sim_path: Option<&str>,
    mode: Mode,
    pm_tcs_sim: &ProcessManager,
) -> Result<(), String> {
    if mode.is_flight() {
        eprintln!(
            "simulate: {mode}: tcs-sim is not started, a run like a flight \
             having no simulated devices"
        );
        return Ok(());
    }
    let Some(sim_path) =
        sim_path.filter(|_| anything_simulated(graph, sim_path))
    else {
        match sim_path {
            Some(path) => eprintln!(
                "{path}: nothing to simulate, so tcs-sim is not started"
            ),
            None => {
                eprintln!(
                    "{device_path}: no simulator file beside it, so \
                           tcs-sim is not started"
                )
            }
        }
        return Ok(());
    };
    let sim_file = SimConfigFile::load(sim_path)
        .map_err(|e| format!("{sim_path}: {e}"))?;
    let at = sim_file.ready().map_err(|e| format!("{sim_path}: {e}"))?;
    let ours = SetUpFor {
        configuration: tcsprotocol::config_digest::digest_of_graph(graph)
            .map_err(|e| format!("{device_path}: {e}"))?,
        simulator: tcsprotocol::config_digest::digest_of_simulator_file(
            sim_path,
        )
        .map_err(|e| format!("{sim_path}: {e}"))?,
        mode,
    };
    let [_, tcs_sim] = CHILDREN;
    match simulator::ask(at, ASK_FIRST).map_err(|e| e.to_string())? {
        Some(answer) => {
            let differences = ours.differences(&answer.set_up_for);
            if !differences.is_empty() {
                return Err(simulator::NotReady::Differs { at, differences }
                    .to_string());
            }
            eprintln!(
                "a simulator is already answering at {at} for this run: \
                       using it, and leaving it running"
            );
            return simulator::wait(at, &ours, WAIT_FOR_SIMULATOR)
                .map_err(|e| e.to_string());
        }
        None => {
            pm_tcs_sim.start_child(tcs_sim, device_path);
        }
    }

    // Waited for a little at a time, so that a tcs-sim that refused to start
    // -- and said why, in its own window -- is noticed as that, rather than
    // waited for until the time runs out.
    let started = tcsos::time::Instant::now();
    loop {
        let waited = started.elapsed();
        match simulator::wait(at, &ours, ASK_FIRST) {
            Ok(()) => return Ok(()),
            Err(simulator::NotReady::Silent { .. })
            | Err(simulator::NotReady::StillStarting { .. })
                if pm_tcs_sim.has_exited() =>
            {
                // What it said is why, said here: it opens no window of
                // its own to say it.
                let said = pm_tcs_sim.said();
                return Err(if said.is_empty() {
                    format!(
                        "tcs-sim stopped before it said at {at} that it was \
                         ready, saying nothing of why"
                    )
                } else {
                    format!(
                        "tcs-sim stopped before it said at {at} that it was \
                         ready, saying:\n{}",
                        said.join("\n")
                    )
                });
            }
            Err(simulator::NotReady::Silent { .. })
                if waited < WAIT_FOR_SIMULATOR => {}
            Err(simulator::NotReady::StillStarting { .. })
                if waited < WAIT_FOR_SIMULATOR => {}
            Err(simulator::NotReady::Silent { at, .. }) => {
                return Err(
                    simulator::NotReady::Silent { at, waited }.to_string()
                )
            }
            Err(simulator::NotReady::StillStarting { at, .. }) => {
                return Err(simulator::NotReady::StillStarting { at, waited }
                    .to_string())
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// The two command links the configuration's `tcspecial` section states.
///
/// The spacecraft's -- where this end sends from, `tcs_cmd.send`, and where
/// the vehicle takes them, `tcs_cmd.recv` -- and the one every node is
/// commanded on. Both ends of each from the file, which is what lets the
/// vehicle refuse a command from anywhere else.
///
/// `None` for a configuration with no section, which takes no commands, as it
/// sends no beacons: the section is where the ports are written down.
///
/// # Arguments
///
/// * `graph` - The configuration.
///
/// # Returns
///
/// Where the spacecraft link sends from, where the interpreter takes
/// commands, and the node link; `None` where there is no `tcspecial`
/// section.
///
/// # Errors
///
/// What `tcsmoc::command_links_of` says is wrong with the section.
fn command_links_of(
    graph: &Graph,
) -> Result<Option<(String, String, Commanded)>, String> {
    let Some(links) = tcsmoc::command_links_of(graph)? else {
        return Ok(None);
    };
    Ok(Some((
        links.from,
        links.interpreter,
        Commanded {
            from: links.nodes_from,
            to: links.nodes_to,
        },
    )))
}

/// Says what the vehicle answered a CONNECT with, and whether it agrees.
///
/// What it read, said the way a beacon says it, so the two can be read
/// against each other, and the verdict kept: a node id means nothing until
/// the two ends have agreed which configuration they are talking about.
///
/// # Arguments
///
/// * `ui`      - The window, whose Last Response says how it went.
/// * `link`    - The link the CONNECT goes on.
/// * `agreed`  - Where the verdict is kept: whether the digests matched, or
///               `None` where the CONNECT did not get through.
/// * `digest`  - The checksum of the configuration this window read.
fn hear_what_the_vehicle_read(
    ui: &MainWindow,
    link: &Mutex<CiLink>,
    agreed: &Agreed,
    digest: tcsprotocol::ConfigDigest,
) {
    ui.set_last_response(SharedString::from(connect_said(
        link, agreed, digest,
    )));
}

/// Sends a CONNECT, keeps the verdict, and says how it went. Touches no
/// window, so that the asking done off the event loop can send one: see
/// [`Asking`].
///
/// # Arguments
///
/// * `link`    - The link the CONNECT goes on.
/// * `agreed`  - Where the verdict is kept: whether the digests matched, or
///               `None` where the CONNECT did not get through.
/// * `digest`  - The checksum of the configuration this window read.
///
/// # Returns
///
/// What `Last Response` is to say of it.
///
/// # Panics
///
/// If the lock on the link is poisoned.
fn connect_said(
    link: &Mutex<CiLink>,
    agreed: &Agreed,
    digest: tcsprotocol::ConfigDigest,
) -> String {
    let answer = {
        let mut guard = link.lock().unwrap();
        match guard.client() {
            Some(client) => client.connect(digest),
            None => return crate::ci_link::NOT_CONNECTED.to_string(),
        }
    };

    // The CONNECT carries no build version, since the vehicle acts on the
    // checksum alone; the answer carries the vehicle's, which is shown
    // against this window's own.
    let version = tcsprotocol::ConfigVersion::of_this_build();
    match answer {
        Ok((theirs, their_digest)) => {
            let same = their_digest == digest;
            if let Ok(mut held) = agreed.lock() {
                *held = Some(same);
            }
            let said = if !same {
                format!(
                    "tcspecial is flying a different configuration: md5 \
                     {their_digest}, not {digest} -- so a node id would name a \
                     node of a graph this window has not read, and Enable and \
                     Disable will not send one"
                )
            } else if theirs != version {
                format!(
                    "tcspecial is version {theirs}, this is {version}; it is \
                     flying the configuration this window read, md5 {digest}"
                )
            } else {
                format!("tcspecial agrees: v{version} md5 {digest}")
            };
            if !same || theirs != version {
                eprintln!("{said}");
            }
            said
        }
        Err(e) => {
            eprintln!("CONNECT did not get through: {e}");
            if let Ok(mut held) = agreed.lock() {
                *held = None;
            }
            format!("CONNECT failed: {e}")
        }
    }
}

/// Ask every panel's node what it has moved, and show it.
///
/// One command per panel rather than one for all of them: a query names a
/// node, and a vehicle that answered for every node at once would be sending
/// the ground counts for nodes nobody asked about. The whole set is asked
/// here because that is what the button means, and what an operator does with
/// it is compare them.
///
/// Each panel takes its node's status from the answer -- running or stopped,
/// which is what the query is for and what the panels cannot otherwise know
/// -- and the counts go in the panel's Configuration popup, beside the rest
/// of what is known about that node.
///
/// # Arguments
///
/// * `ui`     - The window, whose Last Response says what was found.
/// * `link`   - The link the queries go on.
/// * `agreed` - Whether the vehicle has agreed which configuration it is
///              flying.
/// * `model`  - The panels, whose statuses and popups are updated.
fn query_every_node(
    ui: &MainWindow,
    link: &Arc<Mutex<CiLink>>,
    agreed: &Agreed,
    model: &impl Model<Data = DHInfo>,
) {
    if refused_unmatched(ui, link, tcsprotocol::CommandType::QueryNode) {
        return;
    }
    ask_nodes(ui, link, agreed, model, None);
}

/// Asks the vehicle QUERY_THREADS, as often as it takes to have every
/// thread, and shows the answer in the Threads popup: the memory the whole
/// of tcspecial has, and how deep each thread has been into its stack.
///
/// Nothing is asked where the window is not matched for commanding, or the
/// vehicle has not agreed which configuration it is flying, since the node
/// ids the answer names are that configuration's; Last Response says so,
/// or what was found.
///
/// # Arguments
///
/// * `ui`     - The window, whose popup and Last Response show the answer.
/// * `link`   - The link the questions go on.
/// * `agreed` - Whether the vehicle has agreed which configuration it is
///              flying.
/// * `model`  - The panels, which name each node by its id.
///
/// # Panics
///
/// If the lock on the link is poisoned.
fn query_threads(
    ui: &MainWindow,
    link: &Arc<Mutex<CiLink>>,
    agreed: &Agreed,
    model: &impl Model<Data = DHInfo>,
) {
    if refused_unmatched(ui, link, tcsprotocol::CommandType::QueryThreads) {
        return;
    }
    if !may_command_nodes(agreed) {
        ui.set_last_response(SharedString::from(NOT_AGREED));
        return;
    }
    let answer = link.lock().unwrap().client().map(|client| client.threads());
    match answer {
        Some(Ok((threads, memory))) => {
            let names: Vec<(u32, String)> = (0..model.row_count())
                .filter_map(|row| model.row_data(row))
                .filter_map(|info| {
                    Some((u32::try_from(info.dev_id).ok()?, info.name.into()))
                })
                .collect();
            ui.set_threads_report(SharedString::from(threads_report(
                &memory, &threads, &names,
            )));
            ui.set_last_response(SharedString::from(format!(
                "QUERY_THREADS: {} threads, {} mapped, {} locked",
                threads.len(),
                bytes_shown(memory.mapped),
                bytes_shown(memory.locked)
            )));
            ui.invoke_show_threads();
        }
        Some(Err(e)) => ui.set_last_response(SharedString::from(format!(
            "QUERY_THREADS failed: {e}"
        ))),
        None => ui.set_last_response(SharedString::from(
            crate::ci_link::NOT_CONNECTED,
        )),
    }
}

/// Asks the vehicle QUERY_STATUS, and says in Last Response what it
/// answered: what is wrong beside its nodes, such as `segsend` missing.
///
/// Nothing is asked where the window is not matched for commanding; Last
/// Response says so. Pressed from the Command menu's Status, and sent
/// without a press as a beacon first says to ask: see [`Asking::status`].
///
/// # Arguments
///
/// * `ui`   - The window, whose Last Response shows the answer.
/// * `link` - The link the question goes on.
///
/// # Panics
///
/// If the lock on the link is poisoned.
fn query_status(ui: &MainWindow, link: &Arc<Mutex<CiLink>>) {
    if refused_unmatched(ui, link, tcsprotocol::CommandType::QueryStatus) {
        return;
    }
    ui.set_last_response(SharedString::from(status_said(link)));
}

/// Sends QUERY_STATUS and puts its answer in words. Touches no window, so
/// that it can be asked off the window's thread.
///
/// # Arguments
///
/// * `link` - The link the question goes on.
///
/// # Returns
///
/// What Last Response says: each thing the status answers for, with its
/// error number's name and meaning, or why there is no answer.
fn status_said(link: &Mutex<CiLink>) -> String {
    let answer = match link.lock() {
        Ok(mut guard) => guard.client().map(|client| client.query_status()),
        Err(_) => None,
    };
    let said = match answer {
        Some(Ok((tcsprotocol::CommandStatus::Success, status))) => {
            // Each thing, with what its number means where it is wrong:
            // segsend's meaning always, as it was before the threads were
            // answered for.
            let each = [
                ("segsend", status.segsend, true),
                ("signals", status.signals, status.signals.is_error()),
                ("nodes", status.nodes, status.nodes.is_error()),
            ]
            .map(|(what, number, meant)| {
                if meant {
                    format!("{what} {}: {}", number.name(), number.meaning())
                } else {
                    format!("{what} {}", number.name())
                }
            });
            format!("QUERY_STATUS: {}", each.join("; "))
        }
        Some(Ok((refused, _))) => format!("QUERY_STATUS: {refused:?}"),
        Some(Err(e)) => format!("QUERY_STATUS failed: {e}"),
        None => crate::ci_link::NOT_CONNECTED.to_string(),
    };
    eprintln!("{said}");
    said
}

/// A size as an operator reads one: in KiB, in MiB from ten of those, or
/// "unlimited".
///
/// # Arguments
///
/// * `bytes` - The size, or [`tcsprotocol::UNLIMITED`].
///
/// # Returns
///
/// The size, with its unit.
fn bytes_shown(bytes: u64) -> String {
    if bytes == tcsprotocol::UNLIMITED {
        return "unlimited".to_string();
    }
    let kib = bytes / 1024;
    if kib >= 10 * 1024 {
        format!("{:.1} MiB", kib as f64 / 1024.0)
    } else {
        format!("{kib} KiB")
    }
}

/// What the vehicle answered QUERY_THREADS with, as the Threads popup
/// shows it: the process's memory, where it is (see
/// `tcsmoc::memory::Breakdown`), then a line for each thread -- what it is
/// for, its node by name, the most of its stack it has used of the stack it
/// was given, and what of the heap its node built.
///
/// # Arguments
///
/// * `memory`  - The memory the whole of tcspecial has.
/// * `threads` - Every thread, in the order they started.
/// * `names`   - Each panel's node id and name, to name a thread's node by.
///
/// # Returns
///
/// The lines, in columns for a font of one width.
fn threads_report(
    memory: &tcsprotocol::ProcessMemory,
    threads: &[tcsprotocol::ThreadStack],
    names: &[(u32, String)],
) -> String {
    let mut lines = vec![
        format!("mapped     {}", bytes_shown(memory.mapped)),
        format!("resident   {}", bytes_shown(memory.resident)),
        format!("locked     {}", bytes_shown(memory.locked)),
        format!("lock limit {}", bytes_shown(memory.lock_limit)),
        String::new(),
    ];
    let breakdown = tcsmoc::memory::Breakdown::of(memory, threads);
    for part in tcsmoc::memory::Part::ALL {
        lines.push(format!(
            "{:<14} {:>10}",
            part.name(),
            bytes_shown(breakdown.part(part))
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "{:<28} {:>10} {:>10} {:>5} {:>10}",
        "thread", "deepest", "stack", "", "built"
    ));
    for thread in threads {
        let mut what = thread.role.to_string();
        if thread.role.has_node() {
            match names.iter().find(|(id, _)| *id == thread.node.0) {
                Some((_, name)) => what = format!("{what} {name}"),
                None => what = format!("{what} {}", thread.node),
            }
        }
        let share = if thread.stack == 0 {
            0
        } else {
            u64::from(thread.deepest) * 100 / u64::from(thread.stack)
        };
        let mut line = format!(
            "{what:<28} {:>10} {:>10} {share:>4}%",
            bytes_shown(u64::from(thread.deepest)),
            bytes_shown(u64::from(thread.stack)),
        );
        // Only a node's thread has a node that built anything.
        if thread.role.has_node() {
            line.push_str(&format!(
                " {:>10}",
                bytes_shown(u64::from(thread.built))
            ));
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// One node to ask about: its panel, and what the question names it by.
#[derive(Debug, Clone)]
struct Asked {
    /// The panel's row, which what was found is shown in.
    row: usize,
    /// The node's id, which the question names.
    node: tcsprotocol::NodeId,
    /// A consolidator's inputs, in the order of its `world-in`, which are
    /// asked QUERY_CONSOLIDATOR as well; empty for any other node.
    inputs: Vec<String>,
}

/// What a consolidator's QUERY_CONSOLIDATOR came to: what it has sent and
/// its inputs' counts; or why there was no answer, or a refusal.
type Consolidated = Result<
    (
        tcsprotocol::consolidation::ConsolidatorCounts,
        Vec<tcsprotocol::consolidation::InputCounts>,
    ),
    String,
>;

/// What asking one node came to: its panel's row, its QUERY_NODE, and its
/// QUERY_CONSOLIDATOR where it is a consolidator.
type Reply = (usize, Answered, Option<Consolidated>);

/// What a node's QUERY_NODE came to: the status it was answered with,
/// whether the node is running and what it has moved; or why there was no
/// answer.
type Answered =
    Result<(tcsprotocol::CommandStatus, tcsmoc::NodeAnswer), String>;

/// The nodes of the panels, each panel's node once, in the panels' order:
/// every one, or with `declined`, every one the operator has not stopped.
///
/// # Arguments
///
/// * `model`    - The panels.
/// * `declined` - Which panels' nodes the operator has stopped, to leave
///                them out; `None` keeps every node.
///
/// # Returns
///
/// The nodes to ask about.
fn to_ask(
    model: &impl Model<Data = DHInfo>,
    declined: Option<&crate::Declined>,
) -> Vec<Asked> {
    (0..model.row_count())
        .filter(|row| {
            !declined.is_some_and(|declined| was_declined(declined, *row))
        })
        .filter_map(|row| {
            let info = model.row_data(row)?;
            Some(Asked {
                row,
                node: tcsprotocol::NodeId(
                    u32::try_from(info.dev_id).unwrap_or(u32::MAX),
                ),
                inputs: info
                    .inputs
                    .split(", ")
                    .filter(|input| !input.is_empty())
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect()
}

/// Asks each node what it is doing and has moved: one QUERY_NODE a node,
/// each waiting on the vehicle for as long as the client's timeout allows.
/// Touches no window, so that it can be done off the event loop.
///
/// # Arguments
///
/// * `link`  - The link the questions go on.
/// * `asked` - The nodes to ask about.
///
/// # Returns
///
/// Each node's panel row and what its questions came to, a consolidator's
/// QUERY_CONSOLIDATOR with them; a node asked after the link went down is
/// answered with [`crate::ci_link::NOT_CONNECTED`].
fn query_nodes(link: &Mutex<CiLink>, asked: &[Asked]) -> Vec<Reply> {
    asked
        .iter()
        .map(|asked| {
            let answer = match link.lock() {
                Ok(mut guard) => match guard.client() {
                    Some(client) => {
                        client.query_node(asked.node).map_err(|e| e.to_string())
                    }
                    None => Err(crate::ci_link::NOT_CONNECTED.to_string()),
                },
                Err(_) => Err(crate::ci_link::NOT_CONNECTED.to_string()),
            };
            let consolidated =
                (!asked.inputs.is_empty()).then(|| match link.lock() {
                    Ok(mut guard) => match guard.client() {
                        Some(client) => client
                            .consolidator(asked.node)
                            .map_err(|e| e.to_string()),
                        None => Err(crate::ci_link::NOT_CONNECTED.to_string()),
                    },
                    Err(_) => Err(crate::ci_link::NOT_CONNECTED.to_string()),
                });
            (asked.row, answer, consolidated)
        })
        .collect()
}

/// Puts what the nodes answered in their panels: each status, and the
/// counts beside what the panel's Configuration already says.
///
/// # Arguments
///
/// * `model`   - The panels.
/// * `answers` - Each node's panel row and what its question came to.
///
/// # Returns
///
/// What was found, node by node, for `Last Response`.
fn show_node_answers(
    model: &impl Model<Data = DHInfo>,
    answers: &[Reply],
) -> String {
    let mut said = Vec::new();
    for (row, answer, consolidated) in answers {
        let Some(mut info) = model.row_data(*row) else {
            continue;
        };
        match answer {
            // No such node aboard: a tcspecial flying another configuration,
            // which nobody here can speak for.
            Ok((tcsprotocol::CommandStatus::NotFound, _)) => {
                info.status = SharedString::from(UNKNOWN_STATUS);
                said.push(format!("{}: {}", info.name, info.status));
                model.set_row_data(*row, info);
            }
            Ok((status, node)) if status.is_success() => {
                info.status = SharedString::from(status_word(node));
                let counts = &node.counts;
                let consolidated = match consolidated {
                    None => String::new(),
                    Some(Ok((sent, inputs))) => format!(
                        "\n\nwhat it has sent since the vehicle started\n{}",
                        sent_by(sent, &info.inputs, inputs)
                    ),
                    Some(Err(e)) => format!(
                        "\n\nwhat it has sent is not known: QUERY_CONSOLIDATOR \
                         has no answer ({e})"
                    ),
                };
                info.parameters = SharedString::from(format!(
                    "{}\n\nwhat it has moved since the vehicle started\n{}{}",
                    describes(&info),
                    counted(counts),
                    consolidated
                ));
                said.push(format!("{}: {}", info.name, info.status));
                model.set_row_data(*row, info);
            }
            Ok((status, _)) => said.push(format!("{}: {status}", info.name)),
            Err(e) => said.push(format!("{}: no answer ({e})", info.name)),
        }
    }
    said.join("; ")
}

/// The word a panel's status says of a node, from what QUERY_NODE said.
///
/// # Arguments
///
/// * `node` - What the vehicle said of the node.
///
/// # Returns
///
/// [`ACTIVE_STATUS`], [`NO_THREAD_STATUS`] for a node stopped because its
/// thread could not be started, or [`STOPPED_STATUS`].
fn status_word(node: &tcsmoc::NodeAnswer) -> &'static str {
    if node.enabled {
        ACTIVE_STATUS
    } else if node.thread == tcsprotocol::status::ErrorNumber::NoThread {
        NO_THREAD_STATUS
    } else {
        STOPPED_STATUS
    }
}

/// Asks each panel's node what it is doing and has moved, and shows it:
/// every node, or with `declined`, every node the operator has not stopped.
///
/// Nothing is asked where the vehicle has not agreed which configuration it
/// is flying, or where the link is down; Last Response says so, or what each
/// node answered.
///
/// # Arguments
///
/// * `ui`       - The window, whose Last Response says what was found.
/// * `link`     - The link the queries go on.
/// * `agreed`   - Whether the vehicle has agreed which configuration it is
///                flying.
/// * `model`    - The panels, whose statuses and popups are updated.
/// * `declined` - Which panels' nodes the operator has stopped, to leave
///                them out; `None` asks every node.
///
/// # Panics
///
/// If the lock on the link is poisoned.
fn ask_nodes(
    ui: &MainWindow,
    link: &Arc<Mutex<CiLink>>,
    agreed: &Agreed,
    model: &impl Model<Data = DHInfo>,
    declined: Option<&crate::Declined>,
) {
    if !may_command_nodes(agreed) {
        ui.set_last_response(SharedString::from(NOT_AGREED));
        return;
    }
    if link.lock().unwrap().client().is_none() {
        ui.set_last_response(SharedString::from(crate::ci_link::NOT_CONNECTED));
        return;
    }
    let answers = query_nodes(link, &to_ask(model, declined));
    ui.set_last_response(SharedString::from(show_node_answers(
        model, &answers,
    )));
}

/// The question about the nodes that the design owes the spacecraft at two
/// moments, the first beacon and the end of a beacon outage, and the
/// asking of it, off the event loop.
///
/// Neither moment is one at which a QUERY_NODE can always go. Every command
/// but CONNECT, RESTART_ARM and RESTART waits for this window to be matched
/// for commanding (see `tcsmoc::matched`): a beacon carrying this window's
/// checksum with its restart flag clear, and a CONNECT of this window's
/// answered since the match last ended. A first beacon usually comes before
/// Connect has been pressed, with the link down, and a fresh start's carries
/// the restart flag; and an outage ends the match, so the beacons that end
/// it find the window unmatched. So the question is owed from the moment and
/// asked at the first chance after it: at once where the window is matched,
/// as the window becomes matched where it is not, and at a Connect pressed
/// while it is owed. Losing contact again forgets it, the next contact owing
/// its own.
///
/// At the end of an outage the match is made again here, by a CONNECT sent
/// without a press, where nothing can have changed what it would say: the
/// link is still up, its last CONNECT agreed, and the returning beacons
/// carry this window's checksum with the flag clear and no start of
/// tcspecial heard. The operator chose to command this vehicle with that
/// Connect, and an outage is the vehicle not being heard, not the operator
/// changing their mind; making them Disconnect and Connect to ask what they
/// are owed would leave every panel Stale until they did.
#[derive(Clone)]
pub(crate) struct Asking {
    /// The window the answers are shown in.
    ui: slint::Weak<MainWindow>,
    /// The link the questions, and a CONNECT, go on.
    link: Arc<Mutex<CiLink>>,
    /// Whether the link's last CONNECT agreed.
    agreed: Agreed,
    /// Which panels' nodes the operator has stopped, which are not asked
    /// about.
    declined: crate::Declined,
    /// Every panel's node, in the panels' order.
    nodes: Arc<Vec<Asked>>,
    /// This window's configuration's checksum, which a CONNECT carries.
    digest: Option<tcsprotocol::ConfigDigest>,
    /// Whether the question is owed: set as contact is made, cleared as it
    /// is asked and as contact is lost.
    owed: Arc<AtomicBool>,
    /// Held while a question is being settled, so that two threads started
    /// close together neither both ask nor both send a CONNECT.
    one_at_a_time: Arc<Mutex<()>>,
}

/// What settling an owed question came to, for the window to show.
#[derive(Debug, Default)]
struct Found {
    /// What a CONNECT sent first said, where one was.
    connected: Option<String>,
    /// Each node's panel row and what its questions came to; empty where
    /// nothing was asked.
    answers: Vec<Reply>,
}

impl Found {
    /// Shows what was found: the panels take the answers, and `Last
    /// Response` says what the CONNECT and the answers said.
    ///
    /// # Arguments
    ///
    /// * `ui` - The window.
    fn show(&self, ui: &MainWindow) {
        let answered = show_node_answers(&ui.get_dh_model(), &self.answers);
        let said: Vec<&str> = self
            .connected
            .as_deref()
            .into_iter()
            .chain(Some(answered.as_str()))
            .filter(|said| !said.is_empty())
            .collect();
        if !said.is_empty() {
            ui.set_last_response(SharedString::from(said.join("; ")));
        }
    }
}

impl Asking {
    /// What the asking needs, from what the buttons have.
    ///
    /// # Arguments
    ///
    /// * `ui`       - The window.
    /// * `link`     - The command link.
    /// * `agreed`   - Whether the link's last CONNECT agreed.
    /// * `declined` - Which panels' nodes the operator has stopped.
    /// * `digest`   - This window's configuration's checksum.
    /// * `model`    - The panels, whose nodes are the ones asked about.
    ///
    /// # Returns
    ///
    /// The asking, with nothing owed.
    pub(crate) fn new(
        ui: &MainWindow,
        link: &Arc<Mutex<CiLink>>,
        agreed: &Agreed,
        declined: &crate::Declined,
        digest: Option<tcsprotocol::ConfigDigest>,
        model: &impl Model<Data = DHInfo>,
    ) -> Asking {
        Asking {
            ui: ui.as_weak(),
            link: link.clone(),
            agreed: agreed.clone(),
            declined: declined.clone(),
            nodes: Arc::new(to_ask(model, None)),
            digest,
            owed: Arc::new(AtomicBool::new(false)),
            one_at_a_time: Arc::new(Mutex::new(())),
        }
    }

    /// Contact made, on the first beacon or at the end of an outage: the
    /// question is owed, and asked at once where it can be.
    ///
    /// # Arguments
    ///
    /// * `restarted` - Whether the pass that made contact heard a start of
    ///                 tcspecial, after which no CONNECT is sent unpressed.
    pub(crate) fn contact_made(&self, restarted: bool) {
        self.owed.store(true, Ordering::SeqCst);
        self.in_background(!restarted);
    }

    /// Contact lost: what was owed is forgotten.
    pub(crate) fn contact_lost(&self) {
        self.owed.store(false, Ordering::SeqCst);
    }

    /// The window may have become able to ask -- it has become matched for
    /// commanding, or Connect has been pressed -- so a question still owed
    /// is asked.
    pub(crate) fn may_ask_now(&self) {
        if self.owed.load(Ordering::SeqCst) {
            self.in_background(false);
        }
    }

    /// A beacon has said to ask the vehicle's status, while the window is
    /// matched for commanding: QUERY_STATUS is sent on a thread of its own,
    /// and Last Response says what it answered, on the window's.
    pub(crate) fn status(&self) {
        let link = self.link.clone();
        let weak = self.ui.clone();
        thread::spawn(move || {
            let said = status_said(&link);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_last_response(SharedString::from(said));
                }
            });
        });
    }

    /// Settles an owed question on a thread of its own, and shows what it
    /// came to on the window's.
    ///
    /// # Arguments
    ///
    /// * `reconnect` - Whether a CONNECT may be sent first: see
    ///                 [`Asking::settle`].
    fn in_background(&self, reconnect: bool) {
        let asking = self.clone();
        thread::spawn(move || {
            if let Some(found) = asking.settle(reconnect) {
                let weak = asking.ui.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        found.show(&ui);
                    }
                });
            }
        });
    }

    /// Asks the owed question, where it is owed and can be asked, first
    /// sending a CONNECT where `reconnect` allows and one would make the
    /// window matched again. Touches no window: what it found is returned.
    ///
    /// # Arguments
    ///
    /// * `reconnect` - Whether a CONNECT may be sent: only at the end of an
    ///                 outage in which no start of tcspecial was heard.
    ///
    /// # Returns
    ///
    /// What was found, or `None` where nothing was sent.
    fn settle(&self, reconnect: bool) -> Option<Found> {
        let _one = self.one_at_a_time.lock().ok()?;
        if !self.owed.load(Ordering::SeqCst) {
            return None;
        }
        let (up, listening, commanding) = {
            let mut guard = self.link.lock().ok()?;
            let listening = guard.matched().for_listening();
            let commanding = guard.matched().for_commanding();
            (guard.client().is_some(), listening, commanding)
        };
        // Nothing is asked with the link down; the question stays owed, for
        // a Connect pressed while contact holds.
        if !up {
            return None;
        }
        let mut found = Found::default();
        let agreed_before =
            matches!(self.agreed.lock().as_deref(), Ok(Some(true)));
        if reconnect && listening && !commanding && agreed_before {
            if let Some(digest) = self.digest {
                found.connected =
                    Some(connect_said(&self.link, &self.agreed, digest));
            }
        }
        let commanding = self
            .link
            .lock()
            .ok()
            .is_some_and(|guard| guard.matched().for_commanding());
        if commanding
            && may_command_nodes(&self.agreed)
            && self.owed.swap(false, Ordering::SeqCst)
        {
            let asked: Vec<Asked> = self
                .nodes
                .iter()
                .filter(|asked| !was_declined(&self.declined, asked.row))
                .cloned()
                .collect();
            found.answers = query_nodes(&self.link, &asked);
        }
        (found.connected.is_some() || !found.answers.is_empty())
            .then_some(found)
    }
}

/// What a panel says about its node before any query: where its data goes.
///
/// Kept apart from the counts so that a query adds to what the popup said
/// rather than replacing it: both are about the same node, and an operator
/// reading one wants the other beside it.
fn describes(info: &DHInfo) -> String {
    format!("{} (node id {})\n{}", info.name, info.dev_id, info.config)
}

/// What a consolidator has sent and how often each input went into a datum
/// held or as its default, as the popup shows it: a column, as [`counted`]'s
/// is, and in words, since a count of held is what says a device has gone
/// quiet.
///
/// # Arguments
///
/// * `sent`   - What it has sent.
/// * `names`  - Its inputs' names, as the panel holds them.
/// * `inputs` - Each input's counts, in the same order.
///
/// # Returns
///
/// The popup's lines.
fn sent_by(
    sent: &tcsprotocol::consolidation::ConsolidatorCounts,
    names: &str,
    inputs: &[tcsprotocol::consolidation::InputCounts],
) -> String {
    let mut lines = vec![
        format!("datums sent    {}", sent.sent),
        format!("  all new      {}", sent.sent_all_new),
        format!("  interval     {}", sent.sent_interval),
        format!("  moc          {}", sent.sent_moc),
        format!("readings refused {}", sent.refused),
    ];
    let names: Vec<&str> = names.split(", ").collect();
    for (at, input) in inputs.iter().enumerate() {
        let name = names.get(at).copied().unwrap_or("?");
        let new = sent.sent.saturating_sub(input.held + input.none);
        lines.push(format!(
            "input {name}: new {new}, held {}, default {}",
            input.held, input.none
        ));
    }
    lines.join("\n")
}

/// What a node has moved, as the popup shows it.
///
/// A column of name and value, in a font of one width, as every other
/// parameter line in this popup is: the lines only line up that way, and what
/// they are read for is the comparison between them.
///
/// # Arguments
///
/// * `counts` - What the vehicle said the node has moved.
///
/// # Returns
///
/// The popup's lines, one count to a line.
fn counted(counts: &tcsprotocol::NodeCounts) -> String {
    let moved = match counts.last_moved {
        Some(at) => at.time_of_day(),
        // Never, which is not the same as a long time ago: the first has not
        // spoken and the second has gone quiet.
        None => NO_TRANSFER_TIME.to_string(),
    };
    format!(
        "taken          {} bytes in {} reads\n\
         reads failed   {}\n\
         given          {} bytes in {} deliveries\n\
         refused        {}\n\
         dropped        {} (it was stopped)\n\
         asked          {} triggers, {} refused\n\
         strangers      {} (datagrams from elsewhere, turned away)\n\
         last moved     {moved}",
        counts.taken_bytes,
        counts.reads,
        counts.reads_failed,
        counts.given_bytes,
        counts.writes,
        counts.writes_failed,
        counts.dropped,
        counts.asks,
        counts.asks_failed,
        counts.strangers,
    )
}

/// Sets an attribute of the node a panel is for, and says how it went.
///
/// `attribute` and `value` are as they were typed. Neither is checked here:
/// the vehicle refuses an attribute no binding mentions and a value the node
/// will not take, and it is the end that has the configuration it is flying.
/// What is checked here is that there is something to send -- an empty field
/// is a press nobody meant.
///
/// # Arguments
///
/// * `ui`        - The window, whose Last Response says how it went.
/// * `link`      - The link the command goes on.
/// * `agreed`    - Whether the vehicle has agreed which configuration it is
///                 flying; nothing is sent until it has.
/// * `model`     - The panels.
/// * `graph`     - The configuration, which says what type the attribute
///                 is set as.
/// * `plot`      - The plot, told of what was sent once it has been, so
///                 that a thermostat's band is drawn about it from then on,
///                 whatever the vehicle answers; `None` for none.
/// * `row`       - The panel whose node is set; a row with none sends
///                 nothing.
/// * `attribute` - The attribute's name, as typed.
/// * `value`     - The value, as typed, sent as a datum of the attribute's
///                 type (see `tcsprotocol::graph::settings`); text that is
///                 not one is refused here and nothing is sent.
///
/// # Panics
///
/// If the lock on the link is poisoned.
#[allow(clippy::too_many_arguments)]
fn set_a_nodes_attribute(
    ui: &MainWindow,
    link: &Arc<Mutex<CiLink>>,
    agreed: &Agreed,
    model: &Rc<VecModel<DHInfo>>,
    graph: &Graph,
    plot: Option<&Arc<Mutex<Plot>>>,
    row: usize,
    attribute: &str,
    value: &str,
) {
    let Some(info) = model.row_data(row) else {
        return;
    };
    let node =
        tcsprotocol::NodeId(u32::try_from(info.dev_id).unwrap_or(u32::MAX));
    let name = info.name.to_string();

    if attribute.trim().is_empty() || value.is_empty() {
        ui.set_last_response(SharedString::from(format!(
            "SET_NODE {node} ({name}) needs an attribute and a value"
        )));
        return;
    }

    let encoded = match tcsprotocol::graph::settings::encoded(
        graph,
        &name,
        attribute.trim(),
        value.trim(),
    ) {
        Ok(encoded) => encoded,
        Err(why) => {
            ui.set_last_response(SharedString::from(format!(
                "SET_NODE {node} ({name}) not sent: {why}"
            )));
            return;
        }
    };
    if refused_unmatched(ui, link, tcsprotocol::CommandType::SetNode) {
        return;
    }
    if !may_command_nodes(agreed) {
        ui.set_last_response(SharedString::from(NOT_AGREED));
        return;
    }

    let answer = {
        let mut guard = link.lock().unwrap();
        match guard.client() {
            Some(client) => client.set_node(node, attribute.trim(), &encoded),
            None => {
                ui.set_last_response(SharedString::from(
                    crate::ci_link::NOT_CONNECTED,
                ));
                return;
            }
        }
    };

    // Sent: drawn from now as the MOC set it, whatever the vehicle made of
    // it, as the band shows what the ground asked for and the readings show
    // whether the vehicle holds them to it.
    if let Some(Ok(mut plot)) = plot.map(|plot| plot.lock()) {
        plot.setting(
            &name,
            attribute.trim(),
            tcsos::time::Instant::now(),
            &encoded,
        );
    }

    let said = match answer {
        Ok((status, answered, _)) if answered != node => format!(
            "SET_NODE {node} ({name}) was answered about {answered}: the two \
             ends are not reading the same configuration ({status})"
        ),
        Ok((status, _, _)) if status.is_success() => {
            format!(
                "SET_NODE {node} ({name}).{} = {value}: {status}",
                attribute.trim()
            )
        }
        // An attribute no binding mentions and a value the node will not take
        // are both InvalidParameter, so the status says that it was refused
        // and the reason the vehicle sends says why: which word to change.
        Ok((status, _, reason)) if !reason.is_empty() => format!(
            "SET_NODE {node} ({name}).{} = {value} was refused: {status} -- \
             {reason}",
            attribute.trim()
        ),
        // A vehicle that sends no reason: said as the two possibilities,
        // because an operator with the window and no log should still know
        // where to look.
        Ok((status, _, _)) => format!(
            "SET_NODE {node} ({name}).{} = {value} was refused: {status} -- \
             no binding names that attribute, or the node will not take that \
             value",
            attribute.trim()
        ),
        Err(e) => format!("SET_NODE {node} ({name}) failed: {e}"),
    };
    ui.set_last_response(SharedString::from(said));
}

/// Sends one node command about the node a panel is for, and says how it
/// went.
///
/// `row` is the panel, and the id is the `dev_id` the panel shows -- the
/// node's position in the configuration, which is the number a command
/// carries and the number its telemetry port is counted on. One function for
/// Enable and Disable, because everything but the verb is the same.
///
/// An answer of success is the spacecraft saying what the node now is, so the
/// panel's status takes it, and `declined` keeps the operator's word: Disable
/// leaves the node out of the asking done when contact is made, and Enable
/// puts it back.
///
/// # Arguments
///
/// * `ui`       - The window, whose Last Response says how it went.
/// * `link`     - The link the command goes on.
/// * `agreed`   - Whether the vehicle has agreed which configuration it is
///                flying; nothing is sent until it has.
/// * `model`    - The panels, whose status takes a successful answer.
/// * `declined` - The operator's last word about each panel's node.
/// * `row`      - The panel whose node is commanded; a row with none sends
///                nothing.
/// * `enable`   - True for START_NODE (Enable), false for STOP_NODE
///                (Disable).
///
/// # Panics
///
/// If the lock on the link is poisoned.
fn command_a_node(
    ui: &MainWindow,
    link: &Mutex<CiLink>,
    agreed: &Agreed,
    model: &Rc<VecModel<DHInfo>>,
    declined: &crate::Declined,
    row: usize,
    enable: bool,
) {
    let Some(info) = model.row_data(row) else {
        return;
    };
    let node =
        tcsprotocol::NodeId(u32::try_from(info.dev_id).unwrap_or(u32::MAX));
    let name = info.name.to_string();
    let verb = if enable { "START_NODE" } else { "STOP_NODE" };

    let kind = if enable {
        tcsprotocol::CommandType::StartNode
    } else {
        tcsprotocol::CommandType::StopNode
    };
    if refused_unmatched(ui, link, kind) {
        return;
    }
    if !may_command_nodes(agreed) {
        ui.set_last_response(SharedString::from(NOT_AGREED));
        return;
    }

    let answer = {
        let mut guard = link.lock().unwrap();
        match guard.client() {
            Some(client) => {
                if enable {
                    client.start_node(node)
                } else {
                    client.stop_node(node)
                }
            }
            None => {
                ui.set_last_response(SharedString::from(
                    crate::ci_link::NOT_CONNECTED,
                ));
                return;
            }
        }
    };

    let said = match answer {
        // The id in the answer as well as the name: the answer carries the id
        // it was asked about, and an id that came back as another is the one
        // thing this could not otherwise notice.
        Ok((status, answered)) if answered != node => format!(
            "{verb} {node} ({name}) was answered about {answered}: the two \
             ends are not reading the same configuration ({status})"
        ),
        Ok((status, _)) if status.is_success() => {
            let mut info = info;
            info.status = SharedString::from(if enable {
                ACTIVE_STATUS
            } else {
                STOPPED_STATUS
            });
            model.set_row_data(row, info);
            if let Ok(mut flags) = declined.lock() {
                if let Some(flag) = flags.get_mut(row) {
                    *flag = !enable;
                }
            }
            format!("{verb} {node} ({name}): {status}")
        }
        Ok((status, _)) => format!(
            "{verb} {node} ({name}) was refused: \
                                    {status}"
        ),
        Err(e) => format!("{verb} {node} ({name}) failed: {e}"),
    };
    ui.set_last_response(SharedString::from(said));
}

/// What the window does as contact changes and as it becomes matched for
/// commanding, each on the thread it has to be done on. `run` and the
/// manual's screenshots wire their beacon watches with this.
///
/// # Arguments
///
/// * `ui`     - The window.
/// * `asking` - The question owed about the nodes, where there is a link
///              to ask it on.
///
/// # Returns
///
/// The beacon watch's callbacks: contact lost makes every node's status
/// stale, on the window's thread, and forgets what was owed; contact made
/// owes the question, and the window becoming matched for commanding asks
/// it, both off the window's thread; and a beacon saying to ask the
/// vehicle's status, while the window is matched, sends QUERY_STATUS.
pub(crate) fn contacts_for(
    ui: &MainWindow,
    asking: Option<&Asking>,
) -> crate::beacon_receive::Contacts {
    let lost: crate::beacon_receive::OnContact = {
        let weak = ui.as_weak();
        let asking = asking.cloned();
        Arc::new(move || {
            if let Some(asking) = &asking {
                asking.contact_lost();
            }
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    every_node_lost_contact(&ui.get_dh_model());
                }
            });
        })
    };
    crate::beacon_receive::Contacts {
        lost: Some(lost),
        made: asking.cloned().map(|asking| {
            Arc::new(move |restarted| asking.contact_made(restarted))
                as crate::beacon_receive::OnMade
        }),
        commanding: asking.cloned().map(|asking| {
            Arc::new(move || asking.may_ask_now())
                as crate::beacon_receive::OnContact
        }),
        status: asking.cloned().map(|asking| {
            Arc::new(move || asking.status())
                as crate::beacon_receive::OnContact
        }),
    }
}

/// Wires every control that sends a command.
///
/// Apart from `run` so that it can be driven in a test: a button is pressed
/// through Slint's testing backend, and what is being checked is that the
/// press reaches the vehicle and the window says what came back. Everything
/// here asks the link for a client as it goes rather than holding one, so
/// that a disconnect leaves nothing talking to a socket that is closed: see
/// [`crate::ci_link`].
///
/// `digest` is this end's, or `None` for a configuration that could not be
/// digested -- which leaves nothing to check the vehicle's answer against,
/// and so nothing that may be commanded by id.
///
/// `asking` is the question about the nodes owed since contact was made,
/// which a Connect asks where the link was down: see [`Asking`].
///
/// # Arguments
///
/// * `ui`       - The window whose controls are wired.
/// * `link`     - The link every command goes on.
/// * `agreed`   - Whether the vehicle has agreed which configuration it is
///                flying, which a Connect's answer sets.
/// * `digest`   - This end's configuration digest, or `None`.
/// * `model`    - The panels.
/// * `declined` - The operator's last word about each panel's node.
/// * `asking`   - The question owed about the nodes.
/// * `graph`    - The configuration, which says what type each setting is.
/// * `plot`     - The plot, which draws each setting a thermostat is sent
///                from when it was sent; `None` where there is none.
#[allow(clippy::too_many_arguments)]
pub(crate) fn command_buttons(
    ui: &MainWindow,
    link: &Arc<Mutex<CiLink>>,
    agreed: &Agreed,
    digest: Option<tcsprotocol::ConfigDigest>,
    model: &Rc<VecModel<DHInfo>>,
    declined: &crate::Declined,
    asking: &Asking,
    graph: &Arc<Graph>,
    plot: Option<Arc<Mutex<Plot>>>,
) {
    // Connect and Disconnect, the one button whose meaning follows the
    // status. Connecting sends a CONNECT at once, because that is what makes
    // a node id mean anything -- see `Agreed`.
    {
        let weak = ui.as_weak();
        let link = link.clone();
        let agreed = agreed.clone();
        let asking = asking.clone();
        ui.on_link_clicked(move || {
            let ui = weak.unwrap();

            if ui.get_ci_status() == CONNECTED_STATUS {
                // Said in terms of where the link was, not of what the
                // address box says, which may have been edited since.
                let address = {
                    let mut guard = link.lock().unwrap();
                    let address = guard.address().to_string();
                    guard.disconnect();
                    address
                };
                // What was agreed was agreed with that vehicle, over that
                // link: a reconnect asks again.
                if let Ok(mut held) = agreed.lock() {
                    *held = None;
                }
                eprintln!("Disconnected from {address}");
                ui.set_ci_status(SharedString::from(DISCONNECTED_STATUS));
                ui.set_last_response(SharedString::from(format!(
                    "Disconnected \
                                                                 from \
                                                                 {address}"
                )));
                return;
            }

            // Where the address box points now, rather than where the link
            // last went: typing an address and pressing Connect is how this
            // window is told to talk to a different vehicle.
            let address = ui.get_ci_address().to_string();
            if let Err(e) = link.lock().unwrap().connect(&address) {
                eprintln!("Failed to connect to {address}: {e}");
                ui.set_ci_status(SharedString::from(ERROR_STATUS));
                ui.set_last_response(SharedString::from(format!(
                    "Connection to {address} failed: {e}"
                )));
                return;
            }
            ui.set_ci_status(SharedString::from(CONNECTED_STATUS));

            match digest {
                Some(digest) => {
                    hear_what_the_vehicle_read(&ui, &link, &agreed, digest);
                    // A question owed since contact was made, which a
                    // link that was down could not ask.
                    asking.may_ask_now();
                }
                // Nothing to compare with, so nothing may be commanded by id:
                // the warning at startup said why.
                None => ui.set_last_response(SharedString::from(
                    "Connected, and this configuration could not be digested, \
                     so there is nothing to check the vehicle's answer \
                     against: Enable and Disable will not send a node id",
                )),
            }
        });
    }

    // Ping, which says this link reaches the vehicle -- a different fact from
    // the beacon's, which says the vehicle is alive.
    {
        let weak = ui.as_weak();
        let link = link.clone();
        ui.on_ping_clicked(move || {
            let ui = weak.unwrap();
            if refused_unmatched(&ui, &link, tcsprotocol::CommandType::Ping) {
                return;
            }
            let answer =
                link.lock().unwrap().client().map(|client| client.ping());
            let said = match answer {
                Some(Ok(tm)) => {
                    format!("PING OK at {}", tm.header.timestamp.time_of_day())
                }
                Some(Err(e)) => format!("PING failed: {e}"),
                None => crate::ci_link::NOT_CONNECTED.to_string(),
            };
            ui.set_last_response(SharedString::from(said));
        });
    }

    // Query, which asks every node what it has moved. Both the callback the
    // window declares for it and the menu item that is the only way to reach
    // it: `query-all-clicked` is declared and nothing in the window invokes
    // it, so the menu is where an operator presses this.
    {
        let weak = ui.as_weak();
        let link = link.clone();
        let agreed = agreed.clone();
        let model = model.clone();
        ui.on_query_all_clicked(move || {
            if let Some(ui) = weak.upgrade() {
                query_every_node(&ui, &link, &agreed, &model);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let link = link.clone();
        let agreed = agreed.clone();
        let model = model.clone();
        // The key this window arms with, and restarts with: one of its own,
        // made as it starts, so that its Restart is taken only after its own
        // ARM Restart and not after one some other station sent.
        let key = window_arm_key();
        // What the last successful ARM Restart armed: the target the
        // restart must name.
        let armed: Rc<std::cell::RefCell<Option<RestartTarget>>> =
            Rc::new(std::cell::RefCell::new(None));
        // What the target field comes to, shown beside it as it is typed,
        // and to begin with, before anything is sent.
        {
            let weak = ui.as_weak();
            ui.set_restart_target_shown(SharedString::from(
                restart_target_shown("", digest),
            ));
            ui.on_restart_target_edited(move |said| {
                if let Some(ui) = weak.upgrade() {
                    ui.set_restart_target_shown(SharedString::from(
                        restart_target_shown(said.as_str(), digest),
                    ));
                }
            });
        }
        // ARM Restart and Initiate restart as they are sent, at the press or
        // at Go on in the advisory asked before it: one place for what each
        // sends.
        let send_restart: SendRestart = {
            let link = link.clone();
            Rc::new(move |ui: &MainWindow, action| match action {
                // Onto the restart target: this window's configuration
                // unless the operator named another. What it comes to is
                // said with the answer, and kept as the arm's, so that the
                // restart goes onto the same one.
                MenuAction::ArmRestart => {
                    let target = match restart_target_of(
                        ui.get_restart_target().as_str(),
                        digest,
                    ) {
                        Ok(target) => target,
                        Err(why) => {
                            *armed.borrow_mut() = None;
                            ui.set_last_response(SharedString::from(format!(
                                "ARM Restart not sent: {why}"
                            )));
                            return;
                        }
                    };
                    let answer =
                        link.lock().unwrap().client().map(|client| {
                            client.restart_arm(key, target.digest)
                        });
                    let onto = target.said();
                    // Armed only by a success: a refused arm, or one whose
                    // answer never came, is one the restart cannot count on.
                    *armed.borrow_mut() = match &answer {
                        Some(Ok(status)) if status.is_success() => Some(target),
                        _ => None,
                    };
                    ui.set_last_response(SharedString::from(match answer {
                        Some(Ok(status)) => {
                            format!("ARM Restart onto {onto}: {status}")
                        }
                        Some(Err(e)) => {
                            format!("ARM Restart onto {onto} failed: {e}")
                        }
                        None => crate::ci_link::NOT_CONNECTED.to_string(),
                    }));
                }
                // Answered, if the answer comes, before the vehicle goes;
                // the beacons say when it is back, and until then the
                // window's commands are refused unsent. Onto the target the
                // arm was given: one changed since is refused unsent, since
                // the vehicle would refuse it NotArmed and the operator is
                // owed the reason.
                MenuAction::Restart => {
                    let target = match restart_target_of(
                        ui.get_restart_target().as_str(),
                        digest,
                    ) {
                        Ok(target) => target,
                        Err(why) => {
                            ui.set_last_response(SharedString::from(format!(
                                "Initiate restart not sent: {why}"
                            )));
                            return;
                        }
                    };
                    if let Some(was) = armed.borrow().as_ref() {
                        if was.digest != target.digest {
                            ui.set_last_response(SharedString::from(format!(
                                "Initiate restart not sent: the restart \
                                 target is {}, and ARM Restart armed {}: press \
                                 ARM Restart again for the new target",
                                target.said(),
                                was.said()
                            )));
                            return;
                        }
                    }
                    let answer = link
                        .lock()
                        .unwrap()
                        .client()
                        .map(|client| client.restart(key, target.digest));
                    let next = if target.own {
                        "waiting for a beacon of the next start".to_string()
                    } else {
                        format!(
                            "the vehicle will run configuration md5 {}, which \
                             is not this window's: run tcs-moc with that \
                             configuration{} to Connect to it",
                            target.digest,
                            target
                                .file
                                .as_ref()
                                .map(|file| format!(", {}", file.display()))
                                .unwrap_or_default()
                        )
                    };
                    if matches!(&answer, Some(Ok(status)) if status.is_success())
                    {
                        // The arm is used up by the restart.
                        *armed.borrow_mut() = None;
                    }
                    ui.set_last_response(SharedString::from(match answer {
                        Some(Ok(status)) if status.is_success() => {
                            format!("Initiate restart: Success -- {next}")
                        }
                        Some(Ok(status)) => {
                            format!("Initiate restart: {status}")
                        }
                        Some(Err(e)) => format!(
                            "Initiate restart: no answer ({e}) -- if it was \
                             taken, {next}"
                        ),
                        None => crate::ci_link::NOT_CONNECTED.to_string(),
                    }));
                }
                // Nothing else is handed here: the menu sends the rest
                // itself.
                _ => {}
            })
        };
        // What the advisory's Go on is to send, and the two answers to it.
        // The error pop-up has nothing waiting, and its OK is Cancel.
        let pending: Pending = Rc::new(std::cell::RefCell::new(None));
        {
            let weak = ui.as_weak();
            let pending = pending.clone();
            let send_restart = send_restart.clone();
            ui.on_notice_go_on(move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                ui.set_notice_up(false);
                if let Some(action) = pending.borrow_mut().take() {
                    send_restart(&ui, action);
                }
            });
        }
        {
            let weak = ui.as_weak();
            let pending = pending.clone();
            ui.on_notice_cancel(move || {
                *pending.borrow_mut() = None;
                if let Some(ui) = weak.upgrade() {
                    ui.set_notice_up(false);
                }
            });
        }
        ui.on_menu_action(move |action| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            match action {
                // The two the menu can do something about. Each is the same
                // command the button beside it sends, by the same function:
                // one place decides what a press means.
                MenuAction::Query => {
                    query_every_node(&ui, &link, &agreed, &model)
                }
                MenuAction::Threads => {
                    query_threads(&ui, &link, &agreed, &model)
                }
                MenuAction::Status => query_status(&ui, &link),
                MenuAction::Ping => {
                    if refused_unmatched(
                        &ui,
                        &link,
                        tcsprotocol::CommandType::Ping,
                    ) {
                        return;
                    }
                    let answer = link
                        .lock()
                        .unwrap()
                        .client()
                        .map(|client| client.ping());
                    ui.set_last_response(SharedString::from(match answer {
                        Some(Ok(tm)) => {
                            format!(
                                "PING OK at {}",
                                tm.header.timestamp.time_of_day()
                            )
                        }
                        Some(Err(e)) => format!("PING failed: {e}"),
                        None => crate::ci_link::NOT_CONNECTED.to_string(),
                    }));
                }
                // The two that go unmatched, and are asked about first
                // where no CONNECT has been answered: see
                // `advise_before_restart`.
                MenuAction::ArmRestart | MenuAction::Restart => {
                    if !advise_before_restart(
                        &ui, &link, &agreed, action, &pending,
                    ) {
                        send_restart(&ui, action);
                    }
                }
                // The rest are not answered: the three DH items name a data
                // handler where a graph has nodes -- which the panels'
                // buttons command.
                other => ui.set_last_response(SharedString::from(format!(
                    "{other:?} is not answered by the vehicle: a graph has \
                     nodes, which each panel's buttons start, stop and set"
                ))),
            }
        });
    }

    // And each panel's two, about the node that panel is for.
    {
        let weak = ui.as_weak();
        let link = link.clone();
        let agreed = agreed.clone();
        let model = model.clone();
        let declined = declined.clone();
        ui.on_enable_dh(move |row| {
            if let Some(ui) = weak.upgrade() {
                command_a_node(
                    &ui,
                    &link,
                    &agreed,
                    &model,
                    &declined,
                    row as usize,
                    true,
                );
            }
        });
    }
    {
        let weak = ui.as_weak();
        let link = link.clone();
        let agreed = agreed.clone();
        let model = model.clone();
        let declined = declined.clone();
        ui.on_disable_dh(move |row| {
            if let Some(ui) = weak.upgrade() {
                command_a_node(
                    &ui,
                    &link,
                    &agreed,
                    &model,
                    &declined,
                    row as usize,
                    false,
                );
            }
        });
    }
    {
        let weak = ui.as_weak();
        let link = link.clone();
        let agreed = agreed.clone();
        let model = model.clone();
        let graph = graph.clone();
        ui.on_set_dh(move |row, attribute, value| {
            if let Some(ui) = weak.upgrade() {
                set_a_nodes_attribute(
                    &ui,
                    &link,
                    &agreed,
                    &model,
                    &graph,
                    plot.as_ref(),
                    row as usize,
                    attribute.as_str(),
                    value.as_str(),
                );
            }
        });
    }
}

/// Says, from every control, that this configuration names no command link.
///
/// A configuration with no `tcspecial` section states no ports, so there is
/// nowhere to send a command: the controls say that rather than doing
/// nothing, which an operator reads as a window that has stopped working.
///
/// # Arguments
///
/// * `ui` - The window whose controls are wired.
fn no_command_link(ui: &MainWindow) {
    const NO_LINK: &str =
        "This configuration states no tcspecial section, so it says where \
         no command link is: nothing can be started or stopped from here. The \
         panels show what each source sends to the ground.";

    ui.set_ci_status(SharedString::from("None"));
    ui.set_last_response(SharedString::from(NO_LINK));
    for wire in [0, 1, 2] {
        let weak = ui.as_weak();
        match wire {
            0 => ui.on_link_clicked(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_last_response(SharedString::from(NO_LINK));
                }
            }),
            1 => ui.on_ping_clicked(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_last_response(SharedString::from(NO_LINK));
                }
            }),
            _ => ui.on_query_all_clicked(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_last_response(SharedString::from(NO_LINK));
                }
            }),
        }
    }
    let weak = ui.as_weak();
    ui.on_enable_dh(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.set_last_response(SharedString::from(NO_LINK));
        }
    });
    let weak = ui.as_weak();
    ui.on_disable_dh(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.set_last_response(SharedString::from(NO_LINK));
        }
    });
    let weak = ui.as_weak();
    ui.on_set_dh(move |_, _, _| {
        if let Some(ui) = weak.upgrade() {
            ui.set_last_response(SharedString::from(NO_LINK));
        }
    });
    let weak = ui.as_weak();
    ui.on_menu_action(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.set_last_response(SharedString::from(NO_LINK));
        }
    });
}

/// Show the link down where a beacon's number says tcspecial has started
/// again: see [`take_down_at_a_start`].
///
/// # Arguments
///
/// * `weak`      - The window.
/// * `link`      - The command link.
/// * `agreed`    - What the last Connect agreed, forgotten with the link.
/// * `restarted` - Whether the beacon's number says tcspecial started again.
fn beacon_to_commands(
    weak: &slint::Weak<MainWindow>,
    link: &Arc<Mutex<CiLink>>,
    agreed: &Agreed,
    restarted: bool,
) {
    let Some((address, said)) = take_down_at_a_start(link, agreed, restarted)
    else {
        return;
    };
    eprintln!("Disconnected from {address}: {said}");
    let weak = weak.clone();
    let link = link.clone();
    let _ = slint::invoke_from_event_loop(move || {
        // Unless Connect was pressed in between, which brought a link up to
        // the start that came back, and said so itself.
        let down = link
            .lock()
            .map_or(true, |link| link.command_times().is_none());
        if let (Some(ui), true) = (weak.upgrade(), down) {
            ui.set_ci_status(SharedString::from(DISCONNECTED_STATUS));
            ui.set_last_response(SharedString::from(said));
        }
    });
}

/// Take the link down where a beacon's number says tcspecial has started
/// again.
///
/// The start that came back knows nothing of this window, and may be flying
/// other definitions, so what was agreed was agreed with a start that has
/// gone: the window shows Disconnected, and the next thing to press is
/// Connect, which every start now needs -- it begins with the restart flag
/// set, and nothing but CONNECT, RESTART_ARM and RESTART goes until a Connect
/// carrying this window's checksum is answered with it. Whether the start
/// that came back is the one an Initiate restart asked for is not said: the
/// flag is set at every start, and the checksum in the beacons says which
/// configuration it runs.
///
/// # Arguments
///
/// * `link`      - The command link.
/// * `agreed`    - What the last Connect agreed, forgotten with the link.
/// * `restarted` - Whether the beacon's number says tcspecial started again.
///
/// # Returns
///
/// Where the link was, and what Last Response is to say, where this took it
/// down; `None` where the same start goes on or the link was already down.
fn take_down_at_a_start(
    link: &Arc<Mutex<CiLink>>,
    agreed: &Agreed,
    restarted: bool,
) -> Option<(String, &'static str)> {
    if !restarted {
        return None;
    }
    let address = {
        let mut guard = link.lock().ok()?;
        // A link that is down has nothing to take down.
        guard.client()?;
        let address = guard.address().to_string();
        guard.disconnect();
        address
    };
    if let Ok(mut held) = agreed.lock() {
        *held = None;
    }
    Some((address, "tcspecial has started again: press Connect"))
}

/// What the window says of the packets that have come from the vehicle:
/// how many, and how many of them were processed, malformed or dropped for
/// a configuration mismatch, which add up to the first.
///
/// # Arguments
///
/// * `counts` - The window's counts.
///
/// # Returns
///
/// The line.
pub(crate) fn packets_said(counts: &tcsmoc::matched::Counts) -> String {
    format!(
        "Packets: {} received = {} processed + {} malformed + {} mismatched",
        counts.received(),
        counts.processed,
        counts.malformed,
        counts.mismatched
    )
}

/// The key a window arms a restart with: made from the time and the process
/// as the window starts, so that two windows on one vehicle do not share one,
/// and so that a key is never one written down.
///
/// # Returns
///
/// The key.
fn window_arm_key() -> tcsprotocol::ArmKey {
    let nanos = tcsos::time::SystemTime::now()
        .duration_since(tcsos::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    tcsprotocol::ArmKey(nanos ^ (u64::from(tcsos::process::id()) << 32))
}

/// The ping node's answers, on their way to the pinger and its window.
///
/// A ping node is a source like any other, so its answers arrive at its
/// `gateway` node with the rest and are shown in its panel. They are also the
/// answers to the pings sent from the ping window, so the receiver hands each
/// one to the pinger as well, which matches it to its ping and times it.
///
/// The receiver does no more than that and say so: the window is shown what
/// the pinger keeps from the window's own thread, on its own timer -- see
/// `show_answers`.
#[derive(Clone)]
struct PingFeed {
    node: String,
    pinger: Arc<Mutex<Pinger>>,
    window: slint::Weak<PingWindow>,
    /// Whether something has arrived from the ping node that the window has
    /// not yet been shown.
    fresh: Arc<AtomicBool>,
}

/// Hands what the ping node sent down to the pinger, and says the window has
/// something to show. Allocates nothing: see `tcsmoc::ping::Pinger`.
///
/// # Arguments
///
/// * `feed` - The pinger, and the flag that says something is fresh.
/// * `data` - What the ping node sent.
/// * `at`   - When it arrived, by the ground's clock.
fn take_answer(feed: &PingFeed, data: &[u8], at: tcsos::time::Duration) {
    // A poisoned lock is a pinger nobody can use, and this answer goes with
    // it.
    if let Ok(mut pinger) = feed.pinger.lock() {
        pinger.answered(data, at);
        feed.fresh.store(true, Ordering::Release);
    }
}

/// How often the ping window looks for an answer to show. Short, because the
/// answer to a ping somebody has just sent is what they are watching for;
/// cheap, because most looks find nothing and do nothing.
const PING_REFRESH_INTERVAL: tcsos::time::Duration =
    tcsos::time::Duration::from_millis(100);

/// Shows the ping window what the pinger keeps, whenever something new has
/// arrived, from a timer on the window's thread.
///
/// Allocates, for each answer shown: a window shows text, and what it is
/// shown is made on its thread. The receiver, which is the loop that runs for
/// as long as the MOC does, makes none of it.
///
/// # Arguments
///
/// * `feed` - The pinger, the window, and the flag that says something is
///            fresh.
///
/// # Returns
///
/// The running timer, which stops when it is dropped.
fn show_answers(feed: PingFeed) -> slint::Timer {
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        PING_REFRESH_INTERVAL,
        move || {
            if !feed.fresh.swap(false, Ordering::Acquire) {
                return;
            }
            let Some(window) = feed.window.upgrade() else {
                return;
            };
            if let Ok(pinger) = feed.pinger.lock() {
                show_ping(&window, &PingShown::of(pinger.exchange()));
            }
        },
    );
    timer
}

/// Puts what the pinger keeps into the ping window.
///
/// # Arguments
///
/// * `window` - The ping window.
/// * `shown`  - What its rows are to say.
fn show_ping(window: &PingWindow, shown: &PingShown) {
    window.set_sent(shown.sent.clone().into());
    window.set_sent_time(shown.sent_time.clone().into());
    window.set_received(shown.received.clone().into());
    window.set_received_time(shown.received_time.clone().into());
    window.set_round_trip(shown.round_trip.clone().into());
    window.set_up(shown.up.clone().into());
    window.set_down(shown.down.clone().into());
}

/// Keeps what arrives at one gateway node, in the panel of the source it came
/// from -- and hands the ping node's answers to the pinger, where this is the
/// gateway node they come down through. Runs for as long as the MOC does.
///
/// # Arguments
///
/// * `gateway`      - The gateway node's receiver.
/// * `rows`         - Each source's panel row, by the source's name.
/// * `units`        - The sources that send values, and in what unit, shown
///                    as readings rather than as bytes.
/// * `consolidated` - The consolidators, and how each one's datum is laid
///                    out, shown member by member rather than as bytes.
/// * `said_by`      - The sources a simulator stands in for that are
///                    joined to a terminal with words of its own -- a
///                    lander's `landed`, its ratings -- and the terminal,
///                    so that what they send is said as tcs-sim says it.
/// * `arrivals`     - Where the last arrival for each panel is left, by row.
/// * `pings`        - The pinger to hand the ping node's answers to, where
///                    they come down through this gateway node.
/// * `plot`         - The plot window's plot, where there is one, to hand
///                    each value and each switch's decision to.
// Each argument is a thing the loop is handed once and keeps for as long as
// the MOC runs; a struct holding them would only be built to be taken apart.
#[allow(clippy::too_many_arguments)]
fn serve(
    mut gateway: GatewayReceiver,
    rows: Arc<BTreeMap<String, usize>>,
    units: Arc<BTreeMap<String, Unit>>,
    consolidated: Arc<BTreeMap<String, Layout>>,
    said_by: Arc<BTreeMap<String, Terminal>>,
    arrivals: Arrivals,
    pings: Option<PingFeed>,
    plot: Option<Arc<Mutex<Plot>>>,
) {
    // What each source is to this receiver, by its place in the gateway node's
    // sources, worked out before the loop: a datum says which source sent it
    // by that place, so the loop looks nothing up by name.
    struct Source {
        /// The panel it is shown in, if it has one.
        row: Option<usize>,
        unit: Option<Unit>,
        /// Whether it is the ping node whose answers the pinger times.
        pings: bool,
        /// What it is to the plot window's plot, if anything.
        plotted: Option<Plotted>,
        /// How many have arrived from it since the MOC started.
        packets: u64,
        /// How its datum is laid out, where it is a consolidator, and room
        /// to find each input's value in: made here, before the loop.
        layout: Option<(Layout, Vec<std::ops::Range<usize>>)>,
        /// The terminal it is joined to, where that has words for what it
        /// sends.
        terminal: Option<Terminal>,
    }
    let mut sources: Vec<Source> = gateway
        .sources()
        .iter()
        .map(|&source| Source {
            row: rows.get(source).copied(),
            unit: units.get(source).copied(),
            pings: pings.as_ref().is_some_and(|feed| feed.node == source),
            plotted: plot
                .as_ref()
                .and_then(|plot| plot.lock().ok()?.plotted(source)),
            packets: 0,
            layout: consolidated.get(source).map(|layout| {
                (layout.clone(), vec![0..0; layout.inputs.len()])
            }),
            terminal: said_by.get(source).copied(),
        })
        .collect();
    let mut datum = vec![0u8; DATUM_BYTES];
    // A consolidation as text, written again for each datum: its capacity
    // grows to the longest written and is then reused.
    let mut members = String::new();
    // What a source joined to a terminal with words sent, in those words,
    // written again for each datum into text that keeps its capacity.
    let mut words = String::new();
    loop {
        let arrival = match gateway.receive_into(None, &mut datum) {
            Ok(Some(arrival)) => arrival,
            Ok(None) => continue,
            Err(e) => {
                eprintln!("{e}");
                continue;
            }
        };
        let data = &datum[..arrival.length];
        let Some(source) = sources.get_mut(arrival.source) else {
            continue;
        };
        if let Some(feed) = pings.as_ref().filter(|_| source.pings) {
            // The ground's clock, now: a datum is timed as it is taken.
            if let Ok(at) = tcsprotocol::node::vehicle::ping::now() {
                take_answer(feed, data, at);
            }
        }
        if let (Some(plotted), Some(plot)) = (source.plotted, plot.as_ref()) {
            plot::take(plot, plotted, data, tcsos::time::Instant::now());
        }
        let Some(row) = source.row else {
            continue;
        };
        source.packets += 1;
        let mut sample = DHSample::new();
        sample.record(data);
        members.clear();
        if let Some((layout, each)) = source.layout.as_mut() {
            // The receive checked it against this layout already; one that
            // could not be written is shown as bytes, as any other datum.
            if layout.write_text(data, each, "\n", &mut members).is_err() {
                members.clear();
            }
        }
        words.clear();
        if let Some(terminal) = source.terminal {
            if !terminal.write_said(data, &mut words) {
                words.clear();
            }
        }
        if let Ok(mut slots) = arrivals.lock() {
            if let Some(slot) = slots.get_mut(row) {
                match slot {
                    // Written into the arrival there, whose text keeps its
                    // capacity from the last.
                    Some(arrival) => {
                        arrival.at = Timestamp::now();
                        arrival.data = sample;
                        arrival.packets = source.packets;
                        arrival.unit = source.unit;
                        arrival.members.clear();
                        arrival.members.push_str(&members);
                        arrival.said.clear();
                        arrival.said.push_str(&words);
                    }
                    // The first from this source: its arrival is made once.
                    None => {
                        *slot = Some(Arrival {
                            at: Timestamp::now(),
                            data: sample,
                            packets: source.packets,
                            unit: source.unit,
                            members: members.clone(),
                            said: words.clone(),
                        })
                    }
                }
            }
        }
    }
}

/// Sets the ping window up, where the configuration has a ping node the
/// ground can reach both ways: the Ping node button that opens it, and its
/// Send ping, which pings the node through its gateway node's uplink.
///
/// A ping is not a command, and does not go through the client, but the
/// ground sends the vehicle nothing but CONNECT, RESTART_ARM and RESTART
/// before a match, and the answer would be dropped as data from a vehicle
/// not matched: Send ping pressed while the station is not matched for
/// commanding sends nothing, and says why in the ping window and in the
/// same pop-up as a command refused unmatched.
///
/// # Arguments
///
/// * `ui`          - The main window, whose Ping node button opens it.
/// * `ping_window` - The ping window.
/// * `graph`       - The configuration.
/// * `matched`     - Whether this station is matched with the vehicle.
///
/// # Returns
///
/// The gateway node the answers come down through, and what its receiver
/// hands them on to; `None` where there is nothing to ping.
///
/// # Errors
///
/// Where there is a ping node and no way to send to it: its gateway node's
/// uplink cannot be opened.
fn ping_node(
    ui: &MainWindow,
    ping_window: &PingWindow,
    graph: &Graph,
    matched: &Matched,
) -> Result<Option<(String, PingFeed)>, String> {
    let Some(route) = tcsmoc::ping::route_of(graph) else {
        return Ok(None);
    };
    let uplink = Uplink::open(graph, &route.gateway)
        .map_err(|e| format!("{} cannot be pinged: {e}", route.node))?;
    eprintln!(
        "pinging {} through {} at {}",
        route.node,
        route.gateway,
        uplink.to()
    );
    let pinger = Arc::new(Mutex::new(Pinger::new()));
    ping_window.set_node(SharedString::from(route.node.as_str()));
    ui.set_can_ping_node(true);
    {
        let window = ping_window.as_weak();
        ui.on_ping_node_clicked(move || {
            if let Some(window) = window.upgrade() {
                let _ = tcs_ui::windows::show(&window);
            }
        });
    }
    {
        let pinger = pinger.clone();
        let window = ping_window.as_weak();
        let main = ui.as_weak();
        let matched = matched.clone();
        let node = route.node.clone();
        ping_window.on_send_clicked(move || {
            let Some(window) = window.upgrade() else {
                return;
            };
            if !matched.for_commanding() {
                let mut said = format!(
                    "{node} was not pinged: the configurations are not yet \
                     matched, and before a match the ground sends the \
                     vehicle nothing but CONNECT, RESTART_ARM and RESTART."
                );
                if let Some(main) = main.upgrade() {
                    said.push_str(&checksums_said(&main, matched.ours()));
                    show_notice(&main, UNMATCHED_HEADING, &said, false);
                }
                eprintln!("{UNMATCHED_HEADING}: {said}");
                window.set_sent(SharedString::from(said));
                return;
            }
            let sent = tcsprotocol::node::vehicle::ping::now().and_then(|at| {
                let mut pinger =
                    pinger.lock().map_err(|_| "the pinger".to_string())?;
                let message = pinger.ping(at)?;
                uplink.send(message.as_bytes())?;
                Ok(PingShown::of(pinger.exchange()))
            });
            match sent {
                Ok(shown) => show_ping(&window, &shown),
                Err(why) => eprintln!("ping: {why}"),
            }
        });
    }
    Ok(Some((
        route.gateway,
        PingFeed {
            node: route.node,
            pinger,
            window: ping_window.as_weak(),
            fresh: Arc::new(AtomicBool::new(false)),
        },
    )))
}

/// Runs the MOC on a configuration. Does not return.
///
/// What is wrong with the configuration is shown with the rest of what was
/// found at startup, and stops the MOC where it is fatal.
///
/// # Arguments
///
/// * `device_path` - The tcspecial configuration's path.
/// * `sim_path`    - The simulator file's path, if the set has one.
/// * `mode`        - The run's simulation mode, given to what this starts.
/// * `startup`     - What has been found so far, to which this adds.
///
/// # Panics
///
/// If the main window cannot be made.
pub fn run(
    device_path: &str,
    sim_path: Option<&str>,
    mode: Mode,
    mut startup: Startup,
) -> ! {
    let graph = match Graph::load(device_path) {
        Ok(graph) => graph,
        Err(e) => {
            startup.error(format!("{device_path}: {e}"));
            stop(&startup);
        }
    };
    let links = match telemetry::of(&graph) {
        Ok(links) => links,
        Err(refused) => {
            startup.error(format!("{device_path}: {}", refused.why));
            stop(&startup);
        }
    };
    if links.is_empty() {
        startup.warning(format!(
            "{device_path}: nothing in it sends to the ground, so there is \
             nothing for the panels to show"
        ));
    }

    // Whether the vehicle is serving the configuration this MOC read. This
    // MOC digests the configuration files it read, with the function
    // tcspecial digests the files it read with; tcspecial sends its digest in
    // every beacon, and a beacon whose digest differs asks the operator
    // whether to continue anyway -- the panels say where each source's data
    // arrives, and a different configuration may send it somewhere else.
    let digest = match tcsprotocol::config_digest::digest_of_graph(&graph) {
        Ok(digest) => {
            eprintln!(
                "tcs-moc v{} md5 {digest}",
                tcsprotocol::config_digest::ConfigVersion::of_this_build()
            );
            Some(digest)
        }
        Err(e) => {
            startup.warning(format!(
                "{device_path} cannot be digested, so tcspecial's beacons \
                 cannot be checked against it: {e}"
            ));
            None
        }
    };
    // Whether this window is matched with the vehicle: whether the last
    // beacon, heard since this window read its configuration, is recent,
    // clear of the restart flag and carries this configuration's checksum,
    // and whether a Connect of this window's has been answered with it.
    // The beacon watch keeps it; the command link, the data receivers and
    // the counts under Last Response read it. See `tcsmoc::matched`.
    let matched = match digest {
        Some(digest) => Matched::for_configuration(digest),
        None => Matched::with_no_checksum(),
    };

    // The two command links, both ends of each from the file. A configuration
    // with no `tcspecial` section states no ports, so there is nothing to
    // connect to and the buttons say so.
    let (link, vehicle_at) = match command_links_of(&graph) {
        Ok(Some((from, to, commanded))) => (
            Some(Arc::new(Mutex::new(CiLink::down_commanding(
                &from,
                commanded,
                matched.clone(),
            )))),
            to,
        ),
        Ok(None) => {
            startup.warning(format!(
                "{device_path} states no tcspecial section, so it says where \
                 no command link is: nothing can be started or stopped from \
                 here"
            ));
            (None, String::new())
        }
        Err(e) => {
            startup.warning(format!("No command link: {e}"));
            (None, String::new())
        }
    };

    // The simulator, where there is anything to simulate, ready before the
    // vehicle starts: tcspecial judges each device by what is at its endpoint
    // before it opens anything, and a simulated device not made yet is one it
    // does not find. Then the vehicle, which has no command interpreter to ask
    // whether it is already running, so one is started.
    //
    // An installed MOC missing either child is stopped here, before it has
    // started the other: a tcs-sim left running for a tcspecial that could
    // not be started holds the devices' paths and the readiness port for
    // nothing.
    let installed = installed_directory();
    for name in CHILDREN {
        if let Err(e) = child_program(name, installed.as_deref()) {
            startup.error(e);
            stop(&startup);
        }
    }
    let [tcspecial, _] = CHILDREN;
    let pm_tcs_sim = Arc::new(ProcessManager::new());
    if let Err(e) =
        simulator_for(&graph, device_path, sim_path, mode, &pm_tcs_sim)
    {
        // A simulator this started and that never became ready is not left
        // holding the devices' paths.
        pm_tcs_sim.kill();
        startup.error(e);
        stop(&startup);
    }
    let pm_tcspecial = Arc::new(ProcessManager::new());
    pm_tcspecial.start_child(tcspecial, device_path);

    // Noticed by the panels' timer, on the event loop: see
    // `crate::stop_if_asked`. Asked for here, on the MOC's own thread, which
    // is what a signal -- or in a web page, a stop -- is sent to.
    crate::listen_for_stop();

    // The windows, made where windows are made -- which in a web page is not
    // this thread -- and run until they close: by Quit, by the close box, or
    // by a stop.
    let said_by = said_by_of(&graph, device_path, sim_path);
    let window_part = Vehicle {
        sim_path: sim_path.map(str::to_string),
        said_by,
        mode,
        graph,
        links,
        digest,
        matched,
        link,
        vehicle_at,
        startup,
    };
    tcs_ui::windows::on_window_thread(move |closed| {
        show_vehicle(window_part, closed)
    });

    // Then what the MOC started is stopped, here rather than on the event
    // loop: see `crate::close_windows`.
    pm_tcs_sim.kill();
    pm_tcspecial.kill();
    tcsos::process::exit(0);
}

/// The sources a simulator stands in for whose terminals have words for
/// what they send -- a lander's `landed`, said `landed` or `not landed`, and
/// its ratings -- each with its terminal, so that a panel says what arrived
/// as tcs-sim's panel says what was sent.
///
/// Read from the simulator file the run's tcs-sim reads, this station being
/// one that stands beside a simulator: a station flying a vehicle has no
/// simulator file, and shows the bytes.
///
/// # Arguments
///
/// * `graph`       - The configuration, whose nodes are the sources.
/// * `device_path` - Its path, which names it among the configurations a
///                   simulator file may serve.
/// * `sim_path`    - The simulator file, if the run has one.
///
/// # Returns
///
/// Each such source's name and terminal; none where there is no simulator
/// file or it cannot be read, which tcs-sim says for itself.
fn said_by_of(
    graph: &Graph,
    device_path: &str,
    sim_path: Option<&str>,
) -> BTreeMap<String, Terminal> {
    let Some(file) = sim_path.and_then(|path| SimConfigFile::load(path).ok())
    else {
        return BTreeMap::new();
    };
    let file =
        file.for_configuration(&tcsprotocol::sim_config::configuration_name(
            std::path::Path::new(device_path),
        ));
    graph
        .nodes
        .iter()
        .filter_map(|node| {
            let terminal = file.terminal_joined(&node.name)?;
            // An output alone: a terminal the ground drives, as the
            // lander's restart, sends the ground nothing to say.
            let worded = terminal.direction == Direction::Out
                && (terminal.kind == Kind::Decision
                    || terminal.said == Said::Ratings);
            worded.then(|| (node.name.clone(), terminal))
        })
        .collect()
}

/// What the MOC's windows are made from: what [`run`] found and set up
/// before any window was made.
struct Vehicle {
    /// The simulator file's path, if the set has one.
    sim_path: Option<String>,
    /// The sources whose terminals have words for what they send: see
    /// [`said_by_of`].
    said_by: BTreeMap<String, Terminal>,
    /// The run's simulation mode.
    mode: Mode,
    /// The configuration.
    graph: Graph,
    /// Every link that sends to the ground.
    links: Vec<Telemetered>,
    /// The configuration's digest, where it can be worked out.
    digest: Option<tcsprotocol::config_digest::ConfigDigest>,
    /// Whether the window is matched with the vehicle.
    matched: Matched,
    /// The command link, where the configuration states one.
    link: Option<Arc<Mutex<CiLink>>>,
    /// Where the vehicle takes commands, or nothing.
    vehicle_at: String,
    /// What has been found so far, to which the windows add.
    startup: Startup,
}

/// Says what was found as tcs-moc started, where anything was, and then
/// opens the plot window, before the main window is shown.
///
/// In that order because the window saying what was found runs an event
/// loop of its own until it is closed, and that loop ends only once no
/// window is open: a plot window opened before it covered it and kept its
/// loop running, so the main window never came. And not at all where a stop
/// came while it was being read, since a stop has already closed every
/// window it knows of and one shown after would be closed by none.
///
/// # Arguments
///
/// * `startup`     - What was found.
/// * `plot_window` - The plot window, set up but not yet open.
/// * `plotting`    - Whether there is anything for it to plot.
///
/// # Returns
///
/// Whether to go on and show the main window: `false` once a stop has
/// come.
fn present_then_open(
    startup: &Startup,
    plot_window: &PlotWindow,
    plotting: bool,
) -> bool {
    if !startup.is_empty() {
        present(startup);
    }
    if crate::stopping() {
        return false;
    }
    if plotting {
        let _ = tcs_ui::windows::show(plot_window);
    }
    true
}

/// Makes the MOC's windows and runs them until they close.
///
/// # Arguments
///
/// * `vehicle` - What they are made from.
/// * `closed`  - What to say they have closed with: see [`tcs_ui::windows`].
///
/// # Panics
///
/// If a window cannot be made.
fn show_vehicle(vehicle: Vehicle, closed: tcs_ui::windows::Closed) {
    let Vehicle {
        sim_path,
        said_by,
        mode,
        graph,
        links,
        digest,
        matched,
        link,
        vehicle_at,
        mut startup,
    } = vehicle;
    let sim_path = sim_path.as_deref();

    let ui = MainWindow::new().unwrap();
    // In the person's theme; the tests' windows are left in the light one.
    tcs_ui::themed!(ui);
    crate::remember_main_window(&ui);
    crate::remember_to_close(&ui);
    let _ = Sizes::settle(&ui);

    let rows_in_order = panels(&graph, &links, &settable_of(&graph));
    let rows: Arc<BTreeMap<String, usize>> = Arc::new(
        rows_in_order
            .iter()
            .enumerate()
            .map(|(row, info)| (info.name.to_string(), row))
            .collect(),
    );
    // Which sources send values, and in what unit, asked of the configuration
    // once: a panel then shows a reading as the number it is, with its unit,
    // and everything else as bytes. See
    // `tcsprotocol::graph::units::unit_of` for why this is the
    // configuration's answer rather than a guess from the data.
    let units: Arc<BTreeMap<String, Unit>> = Arc::new(
        graph
            .nodes
            .iter()
            .filter_map(|node| {
                tcsprotocol::graph::units::unit_of(&graph, &node.name)
                    .map(|unit| (node.name.clone(), unit))
            })
            .collect(),
    );
    let consolidated = consolidated_of(&graph);
    let said_by = Arc::new(said_by);

    let count = rows_in_order.len();
    let model: Rc<VecModel<DHInfo>> = Rc::new(VecModel::from(rows_in_order));
    ui.set_dh_model(ModelRc::from(model.clone()));

    let sizes = Sizes::of(&ui);
    let shape = grid_shape(&sizes, count);
    ui.window().set_size(window_size(&sizes, &shape, count));

    ui.set_ci_status(SharedString::from(DISCONNECTED_STATUS));
    ui.set_ci_address(SharedString::from(vehicle_at));
    ui.set_last_response(SharedString::from(
        "Each panel is a node. Press Connect to command them",
    ));

    // Whether the vehicle has agreed which configuration it is flying, which
    // is what licenses a node id: see `Agreed`.
    let agreed: Agreed = Arc::new(Mutex::new(None));
    // Which nodes the operator has stopped, which the asking done when
    // contact is made leaves out.
    let declined = declined_for(rows.len());

    let contact = Arc::new(Mutex::new(tcsmoc::beacon::Contact::Lost));
    // The question about the nodes owed as contact is made, where there is a
    // link to ask it on: see `Asking`.
    let asking = link.as_ref().map(|link| {
        Asking::new(&ui, link, &agreed, &declined, digest, model.as_ref())
    });
    // The interval the configuration sends beacons at, which is what says how
    // late one is; a configuration whose interval cannot be read gets the
    // standard schedule, and says so.
    let interval =
        match tcsprotocol::graph::parameters::beacon_interval_of(&graph) {
            Ok(interval) => {
                interval.unwrap_or(tcsmoc::beacon::STANDARD_INTERVAL)
            }
            Err(e) => {
                startup.warning(format!(
                "The beacon interval cannot be read, so the beacon indicator \
                 ages as though it were {:?}: {e}",
                tcsmoc::beacon::STANDARD_INTERVAL
            ));
                tcsmoc::beacon::STANDARD_INTERVAL
            }
        };
    // At the socket the beacon link states, or from the station's peer of a
    // software bus: see `tcsmoc::beacon::open`.
    let _beacon_receive = match tcsmoc::beacon::open(
        &graph,
        crate::config::constants::beacon_schedule(interval),
        digest,
    ) {
        Ok(Some(beacons)) => {
            // A station run as flight holds every beacon to flight code:
            // test code in the vehicle's run or build is asked about as a
            // configuration that differs is. Every beacon says it, so one
            // lost costs nothing. See tcsmoc::beacon::Beacons::flying.
            let beacons = if mode.is_flight() {
                beacons.flying()
            } else {
                beacons
            };
            Some(BeaconReceive::new(
                ui.as_weak(),
                beacons,
                crate::beacon_receive::Decided {
                    contact: contact.clone(),
                    heard: link.clone().map(|link| {
                        let weak = ui.as_weak();
                        let agreed = agreed.clone();
                        Arc::new(move |restarted| {
                            beacon_to_commands(&weak, &link, &agreed, restarted)
                        })
                            as crate::beacon_receive::OnBeacon
                    }),
                    matched: matched.clone(),
                },
                Some(crate::ask_whether_to_continue()),
                // What the nodes do as contact changes: see `contacts_for`.
                contacts_for(&ui, asking.as_ref()),
            ))
        }
        Ok(None) => None,
        Err(e) => {
            startup.warning(format!("Not listening for beacons: {e}"));
            None
        }
    };

    // The ground's end of every link, through tcsmoc::gateway: one receiver
    // per gateway node and one for the devices that report over
    // device_telemetry, each on a thread of its own. A port that cannot be
    // bound is said with the rest of what was found, and costs its panels their
    // data. The ping node, where there is one the ground can reach both ways: a
    // window of its own, opened by Ping node, that pings it and times the
    // answer. See `tcsmoc::ping`.
    let ping_window = PingWindow::new().unwrap();
    tcs_ui::themed!(ping_window);
    crate::remember_to_close(&ping_window);
    let pings = match ping_node(&ui, &ping_window, &graph, &matched) {
        Ok(pings) => pings,
        Err(e) => {
            startup.warning(e);
            None
        }
    };

    // Kept for as long as the window runs: a timer dropped is a timer
    // stopped.
    let _answers = pings.as_ref().map(|(_, feed)| show_answers(feed.clone()));

    // The plot window, where a value or a switch reaches the ground: opened
    // by Plot, and redrawn by a timer of its own, kept for as long as the
    // window runs. See plot.rs.
    let plot_window = PlotWindow::new().unwrap();
    tcs_ui::themed!(plot_window);
    crate::remember_to_close(&plot_window);
    let plot = Plot::of(&graph, |name| links.iter().any(|l| l.source == name))
        .map(|plot| plot.with_ambient(ambient_of(sim_path, mode)))
        .map(|plot| Arc::new(Mutex::new(plot)));
    let _plotting = plot
        .as_ref()
        .map(|plot| plot::show(&ui, &plot_window, plot.clone()));

    let arrivals: Arrivals = Arc::new(Mutex::new(vec![None; count]));
    let gateways: Vec<&str> = graph
        .nodes
        .iter()
        .filter(|n| tcsprotocol::gateway::is_gateway(&n.node_type))
        .map(|n| n.name.as_str())
        .filter(|name| {
            links
                .iter()
                .any(|l| l.via == Via::Gateway(name.to_string()))
        })
        .collect();
    let mut receivers = Vec::new();
    for name in gateways {
        match GatewayReceiver::open(&graph, name) {
            Ok(gateway) => receivers.push(gateway),
            Err(e) => startup.warning(e),
        }
    }
    match GatewayReceiver::open_device_telemetry(&graph) {
        Ok(Some(gateway)) => receivers.push(gateway),
        Ok(None) => {}
        Err(e) => startup.warning(e),
    }
    for mut gateway in receivers {
        // Read only while this window is matched with the vehicle, and
        // counted in the window's counts whether read or dropped.
        gateway.gated_by(matched.clone());
        let rows = rows.clone();
        let units = units.clone();
        let consolidated = consolidated.clone();
        let said_by = said_by.clone();
        let arrivals = arrivals.clone();
        let plot = plot.clone();
        let feed = pings
            .as_ref()
            .filter(|(through, _)| through == gateway.name())
            .map(|(_, feed)| feed.clone());
        thread::spawn(move || {
            serve(
                gateway,
                rows,
                units,
                consolidated,
                said_by,
                arrivals,
                feed,
                plot,
            )
        });
    }

    // The panels, kept current -- and the one thing that keeps running on the
    // event loop whatever else the window is doing, which is where a signal
    // asking the MOC to stop is noticed: see `crate::stop_if_asked`.
    let timer = slint::Timer::default();
    {
        let model = model.clone();
        let arrivals = arrivals.clone();
        let times = link.clone();
        let ui_weak = ui.as_weak();
        let counted = matched.clone();
        timer.start(
            slint::TimerMode::Repeated,
            PANEL_REFRESH_INTERVAL,
            move || {
                crate::stop_if_asked();
                show_arrivals(&model, &arrivals);

                // What has come from the vehicle, and what became of it:
                // atomics, so nothing here waits for the threads that count.
                if let Some(ui) = ui_weak.upgrade() {
                    ui.set_vehicle_packets(SharedString::from(packets_said(
                        &counted.counts(),
                    )));
                }

                // When the last command went out and when its answer came back,
                // which the window shows under the link's own status.
                //
                // try_lock rather than lock: the link belongs to the buttons,
                // and a window that waited for it here would stop repainting
                // exactly while a command was in flight -- which is when an
                // operator is watching it. A pass that cannot have it leaves
                // the times as they are, and the next one is a second away.
                let Some(times) = times.as_ref() else { return };
                if let (Some(ui), Ok(link)) =
                    (ui_weak.upgrade(), times.try_lock())
                {
                    let (sent, received) =
                        link.command_times().unwrap_or((None, None));
                    ui.set_cmd_sent_time(SharedString::from(
                        crate::shown_time(sent),
                    ));
                    ui.set_cmd_recv_time(SharedString::from(
                        crate::shown_time(received),
                    ));
                }
            },
        );
    }

    // The buttons. A configuration with no command link gets handlers that
    // say so, rather than buttons that do nothing when pressed.
    let Some(link) = link else {
        no_command_link(&ui);
        handle_quit(&ui);
        handle_close(&ui);
        if !present_then_open(&startup, &plot_window, _plotting.is_some()) {
            return;
        }
        ask_for_the_edge(&ui, Edge::Top);
        let kept = (
            ping_window,
            plot_window,
            timer,
            _answers,
            _plotting,
            _beacon_receive,
        );
        tcs_ui::windows::run(ui, kept, closed).unwrap();
        return;
    };
    // There is a link, so there is the asking made for it.
    let Some(asking) = asking else {
        unreachable!("the asking is made wherever there is a link")
    };

    command_buttons(
        &ui,
        &link,
        &agreed,
        digest,
        &model,
        &declined,
        &asking,
        &Arc::new(graph.clone()),
        plot.clone(),
    );

    handle_quit(&ui);
    handle_close(&ui);

    if !present_then_open(&startup, &plot_window, _plotting.is_some()) {
        return;
    }
    ask_for_the_edge(&ui, Edge::Top);
    let kept = (
        ping_window,
        plot_window,
        timer,
        _answers,
        _plotting,
        _beacon_receive,
        link,
        asking,
    );
    tcs_ui::windows::run(ui, kept, closed).unwrap();
}

// The manual's screenshots, made from this window on demand: see
// `make screenshots-tcs-moc`.
#[cfg(test)]
mod screenshots;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::Path;

    /// The lander's sources that have words are found from the simulator
    /// file beside lander-b, and only those: a value is shown as a number
    /// already, and the sky's records have no words.
    #[test]
    fn the_landers_landed_and_ratings_are_said_as_tcs_sim_says_them() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let device = root.join("examples/lander-b/lander-b.ytcs");
        let sim = root.join("examples/lander-b/lander-b-sim.yaml");
        let graph = Graph::load(device.to_str().unwrap()).expect("lander-b");
        let said_by = said_by_of(
            &graph,
            device.to_str().unwrap(),
            Some(sim.to_str().unwrap()),
        );
        let names: Vec<&str> = said_by.keys().map(String::as_str).collect();
        assert_eq!(names, ["crashed", "landed", "ratings"]);
        assert_eq!(said_by["landed"].said(b"0").as_deref(), Some("not landed"));
        assert!(said_by_of(&graph, device.to_str().unwrap(), None).is_empty());
    }

    /// What QUERY_THREADS answered is shown with the process's memory first
    /// and a line for each thread, its node named by the panel's name where
    /// there is a panel for it, and by its id where there is not.
    #[test]
    fn the_threads_are_shown_with_their_nodes_named() {
        use tcsprotocol::{
            NodeId, ProcessMemory, ThreadRole, ThreadStack, NO_NODE, UNLIMITED,
        };
        let memory = ProcessMemory {
            mapped: 18 * 1024 * 1024,
            resident: 7 * 1024 * 1024,
            locked: 0,
            lock_limit: UNLIMITED,
            code: 2 * 1024 * 1024,
            heap_in_use: 1024 * 1024,
            ..ProcessMemory::default()
        };
        let threads = [
            ThreadStack {
                role: ThreadRole::Commands,
                node: NO_NODE,
                stack: 262_144,
                deepest: 36_864,
                built: 0,
            },
            ThreadStack {
                role: ThreadRole::Node,
                node: NodeId(1),
                stack: 65_536,
                deepest: 8_192,
                built: 40_960,
            },
            ThreadStack {
                role: ThreadRole::GroundLink,
                node: NodeId(7),
                stack: 65_536,
                deepest: 4_096,
                built: 2_048,
            },
        ];
        let names = [(1, "ping".to_string())];
        let shown = threads_report(&memory, &threads, &names);
        let lines: Vec<&str> = shown.lines().collect();
        assert_eq!(lines[0], "mapped     18.0 MiB");
        assert_eq!(lines[3], "lock limit unlimited");
        // The parts, each named, after the totals.
        assert_eq!(lines[5], "code             2048 KiB", "{shown}");
        assert!(lines[12].starts_with("other "), "{shown}");
        // The threads after them, a node's with what it built.
        assert!(lines[15].starts_with("commands "), "{shown}");
        assert!(lines[15].ends_with("  14%"), "{shown}");
        assert!(lines[16].starts_with("node ping "), "{shown}");
        assert!(lines[16].ends_with("  40 KiB"), "{shown}");
        assert!(lines[17].starts_with("ground link #7 "), "{shown}");
        assert_eq!(bytes_shown(4_096), "4 KiB");
    }

    /// A datum as tcspecial sends it the ground from a source of a string
    /// or bytes: after the count of its bytes, in groups of seven bits.
    ///
    /// # Arguments
    ///
    /// * `data` - The datum.
    ///
    /// # Returns
    ///
    /// The datagram.
    fn as_sent(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        tcsprotocol::link_type::counted(
            data,
            tcsprotocol::link_type::Count::Groups,
            &mut out,
        )
        .expect("counted");
        out
    }

    /// A restart target is this window's configuration where nothing is
    /// typed, a checksum where 32 lower-case hex digits are, and otherwise a
    /// configuration file, checked first: one with problems is refused with
    /// them, and one without is its checksum and its file.
    #[test]
    fn a_restart_target_is_a_file_or_a_checksum_or_this_windows() {
        use tcsprotocol::ConfigDigest;

        let ours = ConfigDigest([0x5A; 16]);
        let own = restart_target_of("", Some(ours)).expect("this window's");
        assert_eq!(own.digest, ours);
        assert!(own.own && own.said().contains("this window's"));
        assert!(
            restart_target_of("", None).is_err(),
            "no checksum of its own"
        );

        let typed = "0123456789abcdef0123456789abcdef";
        let checksum =
            restart_target_of(typed, Some(ours)).expect("a checksum");
        assert_eq!(checksum.digest.to_string(), typed);
        assert!(!checksum.own && checksum.file.is_none());

        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/ping/ping.ytcs");
        let target = restart_target_of(file.to_str().unwrap(), Some(ours))
            .expect("a configuration with nothing wrong with it");
        assert_eq!(
            target.digest,
            tcsprotocol::config_digest::digest_of_file(&file).unwrap()
        );
        assert_eq!(target.file.as_deref(), Some(file.as_path()));
        let said = target.said();
        assert!(said.contains(&target.digest.to_string()), "{said}");
        assert!(said.contains("ping.ytcs"), "{said}");

        let dir = tempfile::tempdir().expect("a directory");
        let wrong = dir.path().join("wrong.ytcs");
        tcsos::fs::write(
            &wrong,
            "vehicle:
  - type compute:
      - compute: a
        function: mean
",
        )
        .unwrap();
        let why = restart_target_of(wrong.to_str().unwrap(), Some(ours))
            .expect_err("a configuration with problems");
        assert!(why.contains("not a configuration the vehicle"), "{why}");
        let why =
            restart_target_of("nowhere.ytcs", Some(ours)).expect_err("neither");
        assert!(why.contains("neither"), "{why}");
    }

    /// ARM Restart and Initiate restart go onto the restart target, the
    /// same one: changing it after the arm refuses the restart unsent,
    /// until ARM Restart is pressed again; a restart onto another
    /// configuration says the vehicle will run it and that tcs-moc must be
    /// run with it to Connect.
    ///
    /// Not a test of its own, for the reason
    /// [`pressing_connect_and_enable_commands_the_vehicle`] is not: called
    /// from `crate::tests::every_panels_data_is_inside_the_window`.
    pub(crate) fn the_restart_controls_go_onto_the_restart_target() {
        use tcsos::net::UdpSocket;
        use tcsprotocol::{
            Command, ConfigDigest, ConfigVersion, ConnectTelemetry, HostPort,
            Telemetry,
        };

        let vehicle = UdpSocket::bind("127.0.0.1:0").expect("a stub socket");
        vehicle
            .set_read_timeout(Some(tcsos::time::Duration::from_secs(10)))
            .expect("a timeout");
        let at = vehicle.local_addr().expect("where it is").to_string();
        let ours = ConfigDigest([0x5Au8; 16]);
        let other = ConfigDigest([0x77u8; 16]);
        let asked = tcsos::thread::spawn(move || {
            let mut buffer = [0u8; 256];
            let mut seen = Vec::new();
            for _ in 0..4 {
                let Ok((size, from)) = vehicle.recv_from(&mut buffer) else {
                    return seen;
                };
                let command =
                    Command::read(&buffer[..size]).expect("a command");
                let seq = command.sequence();
                let answer = match &command {
                    Command::Connect(_) => {
                        Telemetry::Connect(ConnectTelemetry::new(
                            seq,
                            ConfigVersion::of_this_build(),
                            ours,
                            1,
                        ))
                    }
                    Command::RestartArm(cmd) => {
                        seen.push(("arm", cmd.target));
                        tcsprotocol::answer_to(
                            &command,
                            tcsprotocol::CommandStatus::Success,
                        )
                    }
                    Command::Restart(cmd) => {
                        seen.push(("restart", cmd.target));
                        tcsprotocol::answer_to(
                            &command,
                            tcsprotocol::CommandStatus::Success,
                        )
                    }
                    other => panic!("the window sent {:?}", other.cmd_type()),
                };
                vehicle
                    .send_to(&answer.to_bytes(), from)
                    .expect("an answer");
            }
            seen
        });

        let ui = MainWindow::new().expect("a window");
        let model: Rc<VecModel<DHInfo>> = Rc::new(VecModel::default());
        ui.set_ci_status(SharedString::from(DISCONNECTED_STATUS));
        ui.set_ci_address(SharedString::from(at.clone()));
        let matched = tcsmoc::matched::Matched::for_configuration(ours);
        let link = Arc::new(Mutex::new(CiLink::down_commanding(
            "127.0.0.1:0",
            Commanded {
                from: HostPort {
                    address: "127.0.0.1".to_string(),
                    port: 0,
                },
                to: HostPort {
                    address: "127.0.0.1".to_string(),
                    port: 1,
                },
            },
            matched,
        )));
        let agreed: Agreed = Arc::new(Mutex::new(None));
        let declined = declined_for(0);
        let asking = Asking::new(
            &ui,
            &link,
            &agreed,
            &declined,
            Some(ours),
            model.as_ref(),
        );
        command_buttons(
            &ui,
            &link,
            &agreed,
            Some(ours),
            &model,
            &declined,
            &asking,
            &Arc::new(example("simple-app")),
            None,
        );
        assert!(
            ui.get_restart_target_shown().contains("this window's"),
            "the default, shown before anything is sent: {}",
            ui.get_restart_target_shown()
        );
        ui.invoke_link_clicked();
        assert_eq!(ui.get_ci_status().as_str(), CONNECTED_STATUS);

        // Another configuration, by its checksum: shown, armed onto.
        let typed = other.to_string();
        ui.set_restart_target(SharedString::from(typed.clone()));
        ui.invoke_restart_target_edited(SharedString::from(typed.clone()));
        assert!(ui.get_restart_target_shown().contains(&typed));
        ui.invoke_menu_action(MenuAction::ArmRestart);
        let said = ui.get_last_response().to_string();
        assert!(said.contains(&typed) && said.contains("Success"), "{said}");

        // Changed since the arm: refused unsent.
        ui.set_restart_target(SharedString::from(""));
        ui.invoke_menu_action(MenuAction::Restart);
        let said = ui.get_last_response().to_string();
        assert!(said.contains("ARM Restart again"), "{said}");

        // Back to the armed one: the restart goes onto it, and says what
        // the operator has to do next.
        ui.set_restart_target(SharedString::from(typed.clone()));
        ui.invoke_menu_action(MenuAction::Restart);
        let said = ui.get_last_response().to_string();
        assert!(said.contains("Success"), "{said}");
        assert!(said.contains(&format!("will run configuration md5 {typed}")));
        assert!(
            said.contains("run tcs-moc with that configuration"),
            "{said}"
        );

        link.lock().unwrap().disconnect();
        assert_eq!(
            asked.join().expect("the simulated vehicle"),
            vec![("arm", other), ("restart", other)],
            "both onto the target, and nothing sent while it differed"
        );
    }

    /// Pressed while this window is not matched for commanding, a command
    /// other than the three is refused unsent in an error pop-up naming the
    /// beacon's checksum and this window's; ARM Restart pressed before a
    /// CONNECT has been answered asks first, and sends nothing on Cancel and
    /// the arm on Go on.
    ///
    /// The link is brought up without a Connect, which leaves it as a
    /// CONNECT that went unanswered does: up, with nothing agreed. No beacon
    /// is handed to the match, so the window is matched for nothing.
    ///
    /// Not a test of its own, for the reason
    /// [`pressing_connect_and_enable_commands_the_vehicle`] is not: called
    /// from `crate::tests::every_panels_data_is_inside_the_window`.
    pub(crate) fn a_command_pressed_unmatched_is_said_in_a_pop_up() {
        use i_slint_backend_testing::ElementQuery;
        use tcsos::net::UdpSocket;
        use tcsprotocol::{Command, CommandType, ConfigDigest, HostPort};

        let ours = ConfigDigest([0x5Au8; 16]);
        let theirs = ConfigDigest([0x11u8; 16]);

        // A simulated vehicle that answers what it is sent and lists it:
        // nothing but the one arm is to reach it. It keeps listening until
        // told the test is done, not merely until it has heard nothing for
        // a while: the arm comes only after three pop-ups have come and
        // gone, which on a loaded machine can take longer than any wait.
        let vehicle = UdpSocket::bind("127.0.0.1:0").expect("a stub socket");
        vehicle
            .set_read_timeout(Some(tcsos::time::Duration::from_millis(100)))
            .expect("a timeout");
        let at = vehicle.local_addr().expect("where it is").to_string();
        let done = Arc::new(AtomicBool::new(false));
        let finished = done.clone();
        let asked = tcsos::thread::spawn(move || {
            let mut buffer = [0u8; 256];
            let mut seen = Vec::new();
            loop {
                let (size, from) = match vehicle.recv_from(&mut buffer) {
                    Ok(heard) => heard,
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock
                                | std::io::ErrorKind::TimedOut
                        ) && !finished.load(Ordering::Relaxed) =>
                    {
                        continue
                    }
                    Err(_) => break,
                };
                let command =
                    Command::read(&buffer[..size]).expect("a command");
                seen.push(command.cmd_type());
                let answer = tcsprotocol::answer_to(
                    &command,
                    tcsprotocol::CommandStatus::Success,
                );
                vehicle
                    .send_to(&answer.to_bytes(), from)
                    .expect("an answer");
            }
            seen
        });

        let ui = MainWindow::new().expect("a window");
        ui.window().set_size(slint::LogicalSize::new(900.0, 700.0));
        ui.show().expect("shown");
        let graph = example("simple-app");
        let links = telemetry::of(&graph).expect("its links");
        let model: Rc<VecModel<DHInfo>> = Rc::new(VecModel::from(panels(
            &graph,
            &links,
            &settable_of(&graph),
        )));
        ui.set_dh_model(ModelRc::from(model.clone()));
        let here = |port| HostPort {
            address: "127.0.0.1".to_string(),
            port,
        };
        let link = Arc::new(Mutex::new(CiLink::down_commanding(
            "127.0.0.1:0",
            Commanded {
                from: here(0),
                to: here(vehicle_port(&at)),
            },
            Matched::for_configuration(ours),
        )));
        let agreed: Agreed = Arc::new(Mutex::new(None));
        let declined = declined_for(model.row_count());
        let asking = Asking::new(
            &ui,
            &link,
            &agreed,
            &declined,
            Some(ours),
            model.as_ref(),
        );
        command_buttons(
            &ui,
            &link,
            &agreed,
            Some(ours),
            &model,
            &declined,
            &asking,
            &Arc::new(example("simple-app")),
            None,
        );
        link.lock()
            .unwrap()
            .connect(&at)
            .expect("the link comes up");
        ui.set_ci_status(SharedString::from(CONNECTED_STATUS));
        ui.set_beacon_checksum(SharedString::from(theirs.to_string()));

        // A button in the pop-up, pressed as the operator would.
        let press = |label: &'static str| {
            ElementQuery::from_root(&ui)
                .match_inherits("NoticePanel")
                .match_descendants()
                .match_predicate(move |e| {
                    e.accessible_label().as_deref() == Some(label)
                })
                .find_first()
                .unwrap_or_else(|| panic!("the pop-up has {label}"))
                .invoke_accessible_default_action();
        };

        // PING, from the button and from the menu, and a panel's Enable:
        // each an error pop-up, with OK, naming both checksums.
        for pressed in ["Ping", "menu Ping", "Enable"] {
            match pressed {
                "Ping" => ui.invoke_ping_clicked(),
                "menu Ping" => ui.invoke_menu_action(MenuAction::Ping),
                _ => ui.invoke_enable_dh(0),
            }
            assert!(ui.get_notice_up(), "{pressed}: no pop-up");
            assert!(
                !ui.get_notice_asks(),
                "{pressed}: an error, not a question"
            );
            assert_eq!(ui.get_notice_heading().as_str(), UNMATCHED_HEADING);
            let said = ui.get_notice_message().to_string();
            assert!(said.contains("not sent"), "{pressed}: {said}");
            assert!(said.contains(&theirs.to_string()), "{pressed}: {said}");
            assert!(said.contains(&ours.to_string()), "{pressed}: {said}");
            assert!(
                ElementQuery::from_root(&ui)
                    .match_inherits("NoticePanel")
                    .find_first()
                    .is_some(),
                "{pressed}: the pop-up is in the window"
            );
            press("OK");
            assert!(!ui.get_notice_up(), "{pressed}: OK closes it");
        }

        // The beacon carrying this window's own checksum, as one does
        // through an outage: the pop-up says the match was lost and how it
        // comes back, not to compare two checksums that agree.
        ui.set_beacon_checksum(SharedString::from(ours.to_string()));
        ui.invoke_ping_clicked();
        assert!(ui.get_notice_up(), "agreeing checksums: no pop-up");
        assert_eq!(ui.get_notice_heading().as_str(), MATCH_LOST_HEADING);
        let said = ui.get_notice_message().to_string();
        assert!(said.contains("beacons are overdue"), "{said}");
        assert!(!said.contains("Check that"), "{said}");
        let response = ui.get_last_response().to_string();
        assert!(response.contains("sends CONNECT itself"), "{response}");
        press("OK");
        ui.set_beacon_checksum(SharedString::from(theirs.to_string()));

        // ARM Restart, before any CONNECT has been answered: asked first.
        ui.invoke_menu_action(MenuAction::ArmRestart);
        assert!(ui.get_notice_up() && ui.get_notice_asks(), "asked first");
        assert_eq!(ui.get_notice_heading().as_str(), UNANSWERED_HEADING);
        let said = ui.get_notice_message().to_string();
        assert!(said.contains("ARM Restart"), "{said}");
        assert!(said.contains(&theirs.to_string()), "{said}");
        press("Cancel");
        assert!(!ui.get_notice_up(), "Cancel closes it");

        // Again, and Go on: the arm goes, as it would have unasked.
        ui.invoke_menu_action(MenuAction::ArmRestart);
        assert!(ui.get_notice_up(), "asked again");
        press("Go on");
        assert!(!ui.get_notice_up(), "Go on closes it");
        let said = ui.get_last_response().to_string();
        assert!(said.contains("ARM Restart onto"), "{said}");
        assert!(said.contains("Success"), "{said}");

        link.lock().unwrap().disconnect();
        let _ = ui.hide();
        done.store(true, Ordering::Relaxed);
        assert_eq!(
            asked.join().expect("the simulated vehicle"),
            vec![CommandType::RestartArm],
            "the arm Go on sent, and nothing else"
        );
    }

    /// A command refused unmatched says what to do in the case it is in:
    /// where the vehicle's checksum is this station's, that the match was
    /// lost and to Disconnect and Connect, rather than to check two
    /// checksums that agree.
    #[test]
    fn an_unmatched_refusal_fits_its_case() {
        use tcsprotocol::{CommandType, ConfigDigest};

        let ours = ConfigDigest([0x5Au8; 16]);
        let other = ConfigDigest([0x11u8; 16]).to_string();
        let same = ours.to_string();
        let refused =
            tcsprotocol::TcsError::Unmatched(CommandType::Ping).to_string();
        let seen = |theirs, listening, flagged| MatchSeen {
            theirs,
            ours: Some(ours),
            listening,
            flagged,
        };

        // Another checksum, or none heard: the library's words, and both
        // checksums to compare.
        for theirs in [other.as_str(), ""] {
            let said = unmatched_refusal(
                CommandType::Ping,
                &refused,
                seen(theirs, false, false),
            );
            assert_eq!(said.heading, UNMATCHED_HEADING);
            assert_eq!(said.response, refused);
            assert!(said.message.starts_with(&refused), "{said:?}");
            assert!(said.message.contains(&same), "{said:?}");
        }

        // The same checksum: lost, in each of the three ways, and never a
        // word about checking it.
        for (listening, flagged, why, then) in [
            (false, false, "beacons are overdue", "sends CONNECT itself"),
            (false, true, "started again", "Disconnect, then Connect"),
            (
                true,
                false,
                "not been made again",
                "Disconnect, then Connect",
            ),
        ] {
            let said = unmatched_refusal(
                CommandType::Ping,
                &refused,
                seen(&same, listening, flagged),
            );
            assert_eq!(said.heading, MATCH_LOST_HEADING, "{why}");
            for text in [&said.response, &said.message] {
                assert!(text.starts_with("Ping not sent: "), "{text}");
                assert!(text.contains(why), "{text}");
                assert!(text.contains(then), "{text}");
                assert!(!text.contains("Check that"), "{text}");
                assert!(!text.contains("  "), "{text:?}");
            }
            assert!(said.message.contains(&same), "{said:?}");
        }
    }

    /// Runs the window's event loop until `done` says so: what a thread
    /// asked the window's thread to do is done there.
    ///
    /// # Arguments
    ///
    /// * `what` - What is waited for, for the failure.
    /// * `done` - Whether it has happened.
    ///
    /// # Panics
    ///
    /// If it has not happened within ten seconds.
    fn pump_until(what: &str, done: impl Fn() -> bool) {
        let deadline =
            tcsos::time::Instant::now() + tcsos::time::Duration::from_secs(10);
        while !done() {
            assert!(
                tcsos::time::Instant::now() < deadline,
                "waited too long for {what}"
            );
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
            slint::run_event_loop().expect("the event loop");
            thread::sleep(tcsos::time::Duration::from_millis(10));
        }
    }

    /// The port of an address a simulated vehicle is at.
    ///
    /// # Arguments
    ///
    /// * `at` - The address, as `host:port`.
    ///
    /// # Returns
    ///
    /// Its port.
    fn vehicle_port(at: &str) -> u16 {
        at.parse::<tcsos::net::SocketAddr>()
            .expect("an address")
            .port()
    }

    /// QUERY_STATUS, sent where the window is matched for commanding, is
    /// answered with what is wrong beside the nodes, and Last Response says
    /// it by its error number's name and meaning.
    #[test]
    fn the_vehicles_status_is_said_by_name_and_meaning() {
        use tcsos::net::UdpSocket;
        use tcsprotocol::status::{ErrorNumber, VehicleStatus};
        use tcsprotocol::status_version::StatusVersion;
        use tcsprotocol::{
            Command, ConfigDigest, HostPort, QueryStatusTelemetry,
            QueryStatusVersionTelemetry, Telemetry,
        };

        let ours = ConfigDigest([0x5Au8; 16]);
        let matched = Matched::for_configuration(ours);
        matched.beacon(false, Some(ours), tcsmoc::beacon::Stage::Heard, false);
        matched.connect_answered(ours, matched.before_connect());
        assert!(matched.for_commanding());

        // A simulated vehicle whose segsend is not there, and a node of
        // which has no thread.
        let vehicle = UdpSocket::bind("127.0.0.1:0").expect("a stub socket");
        let at = vehicle.local_addr().expect("where it is").to_string();
        let answering = tcsos::thread::spawn(move || {
            let mut buffer = [0u8; 256];
            // The status version first, which the status is read by.
            let (size, from) = vehicle.recv_from(&mut buffer).expect("asked");
            let command = Command::read(&buffer[..size]).expect("a command");
            let Command::QueryStatusVersion(asked) = &command else {
                panic!("the window sent {:?}", command.cmd_type());
            };
            let answer = Telemetry::QueryStatusVersion(
                QueryStatusVersionTelemetry::new(
                    asked.header.sequence,
                    tcsprotocol::CommandStatus::Success,
                    StatusVersion::CURRENT as u16,
                ),
            );
            vehicle.send_to(&answer.to_bytes(), from).expect("answered");
            let (size, from) = vehicle.recv_from(&mut buffer).expect("asked");
            let command = Command::read(&buffer[..size]).expect("a command");
            let Command::QueryStatus(asked) = &command else {
                panic!("the window sent {:?}", command.cmd_type());
            };
            let answer = Telemetry::QueryStatus(QueryStatusTelemetry::new(
                asked.header.sequence,
                tcsprotocol::CommandStatus::Success,
                VehicleStatus {
                    segsend: ErrorNumber::NotFound,
                    signals: ErrorNumber::NoError,
                    nodes: ErrorNumber::NoThread,
                },
            ));
            vehicle.send_to(&answer.to_bytes(), from).expect("answered");
        });

        let here = |port| HostPort {
            address: "127.0.0.1".to_string(),
            port,
        };
        let link = Mutex::new(CiLink::down_commanding(
            "127.0.0.1:0",
            Commanded {
                from: here(0),
                to: here(vehicle_port(&at)),
            },
            matched,
        ));
        link.lock()
            .unwrap()
            .connect(&at)
            .expect("the link comes up");
        assert_eq!(
            status_said(&link),
            "QUERY_STATUS: segsend NotFound: the program is not there; \
             signals NoError; nodes NoThread: its thread could not be \
             started, and the vehicle runs without it"
        );
        answering.join().expect("the stub");
    }

    /// What a refused node command says is one sentence, spaced as one: a
    /// line continuation inside the literal drops the next line's leading
    /// spaces, and text before it that ended in spaces would leave a run.
    #[test]
    fn the_refusal_is_spaced_as_a_sentence() {
        assert!(!NOT_AGREED.contains("  "), "{NOT_AGREED:?}");
    }

    /// An answer from the ping node reaches the pinger, timed, and the
    /// window is told there is something to show -- by a flag, the receiver
    /// making nothing for the window itself.
    #[test]
    fn a_ping_answer_reaches_the_pinger_and_the_window_is_told() {
        use tcsprotocol::node::vehicle::ping;

        let port = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .and_then(|socket| socket.local_addr())
            .expect("a free port")
            .port();
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("vehicle.ytcs");
        // The ping node's name sorts after the gateway node's, so it is
        // node id 1 and its answers arrive at ground_base plus one: `port`.
        tcsos::fs::write(
            &path,
            format!(
                "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:{}\"
        world-in: [pinger]
vehicle:
  - type ping:
      - compute: pinger
        world-out: [ground.pinger]
",
                port - 1
            ),
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let Ok(gateway) = GatewayReceiver::open(&graph, "ground") else {
            // The port was taken between being chosen and being bound.
            return;
        };

        let pinger = Arc::new(Mutex::new(Pinger::new()));
        let at = tcsos::time::Duration::new(1_760_900_000, 0);
        let sent = pinger
            .lock()
            .expect("the pinger")
            .ping(at)
            .expect("a ping")
            .to_string();
        let feed = PingFeed {
            node: "pinger".to_string(),
            pinger: Arc::clone(&pinger),
            window: slint::Weak::default(),
            fresh: Arc::new(AtomicBool::new(false)),
        };
        let fresh = Arc::clone(&feed.fresh);
        let rows = Arc::new(BTreeMap::from([("pinger".to_string(), 0)]));
        let arrivals: Arrivals = Arc::new(Mutex::new(vec![None]));
        thread::spawn(move || {
            serve(
                gateway,
                rows,
                Arc::new(BTreeMap::new()),
                Arc::new(BTreeMap::new()),
                Arc::new(BTreeMap::new()),
                arrivals,
                Some(feed),
                None,
            )
        });

        let answer = ping::reply(sent.as_bytes(), at).expect("answered");
        let vehicle = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .expect("the vehicle's socket");
        vehicle
            .send_to(&as_sent(answer.as_bytes()), ("127.0.0.1", port))
            .expect("sent");

        let deadline =
            tcsos::time::Instant::now() + tcsos::time::Duration::from_secs(5);
        while !fresh.load(Ordering::Acquire) {
            assert!(
                tcsos::time::Instant::now() < deadline,
                "the window was never told of the answer"
            );
            thread::sleep(tcsos::time::Duration::from_millis(10));
        }
        let pinger = pinger.lock().expect("the pinger");
        assert!(
            pinger.exchange().received_at.is_some(),
            "the answer should be timed: {:?}",
            pinger.exchange()
        );
    }

    /// What arrives at a gateway node is put in the panel of the source that
    /// sent it, counted, and marked as values where that source sends them;
    /// a source with no panel is passed over.
    #[test]
    fn each_datum_goes_to_its_sources_panel() {
        let port = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .and_then(|socket| socket.local_addr())
            .expect("a free port")
            .port();
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("vehicle.ytcs");
        tcsos::fs::write(
            &path,
            format!(
                "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:{}\"
        world-in: [a, b]
devices:
  - type network:
      - device: a
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out: [ground.a]
      - device: b
        address: \"127.0.0.1:7002\"
        protocol: udp
        world-out: [ground.b]
",
                // a and b sort before ground: node ids 0 and 1.
                port
            ),
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let Ok(gateway) = GatewayReceiver::open(&graph, "ground") else {
            // The port was taken between being chosen and being bound.
            return;
        };

        // b has the second panel and sends values; a has no panel.
        let rows = Arc::new(BTreeMap::from([("b".to_string(), 1)]));
        let units = Arc::new(BTreeMap::from([("b".to_string(), Unit::Kelvin)]));
        let arrivals: Arrivals = Arc::new(Mutex::new(vec![None, None]));
        {
            let arrivals = arrivals.clone();
            thread::spawn(move || {
                serve(
                    gateway,
                    rows,
                    units,
                    Arc::new(BTreeMap::new()),
                    Arc::new(BTreeMap::new()),
                    arrivals,
                    None,
                    None,
                )
            });
        }

        let vehicle = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .expect("the vehicle's socket");
        vehicle
            .send_to(&as_sent(b"from a"), ("127.0.0.1", port))
            .expect("sent");
        for _ in 0..2 {
            vehicle
                .send_to(&as_sent(b"293.15"), ("127.0.0.1", port + 1))
                .expect("sent");
        }

        let deadline =
            tcsos::time::Instant::now() + tcsos::time::Duration::from_secs(5);
        loop {
            let slots = arrivals.lock().expect("the slots");
            if let Some(arrival) = &slots[1] {
                if arrival.packets == 2 {
                    assert_eq!(
                        &arrival.data.bytes[..arrival.data.len as usize],
                        b"293.15"
                    );
                    assert_eq!(arrival.unit, Some(Unit::Kelvin));
                    assert!(
                        slots[0].is_none(),
                        "a has no panel, and filled one"
                    );
                    break;
                }
            }
            drop(slots);
            assert!(
                tcsos::time::Instant::now() < deadline,
                "b's two data did not reach its panel"
            );
            thread::sleep(tcsos::time::Duration::from_millis(10));
        }
    }

    /// A consolidator's datum is shown in its panel member by member, in
    /// the order of its inputs, the string from the datum's end back in its
    /// place; and the next datum's members replace the last's.
    #[test]
    fn a_consolidation_is_shown_by_member() {
        let port = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .and_then(|socket| socket.local_addr())
            .expect("a free port")
            .port();
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("vehicle.ytcs");
        tcsos::fs::write(
            &path,
            format!(
                "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:{port}\"
        world-in: [pack]
devices:
  - type network:
      - device: label
        address: \"127.0.0.1:7003\"
        protocol: udp
        world-out-type: \"string(8)\"
        world-out: [pack.name]
      - device: temp
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out-type: \"u16\"
        world-out: [pack.temp]
      - device: valve
        address: \"127.0.0.1:7002\"
        protocol: udp
        world-out-type: \"boolean\"
        world-out: [pack.valve]
vehicle:
  - type compute:
      - compute: pack
        function: consolidator
        send: [all_new, moc]
        defaults: [name=\"\", temp=0, valve=0]
        world-in: [name, temp, valve]
        world-out: [ground.pack]
"
            ),
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let Ok(gateway) = GatewayReceiver::open(&graph, "ground") else {
            // The port was taken between being chosen and being bound.
            return;
        };
        let consolidated = consolidated_of(&graph);
        let layout = consolidated["pack"].clone();
        // The consolidator's port: ground_base plus its node id.
        let at = port
            + u16::try_from(tcsprotocol::graph::telemetry::ids(&graph)["pack"])
                .expect("a node id");

        let rows = Arc::new(BTreeMap::from([("pack".to_string(), 0)]));
        let arrivals: Arrivals = Arc::new(Mutex::new(vec![None]));
        {
            let arrivals = arrivals.clone();
            thread::spawn(move || {
                serve(
                    gateway,
                    rows,
                    Arc::new(BTreeMap::new()),
                    consolidated,
                    Arc::new(BTreeMap::new()),
                    arrivals,
                    None,
                    None,
                )
            });
        }

        let vehicle = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .expect("the vehicle's socket");
        let shown = |packets: u64| {
            let deadline = tcsos::time::Instant::now()
                + tcsos::time::Duration::from_secs(5);
            loop {
                if let Some(arrival) = &arrivals.lock().expect("the slots")[0] {
                    if arrival.packets == packets {
                        return arrival.panel_lines().1;
                    }
                }
                assert!(
                    tcsos::time::Instant::now() < deadline,
                    "datum {packets} did not reach the panel"
                );
                thread::sleep(tcsos::time::Duration::from_millis(10));
            }
        };
        let mut datum = [0u8; 32];
        for (n, (name, wanted)) in [
            (&b"hot"[..], "name=\"hot\" temp=4660 valve=1"),
            (&b""[..], "name=\"\" temp=4660 valve=1"),
        ]
        .into_iter()
        .enumerate()
        {
            let used = layout
                .pack(&[name, &[0x12, 0x34], &[1]], &mut datum)
                .expect("it packs");
            vehicle
                .send_to(&as_sent(&datum[..used]), ("127.0.0.1", at))
                .expect("sent");
            assert_eq!(shown(n as u64 + 1), wanted);
        }
    }

    /// When contact is lost every node's status is stale, whatever each said
    /// before: what the spacecraft answered while it was heard from is not
    /// known to be true now.
    #[test]
    fn losing_contact_makes_every_status_stale() {
        let rows: Vec<DHInfo> = [
            ACTIVE_STATUS,
            STOPPED_STATUS,
            NO_THREAD_STATUS,
            UNKNOWN_STATUS,
        ]
        .into_iter()
        .map(|status| DHInfo {
            status: SharedString::from(status),
            ..Default::default()
        })
        .collect();
        let model = ModelRc::from(Rc::new(VecModel::from(rows)));

        every_node_lost_contact(&model);

        let statuses: Vec<String> =
            model.iter().map(|info| info.status.to_string()).collect();
        assert_eq!(statuses, [STALE_STATUS; 4]);
    }

    /// A node the vehicle left stopped because its thread could not be
    /// started says so, apart from one an operator stopped, and Last
    /// Response says it too.
    #[test]
    fn a_node_without_its_thread_says_no_thread() {
        let rows: Vec<DHInfo> = ["threadless", "stopped", "running"]
            .into_iter()
            .map(|name| DHInfo {
                name: SharedString::from(name),
                status: SharedString::from(UNKNOWN_STATUS),
                ..Default::default()
            })
            .collect();
        let model = ModelRc::from(Rc::new(VecModel::from(rows)));
        let answer = |enabled, thread| {
            Ok((
                tcsprotocol::CommandStatus::Success,
                tcsmoc::NodeAnswer {
                    enabled,
                    thread,
                    counts: tcsprotocol::NodeCounts::default(),
                },
            ))
        };
        use tcsprotocol::status::ErrorNumber;
        let answers: Vec<Reply> = vec![
            (0, answer(false, ErrorNumber::NoThread), None),
            (1, answer(false, ErrorNumber::NoError), None),
            (2, answer(true, ErrorNumber::NoError), None),
        ];

        let said = show_node_answers(&model, &answers);

        let statuses: Vec<String> =
            model.iter().map(|info| info.status.to_string()).collect();
        assert_eq!(statuses, [NO_THREAD_STATUS, STOPPED_STATUS, ACTIVE_STATUS]);
        assert!(said.contains("threadless: No thread"), "{said}");
    }

    /// The thermostat sends nothing to the ground, its decisions going to
    /// the heaters' switches, and the ground may set its setpoint: it has a
    /// panel of its own, after no link, whose Set sends SET_NODE to the
    /// thermostat's own node id, with the setpoint encoded as the node
    /// takes it. Every source's panel is there as before.
    #[test]
    fn a_node_the_ground_may_set_has_a_panel_though_it_sends_nothing() {
        let graph = example("thermostat");
        let links = telemetry::of(&graph).expect("its links to the ground");
        assert!(
            links.iter().all(|link| link.source != "thermostat"),
            "the thermostat sends the ground nothing"
        );
        let shown = panels(&graph, &links, &settable_of(&graph));
        assert_eq!(shown.len(), links.len() + 1);
        let panel = shown
            .iter()
            .find(|panel| panel.name == "thermostat")
            .expect("a panel for the thermostat");
        let id = telemetry::ids(&graph)["thermostat"];
        assert_eq!(panel.dev_id, i32::try_from(id).unwrap());
        assert_eq!(panel.settable.as_str(), "setpoint");
        assert_eq!(panel.setting.as_str(), "setpoint");
        assert_eq!(panel.config.as_str(), SENDS_NOTHING);
        assert!(tcsprotocol::graph::settings::encoded(
            &graph,
            panel.name.as_str(),
            panel.setting.as_str(),
            "295.15",
        )
        .is_ok());
        let mut ids: Vec<i32> = shown.iter().map(|p| p.dev_id).collect();
        let sorted = {
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            sorted
        };
        assert_eq!(ids, sorted, "in node id order");
        ids.dedup();
        assert_eq!(ids.len(), shown.len(), "each node once");
    }

    fn example(name: &str) -> Graph {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        Graph::load(root.join(format!("examples/{name}/{name}.ytcs")))
            .expect("the example reads")
    }

    /// The fixture of a device nothing is drawn from, which reports to the
    /// ground over the section's `device_telemetry`: what the minimal
    /// example was before it had a gateway.
    fn undrawn() -> Graph {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        Graph::load(root.join("tests/undrawn/undrawn.ytcs"))
            .expect("the fixture reads")
    }

    /// A consolidator's panel names its inputs, which it is asked
    /// QUERY_CONSOLIDATOR about, and no other panel does; its inputs, which
    /// reach the ground only in its datum, have no panels of their own.
    #[test]
    fn a_consolidators_panel_names_its_inputs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let graph = Graph::load(root.join("tests/consolidator/yamcs.ytcs"))
            .expect("the fixture reads");
        let links = telemetry::of(&graph).expect("its links");
        let panels = panels(&graph, &links, &settable_of(&graph));
        let named: Vec<(&str, i32, &str, &str)> = panels
            .iter()
            .map(|p| {
                (
                    p.name.as_str(),
                    p.dev_id,
                    p.config.as_str(),
                    p.inputs.as_str(),
                )
            })
            .collect();
        assert_eq!(
            named,
            vec![
                ("label", 1, "to gateway, at 127.0.0.1:26701", ""),
                (
                    "pack",
                    2,
                    "to gateway, at 127.0.0.1:26702",
                    "temp, valve, name"
                ),
            ]
        );
        let asked = to_ask(&VecModel::from(panels), None);
        assert_eq!(asked[1].inputs, ["temp", "valve", "name"]);
        assert!(asked[0].inputs.is_empty());
    }

    /// What a consolidator has sent is shown by trigger, and each input's
    /// new, held and none by name, new being what was sent less the other
    /// two.
    #[test]
    fn a_consolidators_counts_are_shown_by_input() {
        let sent = tcsprotocol::consolidation::ConsolidatorCounts {
            sent: 10,
            sent_all_new: 4,
            sent_interval: 6,
            sent_moc: 1,
            refused: 2,
        };
        let inputs = [
            tcsprotocol::consolidation::InputCounts { held: 3, none: 1 },
            tcsprotocol::consolidation::InputCounts { held: 0, none: 0 },
        ];
        let shown = sent_by(&sent, "temp, valve", &inputs);
        assert!(shown.contains("datums sent    10"), "{shown}");
        assert!(shown.contains("interval     6"), "{shown}");
        assert!(shown.contains("readings refused 2"), "{shown}");
        assert!(
            shown.contains("input temp: new 6, held 3, default 1"),
            "{shown}"
        );
        assert!(
            shown.contains("input valve: new 10, held 0, default 0"),
            "{shown}"
        );
    }

    /// One panel per source, in node id order, saying where its data
    /// arrives; and the thermostat's, which the ground may set though it
    /// sends nothing, in its place among them.
    #[test]
    fn each_source_has_a_panel_in_device_id_order() {
        let graph = example("thermostat");
        let links = telemetry::of(&graph).expect("its links");
        let panels = panels(&graph, &links, &settable_of(&graph));
        let named: Vec<(String, i32)> = panels
            .iter()
            .map(|p| (p.name.to_string(), p.dev_id))
            .collect();
        assert_eq!(
            named,
            vec![
                ("consensus_temp".to_string(), 0),
                // The heaters' switches, each reporting what it was last
                // told, which the ground sees in place of the thermostat's
                // decision.
                ("gpio-out-tmass1".to_string(), 2),
                ("gpio-out-tmass2".to_string(), 3),
                ("thermostat".to_string(), 7),
                ("to_k1".to_string(), 8),
                ("to_k2".to_string(), 9),
                ("to_k3".to_string(), 10),
            ]
        );
        // to_k3, node id 10, at ground_base plus that.
        assert!(
            panels[6].config.contains("to gateway"),
            "{}",
            panels[6].config
        );
        assert!(panels[6].config.contains("5110"), "{}", panels[6].config);
    }

    /// A panel says the packet size its configuration gives its source, and
    /// says plainly where the configuration gives none, rather than nought.
    #[test]
    fn a_panel_says_its_sources_packet_size() {
        let sizes = |graph: &Graph| -> Vec<(String, String)> {
            let links = telemetry::of(graph).expect("its links");
            panels(graph, &links, &settable_of(graph))
                .iter()
                .map(|p| (p.name.to_string(), p.packet_size.to_string()))
                .collect()
        };
        let said = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(name, size)| (name.to_string(), size.to_string()))
                .collect()
        };

        // The width of the type each source sends: a kelvin is four bytes,
        // and a heater's switch, a set of one line, is a u8.
        assert_eq!(
            sizes(&example("thermostat")),
            said(&[
                ("consensus_temp", "4 bytes"),
                ("gpio-out-tmass1", "1 byte"),
                ("gpio-out-tmass2", "1 byte"),
                ("thermostat", NO_PACKET_SIZE),
                ("to_k1", "4 bytes"),
                ("to_k2", "4 bytes"),
                ("to_k3", "4 bytes"),
            ])
        );

        // Bytes, whose length is each datum's own: not fixed, and said so.
        let mut graph = example("minimal");
        assert_eq!(sizes(&graph), said(&[("sensor", NO_PACKET_SIZE)]));

        // Unless the node says how much a read asks for.
        let sensor = graph
            .nodes
            .iter_mut()
            .find(|node| node.name == "sensor")
            .expect("the sensor");
        sensor
            .attributes
            .insert("read_size".to_string(), tcsprotocol::Scalar::of("6"));
        assert_eq!(sizes(&graph), said(&[("sensor", "6 bytes")]));
    }

    /// The undrawn fixture's sensor reports over device_telemetry.
    #[test]
    fn an_untouched_device_has_a_panel_too() {
        let graph = undrawn();
        let links = telemetry::of(&graph).expect("its links");
        let panels = panels(&graph, &links, &settable_of(&graph));
        assert_eq!(panels.len(), 1);
        assert_eq!(panels[0].name.as_str(), "sensor");
        assert!(
            panels[0].config.contains("device_telemetry"),
            "{}",
            panels[0].config
        );
    }

    /// The two command links come from the file, both ends of each.
    ///
    /// Both ends because the vehicle checks the one it receives on: a command
    /// from anywhere but where the configuration says the ground sends from
    /// is ignored, so a window that chose its own source port would be
    /// ignored in silence.
    #[test]
    fn the_command_links_are_the_ones_the_file_states() {
        let (from, to, commanded) = command_links_of(&example("simple-app"))
            .expect("the section reads")
            .expect("it has one");

        // tcs_cmd.send and tcs_cmd.recv: this end sends from the first and
        // the vehicle takes them on the second.
        assert_eq!(from, "127.0.0.31:4100");
        assert_eq!(to, "127.0.0.32:4000");

        // And one link for every node, not one per node: the base itself,
        // with nothing added to it, because the id is in the message.
        let Commanded { from, to } = commanded;
        assert_eq!(from.to_string(), "127.0.0.31:4300");
        assert_eq!(to.to_string(), "127.0.0.32:4200");
    }

    /// A panel offers what the configuration says may be set on its node, and
    /// nothing else.
    ///
    /// From the `commands` section and not from the spacecraft: what the
    /// ground may set is written in the file both ends read. The thermostat
    /// example binds one attribute of one node, so one of its four panels
    /// offers a field and the other three say they offer none.
    #[test]
    fn a_panel_offers_what_its_node_binds() {
        let graph = example("thermostat");
        let settable = settable_of(&graph);
        assert_eq!(
            settable.get("thermostat").map(Vec::as_slice),
            Some(&["setpoint".to_string()][..]),
            "the example binds the thermostat's setpoint and nothing else"
        );

        let shown = panels(
            &graph,
            &telemetry::of(&graph).expect("its links"),
            &settable,
        );
        // The thermostat is one of the panels, its decision reaching the
        // ground as well as the heaters, and it is the one that binds
        // something: its panel offers the setpoint and the others offer
        // nothing.
        for panel in &shown {
            let offered = match panel.name.as_str() {
                "thermostat" => ("setpoint", "setpoint"),
                _ => ("", ""),
            };
            assert_eq!(
                (panel.settable.as_str(), panel.setting.as_str()),
                offered,
                "what {} offers",
                panel.name
            );
        }

        // And a source that does bind something offers it, with the first of
        // them in the field: one binding is the ordinary case, and then
        // nothing has to be typed but the value.
        let mut both = settable.clone();
        both.insert(
            shown[0].name.to_string(),
            vec!["setpoint".to_string(), "band".to_string()],
        );
        let offered =
            panels(&graph, &telemetry::of(&graph).expect("its links"), &both);
        assert_eq!(offered[0].settable.as_str(), "setpoint, band");
        assert_eq!(offered[0].setting.as_str(), "setpoint");
    }

    /// A node command waits for the two ends to agree what they read.
    ///
    /// A node id is a position in a configuration, so an id sent to a vehicle
    /// flying a different one names whatever is in that position there --
    /// which is a node the operator did not choose. Nothing is sent until a
    /// CONNECT has agreed, and a connect that failed or disagreed leaves it
    /// refused.
    #[test]
    fn a_node_is_not_commanded_until_the_two_ends_agree() {
        let agreed: Agreed = Arc::new(Mutex::new(None));
        assert!(
            !may_command_nodes(&agreed),
            "nothing has agreed anything yet"
        );

        *agreed.lock().unwrap() = Some(false);
        assert!(
            !may_command_nodes(&agreed),
            "the vehicle is flying another configuration"
        );

        *agreed.lock().unwrap() = Some(true);
        assert!(may_command_nodes(&agreed));
    }

    /// The window's line of counts says all four, and the three that say
    /// what became of each packet add up to the first.
    #[test]
    fn the_packets_line_says_all_four_counts() {
        let said = packets_said(&tcsmoc::matched::Counts {
            processed: 7,
            malformed: 1,
            mismatched: 4,
        });
        assert_eq!(
            said,
            "Packets: 12 received = 7 processed + 1 malformed + 4 mismatched"
        );
    }

    /// A beacon whose number says tcspecial started again takes the link
    /// down and forgets what was agreed, because the start that came back
    /// knows nothing of this window; one of the same start leaves both.
    #[test]
    fn a_new_start_takes_the_link_down() {
        let link = Arc::new(Mutex::new(CiLink::down_commanding(
            "127.0.0.1:0",
            Commanded {
                from: tcsprotocol::HostPort {
                    address: "127.0.0.1".to_string(),
                    port: 0,
                },
                to: tcsprotocol::HostPort {
                    address: "127.0.0.1".to_string(),
                    port: 1,
                },
            },
            Matched::for_configuration(tcsprotocol::ConfigDigest([0x5A; 16])),
        )));
        let agreed: Agreed = Arc::new(Mutex::new(Some(true)));
        link.lock().unwrap().connect("127.0.0.1:1").expect("up");

        assert_eq!(take_down_at_a_start(&link, &agreed, false), None);
        assert!(link.lock().unwrap().client().is_some(), "still up");
        assert!(may_command_nodes(&agreed));

        let (address, said) =
            take_down_at_a_start(&link, &agreed, true).expect("taken down");
        assert_eq!(address, "127.0.0.1:1");
        assert!(said.contains("press Connect"), "{said}");
        assert!(link.lock().unwrap().client().is_none(), "down");
        assert!(!may_command_nodes(&agreed), "nothing agreed");
        assert_eq!(
            take_down_at_a_start(&link, &agreed, true),
            None,
            "a link already down has nothing to take down"
        );
    }
    /// Send ping, pressed, pings the ping node through its gateway node, and
    /// the node's answer, taken as the receiver takes it, is timed in the
    /// window.
    ///
    /// The plot window is opened once what was found has been read, and
    /// not at all once a stop has come, nor is the main window to be shown
    /// then.
    ///
    /// Run from lib.rs's window test, which owns the testing backend, and
    /// last there, since it sets the process's stop for a moment.
    pub(crate) fn the_plot_window_opens_after_the_notice_and_not_after_a_stop()
    {
        use tcsos::sync::atomic::Ordering;

        let window = PlotWindow::new().expect("a plot window");
        let nothing = Startup::default();
        assert!(present_then_open(&nothing, &window, true));
        assert!(window.window().is_visible(), "opened");
        tcs_ui::windows::hide(&window).expect("closed");

        crate::ask_to_stop();
        let went_on = present_then_open(&nothing, &window, true);
        crate::STOPPING.store(false, Ordering::Relaxed);
        assert!(!went_on, "the main window is not to be shown");
        assert!(!window.window().is_visible(), "opened after a stop");
    }

    /// Run from `main.rs`'s window test, which owns the testing backend. The
    /// vehicle is a socket this test holds where the gateway node binds, so
    /// what is checked is the press and the answer and not tcspecial.
    pub(crate) fn pressing_send_ping_pings_the_node_and_times_its_answer() {
        use tcsos::net::UdpSocket;
        use tcsprotocol::node::vehicle::ping;

        let vehicle = UdpSocket::bind("127.0.0.1:0").expect("a stub socket");
        vehicle
            .set_read_timeout(Some(tcsos::time::Duration::from_secs(2)))
            .expect("a timeout");
        let port = vehicle.local_addr().expect("where it is").port();
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("ping.ytcs");
        tcsos::fs::write(
            &path,
            format!(
                "gateways:
  - type gateway_radio:
      - gateway: gateway
        address: \"127.0.0.1:{port}\"
        ground_base: \"127.0.0.1:9100\"
        moc-out: [ping.gateway]
        world-in: [ping]
vehicle:
  - type ping:
      - compute: ping
        world-out: [gateway.ping]
        moc-in: [gateway]
"
            ),
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");

        let ui = MainWindow::new().expect("a window");
        let ping_window = PingWindow::new().expect("the ping window");
        let ours = tcsprotocol::ConfigDigest([0x5A; 16]);
        let matched = Matched::for_configuration(ours);
        let (through, feed) = ping_node(&ui, &ping_window, &graph, &matched)
            .expect("it can be pinged")
            .expect("there is a ping node");
        assert_eq!(through, "gateway");
        assert!(ui.get_can_ping_node(), "the Ping node button is there");
        ui.invoke_ping_node_clicked();

        // The press -- Enter, which the window takes from the moment it
        // opens, as it does a click on Send ping.
        let press = || {
            for event in [
                slint::platform::WindowEvent::KeyPressed {
                    text: slint::platform::Key::Return.into(),
                },
                slint::platform::WindowEvent::KeyReleased {
                    text: slint::platform::Key::Return.into(),
                },
            ] {
                ping_window.window().dispatch_event(event);
            }
        };

        // Before a match: nothing goes up, and the press says why, in the
        // ping window and in the pop-up a command refused unmatched is.
        press();
        assert!(ui.get_notice_up(), "the pop-up is up");
        assert_eq!(ui.get_notice_heading().as_str(), UNMATCHED_HEADING);
        assert!(
            ping_window.get_sent().contains("was not pinged"),
            "{}",
            ping_window.get_sent()
        );
        vehicle
            .set_read_timeout(Some(tcsos::time::Duration::from_millis(200)))
            .expect("a timeout");
        let mut nothing = [0u8; 64];
        assert!(
            vehicle.recv_from(&mut nothing).is_err(),
            "a ping went up before a match"
        );
        vehicle
            .set_read_timeout(Some(tcsos::time::Duration::from_secs(2)))
            .expect("a timeout");
        ui.set_notice_up(false);

        // Matched, as a clear beacon of this configuration and a CONNECT
        // answered with it make it: a ping goes up, numbered from one, and is
        // shown.
        matched.beacon(false, Some(ours), tcsmoc::beacon::Stage::Heard, false);
        matched.connect_answered(ours, matched.before_connect());
        assert!(matched.for_commanding());
        press();
        let mut buffer = [0u8; ping::REPLY_BYTES];
        let (got, _) =
            vehicle.recv_from(&mut buffer).expect("the ping arrived");
        let sent = std::str::from_utf8(&buffer[..got])
            .expect("text")
            .to_string();
        assert_eq!(
            ping::read_message(sent.as_bytes()).expect("a ping").count,
            1
        );
        assert_eq!(ping_window.get_sent().as_str(), sent);
        assert_eq!(
            ping_window.get_received_time().as_str(),
            tcsmoc::ping::NO_PRECISE_TIME,
            "nothing has answered it"
        );

        // The answer, as the receiver hands it on, with the times filled in:
        // the window is told there is one, and shown it as its timer is.
        let had = ping::now().expect("a clock");
        let answer = ping::reply(sent.as_bytes(), had).expect("answered");
        take_answer(
            &feed,
            answer.as_bytes(),
            had + tcsos::time::Duration::from_millis(1),
        );
        assert!(feed.fresh.load(Ordering::Acquire), "the window is told");
        show_ping(
            &ping_window,
            &PingShown::of(feed.pinger.lock().expect("the pinger").exchange()),
        );
        assert_eq!(
            ping_window.get_received().as_str(),
            String::from_utf8_lossy(answer.as_bytes())
        );
        assert!(!ping_window.get_received_time().is_empty());
        assert!(
            ping_window.get_round_trip().ends_with(" ms"),
            "{}",
            ping_window.get_round_trip()
        );
        assert!(
            ping_window.get_down().starts_with("1.000000"),
            "{}",
            ping_window.get_down()
        );

        // And a configuration with nothing to ping has no button.
        let other = MainWindow::new().expect("a window");
        let other_ping = PingWindow::new().expect("a ping window");
        assert!(ping_node(&other, &other_ping, &example("beacon"), &matched)
            .expect("nothing wrong")
            .is_none());
        assert!(!other.get_can_ping_node());
    }

    /// Connect, and then a panel's Enable, reach the vehicle and say what came
    /// back.
    ///
    /// Through the window, by pressing the buttons: everything below the
    /// handlers is tested on its own, and what this adds is the wiring -- that
    /// the press reaches the handler, the handler reaches the vehicle, and
    /// what the vehicle answered lands in Last Response. That was the one part
    /// of the command half nothing could check.
    ///
    /// The vehicle is simulated on a loopback port, answering a CONNECT with
    /// the digest this window read and a STOP_NODE with success. It answers
    /// the real messages, by the same serialisation tcspecial uses, so the
    /// client is exercised rather than mocked.
    ///
    /// Not a test of its own: one test per binary may start the testing
    /// backend, and its windows belong to the thread that made them. Called
    /// from `crate::tests::every_panels_data_is_inside_the_window`.
    pub(crate) fn pressing_connect_and_enable_commands_the_vehicle() {
        use i_slint_backend_testing::ElementHandle;
        use tcsos::net::UdpSocket;
        use tcsprotocol::{
            Command, ConfigDigest, ConfigVersion, ConnectTelemetry, HostPort,
            NodeTelemetry, Telemetry,
        };

        let ours = ConfigDigest([0x5Au8; 16]);
        // This window has heard a clear beacon of its own configuration, as
        // the beacon thread would say: matched for listening, so that a
        // Connect answered with its checksum matches it for commanding.
        let matched = Matched::for_configuration(ours);
        matched.beacon(false, Some(ours), tcsmoc::beacon::Stage::Heard, false);

        // A simulated vehicle: one socket for both links, since what is being
        // tested is that a press gets an answer back and not which socket it
        // went out on. Two commands, then it stops.
        let vehicle = UdpSocket::bind("127.0.0.1:0").expect("a stub socket");
        let at = vehicle.local_addr().expect("where it is").to_string();
        // What the stub was asked to set, so the test can say the typed
        // attribute and value are what went out.
        type Setting = (String, Vec<u8>);
        let was_set: Arc<Mutex<Option<Setting>>> = Arc::new(Mutex::new(None));
        let setting = was_set.clone();
        let answering = tcsos::thread::spawn(move || {
            let mut buffer = [0u8; 65535];
            let mut seen = Vec::new();
            for _ in 0..9 {
                let (size, from) = match vehicle.recv_from(&mut buffer) {
                    Ok(got) => got,
                    Err(_) => return seen,
                };
                let command =
                    Command::read(&buffer[..size]).expect("a command");
                let seq = command.sequence();
                seen.push(command.cmd_type());
                let answer = match &command {
                    Command::Connect(_) => {
                        Telemetry::Connect(ConnectTelemetry::new(
                            seq,
                            ConfigVersion::of_this_build(),
                            // The same digest the window read: a vehicle flying
                            // the configuration this window is showing.
                            ConfigDigest([0x5Au8; 16]),
                            1,
                        ))
                    }
                    Command::StopNode(cmd) => {
                        Telemetry::StopNode(NodeTelemetry::stopped(
                            seq,
                            tcsprotocol::CommandStatus::Success,
                            cmd.node,
                        ))
                    }
                    Command::StartNode(cmd) => {
                        Telemetry::StartNode(NodeTelemetry::started(
                            seq,
                            tcsprotocol::CommandStatus::Success,
                            cmd.node,
                        ))
                    }
                    Command::SetNode(cmd) => {
                        *setting.lock().expect("the record") = Some((
                            cmd.attribute.to_string(),
                            cmd.value.to_vec(),
                        ));
                        Telemetry::SetNode(tcsprotocol::SetNodeTelemetry::new(
                            seq,
                            tcsprotocol::CommandStatus::Success,
                            cmd.node,
                        ))
                    }
                    Command::QueryNode(cmd) => {
                        Telemetry::QueryNode(
                            tcsprotocol::QueryNodeTelemetry::new(
                                seq,
                                tcsprotocol::CommandStatus::Success,
                                cmd.node,
                                // Stopped, so the panel has something to show
                                // that it could not have known without asking.
                                false,
                                tcsprotocol::NodeCounts {
                                    taken_bytes: 480,
                                    reads: 40,
                                    asks: 40,
                                    ..Default::default()
                                },
                            ),
                        )
                    }
                    other => panic!("the window sent {:?}", other.cmd_type()),
                };
                let data = answer.to_bytes();
                vehicle.send_to(&data, from).expect("an answer");
            }
            seen
        });

        let ui = MainWindow::new().expect("a window");
        let _ = Sizes::settle(&ui);

        // One panel, for a node whose id is 1, as the example's is -- and a
        // binding on it, so the popup has a field to press Set in. The
        // example states none, so the test states one, and calls the panel's
        // node the thermostat, whose setpoint the thermostat example says is
        // a kelvin: what is being checked is the press and not the file.
        let graph = example("simple-app");
        let mut links = telemetry::of(&graph).expect("its links");
        links[0].source = "thermostat".to_string();
        let mut settable = settable_of(&graph);
        settable.insert(links[0].source.clone(), vec!["setpoint".to_string()]);
        let model: Rc<VecModel<DHInfo>> =
            Rc::new(VecModel::from(panels(&graph, &links, &settable)));
        ui.set_dh_model(ModelRc::from(model.clone()));
        ui.set_ci_status(SharedString::from(DISCONNECTED_STATUS));
        ui.set_ci_address(SharedString::from(at.clone()));

        let link = Arc::new(Mutex::new(CiLink::down_commanding(
            "127.0.0.1:0",
            Commanded {
                from: HostPort {
                    address: "127.0.0.1".to_string(),
                    port: 0,
                },
                to: at
                    .parse::<tcsos::net::SocketAddr>()
                    .map(|a| HostPort {
                        address: a.ip().to_string(),
                        port: a.port(),
                    })
                    .expect("an address"),
            },
            matched.clone(),
        )));
        let agreed: Agreed = Arc::new(Mutex::new(None));
        let declined = declined_for(model.row_count());
        let asking = Asking::new(
            &ui,
            &link,
            &agreed,
            &declined,
            Some(ours),
            model.as_ref(),
        );
        // Contact made while the link was down, as the beacon thread would
        // say it: the question is owed, and nothing can ask it yet.
        asking.owed.store(true, Ordering::SeqCst);
        assert!(asking.settle(true).is_none(), "nothing asked, link down");
        assert!(asking.owed.load(Ordering::SeqCst), "and it is still owed");
        // The asking done as contact is made, as the beacon thread does it
        // but on this thread, so that what it sends is in order with the
        // presses: owed, settled, and shown.
        // The thermostat's plot, told of each setting sent.
        let plot = Arc::new(Mutex::new(
            Plot::of(&example("thermostat"), |_| true).expect("a plot"),
        ));
        let owe_and_settle = |reconnect: bool| {
            asking.owed.store(true, Ordering::SeqCst);
            if let Some(found) = asking.settle(reconnect) {
                found.show(&ui);
            }
        };
        command_buttons(
            &ui,
            &link,
            &agreed,
            Some(ours),
            &model,
            &declined,
            &asking,
            &Arc::new(example("thermostat")),
            Some(plot.clone()),
        );

        // A panel starts at Unknown: nothing has been asked.
        assert_eq!(
            model.row_data(0).expect("the panel").status.as_str(),
            UNKNOWN_STATUS
        );

        let press = |label: &str| {
            let found: Vec<ElementHandle> =
                ElementHandle::find_by_accessible_label(&ui, label).collect();
            assert_eq!(
                found.len(),
                1,
                "one {label} button, found {}",
                found.len()
            );
            found[0].invoke_accessible_default_action();
        };

        // Before anything is pressed, a node command is refused: the two ends
        // have not agreed what they read.
        press("Enable");
        assert_eq!(
            ui.get_last_response().as_str(),
            NOT_AGREED,
            "a node id must not go out before CONNECT has agreed"
        );

        // Connect, which brings the link up and sends a CONNECT.
        press("Connect");
        assert_eq!(ui.get_ci_status().as_str(), CONNECTED_STATUS);
        assert!(
            ui.get_last_response().as_str().contains("agrees"),
            "the window should say the vehicle agreed: {}",
            ui.get_last_response()
        );
        assert!(may_command_nodes(&agreed), "and remember that it did");
        // And, contact having been made before the link was up, the Connect
        // asked what the node is doing, off the window's thread: stopped,
        // which only asking could tell.
        pump_until("the owed question answered", || {
            model.row_data(0).expect("the panel").status.as_str()
                == STOPPED_STATUS
        });
        assert!(!asking.owed.load(Ordering::SeqCst), "nothing is owed now");
        assert!(
            ui.get_last_response()
                .as_str()
                .contains("thermostat: Stopped"),
            "Last Response says what was found: {}",
            ui.get_last_response()
        );
        // Asked once, a Connect asks nothing more: were it to, the simulated
        // vehicle's list below would say so.
        assert!(asking.settle(false).is_none(), "nothing more to ask");

        // And now a panel's Disable reaches the vehicle, which answers about
        // the node the panel is for.
        press("Disable");
        let said = ui.get_last_response().to_string();
        assert!(
            said.contains("STOP_NODE") && said.contains("Success"),
            "the answer should be shown: {said}"
        );
        assert!(
            said.contains("thermostat"),
            "and say which node it was about: {said}"
        );
        // The panel takes the answer, and the operator's word is kept.
        assert_eq!(
            model.row_data(0).expect("the panel").status.as_str(),
            STOPPED_STATUS
        );
        assert!(was_declined(&declined, 0), "Disable is the operator's word");

        // Contact made now asks nothing: the one node is one the operator
        // stopped. Were it asked, the simulated vehicle's list below would
        // say so.
        owe_and_settle(false);

        // And the Set button in the panel's popup, which has to be opened
        // first: a popup's contents are not built until it is shown.
        press("Configuration");

        // The popup's two fields, found by what is in them rather than by a
        // label: a LineEdit carries no accessible label, and these two are
        // told apart by the thing the test is checking -- the attribute comes
        // filled in from the binding and the value does not.
        let fields: Vec<ElementHandle> =
            ElementHandle::find_by_element_type_name(&ui, "LineEdit")
                // Not the restart target's, which starts empty too.
                .filter(|field| {
                    field
                        .accessible_label()
                        .is_none_or(|label| label != "Restart target")
                })
                .filter(|field| {
                    field.accessible_value().is_some_and(|held| {
                        held == "setpoint" || held.is_empty()
                    })
                })
                .collect();
        assert_eq!(
            fields.len(),
            2,
            "the popup should have the attribute and the value: {:?}",
            fields
                .iter()
                .map(|f| f.accessible_value().map(|v| v.to_string()))
                .collect::<Vec<_>>()
        );
        assert!(
            fields.iter().any(|field| field
                .accessible_value()
                .is_some_and(|held| held == "setpoint")),
            "one field should start with the attribute the binding names, so \
             that only the value has to be typed"
        );
        let value = fields
            .iter()
            .find(|field| {
                field.accessible_value().is_some_and(|held| held.is_empty())
            })
            .expect("the value field, which starts empty");
        value.set_accessible_value("300.0");
        press("Set");

        let said = ui.get_last_response().to_string();
        assert!(
            said.contains("SET_NODE")
                && said.contains("setpoint")
                && said.contains("300.0"),
            "the answer should be shown: {said}"
        );
        assert_eq!(
            was_set.lock().expect("the record").clone(),
            Some((
                "setpoint".to_string(),
                tcsprotocol::node::vehicle::compute::value_bytes(
                    300.0,
                    Unit::Kelvin
                )
                .expect("a temperature")
                .to_vec()
            )),
            "what was typed went out as the kelvin a setpoint is"
        );
        // And the plot draws the band about it from now: what the MOC
        // sent, whatever the vehicle made of it.
        assert_eq!(
            plot.lock().expect("the plot").setpoint_of("thermostat"),
            Some(300.0),
            "the band follows the setpoint sent"
        );

        // And Query All, which is the one control whose answer the panels
        // take something from: a node that is running and one the ground
        // stopped cannot be told apart from what arrives, which is why the
        // query exists.
        // Through the menu, which is where the Query control is: the window
        // declares a query-all callback and nothing in it invokes one.
        press("Command");
        press("Query");
        assert_eq!(
            model.row_data(0).expect("the panel").status.as_str(),
            STOPPED_STATUS,
            "the panel should say what the query answered"
        );
        let shown =
            model.row_data(0).expect("the panel").parameters.to_string();
        assert!(
            shown.contains("480 bytes in 40 reads")
                && shown.contains("40 triggers"),
            "and the counts should be in the popup: {shown}"
        );
        assert!(
            shown.contains("node id"),
            "beside what the popup said already: {shown}"
        );
        // And the popup shows the counts whole: as wide and as tall as the
        // list, where at a fixed 300 by 340 it cut the lines off at its
        // right edge and the last of them under the field below.
        ui.window().set_size(slint::LogicalSize::new(900.0, 800.0));
        ui.show().expect("shown");
        press("Configuration");
        let list =
            ElementHandle::find_by_element_id(&ui, "DHPanel::parameters-text")
                .next()
                .expect("the popup's list");
        let room = ElementHandle::find_by_element_id(
            &ui,
            "DHPanel::parameters-scroll",
        )
        .next()
        .expect("the popup's scrolling area");
        assert!(
            room.size().width >= list.size().width
                && room.size().height >= list.size().height,
            "the list is {:?} in an area {:?}",
            list.size(),
            room.size()
        );
        let _ = ui.hide();

        // Enable puts the node back: Active, and no longer declined.
        press("Enable");
        assert_eq!(
            model.row_data(0).expect("the panel").status.as_str(),
            ACTIVE_STATUS
        );
        assert!(
            !was_declined(&declined, 0),
            "Enable is the operator's word too"
        );

        // So contact made asks about it, and the panel says what the
        // spacecraft answered -- stopped, which only asking could tell.
        owe_and_settle(false);
        assert_eq!(
            model.row_data(0).expect("the panel").status.as_str(),
            STOPPED_STATUS,
            "contact made should have asked the spacecraft"
        );

        // An outage: the beacons go overdue, which ends the match for
        // commanding, and come back clear and carrying this window's
        // checksum. Contact made again sends a CONNECT unpressed, the link
        // being up and its last CONNECT having agreed, and asks once it is
        // matched again: no Disconnect and Connect.
        matched.beacon(false, Some(ours), tcsmoc::beacon::Stage::Aging, false);
        matched.beacon(false, Some(ours), tcsmoc::beacon::Stage::Heard, false);
        assert!(!matched.for_commanding(), "the outage ended the match");
        // Not where the beacons that ended it heard a start of tcspecial:
        // that is the operator's to Connect to.
        owe_and_settle(false);
        assert!(!matched.for_commanding(), "no CONNECT after a start");
        owe_and_settle(true);
        assert!(matched.for_commanding(), "matched again, unpressed");
        let said = ui.get_last_response().to_string();
        assert!(
            said.contains("agrees") && said.contains("thermostat: Stopped"),
            "Last Response says what the CONNECT and the asking found: {said}"
        );

        let sent = answering.join().expect("the simulated vehicle answered");
        assert_eq!(
            sent,
            vec![
                tcsprotocol::CommandType::Connect,
                tcsprotocol::CommandType::QueryNode,
                tcsprotocol::CommandType::StopNode,
                tcsprotocol::CommandType::SetNode,
                tcsprotocol::CommandType::QueryNode,
                tcsprotocol::CommandType::StartNode,
                tcsprotocol::CommandType::QueryNode,
                tcsprotocol::CommandType::Connect,
                tcsprotocol::CommandType::QueryNode
            ],
            "the commands the presses and contact made should have sent, and \
             no query of a node the operator had stopped"
        );
    }

    /// tcs-sim is started only for a configuration it has something to
    /// simulate.
    #[test]
    fn the_simulator_is_started_only_with_something_to_simulate() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let sim = |name: &str| {
            root.join(format!("examples/{name}/{name}-sim.yaml"))
                .to_str()
                .expect("a path")
                .to_string()
        };
        assert!(anything_simulated(
            &example("minimal"),
            Some(&sim("minimal"))
        ));
        assert!(!anything_simulated(
            &example("simple-app"),
            Some(&sim("simple-app"))
        ));

        // And a set with no simulator file beside it simulates nothing: it
        // used to be read against another set's file, which complained about
        // handlers it had never heard of.
        assert!(!anything_simulated(&example("minimal"), None));
    }

    /// The plot is given the simulated world's ambient temperature in a run
    /// that simulates, and not in a flight run, nor from a simulator file
    /// with no world or none stated.
    #[test]
    fn the_worlds_ambient_is_plotted_only_in_a_simulated_run() {
        let dir = tempfile::tempdir().expect("a directory");
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            tcsos::fs::write(&path, text).expect("written");
            path.to_str().expect("a path").to_string()
        };
        let world =
            write("world-sim.yaml", "world:\n  ambient_temp: \"288.15 K\"\n");
        assert_eq!(ambient_of(Some(&world), Mode::All), Some(288.15));
        assert_eq!(ambient_of(Some(&world), Mode::Some), Some(288.15));
        assert_eq!(ambient_of(Some(&world), Mode::None), None);
        let none = write("none-sim.yaml", "groups: []\n");
        assert_eq!(ambient_of(Some(&none), Mode::All), None);
        assert_eq!(ambient_of(None, Mode::All), None);
    }
}
