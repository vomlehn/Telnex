//! tcs-cfge: editing a TCSpecial configuration as a diagram.
//!
//! The configuration is a graph -- nodes joined by links, as
//! `tcs-cfge-design.rst` specifies -- and a graph is a thing better drawn than
//! typed. What this program is for is placing nodes, joining them, and filling
//! in what each one needs, with the file on disk kept in step as the work
//! happens.
//!
//! Three things about it were asked for and are not incidental:
//!
//! * **Nothing is told apart by colour alone.** Every node type differs from
//!   every other in at least two of outline, the line around it, border width
//!   and size;
//!   see `style.rs`, where a test fails if that stops being true. Orange is
//!   reserved for things that are wrong, and is the only colour with a meaning
//!   of its own but for the yellow of a terminal nothing is linked to; red
//!   is not used, being kept for what is safety-critical.
//! * **Every edit is written as it is made**, which is `editor.rs`, and
//!   written in a way that cannot damage the file that was there, which is
//!   `save.rs`. Saving is therefore never something a person has to remember.
//!   There is a Save button all the same -- it writes every file now, which is
//!   what retries a write that failed -- and the way out of the program writes
//!   anything the files do not have.
//! * **Undo goes back to the start of the session**, and past a crash, because
//!   the history is written down beside the document; see `journal.rs`.
//! * **It is lazy.** Every value entered has to be valid and none of them has
//!   to be entered: an editor that insisted on a complete node before it would
//!   let you move on is one that fights a person working out what they are
//!   describing. Requiring that it all be entered belongs to `tcs-verify` and
//!   the flight software, where the complaint can name the file and the line.
//!   See `document.rs`.
//!
//! A session may be given a second file, the simulator's own configuration.
//! Nothing of it is on the canvas -- it introduces no nodes and no connections
//! -- so it is edited from the menu; see `sim.rs`.

mod about;
mod clipboard;
mod document;
mod editor;
mod faithful;
mod find;
mod headless;
mod history;
mod journal;
mod nodes;
mod print;
mod read;
mod recent;
mod save;
mod settings;
/// The screenshots in the manual: an ignored test, `make
/// screenshots-tcs-cfge`.
#[cfg(test)]
mod shots;
/// What the colours look like to a reader who cannot see all of them. Used by
/// the palette's tests and by nothing at run time.
#[cfg(test)]
mod sight;
mod sim;
mod subdiagram;
mod title;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};
// How a configuration is drawn, shared with tcspecial's visual window: the
// panes, the node shapes, the routes, the colours and the settings that say
// where the panes are divided. Named here so that `crate::pane` and the rest
// read as they did while these were this program's own.
use tcs_diagram::look::ground_of;
use tcs_diagram::{look, pane, physical, route, style};

use document::{Concern, Document, Fault, Seen};
use editor::Editor;
use journal::{Edit, Link};
use pane::{
    confine, dividers_for, edges_of, is_device, pane_of, percents_for, size_of,
    Dividers, Pane, WORKING_WIDTH,
};
use style::NodeType;
use subdiagram::{Home, Qualified};
use tcsprotocol::graph::check::{Problem, Severity};
use tcsprotocol::node::chip;
use tcsprotocol::node::vehicle::compute::{
    rectangular_wave, RectangularWaveParams,
};

slint::include_modules!();

/// Refuses a value typed into a window's field with a space, a tab or a
/// line break around it, by the readers' own rule
/// (`tcsprotocol::graph::handler::untrimmed`): the editor must never write a
/// file it cannot read back. What is wrong is said in the window, and the
/// field keeps what was typed so that it can be put right; a value taken
/// clears what was said.
///
/// # Arguments
///
/// * `$weak`  - A weak handle on the window, which has `typed-trouble`.
/// * `$what`  - What the value is, as the message names it.
/// * `$value` - The value as typed.
///
/// Returns from the enclosing callback when the value is refused.
macro_rules! refuse_spaced {
    ($weak:expr, $what:expr, $value:expr) => {
        let refused =
            tcsprotocol::graph::handler::untrimmed(&$what, &$value).err();
        if let Some(window) = $weak.upgrade() {
            window
                .set_typed_trouble(refused.clone().unwrap_or_default().into());
        }
        if refused.is_some() {
            return;
        }
    };
}

/// How far one divider may be dragged, given what is already on the canvas.
///
/// Two rules, and the narrower of the two wins. No pane may be squeezed below
/// a tenth of the working pane, which is what was asked for and is in
/// `settings.rs` as the percentages that are allowed -- so a divider also
/// stops a tenth short of its neighbour. And a divider does not pass a
/// node: it stops against the right edge of the rightmost node of the pane on
/// its left and against the left edge of the leftmost node of the pane on its
/// right.
///
/// The second rule is what keeps the panes honest without moving anything. The
/// alternative was to let a divider go where it liked and shunt the nodes it
/// passed, which is a gesture that quietly rearranges a diagram -- and one
/// that would have to carry every node it moved through the history to be
/// undoable. A line that stops against a node says what it is doing while it
/// does it.
///
/// A node already on the wrong side of a divider holds nothing: it is a node a
/// file put there, it comes home when it is next dragged, and letting it pin
/// the divider would mean one such node froze the control.
///
/// # Arguments
///
/// * `document` - The configuration whose nodes the divider stops against.
/// * `dividers` - Where both dividers are now, in working-pane units.
/// * `which`    - The divider being dragged: `Pane::Devices` for the one
///                between the device and vehicle panes, anything else for
///                the one between the vehicle and gateway panes.
///
/// # Returns
///
/// The least and greatest positions the divider may take, the second never
/// below the first.
fn divider_range(
    document: &Document,
    dividers: Dividers,
    which: Pane,
) -> (i32, i32) {
    // Which panes this divider is between, and the room its neighbours keep.
    let step = WORKING_WIDTH * settings::LEAST / 100;
    let (left, right, mut low, mut high) = match which {
        // The device divider: between the device pane and the vehicle's.
        Pane::Devices => {
            (Pane::Devices, Pane::Vehicle, step, dividers.vehicle - step)
        }
        // And the vehicle divider, between the vehicle's and the gateway pane.
        _ => (
            Pane::Vehicle,
            Pane::Gateway,
            dividers.devices + step,
            WORKING_WIDTH - step,
        ),
    };

    let (_, here) = edges_of(left, dividers);
    for node in &document.nodes {
        let (width, _) = size_of(&node.node_type);
        let pane = pane_of(&node.node_type);
        let edge = node.at.0 + width as i32;
        if pane == right {
            if node.at.0 >= here {
                high = high.min(node.at.0);
            }
        } else if pane == left && edge <= here {
            low = low.max(edge);
        }
    }
    (low, high.max(low))
}

/// Where the ground station goes in a configuration that is new.
///
/// The upper right of the gateway working pane, clear of the pane's own label:
/// the gateway pane being the rightmost, the node is held off its right edge.
/// Where a node may be, at 209 millimetres across and 9 down -- see
/// `pane::NODE_STEP_MM` and the test below, which holds it there.
const GATEWAY_PLACE: (i32, i32) = (790, 34);
// Clear of the strip the panes' names are written in, as everything the
// editor places is: see `pane::NAMES`, which the test below holds this to.
const _: () = assert!(GATEWAY_PLACE.1 >= pane::NAMES.0 + pane::NAMES.1);

/// Every window currently showing part of the document.
///
/// Something selected on a page that is not one of its nodes.
#[derive(Debug, Clone, PartialEq)]
enum Picked {
    /// A line, which is selected by a right click on it.
    Link(Link),
    /// A physical component, by its name.
    Physical(String),
}

/// What is to happen once the offer to save, if one is made, is answered:
/// the editor left, the configuration closed, or another opened in its
/// place.
///
/// Carried rather than decided again when the answer comes, because the
/// answer comes from a window of its own -- Save, Save as, or leaving the
/// changes -- and each of those ends by doing what was asked before it was
/// made. See [`leave`] and [`carry_on`].
enum Next {
    /// Out of the editor: File > Exit, and the questions at startup.
    Exit,
    /// No configuration open, the window kept: File > Close.
    Close,
    /// Another configuration in this window: File > Open. Its files are
    /// already read, so that one that cannot be read is said before the one
    /// open now is let go.
    Open(Box<Editor>),
}

/// What the windows hold for somebody between presses, beside what they
/// draw: the nodes selected with the chosen one, what was copied, and what
/// is to happen once an offer to save is answered.
///
/// Apart from the rest of [`Views`] only so that it is one field to give a
/// window's views: each is empty until somebody does something.
#[derive(Default)]
struct Held {
    /// The nodes selected beside the one in `Views::chosen`, by the page's
    /// home as `chosen` is keyed, each by its own name on the page: what a
    /// press with Ctrl or Shift held, a box drawn on bare sheet, and Edit >
    /// Select all add. Empty for a page with one node selected or none.
    ///
    /// Apart from `chosen` rather than in place of it, because one node is
    /// still the one a press last went to -- the one the Delete key asks
    /// about by name, and the one a drag is of -- and everything that knows
    /// about one selected node goes on knowing about it.
    also: RefCell<BTreeMap<String, BTreeSet<String>>>,
    /// What Copy or Cut last took, kept for as long as the editor runs, so
    /// that it can be pasted into a configuration opened after it was
    /// copied. See `clipboard`.
    clipping: RefCell<Option<clipboard::Clipping>>,
    /// What is to happen once the offer to save is answered, while it is
    /// being made: see [`Next`].
    next: RefCell<Option<Next>>,
    /// The nodes the question about deleting several is about, by their
    /// page and their own names, while it is asked: see [`confirm_removal`].
    deleting: RefCell<Option<(Home, Vec<String>)>>,
}

/// Grows a window of fields to hold all it shows, every field in view and
/// each box its full width, when what it shows has grown: a window keeps the
/// size it opened at, and one sized for what it opened on would cut off a
/// node's fields when a complaint appears over them, or a component's when it
/// is made to show one with more. A window not yet shown is sized when it is.
///
/// A macro because the windows are of several types, each with its own
/// `wanted-width` and `wanted-height`, the size its markup wants.
macro_rules! fit {
    ($window:expr) => {{
        let window = $window;
        let size = window
            .window()
            .size()
            .to_logical(window.window().scale_factor());
        let wanted = slint::LogicalSize::new(
            size.width.max(window.get_wanted_width()),
            size.height.max(window.get_wanted_height()),
        );
        if window.window().is_visible() && wanted != size {
            window.window().set_size(wanted);
        }
    }};
}

/// Shows a question's window, or a notice's, whole: tall enough for what it
/// says at the width it has, wrapped lines included, so that the buttons
/// that answer it are in view. See [`fit!`], which needs it shown.
///
/// A macro for the reason `fit!` is one. It gives what `show` gives.
macro_rules! ask {
    ($window:expr) => {{
        let window = $window;
        let shown = window.show();
        if shown.is_ok() {
            fit!(window);
        }
        shown
    }};
}

/// The top diagram, and one per open subdiagram. Held so that an edit made in
/// any of them can redraw all of them -- which is the whole of keeping them in
/// step: there is one document, and after every edit every window is drawn
/// from it again. Nothing is copied between windows, so nothing can disagree.
struct Views {
    top: slint::Weak<MainWindow>,
    open: BTreeMap<String, MainWindow>,
    /// Where the two dividers between the three working panes sit, in the
    /// coordinates the file holds.
    ///
    /// One for every window, because it is one canvas divided one way: a
    /// subdiagram is a page of the same configuration, and a device is on
    /// the same side of every page of it. Shared rather than copied so that
    /// moving it in one window moves it in all of them, which is the same
    /// arrangement the document itself has.
    ///
    /// Not in the document: it is a working preference and not part of the
    /// diagram. See `settings.rs`.
    divider: Rc<std::cell::Cell<Dividers>>,
    /// And how the selection column is divided, as two lists' percentages of
    /// it: the gateway list's and the vehicle list's, the device list taking
    /// what is left. By list rather than by position, as the settings keep
    /// them.
    ///
    /// Percentages rather than pixels, because the column is as tall as the
    /// window and a share is what somebody chose -- the same distinction
    /// `settings.rs` draws for the working panes, kept in the same file.
    /// Shared between windows for the reason the dividers above are.
    lists: Rc<std::cell::Cell<(i32, i32)>>,
    /// Which node each window's panel is showing, by the window's home.
    ///
    /// Per window, because two windows looking at two subdiagrams are looking
    /// at two different nodes and a single selection would make one of them
    /// follow the other.
    chosen: Rc<RefCell<BTreeMap<String, String>>>,
    /// What each window has selected that is not a node, by the window's
    /// home: a line or a physical component. A window has a node in `chosen`
    /// or something here, never both, and whichever it has is what the
    /// Delete key takes.
    picked: Rc<RefCell<BTreeMap<String, Picked>>>,
    /// The group window, if one is open.
    ///
    /// One window and not one per group, as subdiagrams have. A subdiagram is
    /// a page, and two of them are two drawings worth seeing at once; a group
    /// is a set of attributes, and a second window would be a second copy of
    /// the same form. Choosing another group re-points this one, which is also
    /// what makes the menu behave like a menu.
    group: Option<GroupWindow>,
    /// The end of a link in somebody's hand, if any: see `Drawing::holding`.
    ///
    /// The one piece of a gesture the drawing needs to know about, because a
    /// line being dragged away by its end is drawn nowhere until the hand puts
    /// it down. Shared with the gesture's own handlers, as `chosen` is.
    drawing: Rc<RefCell<Option<Drawing>>>,
    /// The nodes whose attributes are open, by the name a link would use.
    ///
    /// One window per node and several at once, which is what they are for: a
    /// panel showing whichever node was last pressed made comparing two
    /// sensors on one bus a matter of pressing, reading, pressing and
    /// remembering. Each stays until it is closed.
    attributes: BTreeMap<String, NodeWindow>,
    /// The offer to save on the way out, while it is being made.
    ///
    /// Held so that pressing Exit twice does not stack two of them, and so
    /// that answering it can take it away again.
    leaving: Option<LeaveWindow>,
    /// The question Save as asks before it writes over files that are there
    /// already, while it is being asked.
    ///
    /// Held so that the window lives while it waits, and so that a second
    /// Save as replaces the question rather than stacking another.
    replacing: Option<ReplaceWindow>,
    /// The list of what might be wrong, while it is open.
    ///
    /// One window for both lists -- what has not been looked at and what was
    /// set aside -- pointed at either by its own `aside` flag. Held so that
    /// pressing the button twice does not stack two of them, and so that the
    /// list can be refreshed under somebody's eyes as they act on it.
    concerns: Option<ConcernsWindow>,
    /// The question a node's Delete asks, while it is being asked.
    ///
    /// Held so that pressing Delete twice does not stack two of them, and so
    /// that answering one takes it away. One at a time: it names the node it
    /// is about, and a second question about another node would leave a person
    /// answering whichever window happened to be on top.
    deleting: Option<DeleteWindow>,
    /// The warning about the errors the file opened with, while it is up:
    /// the main window, which gives it in front of its own drawing. See
    /// `warn_of_errors`.
    names: Option<slint::Weak<MainWindow>>,
    /// The window that says what went wrong, and what it last said.
    ///
    /// One window, re-pointed: two of them side by side would be two copies of
    /// one sentence. What it last said is kept so that an error is shown once
    /// -- every edit redraws every window, and a window that popped up again
    /// on each of them would be a window nobody could type past.
    alert: Option<AlertWindow>,
    alerted: Rc<RefCell<String>>,
    /// Which faults have been put in front of somebody already.
    ///
    /// By the sentence, because that is what was shown. A fault that is no
    /// longer there is forgotten, so one put right and made again is said
    /// again -- see `alert_faults`.
    faulted: Rc<RefCell<std::collections::BTreeSet<String>>>,
    /// The simulator's groups window, if it is open, and which group it is
    /// showing.
    ///
    /// The groups and not the simulated devices: a device's settings belong
    /// to a device that is already on the canvas, so they are shown in its
    /// panel under a rule. A window of its own would be a second place to look
    /// for what one node says about itself.
    sim_groups: Option<SimWindow>,
    showing_sim_group: Rc<RefCell<String>>,
    /// The physical components' window, if one is open, and which component
    /// it shows: the simulator groups' window, pointed at the world's
    /// components instead. See [`show_physical`].
    physical: Option<SimWindow>,
    showing_physical: Rc<RefCell<String>>,
    /// The physical list's share of the selection column, at its top, in per
    /// cent: kept beside `lists` and saved with it.
    physical_list: Rc<std::cell::Cell<i32>>,
    /// Whether every edit is written as it is made, as the File menu's
    /// Autosave says: kept beside the shares and saved with them.
    autosave: Rc<std::cell::Cell<bool>>,
    /// The tcspecial parameters window, if one is open.
    ///
    /// One, like the group window and for the same reason: it is a form about
    /// the configuration rather than a page of it, and a second copy would be
    /// two sets of fields writing to one set of values.
    parameters: Option<ParametersWindow>,
    /// Which group that window is showing.
    ///
    /// Shared with the window's own handlers, because a group can be renamed
    /// from inside it: a handler that had captured the name the window was
    /// made with would go on editing a group that no longer exists.
    showing: Rc<RefCell<String>>,
    /// The configuration's errors, as the errors button lists them: worked
    /// out again at every refresh, so an error put right leaves the list as
    /// it is put right. See [`errors_of`].
    errors: Rc<RefCell<Vec<Trouble>>>,
    /// What `tcs-verify` warned of, as concerns, worked out with the errors:
    /// kept so that the concerns' buttons and list, which count and index
    /// it, need not ask tcs-verify again. See [`concerns_of`].
    unfinished: Rc<RefCell<Vec<Concern>>>,
    /// The line chosen from the errors button, drawn lit until it is put
    /// right or another error is chosen.
    lit: Rc<RefCell<Option<Link>>>,
    /// The selection beyond one node, the clipboard, and what follows the
    /// offer to save: see [`Held`].
    held: Held,
}

impl Views {
    /// Says which node is drawn as chosen, and nothing else.
    ///
    /// Apart from [`Views::refresh`] because choosing a node must not rebuild
    /// the canvas. Rebuilding it replaces every element on it, including the
    /// one the pointer is pressing -- and a press is how a node is chosen, so
    /// a full redraw there destroyed the element mid-gesture and the drag that
    /// had just begun went with it. A dragged node sat exactly where it was
    /// and nothing said why.
    ///
    /// Nothing on the canvas needs rebuilding for a selection anyway: a node
    /// is drawn as chosen by comparing its name with the window's `selected`,
    /// so setting that one property is the whole of it. What a node says about
    /// itself is in a window of its own -- see [`show_node`] -- which is not
    /// touched by a press.
    ///
    /// # Arguments
    ///
    /// * `home` - The window to tell: `None` for the main window, or the
    ///            name of the group an open subdiagram window shows.
    fn chose(&self, home: &Home) {
        let key = home.clone().unwrap_or_default();
        let window = match home {
            None => self.top.upgrade(),
            Some(home) => self.open.get(home).map(|w| w.clone_strong()),
        };
        let Some(window) = window else {
            return;
        };
        let node = self.chosen.borrow().get(&key).cloned();
        window.set_selected(node.unwrap_or_default().into());
        self.mark_also(&window, &key);
        // A line's place among the lines is the picking handler's to say,
        // having it to hand; anything else selected is no line.
        let picked = self.picked.borrow().get(&key).cloned();
        if !matches!(picked, Some(Picked::Link(_))) {
            window.set_selected_link(-1);
        }
        let physical = match picked {
            Some(Picked::Physical(name)) => name,
            _ => String::new(),
        };
        window.set_selected_physical(physical.into());
    }

    /// Selects one thing on a page, or nothing, in place of whatever was
    /// selected there, and draws it so.
    ///
    /// # Arguments
    ///
    /// * `home`   - The page: `None` for the top.
    /// * `node`   - The node selected, if it is a node.
    /// * `picked` - What is selected otherwise, if anything.
    fn select(
        &self,
        home: &Home,
        node: Option<String>,
        picked: Option<Picked>,
    ) {
        let key = home.clone().unwrap_or_default();
        match node {
            Some(node) => self.chosen.borrow_mut().insert(key.clone(), node),
            None => self.chosen.borrow_mut().remove(&key),
        };
        self.held.also.borrow_mut().remove(&key);
        match picked {
            Some(picked) => self.picked.borrow_mut().insert(key, picked),
            None => self.picked.borrow_mut().remove(&key),
        };
        self.chose(home);
    }

    /// The nodes selected on a page: the chosen one first, then any others
    /// in the order of their names.
    ///
    /// # Arguments
    ///
    /// * `home` - The page: `None` for the top.
    ///
    /// # Returns
    ///
    /// Each node's own name on the page; nothing for a page with no node
    /// selected.
    fn selection(&self, home: &Home) -> Vec<String> {
        let key = home.clone().unwrap_or_default();
        let chosen = self.chosen.borrow().get(&key).cloned();
        let also = self.held.also.borrow().get(&key).cloned();
        chosen
            .into_iter()
            .chain(also.into_iter().flatten())
            .collect()
    }

    /// Selects some nodes on a page, in place of whatever was selected
    /// there or beside the nodes that were, and draws them so.
    ///
    /// # Arguments
    ///
    /// * `home`   - The page: `None` for the top.
    /// * `names`  - The nodes, each by its own name on the page; the first
    ///              becomes the chosen one where none is.
    /// * `adding` - Whether to keep the nodes selected already, as a box
    ///              drawn with Ctrl or Shift held does.
    fn gather(&self, home: &Home, names: Vec<String>, adding: bool) {
        let mut all = if adding {
            self.selection(home)
        } else {
            Vec::new()
        };
        for name in names {
            if !all.contains(&name) {
                all.push(name);
            }
        }
        let mut all = all.into_iter();
        // One thing selected on a page, and that is the nodes: a line or a
        // component selected before is selected no longer.
        self.select(home, all.next(), None);
        let rest: BTreeSet<String> = all.collect();
        if !rest.is_empty() {
            let key = home.clone().unwrap_or_default();
            self.held.also.borrow_mut().insert(key, rest);
        }
        self.chose(home);
    }

    /// Adds a node to a page's selection, or takes it out of it: a press on
    /// it with Ctrl or Shift held.
    ///
    /// The node taken out where it was the chosen one leaves another of the
    /// selection chosen in its place, so that what is still selected is
    /// still what the Delete key takes.
    ///
    /// # Arguments
    ///
    /// * `home` - The page: `None` for the top.
    /// * `name` - The node's own name on the page.
    fn toggle(&self, home: &Home, name: &str) {
        let mut all = self.selection(home);
        match all.iter().position(|one| one == name) {
            Some(at) => {
                all.remove(at);
            }
            None => all.push(name.to_string()),
        }
        self.gather(home, all, false);
    }

    /// Draws the nodes selected beside the chosen one as selected, in one
    /// window, and nothing else.
    ///
    /// By a flag for each node the window draws, in the order it draws
    /// them, so that it is one property to set and the canvas is not
    /// rebuilt: see [`Views::chose`] for why that matters.
    ///
    /// # Arguments
    ///
    /// * `window` - The page's window.
    /// * `key`    - The page, as `chosen` is keyed: empty for the top.
    fn mark_also(&self, window: &MainWindow, key: &str) {
        let also = self.held.also.borrow();
        let also = also.get(key);
        let flags: Vec<bool> = window
            .get_nodes()
            .iter()
            .map(|node| {
                also.is_some_and(|also| also.contains(node.name.as_str()))
            })
            .collect();
        window.set_also_chosen(ModelRc::from(Rc::new(VecModel::from(flags))));
        window.set_can_paste(self.held.clipping.borrow().is_some());
    }

    /// Draws in yellow each terminal of a page's nodes that tcs-verify
    /// warned has nothing linked to it and is not marked optional.
    ///
    /// From the warnings worked out at this refresh, kept in `unfinished`,
    /// rather than by asking again: tcs-verify reads the files, and once
    /// per edit is enough. A terminal marked optional is not drawn so, its
    /// being left unlinked having been decided.
    ///
    /// # Arguments
    ///
    /// * `window` - The page's window, its nodes already drawn.
    /// * `home`   - The page: `None` for the top.
    fn mark_unlinked(&self, window: &MainWindow, home: &Home) {
        let unfinished = self.unfinished.borrow();
        let nodes = window.get_nodes();
        for at in 0..nodes.row_count() {
            let Some(mut view) = nodes.row_data(at) else {
                continue;
            };
            let absolute = Qualified::of(view.name.as_str(), home).absolute();
            let mut changed = false;
            for concern in unfinished.iter() {
                let Concern::Terminal {
                    node,
                    terminal,
                    optional: false,
                } = concern
                else {
                    continue;
                };
                if *node != absolute {
                    continue;
                }
                let drawn = match terminal.as_str() {
                    "world-in" => &mut view.world_in,
                    "world-out" => &mut view.world_out,
                    "moc-in" => &mut view.moc_in,
                    "moc-out" => &mut view.moc_out,
                    _ => continue,
                };
                drawn.unlinked = true;
                changed = true;
            }
            if changed {
                nodes.set_row_data(at, view);
            }
        }
    }

    /// Says what went wrong where it cannot be missed.
    ///
    /// Once per thing that goes wrong, and that is what `alerted` is for:
    /// every edit redraws every window, so a window shown on each of them
    /// would be one nobody could type past. A trouble that is still the same
    /// trouble has already been said.
    ///
    /// The orange line in the bar stays as well, and the two are not the same
    /// thing: the line is the state -- "saved", or what is wrong with the last
    /// save -- and this is the moment it went wrong. An error nobody sees is
    /// an error that gets worse: a full device stays full while every edit
    /// after it is one more the files do not have.
    ///
    /// # Arguments
    ///
    /// * `editor` - The session whose trouble, and whose configuration's
    ///              faults, are to be said.
    fn alert(&self, editor: &Editor) {
        let said = editor.trouble().unwrap_or_default().to_string();
        if said != *self.alerted.borrow() {
            *self.alerted.borrow_mut() = said.clone();
            if !said.is_empty() {
                self.say(
                    "Something did not work.",
                    &said,
                    "The session is still open. Put the cause right and press \
                     Save, or carry on editing -- nothing has been lost.",
                );
            }
        }
        self.alert_faults(editor);
    }

    /// Says what is wrong with the configuration, the first time it is
    /// wrong.
    ///
    /// A fault is an error: two nodes of one name, two lines into one input, a
    /// value a rule refuses. The configuration will not fly with one in it, so
    /// `tcs-verify` fails and the flight software would refuse the file -- and
    /// until now the editor said it in orange on the node and nowhere else,
    /// which is a sentence inside a box forty-eight pixels tall.
    ///
    /// Once per fault, and the set of what has been said is kept so that a
    /// fault put right and made again is said again: every edit refreshes
    /// every window, and a window that came back on each of them would be one
    /// nobody could type past. The orange on the node stays, and so does the
    /// sentence in the node's own window; this is the moment it appeared.
    ///
    /// # Arguments
    ///
    /// * `editor` - The session whose configuration's faults are said.
    fn alert_faults(&self, editor: &Editor) {
        let faults: Vec<String> = editor
            .faults()
            .iter()
            .map(|fault| fault.describe())
            .collect();

        // What is new, and what has gone: a fault that is no longer there is
        // forgotten, which is what lets it be said again if it comes back.
        let mut alerted = self.faulted.borrow_mut();
        alerted.retain(|said| faults.contains(said));
        let fresh: Vec<String> = faults
            .iter()
            .filter(|said| !alerted.contains(*said))
            .cloned()
            .collect();
        if fresh.is_empty() {
            return;
        }
        for said in &fresh {
            alerted.insert(said.clone());
        }
        drop(alerted);

        // Every one, in the order the checking found them.
        let said = fresh.join("; ");

        self.say(
            "Something is wrong with the configuration.",
            &said,
            "It is drawn in orange on the node it is about, and said again in \
             that node's own window. Nothing has been lost, and the \
             configuration will not fly until it is put right.",
        );
    }

    /// Puts an alert in front of somebody: inside the main window while it
    /// is still inert at startup, and in the alert window of its own after.
    ///
    /// # Arguments
    ///
    /// * `heading` - The alert's first line, saying what kind of thing
    ///               went wrong.
    /// * `said`    - What went wrong.
    /// * `advice`  - What to do about it.
    fn say(&self, heading: &str, said: &str, advice: &str) {
        // As the editor starts, in front of the main window's drawing and
        // inside it, as the question about the file's problems is: the main
        // window is inert until it is read, and a window of its own cannot be
        // kept in front of the main one on every desktop. See `alert-up` in
        // the markup.
        if let Some(top) = self.top.upgrade().filter(|top| top.get_inert()) {
            top.set_alert_heading(heading.into());
            top.set_alert_trouble(said.into());
            top.set_alert_advice(advice.into());
            top.set_alert_up(true);
            return;
        }
        let Some(window) = &self.alert else { return };
        window.set_heading(heading.into());
        window.set_trouble(said.into());
        window.set_advice(advice.into());
        if let Err(e) = ask!(window) {
            // Nowhere to say it but the terminal, the thing that says things
            // having failed.
            eprintln!("tcs-cfge: {e}");
        }
    }

    /// Redraws the lines, and nothing else.
    ///
    /// For the moment a link's end is taken hold of: the line comes off the
    /// drawing while the hand is moving, and the nodes must not be touched.
    /// Rebuilding them would destroy the element holding the pointer, which
    /// takes the rest of the gesture with it -- the fault this window has made
    /// once already, when the same press that chose a node rebuilt the canvas
    /// under it.
    ///
    /// # Arguments
    ///
    /// * `editor` - The session whose links are drawn.
    fn relink(&self, editor: &Editor) {
        let held = self
            .drawing
            .borrow()
            .as_ref()
            .and_then(|drawing| drawing.holding.clone());
        let lit = self.lit.borrow();
        if let Some(top) = self.top.upgrade() {
            let (_, links) = views_of(
                editor,
                &None,
                self.divider.get(),
                held.as_ref(),
                lit.as_ref(),
            );
            top.set_links(ModelRc::from(Rc::new(VecModel::from(links))));
            top.set_selected_link(picked_index(
                editor.document(),
                &None,
                held.as_ref(),
                self.picked.borrow().get(""),
            ));
        }
        for (name, window) in &self.open {
            let home = Some(name.clone());
            let (_, links) = views_of(
                editor,
                &home,
                self.divider.get(),
                held.as_ref(),
                lit.as_ref(),
            );
            window.set_links(ModelRc::from(Rc::new(VecModel::from(links))));
            window.set_selected_link(picked_index(
                editor.document(),
                &home,
                held.as_ref(),
                self.picked.borrow().get(name),
            ));
        }
    }

    /// Draws every window from the document as it now is, and alerts on
    /// whatever has newly gone wrong.
    ///
    /// # Arguments
    ///
    /// * `editor` - The session whose document is drawn.
    fn refresh(&self, editor: &Editor) {
        self.alert(editor);
        // The errors as they now are, for the button; and the line chosen
        // from it is put out once it is put right.
        let (errors, unfinished) = errors_of(editor);
        *self.unfinished.borrow_mut() = unfinished;
        // The list of concerns, if it is open, as the concerns now are: a
        // concern that stops applying leaves it by itself, and one an edit,
        // an undo or a redo raises joins it, as an error does the errors'
        // menu. Whichever of the two lists it is showing.
        if let Some(window) = self.concerns.as_ref() {
            list_concerns(editor, self, window.get_aside());
        }
        {
            let mut lit = self.lit.borrow_mut();
            let still = |line: &Link| {
                errors.iter().any(|trouble| {
                    matches!(&trouble.fix,
                        Fix::Line(wrong) if wrong.same_connection(line))
                })
            };
            if lit.as_ref().is_some_and(|line| !still(line)) {
                *lit = None;
            }
        }
        let error_rows: Vec<slint::SharedString> = errors
            .iter()
            .map(|trouble| trouble.label().into())
            .collect();
        *self.errors.borrow_mut() = errors;
        let lit = self.lit.borrow();
        let chosen = self.chosen.borrow();
        let picked = self.picked.borrow();
        let divider = self.divider.get();
        let lists = self.lists.get();
        // The link whose end is in somebody's hand, which is drawn nowhere:
        // a line that stayed put while its end was being dragged away would
        // be a line saying the gesture had not started.
        let held = self
            .drawing
            .borrow()
            .as_ref()
            .and_then(|drawing| drawing.holding.clone());
        if let Some(window) = &self.physical {
            put_physical(window, editor, &self.showing_physical.borrow());
        }
        if let Some(window) = &self.group {
            put_group(window, editor, &self.showing.borrow());
        }
        if let Some(window) = &self.parameters {
            put_parameters(window, editor);
        }
        if let Some(window) = &self.sim_groups {
            put_sim_groups(window, editor, &self.showing_sim_group.borrow());
        }
        // Every node whose attributes are open. A node that has since been
        // removed shows itself as empty rather than vanishing: a window that
        // disappeared would leave somebody wondering what they had pressed.
        for (node, window) in &self.attributes {
            put_node(window, editor, node);
        }
        if let Some(top) = self.top.upgrade() {
            // Again after every edit, because Save as changes the file.
            top.set_path(editor.files().0.display().to_string().into());
            put(
                &top,
                editor,
                &None,
                (chosen.get("").map(|s| s.as_str()), picked.get("")),
                divider,
                lists,
                (held.as_ref(), lit.as_ref()),
            );
            self.mark_also(&top, "");
            self.mark_unlinked(&top, &None);
            top.set_closed(!editor.is_open());
        }
        for (name, window) in &self.open {
            window.set_path(editor.files().0.display().to_string().into());
            put(
                window,
                editor,
                &Some(name.clone()),
                (chosen.get(name).map(|s| s.as_str()), picked.get(name)),
                divider,
                lists,
                (held.as_ref(), lit.as_ref()),
            );
            self.mark_also(window, name);
            self.mark_unlinked(window, &Some(name.clone()));
        }
        // The same list in every window, each of which has the button; and
        // what might be wrong, counted on the two buttons beside it, the list
        // itself being a window. See `concerns_of`.
        let error_rows = ModelRc::from(Rc::new(VecModel::from(error_rows)));
        let (raised, aside) = concerns_of(editor, self);
        for window in self.top.upgrade().iter().chain(self.open.values()) {
            window.set_error_rows(error_rows.clone());
            window.set_concern_count(raised.len() as i32);
            window.set_aside_count(aside.len() as i32);
        }
        // How the selection column is shared, in every window alike.
        let physical_list = self.physical_list.get();
        for window in self.top.upgrade().iter().chain(self.open.values()) {
            window.set_physical_list_percent(physical_list);
        }
    }
}

/// Whether this session was started with `--read-only`: see `main`.
///
/// Once, at startup, and then only read: a session is one or the other for
/// as long as it runs. Unset is a session that may edit, which is what every
/// test and every window made outside `main` is.
static READ_ONLY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Whether this session may change nothing.
fn read_only() -> bool {
    READ_ONLY.get().copied().unwrap_or(false)
}

/// Tell a window whether this session may change anything, which is what
/// greys the controls that would: see `Session` in the markup; and draw it
/// in the person's theme. Every window is told as it is made, a global being
/// one per window rather than one per program.
///
/// The theme is the one `main` read from the person's settings; a window
/// made before they are read, or with none read -- a test's, or the one
/// Print draws its pages in -- is light, as paper is.
macro_rules! session {
    ($window:expr) => {{
        $window.global::<Session>().set_read_only(read_only());
        tcs_ui::themed!($window);
    }};
}

/// Put into a window the things that never change while it is open.
///
/// The two selection panes, and how wide the working pane is. Apart from
/// [`put`] because nothing here depends on the document or on what anybody has
/// moved: a refresh after every edit would rebuild two models that cannot have
/// changed. Where the divider is does change, so that is in `put`.
macro_rules! furnish {
    ($window:expr, $described:expr) => {{
        let window = $window;
        let described = $described;
        window.set_gateway_palette(palette_of(Pane::Gateway, described));
        window.set_vehicle_palette(palette_of(Pane::Vehicle, described));
        window.set_device_palette(palette_of(Pane::Devices, described));
        window.set_working_width(WORKING_WIDTH as f32);
        // How long the sheet is: one length for all three panes, which is what
        // makes them scroll together. See pane::WORKING_HEIGHT.
        window.set_working_height(pane::WORKING_HEIGHT as f32);
        // What each pane is painted. Here with the palette rather than in the
        // markup, because which ground belongs to which pane is a rule with
        // tests on it: see style::ground_of.
        window.set_gateway_ground(colour(&ground_of(style::Ground::Gateway)));
        window.set_vehicle_ground(colour(&ground_of(style::Ground::Vehicle)));
        window.set_device_ground(colour(&ground_of(style::Ground::Devices)));
    }};
}

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    /// The files named, in the order given: the configuration, and the
    /// simulator's file after it. None for a window with nothing open.
    files: Vec<String>,
    /// Whether the session may change nothing: `-r`, `--read-only` or
    /// `--readonly`.
    read_only: bool,
    /// Whether the usage was asked for instead of a session: `-h` or
    /// `--help`.
    help: bool,
    /// The PDF to print the configuration to instead of opening a window on
    /// it: `--print <file>`. See [`print_to`].
    print: Option<String>,
    /// Whether that print is left as it is where it was printed from the
    /// files as they are now: `--if-changed`.
    if_changed: bool,
    /// Whether the simulator file's world may use the experimental and
    /// provisional parts of the physical model: `--provisional-physical`.
    /// See `tcsprotocol::node::physical::provisional`.
    provisional: bool,
}

/// Reads the command line: the files it names, in order, whether the session
/// is to be read-only, and whether the usage was asked for instead.
///
/// The flags wherever they are, in any of their spellings. Any other word
/// starting with a dash is refused rather than taken for a file name: a
/// mistyped flag would otherwise be a configuration created under that name.
/// More than two files is refused too, there being nothing for a third to be.
///
/// # Arguments
///
/// * `words` - The command line's words, without the program's name.
///
/// # Returns
///
/// What the words ask for.
///
/// # Errors
///
/// A sentence saying what is wrong, for a word that starts with a dash and
/// is not a flag (a lone `-` is a file name), or for more than two files.
fn command_line(words: impl Iterator<Item = String>) -> Result<Asked, String> {
    let mut files = Vec::new();
    let mut read_only = false;
    let mut help = false;
    let mut print = None;
    let mut if_changed = false;
    let mut provisional = false;
    let mut words = words;
    while let Some(word) = words.next() {
        match word.as_str() {
            "-r" | "--read-only" | "--readonly" => read_only = true,
            "-h" | "--help" => help = true,
            "--if-changed" => if_changed = true,
            tcsprotocol::node::physical::provisional::FLAG => {
                provisional = true
            }
            // The PDF's name follows, and is never a flag: a name forgotten
            // would otherwise take the configuration's place, and the
            // configuration would be written over by its picture.
            "--print" => match words.next() {
                Some(pdf) if !pdf.starts_with('-') && pdf.ends_with(".pdf") => {
                    print = Some(pdf)
                }
                _ => {
                    return Err("--print is followed by the PDF to write, \
                                whose name ends in \".pdf\""
                        .to_string());
                }
            },
            flag if flag.starts_with('-') && flag != "-" => {
                return Err(format!("there is no option {flag:?}"));
            }
            _ => files.push(word),
        }
    }
    if files.len() > 2 {
        return Err(format!(
            "{} files were named, and tcs-cfge takes a configuration and a \
             simulator file",
            files.len()
        ));
    }
    if if_changed && print.is_none() {
        return Err("--if-changed is said of a print, and goes with --print"
            .to_string());
    }
    Ok(Asked {
        files,
        read_only,
        help,
        print,
        if_changed,
        provisional,
    })
}

/// What is said when the command line is not one tcs-cfge takes, and by
/// `--help`.
const USAGE: &str = "usage: tcs-cfge [-h | --help] [-r | --read-only] \
     [--provisional-physical] [--print <PDF file> [--if-changed]] \
     [<configuration file> [<simulator file>]]";

/// Says what the command line takes, on standard output: `--help`.
fn print_help() {
    println!("tcs-cfge: {USAGE}");
    println!(
        "tcs-cfge: with no file named, the window opens with nothing in it, \
         and File > Open chooses a configuration"
    );
    println!(
        "tcs-cfge: a configuration named need not exist yet; with Autosave \
         on, as it is unless turned off, it is written as edits are made"
    );
    println!(
        "tcs-cfge: while it is edited, a history of the edits is kept in the \
         state directory, $XDG_STATE_HOME/tcs-cfge or \
         ~/.local/state/tcs-cfge, so that a crash loses nothing; leaving \
         tcs-cfge deletes it"
    );
    println!(
        "tcs-cfge: a second file is the simulator's own configuration -- how \
         fast a simulated device sends and what it does wrong -- and is \
         edited from the menu. It is written as YAML, so its name has to end \
         in \".yaml\""
    );
    println!(
        "tcs-cfge: -r, --read-only or --readonly opens the files to look at: \
         nothing in them can be changed and nothing is written"
    );
    println!(
        "tcs-cfge: --print <PDF file> opens no window: it writes every page of \
         the configuration -- the top page and each subdiagram's -- to the \
         PDF, as File > Print does, and writes nothing else; with \
         --if-changed, a PDF printed from the files as they are now is left \
         as it is"
    );
}

/// Runs the editor: reads the command line and the files it names, opens
/// and wires the windows, runs the event loop, and on the way out writes
/// anything the files do not have and removes the session's history.
///
/// A command line tcs-cfge does not take says why on standard error and
/// exits with status 2. No configuration named opens the window with none
/// open, for File > Open to choose one.
///
/// # Returns
///
/// `Ok` once the event loop has ended.
///
/// # Errors
///
/// The toolkit's error when the main window cannot be made or shown, or the
/// event loop cannot run.
fn main() -> Result<(), slint::PlatformError> {
    // The flags, wherever they are, and the files in the order given. One
    // flag: `-r`, `--read-only` or `--readonly`, a session that shows a
    // configuration and changes nothing -- see `Editor::set_read_only` and
    // `command_line`.
    let asked = match command_line(std::env::args().skip(1)) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("tcs-cfge: {why}");
            eprintln!("tcs-cfge: {USAGE}");
            std::process::exit(2);
        }
    };
    if asked.help {
        print_help();
        return Ok(());
    }
    if asked.provisional {
        tcsprotocol::node::physical::provisional::allow();
    }
    if let Some(pdf) = &asked.print {
        match print_to(
            std::path::Path::new(pdf),
            &asked.files,
            asked.if_changed,
        ) {
            Ok(Some(count)) => {
                let pages = if count == 1 { "page" } else { "pages" };
                eprintln!("tcs-cfge: printed {pdf}: {count} {pages}");
                return Ok(());
            }
            Ok(None) => {
                eprintln!("tcs-cfge: {pdf} is up to date");
                return Ok(());
            }
            Err(why) => {
                eprintln!("tcs-cfge: {why}");
                std::process::exit(1);
            }
        }
    }
    // The person's window settings, before any window is opened, so that a
    // mistake in them is told before a window appears in a theme nobody
    // chose. After Print, which draws on paper and so is always light, and
    // has no need of them: see `session!`.
    tcs_ui::settings::load_or_exit("tcs-cfge");
    let _ = READ_ONLY.set(asked.read_only);
    let mut files = asked.files.into_iter();

    // The configuration, where one was named. Without one the editor opens
    // with nothing in it, for File > Open to choose one: see
    // `Editor::closed`.
    let path = files.next();
    // The simulator's configuration, where one was named. A second argument
    // and not a name derived from the first: the shipped sets call it after
    // the configuration with `sim` on the end, and nothing requires that.
    //
    // Refused here rather than reported in the window when the name is not a
    // YAML one: it is the command line that is wrong, the window would be
    // showing a session with half of what was asked for, and the remedy is to
    // type the name again. See `sim::must_be_yaml`.
    let simulator = files.next();
    if let Some(simulator) = &simulator {
        if let Err(why) = sim::must_be_yaml(std::path::Path::new(simulator)) {
            eprintln!("tcs-cfge: {why}");
            std::process::exit(2);
        }
    }

    // How the canvas was divided when the editor was last used, which is a
    // preference and not part of the configuration: see settings.rs. Reading
    // it is also what makes the directory, so it exists from the first run
    // whether or not anything has been saved into it.
    //
    // Before the configuration, because where the dividers are decides which
    // pane each node belongs in, and a node the file draws in the wrong one is
    // brought into its own as the file is read.
    let settings = settings::load();
    let divider = Rc::new(std::cell::Cell::new(Dividers {
        physical: pane::physical_width(settings.physical_percent),
        ..dividers_for(settings.gateway_percent, settings.vehicle_percent)
    }));
    // And how the selection column was divided, which is the same preference
    // the other way: see `Views::lists`.
    let lists = Rc::new(std::cell::Cell::new((
        settings.list_gateway_percent,
        settings.list_vehicle_percent,
    )));

    // The histories of sessions nobody is coming back to: a week old, or whose
    // configuration is no longer there. Once, at startup, before anything is
    // opened -- see `crate::history::prune`.
    //
    // Not in a read-only session, which deletes nothing: the histories are
    // other sessions' business.
    if !read_only() {
        let gone = history::prune(std::time::SystemTime::now());
        if gone > 0 {
            eprintln!("tcs-cfge: {gone} old session histories were removed");
        }
    }

    // The configuration: see Editor::open.
    //
    // A file that is there and cannot be opened ends the editor, saying why:
    // a session on it would write over it at the first edit with what had
    // been drawn in an empty window. A file not there yet is begun.
    let refused = |why: String| -> ! {
        eprintln!("tcs-cfge: {why}");
        std::process::exit(1);
    };
    let editor = match &path {
        Some(path) => Editor::open(std::path::Path::new(path), divider.get())
            .unwrap_or_else(|why| refused(why)),
        None => Editor::closed(),
    };
    let editor = Rc::new(RefCell::new(editor));
    if path.is_some() {
        // Before anything can be edited -- the seeding below included, which
        // is an edit like any other and so is not made.
        editor.borrow_mut().set_read_only(read_only());
        editor.borrow_mut().set_autosave(settings.autosave);
        if let Some(simulator) = &simulator {
            editor
                .borrow_mut()
                .open_simulator(std::path::Path::new(simulator))
                .unwrap_or_else(|why| refused(why));
        }
        // The undo history, and whatever a session that stopped badly had
        // not written, once every file is open, the history being of them
        // all: see `Editor::recover`. Before the seeding, which would be an
        // edit on top of a document the history does not yet describe.
        editor.borrow_mut().recover();
        seed(&mut editor.borrow_mut());
    }

    let (ui, _views) = open_main(&editor, &settings, divider, lists)?;
    let outcome = slint::run_event_loop();
    let _ = ui.hide();

    // On the way out, anything the files do not have.
    //
    // With Autosave on there is normally nothing: every edit is written as it
    // is made, so the configuration on disk is already the configuration in
    // the window. What this catches then is the session where a write failed
    // -- a full device, a directory made read-only -- and was then put right
    // without another edit being made. With it off, it is every edit since
    // the last Save, which the way out writes too. Leaving a session's work
    // in a process that is ending is the one way this editor could lose
    // anything, so it is worth one more try and one plain sentence either
    // way -- unless the offer to save was answered "Leave without saving",
    // which lets the unsaved edits go first, leaving nothing to write.
    let mut kept = false;
    if editor.borrow().unsaved() {
        // Named as it is now, which Save as may have changed.
        let path = editor.borrow().files().0.display().to_string();
        editor.borrow_mut().save();
        match editor.borrow().trouble() {
            None => eprintln!("tcs-cfge: saved {path} on the way out"),
            Some(why) => {
                // The one case where the history is the only copy of a
                // session's work, so it is the one case where it is kept:
                // this exit is tidy as a gesture and not as an outcome.
                kept = true;
                eprintln!(
                    "tcs-cfge: {path} could not be saved: {why}\n\
                     tcs-cfge: the work of this session is in {}",
                    editor
                        .borrow()
                        .journal_path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| {
                            "no history, there being nowhere to \
                                             keep one"
                                .to_string()
                        })
                );
            }
        }
    }

    // And the history goes, this being an exit that was asked for.
    //
    // What is kept is the history of a session that ended *badly* -- a crash,
    // a kill, a machine that went down -- because that is the undo somebody
    // will want when they come back. A session that ended tidily has no
    // further use for its own, and a directory that only ever grows is a
    // directory somebody has to tidy. See `crate::history`.
    if !kept {
        editor.borrow().forget_history();
    }

    outcome
}

/// How large the window `--print` draws its pages in, in pixels: the
/// larger, the fewer the steps across a page. See [`print_to`].
const PRINT_WINDOW: (u32, u32) = (2400, 1600);

/// Prints a configuration to a PDF, with no window on a screen:
/// `--print`.
///
/// Every page, the top page and each subdiagram's, as File > Print prints
/// them, drawn by Slint's software renderer in a window in memory. The
/// files are read and nothing is written but the PDF: the session is
/// read-only, keeps no history and reads no settings, the panes being
/// divided as they are until somebody moves them, so that a print is the
/// same whoever makes it.
///
/// # Arguments
///
/// The PDF records a digest of the files it was printed from: see
/// `print::sources_digest`. Asked to print only if they have changed, a PDF
/// that recorded the digest they have now is left as it is.
///
/// # Arguments
///
/// * `out`        - The PDF to write.
/// * `files`      - The configuration, and the simulator's file or nothing.
/// * `if_changed` - Whether to leave a PDF printed from the files as they
///                  are now as it is.
///
/// # Returns
///
/// How many pages were printed; none where the PDF was left as it was.
///
/// # Errors
///
/// A sentence saying what is wrong: no configuration named, or one that is
/// not there or cannot be read, a window that cannot be made or drawn, or
/// a PDF that cannot be written.
fn print_to(
    out: &std::path::Path,
    files: &[String],
    if_changed: bool,
) -> Result<Option<usize>, String> {
    let Some(path) = files.first().map(std::path::Path::new) else {
        return Err("--print needs the configuration to print".to_string());
    };
    if !tcsos::fs::path_exists(path) {
        return Err(format!(
            "{} is not there, so there is nothing to print",
            path.display()
        ));
    }
    slint::platform::set_platform(Box::new(headless::Headless))
        .map_err(|e| format!("no window can be made to print in: {e}"))?;
    let _ = READ_ONLY.set(true);
    let settings = settings::Settings::default();
    let dividers = Dividers {
        physical: pane::physical_width(settings.physical_percent),
        ..dividers_for(settings.gateway_percent, settings.vehicle_percent)
    };
    let lists = (settings.list_gateway_percent, settings.list_vehicle_percent);

    let mut editor = Editor::open(path, dividers)?;
    editor.set_read_only(true);
    if let Some(simulator) = files.get(1).map(std::path::Path::new) {
        sim::must_be_yaml(simulator)?;
        editor.open_simulator(simulator)?;
    }
    let sources = print::sources_digest(editor.document(), path)?;
    if if_changed {
        let printed = std::fs::read(out).ok();
        let recorded = printed.as_deref().and_then(print::recorded_sources);
        if recorded.as_deref() == Some(sources.as_str()) {
            return Ok(None);
        }
    }

    let ui = MainWindow::new().map_err(|e| e.to_string())?;
    session!(&ui);
    furnish!(&ui, descriptions());
    ui.set_physical_palette(physical_palette());
    ui.set_physical_ground(colour(&ground_of(style::Ground::Physical)));
    ui.set_physical_list_percent(settings.list_physical_percent);
    ui.show().map_err(|e| e.to_string())?;
    let draw = |window: &MainWindow| {
        headless::drawn(window.window(), PRINT_WINDOW);
    };
    draw(&ui);

    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let pages = print::pages_of(editor.document(), &file);
    let printed = print::made_now(
        &ui,
        &pages,
        &|window: &MainWindow, home: &Home| {
            show_page(window, &editor, home, dividers, lists)
        },
        &|_: &MainWindow| {},
        &draw,
    )?;
    if printed.is_empty() {
        return Err(format!(
            "{} has nothing drawn in it to print",
            path.display()
        ));
    }
    std::fs::write(out, print::pdf_of(&printed, &file, Some(&sources)))
        .map_err(|why| format!("{} cannot be written: {why}", out.display()))?;
    Ok(Some(printed.len()))
}

/// Makes, fills, wires and shows the main window on a session's editor, and
/// raises whatever the files arrived with in front of it.
///
/// The whole of what `main` does between reading the files and running the
/// event loop, apart from it so that the screenshots in the manual are taken
/// of a window opened the way a person's is: see `shots`.
///
/// # Arguments
///
/// * `editor`   - The session's editor, its files read and seeded.
/// * `settings` - The preferences read as the editor started.
/// * `divider`  - Where the working panes are divided, shared by every
///                window.
/// * `lists`    - How the selection column is divided, shared likewise.
///
/// # Returns
///
/// The main window, shown, and the windows the session keeps.
///
/// # Errors
///
/// The toolkit's error when the main window cannot be made or shown.
fn open_main(
    editor: &Rc<RefCell<Editor>>,
    settings: &settings::Settings,
    divider: Rc<std::cell::Cell<Dividers>>,
    lists: Rc<std::cell::Cell<(i32, i32)>>,
) -> Result<(MainWindow, Rc<RefCell<Views>>), slint::PlatformError> {
    let ui = MainWindow::new()?;
    session!(&ui);
    furnish!(&ui, descriptions());
    // The physical list and its pane's tint, which only the main window has:
    // see `physical_palette`.
    ui.set_physical_palette(physical_palette());
    ui.set_physical_ground(colour(&ground_of(style::Ground::Physical)));
    ui.set_physical_list_percent(settings.list_physical_percent);
    ui.on_titled(|base, path, width| title::titled(&base, &path, width).into());

    let views = Rc::new(RefCell::new(Views {
        top: ui.as_weak(),
        open: BTreeMap::new(),
        chosen: Rc::new(RefCell::new(BTreeMap::new())),
        picked: Rc::new(RefCell::new(BTreeMap::new())),
        drawing: Rc::new(RefCell::new(None)),
        divider,
        lists,
        group: None,
        parameters: None,
        attributes: BTreeMap::new(),
        leaving: None,
        replacing: None,
        concerns: None,
        deleting: None,
        names: None,
        alert: None,
        alerted: Rc::new(RefCell::new(String::new())),
        faulted: Rc::new(RefCell::new(Default::default())),
        sim_groups: None,
        showing_sim_group: Rc::new(RefCell::new(String::new())),
        physical: None,
        showing_physical: Rc::new(RefCell::new(String::new())),
        physical_list: Rc::new(std::cell::Cell::new(
            settings.list_physical_percent,
        )),
        autosave: Rc::new(std::cell::Cell::new(settings.autosave)),
        showing: Rc::new(RefCell::new(String::new())),
        errors: Rc::new(RefCell::new(Vec::new())),
        lit: Rc::new(RefCell::new(None)),
        unfinished: Rc::new(RefCell::new(Vec::new())),
        held: Held::default(),
    }));
    alerting(&views);
    // Which node the panel is showing, per window.
    //
    // Deliberately not in the document: what somebody is looking at is not
    // something the vehicle flies, and an edit for it would make choosing a
    // node undoable, which is not what undo is for.
    let chosen: Rc<RefCell<BTreeMap<String, String>>> =
        Rc::new(RefCell::new(BTreeMap::new()));

    // Which node a link is being drawn from, while the gesture is running.
    // Nothing is recorded until it finishes on another node, so a drag that
    // ends nowhere leaves no trace.
    let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));

    // What the file arrived with is counted as said before anything is drawn,
    // so that the alert leaves it to the warning about it: see
    // `warn_of_errors`, below. Drawing is what raises the alert, and the
    // first drawing is the next line.
    closing(&ui, &views);

    // The main window first, so that whatever came up as the editor started
    // is read over a drawing rather than instead of one. Nothing is painted
    // until the event loop runs, which is after all of this, so it is shown
    // before it is filled and is never seen empty.
    //
    // It takes no presses while any of that is up, and is inert from the
    // start, until what came up is known: an alert said while it is inert is
    // said in front of its drawing, inside it, which is what `Views::say`
    // asks it. See `inert` in the markup, set again below.
    ui.set_inert(true);
    ui.show()?;

    settled(editor, &views);
    views.borrow().refresh(&editor.borrow());

    views.borrow_mut().chosen = chosen.clone();
    // The same half-drawn gesture the handlers hold, so the canvas can leave
    // the line being dragged off the drawing: see Views::drawing.
    views.borrow_mut().drawing = drawing.clone();
    wire(&ui, editor, &views, &drawing, &chosen, &None);
    wire_physical(&ui, editor, &views, &None);
    remembered(editor, &views);

    // And the warning about whatever is wrong with the file as it arrived,
    // in front of the window that is already up: see `warn_of_errors`.
    //
    // The alert is told to keep quiet about those first, so that a file with
    // errors does not open with two windows about them. What the alert is for
    // after this is what goes wrong *while somebody works*: a fault they
    // introduced, which is news, where the state the file arrived in is what
    // the warning says.
    //
    // Before it, where the configuration is kept in both spellings and the
    // two differ, the question about that, which asks for the warning once
    // it is answered: see `warn_of_spellings`.
    warn_of_spellings(editor, &views);

    // And the main window takes no presses while any of that is still being
    // read: the question about the file's problems, the alert about a file
    // that could not be read. The drawing is there to be looked at -- it is
    // what the question is about -- and nothing in it can be edited behind a
    // window asking about the state the file arrived in. Each of those
    // windows gives the presses back as it goes: see `listen_when_read`.
    let waiting = startup_waiting(&views, None);
    ui.set_inert(waiting);
    // And those windows in front of it for as long as it waits for them,
    // whatever the window manager would have done with a window shown after
    // another: see `on_top`.
    on_top(&views, waiting);
    Ok((ui, views))
}

/// Wire a window's callbacks to the one editor.
///
/// `home` is the subdiagram the window is editing, so a node placed in it goes
/// into that subdiagram's file. Every page's window is the same window, so
/// every page is wired the same way and can be edited in the same ways; what
/// differs is only the home it passes.
///
/// # Arguments
///
/// * `window`  - The window.
/// * `editor`  - The one editor every window edits.
/// * `views`   - The windows, redrawn after each edit.
/// * `drawing` - The link being drawn, while that gesture runs.
/// * `chosen`  - Which node each window shows as chosen, by the group it
///               shows (`""` for the main window).
/// * `home`    - The page the window shows: `None` for the top.
#[allow(clippy::too_many_arguments)]
fn wire(
    window: &MainWindow,
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    drawing: &Rc<RefCell<Option<Drawing>>>,
    chosen: &Rc<RefCell<BTreeMap<String, String>>>,
    home: &Home,
) {
    {
        // Opening a subdiagram, from its box's menu or its mark.
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let chosen = chosen.clone();
        window.on_open_subdiagram(move |name| {
            open_page(&editor, &views, &drawing, &chosen, &name);
        });
    }
    {
        // An error chosen from the errors button's menu.
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let chosen = chosen.clone();
        window.on_error_chosen(move |which| {
            go_to_error(&editor, &views, &drawing, &chosen, which as usize);
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        window.on_undo_clicked(move || {
            editor.borrow_mut().undo();
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        window.on_redo_clicked(move || {
            editor.borrow_mut().redo();
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        // A weak handle to the window the press came from: the
        // placement depends on what that window is showing, and
        // scrolling it afterwards is half of what placing a node
        // means. Weak because the closure outlives nothing and the
        // window owns the closure.
        let window_for_place = window.as_weak();
        window.on_place_node(move |called, node_type, sets| {
            // What the window is showing, which is what decides where
            // a new node goes: as high as it fits *in view*. The
            // window is asked rather than told, because the person
            // scrolling is the one who moved it.
            let visible = (
                (-window_for_place
                    .upgrade()
                    .map(|w| w.get_canvas_offset())
                    .unwrap_or(0.0))
                .round() as i32,
                window_for_place
                    .upgrade()
                    .map(|w| w.get_canvas_view_height())
                    .unwrap_or(0.0)
                    .round() as i32,
            );
            let at = next_place(
                editor.borrow().document(),
                &home,
                &node_type,
                views.borrow().divider.get(),
                visible,
            );
            add_node(&editor, &home, &called, &node_type, &sets, at);
            views.borrow().refresh(&editor.borrow());
            // And the sheet is scrolled so the new node is at the top
            // of the view. It was placed where it fits, which may be
            // above or below what the window was showing; a node
            // placed out of sight is a press that did nothing as far
            // as the person who made it can tell.
            if let Some(window) = window_for_place.upgrade() {
                window.set_canvas_offset(-(at.1 as f32));
            }
        });
    }
    {
        // An entry carried out of a list and let go on the sheet: the node
        // goes where it was let go, on the grid and inside its own pane, as
        // one dragged there would. Let go in another type's pane, it stops
        // at its own pane's edge rather than being refused, as a drag does,
        // so that the gesture always places something where it can be seen.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_drop_node(move |called, node_type, sets, x, y| {
            let dividers = views.borrow().divider.get();
            let at = confine(
                &node_type,
                dividers,
                snap((
                    x.round() as i32 - sheet_left(dividers, &home),
                    y.round() as i32,
                )),
            );
            add_node(&editor, &home, &called, &node_type, &sets, at);
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        // A second handle, for the click that opens a window: the
        // borrow taken to read the document has to be dropped before
        // the window's own handlers can run.
        let editor_for_click = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_node_moved(move |name, dx, dy| {
            {
                let mut editor = editor.borrow_mut();
                let absolute = Qualified::of(&name, &home).absolute();
                // Where it was, from the document rather than from the
                // window: the window has been drawing it offset by the
                // drag, and the edit has to be relative to the
                // document.
                let (was, node_type) = match editor.document().node(&absolute) {
                    Some(node) => (node.at, node.node_type.clone()),
                    None => return,
                };
                // Brought back inside its own pane: a device dragged
                // left stops at the divider rather than crossing it.
                // The drag is clamped rather than refused, so pushing
                // a node at the edge moves it along the edge instead
                // of doing nothing.
                let now = confine(
                    &node_type,
                    views.borrow().divider.get(),
                    snap((
                        was.0 + dx.round() as i32,
                        was.1 + dy.round() as i32,
                    )),
                );
                // A press that moved nothing is a click, and a click
                // on a node is a request to see what it says. Told
                // apart by the distance and not by the time: a gesture
                // that means one thing or another depending on how
                // long it took is a gesture that does the wrong one
                // under pressure.
                //
                // The *gesture* and not the position it works out to.
                // Those are different questions, and asking the second
                // one lost a node's first click: a node whose position
                // is not on the grid, or is outside the pane its type
                // belongs to -- a file somebody hand-edited, a
                // configuration from a build that drew the panes
                // differently -- resolves to somewhere other than
                // where it is, so `now != was` and a click on it was
                // read as a drag. It moved instead of opening, and the
                // second click opened it.
                if dx.round() as i32 == 0 && dy.round() as i32 == 0 {
                    drop(editor);
                    show_node(&editor_for_click, &views, &absolute);
                    return;
                }
                // A drag that ends where it started: no edit, and no
                // window either. Dragging a node against a divider and
                // back is a gesture that changed nothing, and an entry
                // in the history for it would be an undo that does
                // nothing visible.
                // One of several selected: all of them move by the
                // same distance, each held inside its own pane, in one
                // edit, so one Undo puts them all back.
                let names = selected_with(&views.borrow(), &home, &name);
                if names.len() > 1 {
                    let edits: Vec<Edit> = names
                        .iter()
                        .filter_map(|one| {
                            let whole = Qualified::of(one, &home).absolute();
                            let node = editor.document().node(&whole)?;
                            let now = confine(
                                &node.node_type,
                                views.borrow().divider.get(),
                                snap((
                                    node.at.0 + dx.round() as i32,
                                    node.at.1 + dy.round() as i32,
                                )),
                            );
                            (now != node.at).then_some(Edit::MoveNode {
                                node: whole,
                                was: node.at,
                                now,
                            })
                        })
                        .collect();
                    if edits.is_empty() {
                        return;
                    }
                    editor.edit(Edit::Group { edits });
                } else {
                    if now == was {
                        return;
                    }
                    editor.edit(Edit::MoveNode {
                        node: absolute,
                        was,
                        now,
                    });
                }
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // Writing every file of the configuration now. Nothing to do
        // in the ordinary case -- every edit is written as it is made
        // -- and the way to retry a write that failed. See
        // Editor::save.
        let editor = editor.clone();
        let views = views.clone();
        window.on_save_clicked(move || {
            editor.borrow_mut().save();
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // Autosave, from the File menu: on, and what was waiting is written
        // at once; either way kept as a setting, and every window's menu says
        // the same.
        let editor = editor.clone();
        let views = views.clone();
        window.on_autosave_toggled(move |on| {
            editor.borrow_mut().set_autosave(on);
            views.borrow().autosave.set(on);
            remember(&views.borrow());
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // Every file somewhere else, from the File menu: see
        // save_as.
        let editor = editor.clone();
        let views = views.clone();
        window.on_save_as_clicked(move || {
            save_as(&editor, &views, false);
        });
    }
    {
        // The menu item that opens what tcspecial is configured with.
        let editor = editor.clone();
        let views = views.clone();
        window.on_edit_parameters(move || {
            show_parameters(&editor, &views);
        });
    }
    {
        // Every node to the top of its own pane, and the view back at
        // the top of the sheet: see `Editor::arrange`.
        let editor = editor.clone();
        let views = views.clone();
        let window_for_scroll = window.as_weak();
        window.on_arrange(move || {
            let dividers = views.borrow().divider.get();
            editor.borrow_mut().arrange(dividers);
            // And the view back at the top of the sheet, because that
            // is where the nodes have gone. A view left halfway down
            // one would make the command look as though it had emptied
            // the canvas.
            if let Some(window) = window_for_scroll.upgrade() {
                window.set_canvas_offset(0.0);
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // And the simulator's groups of settings. A simulated
        // device's own settings are in its node's panel, under a
        // rule: see panel_of.
        let editor = editor.clone();
        let views = views.clone();
        window.on_edit_simulator_groups(move || {
            show_sim_groups(&editor, &views);
        });
    }
    {
        // The groups, from the File menu. Which group is chosen is
        // the window's own business now: a list of what a
        // configuration happens to contain is data, and a control
        // holding data belongs with the form that edits it.
        let editor = editor.clone();
        let views = views.clone();
        window.on_edit_groups(move || {
            show_group(&editor, &views);
        });
    }
    {
        // The way out. Where something has been changed that the
        // files do not have, the offer to write it comes first: see
        // leave.
        let editor = editor.clone();
        let views = views.clone();
        window.on_exit_requested(move || {
            leave(&editor, &views, Next::Exit);
        });
    }
    {
        // Moving either divider between the three working panes.
        //
        // Told once, when the gesture finishes, as a node's drag is:
        // the line follows the pointer in the window and this is what
        // it settles on. Not an edit -- there is nothing to undo,
        // because the configuration has not changed -- so it is
        // written to the settings instead of to the history.
        {
            let editor = editor.clone();
            let views = views.clone();
            window.on_device_divider_moved(move |dx: f32| {
                drag_divider(&editor, &views, Pane::Devices, dx);
            });
        }
        {
            let editor = editor.clone();
            let views = views.clone();
            window.on_vehicle_divider_moved(move |dx: f32| {
                drag_divider(&editor, &views, Pane::Vehicle, dx);
            });
        }
        // And either line between the three selection lists, which is
        // the same gesture down the column: see drag_list_divider.
        {
            let editor = editor.clone();
            let views = views.clone();
            window.on_device_list_divider_moved(move |dy: f32, tall: f32| {
                drag_list_divider(&editor, &views, Pane::Devices, dy, tall);
            });
        }
        {
            let editor = editor.clone();
            let views = views.clone();
            window.on_vehicle_list_divider_moved(move |dy: f32, tall: f32| {
                drag_list_divider(&editor, &views, Pane::Vehicle, dy, tall);
            });
        }
    }
    // Drawing a link, in three clicks: the terminal, which takes a
    // line in hand; the node it goes to, which offers what it can be
    // made into there; and the offer. What is offered is the window's
    // own, because the menu asking it is.
    let asking: Rc<RefCell<Vec<Offer>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let drawing = drawing.clone();
        let home = home.clone();
        let editor_for_press = editor.clone();
        let views_for_press = views.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        window.on_link_started(move |name, terminal| {
            let at = Drawing {
                node: Qualified::of(&name, &home).absolute(),
                terminal: terminal.to_string(),
                holding: None,
            };
            // A terminal with one link on it is a line being picked up
            // by its end; one with none, or with several, is a line
            // about to be drawn. See Drawing::holding.
            let sink = tcsprotocol::graph::terminals::stream_of(&at.terminal)
                .map(|(sink, _)| sink)
                .unwrap_or(false);
            let held = {
                let editor = editor_for_press.borrow();
                let theirs = attached(editor.document(), &at, sink);
                match theirs.as_slice() {
                    [one] => Some(one.clone()),
                    _ => None,
                }
            };
            if let Some(window) = weak.upgrade() {
                window.set_join_offers(ModelRc::default());
                window.set_join_hint(
                    in_hand(&at.terminal, held.is_some()).into(),
                );
                window.set_joining("node".into());
            }
            asking.borrow_mut().clear();
            *drawing.borrow_mut() = Some(Drawing {
                holding: held,
                ..at
            });
            // Taken off the drawing while the line is in hand, so it
            // follows the hand rather than staying where it was. The
            // lines only: rebuilding the nodes would destroy the
            // element holding the pointer and the rest of the press
            // with it. See Views::relink.
            views_for_press.borrow().relink(&editor_for_press.borrow());
        });
    }
    {
        let drawing = drawing.clone();
        let home = home.clone();
        let editor = editor.clone();
        let views = views.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        // A line taken from the page's own edge: the subdiagram's box
        // seen from inside, so the line is the box's, by the box's
        // name, and the node clicked next is shown or hidden there.
        window.on_edge_started(move |terminal| {
            let Some(inside) = home.clone() else {
                return;
            };
            if let Some(window) = weak.upgrade() {
                window.set_join_offers(ModelRc::default());
                window.set_join_hint(
                    format!(
                        "The edge's {terminal} is in hand: click a \
                                 node to join it to a node outside, or to \
                                 show it outside there or hide it. Escape, \
                                 or a click on bare sheet, puts it down."
                    )
                    .into(),
                );
                window.set_joining("node".into());
            }
            asking.borrow_mut().clear();
            *drawing.borrow_mut() = Some(Drawing {
                node: inside,
                terminal: terminal.to_string(),
                holding: None,
            });
            views.borrow().relink(&editor.borrow());
        });
    }
    {
        let window_for_drawing = window.as_weak();
        let drawing_for_motion = drawing.clone();
        let editor_for_motion = editor.clone();
        let home_for_motion = home.clone();
        let views_for_motion = views.clone();
        // Where the pointer is, while a line is in hand. The line
        // follows it: a line that stayed at the terminal until it was
        // put somewhere would be a gesture with nothing to aim.
        window.on_link_moved(move |x, y| {
            let Some(window) = window_for_drawing.upgrade() else {
                return;
            };
            let said = drawing_for_motion
                .borrow()
                .as_ref()
                .and_then(|from| {
                    let editor = editor_for_motion.borrow();
                    let anchor = anchored(
                        editor.document(),
                        &home_for_motion,
                        views_for_motion.borrow().divider.get(),
                        from,
                    )?;
                    Some(route::drawing(anchor, (x, y)))
                })
                .unwrap_or_default();
            window.set_drawing_route(said.into());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let home = home.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        // A click with a line in hand. On bare sheet, the line is put
        // down and nothing changes; on a node, what the line can be
        // made into there is asked; and on a node that can take
        // nothing of it, the line stays in hand and the window says
        // why, which is a better answer to a near miss than throwing
        // away a line that took a click to pick up.
        window.on_link_clicked(move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.set_join_offers(ModelRc::default());
            asking.borrow_mut().clear();
            let Some(from) = drawing.borrow().clone() else {
                stop_joining(&window, &drawing);
                return;
            };
            // A line from a device, clicked on a physical component: what
            // the device's simulation can be joined to there, as a line
            // from the component to the device would offer.
            let dividers = views.borrow().divider.get();
            let component =
                device_joins(&editor.borrow(), dividers, &home, &from, (x, y));
            if let Some((component, meant)) = component {
                if meant.is_empty() {
                    window.set_join_hint(
                        format!(
                            "{component} has nothing this line can join. {}",
                            in_hand(&from.terminal, from.holding.is_some())
                        )
                        .into(),
                    );
                    return;
                }
                let offers = physical_offers(&editor.borrow(), &meant);
                window.set_join_heading(component.into());
                window.set_join_offers(offers_model(&offers));
                *asking.borrow_mut() = offers;
                return;
            }
            let document_node = {
                let editor = editor.borrow();
                let document = editor.document();
                // A line taken on another page is no line on this
                // one: see anchored.
                let anchor = anchored(document, &home, dividers, &from);
                // The page's own edge, where a node of the page is
                // shown outside it, named for the menu as the
                // subdiagram's edge.
                let edge = anchor
                    .and(edge_under(&home, dividers, (x, y)))
                    .zip(home.as_deref())
                    .map(|(edge, inside)| {
                        let offers = if from.terminal == edge {
                            let mut offers =
                                edge_offers(document, inside, &from.node, edge);
                            offers.extend(outside_offers(
                                document, inside, &from.node, edge,
                            ));
                            offers
                        } else {
                            Vec::new()
                        };
                        (format!("{inside}/the edge"), offers)
                    });
                edge.or_else(|| {
                    anchor
                        .and_then(|_| node_under(document, &home, (x, y)))
                        .map(|node| {
                            let offers = offered(document, &from, &node);
                            (node, offers)
                        })
                })
            };
            let Some((node, offers)) = document_node else {
                stop_joining(&window, &drawing);
                views.borrow().refresh(&editor.borrow());
                return;
            };
            let shown = Qualified::parse(&node).node;
            if offers.is_empty() {
                let boxed = is_box(editor.borrow().document(), &node);
                let at = tcsprotocol::graph::terminals::answers(&from.terminal);
                let nothing = match at {
                    // A box whose file shows nothing there: what to
                    // do about that is inside it.
                    Some(at) if boxed => format!(
                        "{node} shows nothing at its {at}: open it, \
                                 and join a node to its {at} at the edge."
                    ),
                    _ => format!("{shown} has nothing this line can join."),
                };
                window.set_join_hint(
                    format!(
                        "{nothing} {}",
                        in_hand(&from.terminal, from.holding.is_some())
                    )
                    .into(),
                );
                return;
            }
            window.set_join_heading(shown.into());
            window.set_join_offers(offers_model(&offers));
            *asking.borrow_mut() = offers;
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        // The offer chosen: its edit is made, and the line is put
        // down whatever it was.
        window.on_link_chosen(move |chosen| {
            let offers = std::mem::take(&mut *asking.borrow_mut());
            if let Some(window) = weak.upgrade() {
                stop_joining(&window, &drawing);
            }
            let edit = usize::try_from(chosen)
                .ok()
                .and_then(|chosen| offers.into_iter().nth(chosen))
                .and_then(|offer| offer.edit);
            if let Some(edit) = edit {
                editor.borrow_mut().edit(edit);
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        // The line put down, with nothing made of it. Always a
        // refresh: a line picked up was taken off the drawing while
        // it was in hand, and has to be put back.
        window.on_link_stopped(move || {
            asking.borrow_mut().clear();
            if let Some(window) = weak.upgrade() {
                stop_joining(&window, &drawing);
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        // The Delete key, with a line in hand that was picked up off
        // a terminal: that line taken out. A line being drawn from
        // nothing has nothing to take out, and is put down.
        window.on_link_removed(move || {
            asking.borrow_mut().clear();
            let held = drawing
                .borrow()
                .as_ref()
                .and_then(|from| from.holding.clone());
            if let Some(window) = weak.upgrade() {
                stop_joining(&window, &drawing);
            }
            if let Some(link) = held {
                editor.borrow_mut().edit(Edit::RemoveLink { link });
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor_for_menu = editor.clone();
        let views_for_menu = views.clone();
        let home_for_menu = home.clone();
        // Edit, from the menu a click on a node opens: the window
        // that shows what the node says, which is what a click used
        // to open on its own.
        window.on_node_edit(move |name| {
            let absolute = Qualified::of(&name, &home_for_menu).absolute();
            show_node(&editor_for_menu, &views_for_menu, &absolute);
        });
    }
    {
        let editor_for_concerns = editor.clone();
        let views_for_concerns = views.clone();
        // What might be wrong, and what was set aside: one window,
        // pointed at either list. See `show_concerns`.
        window.on_show_concerns(move || {
            show_concerns(&editor_for_concerns, &views_for_concerns, false);
        });
    }
    {
        let editor_for_aside = editor.clone();
        let views_for_aside = views.clone();
        window.on_show_aside(move || {
            show_concerns(&editor_for_aside, &views_for_aside, true);
        });
    }
    {
        let editor_for_delete = editor.clone();
        let views_for_delete = views.clone();
        let home_for_delete = home.clone();
        // And Delete, which asks before it does anything: see
        // `confirm_delete`.
        //
        // A node among several selected takes the others with it, as the
        // Delete key does: see `selected_with`.
        window.on_node_delete(move |name| {
            let names = selected_with(
                &views_for_delete.borrow(),
                &home_for_delete,
                &name,
            );
            confirm_delete(
                &editor_for_delete,
                &views_for_delete,
                &home_for_delete,
                &names,
            );
        });
    }
    {
        // Choosing a node: the outline follows, and nothing is
        // recorded. What the node says about itself is a window of
        // its own, reached through the node's menu, so a press has
        // only the outline to change.
        let views = views.clone();
        let home = home.clone();
        window.on_node_selected(move |name| {
            // The outline only: choosing a node is the same press
            // that starts dragging it, and rebuilding the canvas here
            // would replace the element the pointer is holding. See
            // Views::chose.
            //
            // A press on one of several selected keeps them all, so
            // that the drag it may start moves them together; a click
            // that does not drag then selects it alone. See
            // on_node_clicked, below.
            let views = views.borrow();
            let all = views.selection(&home);
            if all.len() > 1
                && all.iter().any(|one| one.as_str() == name.as_str())
            {
                return;
            }
            views.select(&home, Some(name.to_string()), None);
        });
    }
    {
        // A node being dragged, as the hand moves: the lines drawn again
        // with it, and with the nodes selected with it, where the hand has
        // them, so that the lines follow the drag rather than jumping when
        // it ends. Only the lines: the nodes are under the hand, and
        // rebuilding them would end the gesture (see Views::relink). Nothing
        // is recorded; the drag's own end is the edit, and nought, which
        // the drag says as it ends, puts the lines back as the document has
        // them.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        let weak = window.as_weak();
        window.on_node_dragging(move |name, dx, dy| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let views = views.borrow();
            let editor = editor.borrow();
            let dividers = views.divider.get();
            let (dx, dy) = (dx.round() as i32, dy.round() as i32);
            let mut document = editor.document().clone();
            if (dx, dy) != (0, 0) {
                let names = selected_with(&views, &home, &name);
                for node in &mut document.nodes {
                    if node.home == home && names.contains(&node.name) {
                        node.at = (node.at.0 + dx, node.at.1 + dy);
                    }
                }
            }
            let lit = views.lit.borrow();
            window.set_links(ModelRc::from(Rc::new(VecModel::from(lines_of(
                &document,
                &home,
                dividers,
                None,
                lit.as_ref(),
            )))));
            let (_, physical) = physical_views_of(&document, dividers, &home);
            window.set_physical_links(ModelRc::from(Rc::new(VecModel::from(
                physical,
            ))));
        });
    }
    {
        // A press with Ctrl or Shift held: the node added to what is
        // selected, or taken out of it.
        let views = views.clone();
        let home = home.clone();
        window.on_node_toggled(move |name| {
            views.borrow().toggle(&home, &name);
        });
    }
    {
        // A click on a node that did not drag it, without Ctrl or Shift:
        // it alone selected, among several or not.
        let views = views.clone();
        let home = home.clone();
        window.on_node_clicked(move |name| {
            views.borrow().select(&home, Some(name.to_string()), None);
        });
    }
    {
        // A box drawn on bare sheet: every node wholly inside it
        // selected, beside what was where Ctrl or Shift was held. In the
        // working panes' coordinates, as the nodes are drawn.
        let views = views.clone();
        let home = home.clone();
        let weak = window.as_weak();
        window.on_band_chosen(move |left, top, right, bottom, adding| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let inside: Vec<String> = window
                .get_nodes()
                .iter()
                .filter(|node| {
                    node.x >= left
                        && node.y >= top
                        && node.x + node.width <= right
                        && node.y + node.height <= bottom
                })
                .map(|node| node.name.to_string())
                .collect();
            views.borrow().gather(&home, inside, adding);
        });
    }
    {
        // Edit > Select all: every node on the page.
        let views = views.clone();
        let home = home.clone();
        let weak = window.as_weak();
        window.on_select_all(move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let all: Vec<String> = window
                .get_nodes()
                .iter()
                .map(|node| node.name.to_string())
                .collect();
            views.borrow().gather(&home, all, false);
        });
    }
    {
        // Edit > Copy: what is selected on the page, taken into the
        // editor's own clipboard. See clipboard.rs.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_copy_clicked(move || {
            copy_selection(&editor, &views, &home, false);
        });
    }
    {
        // Edit > Cut: the same, and the nodes taken away in one edit.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_cut_clicked(move || {
            copy_selection(&editor, &views, &home, true);
        });
    }
    {
        // Edit > Paste: what was copied, put on this page and selected.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_paste_clicked(move || {
            paste_clipping(&editor, &views, &home);
        });
    }
    {
        // File > Open recent: a session the list keeps, and the list
        // emptied.
        let editor = editor.clone();
        let views = views.clone();
        window.on_recent_chosen(move |which| {
            open_recent(&editor, &views, usize::try_from(which).unwrap_or(0));
        });
    }
    {
        let views = views.clone();
        window.on_recent_cleared(move || {
            recent::store(&[]);
            show_recent(&views, &[]);
        });
    }
    {
        // Edit > Find, and Find next: the next node of any page whose name
        // has what was typed, brought into view on its page, chosen. What
        // was last found is this window's, and a search for something else
        // starts again from the first.
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let chosen = chosen.clone();
        let window_weak = window.as_weak();
        let last: Rc<RefCell<(String, Option<String>)>> =
            Rc::new(RefCell::new((String::new(), None)));
        window.on_find_next(move |wanted| {
            let after = {
                let last = last.borrow();
                (last.0 == wanted.as_str())
                    .then(|| last.1.clone())
                    .flatten()
            };
            let found = find::next(
                editor.borrow().document(),
                &wanted,
                after.as_deref(),
            );
            let said = match &found {
                Some(found) => {
                    format!("{} of {}: {}", found.place, found.of, found.node)
                }
                None => "no node's name has that in it".to_string(),
            };
            *last.borrow_mut() =
                (wanted.to_string(), found.as_ref().map(|f| f.node.clone()));
            if let Some(window) = window_weak.upgrade() {
                window.set_find_said(said.into());
            }
            if let Some(found) = found {
                bring_into_view(
                    &editor,
                    &views,
                    &drawing,
                    &chosen,
                    &found.node,
                );
            }
        });
    }
    {
        // Help: the manual, and what this is.
        let views = views.clone();
        window.on_manual_asked(move || {
            let manual = manual_place();
            if let Err(why) = print::open_in_viewer(&manual) {
                views.borrow().say(
                    "The manual could not be opened.",
                    &format!("{manual}: {why}"),
                    "Open it in a browser yourself.",
                );
            }
        });
    }
    {
        let views = views.clone();
        window.on_about_asked(move || {
            views.borrow().say(
                &format!("tcs-cfge {}", env!("TCS_VERSION")),
                "The TCS configuration editor: it draws a tcspecial \
                 configuration as the graph it is, and edits it.",
                &format!(
                    "Free software, under the MIT or the Apache 2.0 \
                     license, at your choice. Its source is at {SOURCE}, \
                     and its manual under Help."
                ),
            );
        });
    }
    {
        // File > New: the desktop's own Save dialog, and the configuration
        // named begun in this window in place of this one. See new_asked.
        let editor = editor.clone();
        let views = views.clone();
        window.on_new_clicked(move || {
            new_asked(&editor, &views);
        });
    }
    {
        // File > Open: the desktop's own dialog, and the files chosen
        // opened in this window in place of these. See open_asked.
        let editor = editor.clone();
        let views = views.clone();
        window.on_open_clicked(move || {
            open_asked(&editor, &views);
        });
    }
    {
        // File > Close: the configuration put away, the window kept.
        let editor = editor.clone();
        let views = views.clone();
        window.on_close_clicked(move || {
            leave(&editor, &views, Next::Close);
        });
    }
    {
        // A physical component pressed, selected as a node is.
        let views = views.clone();
        let home = home.clone();
        window.on_physical_picked(move |name| {
            let picked = Picked::Physical(name.to_string());
            views.borrow().select(&home, None, Some(picked));
        });
    }
    {
        // Nothing selected: a click on the page that was on no line
        // and no shape.
        let views = views.clone();
        let home = home.clone();
        window.on_unpicked(move || {
            views.borrow().select(&home, None, None);
        });
    }
    {
        // Which line is under a click, by its place among the page's
        // lines: the nearest within a few pixels of its edge, so a line
        // is as easy to hit as it is wide. Only the document's lines,
        // not the ones the edge draws to what no line joins yet, which
        // there is nothing to select or delete of.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        let weak = window.as_weak();
        window.on_link_at(move |x, y| {
            let Some(window) = weak.upgrade() else {
                return -1;
            };
            let views = views.borrow();
            let held = views
                .drawing
                .borrow()
                .as_ref()
                .and_then(|drawing| drawing.holding.clone());
            let editor = editor.borrow();
            let real =
                drawn_links(editor.document(), &home, held.as_ref()).len();
            line_under(&window.get_links(), real, (x, y))
                .map_or(-1, |at| at as i32)
        });
    }
    {
        // What a pointer resting on a line is told.
        let weak = window.as_weak();
        window.on_tip_at(move |x, y, page_x| {
            weak.upgrade()
                .map_or_else(Default::default, |w| tip_at(&w, (x, y), page_x))
        });
    }
    {
        // Where the drawing is, or the selection, for the View menu to zoom
        // to.
        let weak = window.as_weak();
        window.on_extent(move |selection| {
            weak.upgrade()
                .map_or_else(Default::default, |w| extent_of(&w, selection))
        });
    }
    {
        // Print, from the File menu of any page's window: every page of the
        // configuration, the top page and each subdiagram's, its working
        // panes trimmed to the nodes and the lines, made one PDF and opened
        // to print. Drawn page by page in the main window, which is put
        // back afterwards. See print.rs.
        let editor = editor.clone();
        let views = views.clone();
        window.on_print_clicked(move || {
            let Some(top) = views.borrow().top.upgrade() else {
                return;
            };
            let path = editor.borrow().files().0.to_path_buf();
            let file = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let pages = print::pages_of(editor.borrow().document(), &file);
            let show: Rc<print::ShowPage> = {
                let editor = editor.clone();
                let views = views.clone();
                Rc::new(move |window: &MainWindow, home: &Home| {
                    let views = views.borrow();
                    show_page(
                        window,
                        &editor.borrow(),
                        home,
                        views.divider.get(),
                        views.lists.get(),
                    )
                })
            };
            let restore: Rc<dyn Fn(&MainWindow)> = {
                let editor = editor.clone();
                let views = views.clone();
                Rc::new(move |window: &MainWindow| {
                    window.set_editing("".into());
                    views.borrow().refresh(&editor.borrow());
                })
            };
            print::print(
                &top,
                pages,
                show,
                restore,
                &path.display().to_string(),
            );
        });
    }
    {
        // A line selected by a right click on it.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        let weak = window.as_weak();
        window.on_link_picked(move |at| {
            let link = {
                let views = views.borrow();
                let held = views
                    .drawing
                    .borrow()
                    .as_ref()
                    .and_then(|drawing| drawing.holding.clone());
                let editor = editor.borrow();
                usize::try_from(at).ok().and_then(|at| {
                    drawn_links(editor.document(), &home, held.as_ref())
                        .get(at)
                        .map(|link| (*link).clone())
                })
            };
            let Some(link) = link else {
                return;
            };
            views.borrow().select(&home, None, Some(Picked::Link(link)));
            if let Some(window) = weak.upgrade() {
                window.set_selected_link(at);
            }
        });
    }
    {
        // A line deleted, from its menu or by the Delete key: at once,
        // a line taking nothing with it, and undone by one undo.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_link_delete(move |at| {
            let link = {
                let views = views.borrow();
                let held = views
                    .drawing
                    .borrow()
                    .as_ref()
                    .and_then(|drawing| drawing.holding.clone());
                let editor = editor.borrow();
                usize::try_from(at).ok().and_then(|at| {
                    drawn_links(editor.document(), &home, held.as_ref())
                        .get(at)
                        .map(|link| (*link).clone())
                })
            };
            let Some(link) = link else {
                return;
            };
            {
                let views = views.borrow();
                let key = home.clone().unwrap_or_default();
                let mut picked = views.picked.borrow_mut();
                if picked.get(&key) == Some(&Picked::Link(link.clone())) {
                    picked.remove(&key);
                }
            }
            editor.borrow_mut().edit(Edit::RemoveLink { link });
            views.borrow().refresh(&editor.borrow());
        });
    }
    let _ = window;
}

/// Opens a subdiagram's page in a window of its own: the main window,
/// drawing that page.
///
/// A window per subdiagram, made once and raised afterwards: asking twice
/// should bring the window forward, not make a second one showing the same
/// thing. The same window as the top page's, furnished and wired the same
/// way, so that every page has the same panes, lists and edits.
///
/// # Arguments
///
/// * `editor`  - The one editor every window edits.
/// * `views`   - The windows, which keep the new one.
/// * `drawing` - The link being drawn, while that gesture runs.
/// * `chosen`  - Which node each window shows as chosen.
/// * `name`    - The subdiagram, as its box is named.
fn open_page(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    drawing: &Rc<RefCell<Option<Drawing>>>,
    chosen: &Rc<RefCell<BTreeMap<String, String>>>,
    name: &str,
) {
    if let Some(already) = views.borrow().open.get(name) {
        let _ = already.show();
        return;
    }

    let window = match MainWindow::new() {
        Ok(window) => {
            session!(&window);
            window
        }
        Err(e) => {
            eprintln!("tcs-cfge: {name} cannot be opened: {e}");
            return;
        }
    };
    window.set_editing(name.into());
    furnish!(&window, descriptions());
    window.set_physical_palette(physical_palette());
    window.set_physical_ground(colour(&ground_of(style::Ground::Physical)));
    window.on_titled(|base, path, width| {
        title::titled(&base, &path, width).into()
    });
    let home = Some(name.to_string());
    wire(&window, editor, views, drawing, chosen, &home);
    wire_physical(&window, editor, views, &home);
    if let Some(top) = views.borrow().top.upgrade() {
        window.set_recent(top.get_recent());
    }
    if let Err(e) = window.show() {
        eprintln!("tcs-cfge: {name} cannot be shown: {e}");
        return;
    }
    views.borrow_mut().open.insert(name.to_string(), window);
    views.borrow().refresh(&editor.borrow());
}

/// Puts the editor's state into a page's window.
///
/// One function rather than a set of setters called from each place that
/// changes something: a window refreshed in one place cannot be refreshed
/// partly.
///
/// # Arguments
///
/// * `ui`               - The page's window.
/// * `editor`           - The session drawn.
/// * `home`             - The page drawn: `None` for the top of the
///                        configuration.
/// * `(chosen, picked)` - The name of the node drawn as chosen, if any; and
///                        what is selected that is not a node, if anything.
/// * `dividers`         - Where the working pane's dividers are.
/// * `lists`            - The gateway and vehicle selection lists' shares
///                        of their column, in per cent.
/// * `(held, lit)`      - The link whose end is being dragged, which is
///                        drawn nowhere; and the one chosen from the
///                        errors button, which is drawn lit.
fn put(
    ui: &MainWindow,
    editor: &Editor,
    home: &Home,
    (chosen, picked): (Option<&str>, Option<&Picked>),
    dividers: Dividers,
    lists: (i32, i32),
    (held, lit): (Option<&Link>, Option<&Link>),
) {
    ui.set_device_divider(dividers.devices as f32);
    ui.set_vehicle_divider(dividers.vehicle as f32);
    ui.set_gateway_list_percent(lists.0);
    ui.set_vehicle_list_percent(lists.1);
    ui.set_has_simulator(editor.document().simulator.is_some());
    let (physical_nodes, physical_links) =
        physical_views_of(editor.document(), dividers, home);
    // The Physical pane whether or not there is a simulator file for it to be
    // the world of: some of every pane is always to be seen, and a pane that
    // appeared only with a second file would be one nobody knew to look for.
    // Without one it says so, as the list does.
    ui.set_physical_width(dividers.physical as f32);
    ui.set_physical_nodes(ModelRc::from(Rc::new(VecModel::from(
        physical_nodes,
    ))));
    ui.set_physical_links(ModelRc::from(Rc::new(VecModel::from(
        physical_links,
    ))));
    // A subdiagram's page has an edge, in its margins, where what comes
    // from outside it arrives and what leaves it goes: see
    // tcs_diagram::style::edge_box. The top page has nothing outside it.
    match home {
        Some(_) => {
            ui.set_edge_width(style::EDGE as f32);
            ui.set_edge_terminals(ModelRc::from(Rc::new(VecModel::from(
                edge_views(dividers),
            ))));
        }
        None => {
            ui.set_edge_width(0.0);
            ui.set_edge_terminals(ModelRc::default());
        }
    }
    let (nodes, links) = views_of(editor, home, dividers, held, lit);
    ui.set_selected(chosen.unwrap_or_default().into());
    ui.set_nodes(ModelRc::from(Rc::new(VecModel::from(nodes))));
    ui.set_links(ModelRc::from(Rc::new(VecModel::from(links))));
    // A line selected is found again by what it joins, its place among the
    // lines being whatever this drawing made it; one that has gone is
    // selected no longer, and nor is a component that has.
    ui.set_selected_link(picked_index(editor.document(), home, held, picked));
    let physical =
        match picked {
            Some(Picked::Physical(name))
                if editor.document().simulator.as_ref().is_some_and(
                    |sim| sim.world.components.contains_key(name),
                ) =>
            {
                name.as_str()
            }
            _ => "",
        };
    ui.set_selected_physical(physical.into());
    ui.set_undo_depth(editor.undo_depth() as i32);
    ui.set_autosave(editor.autosave());
    ui.set_redo_depth(editor.journal().redoable() as i32);
    ui.set_undo_label(label(editor.journal().next_undo()));
    ui.set_redo_label(label(editor.journal().next_redo()));
    ui.set_trouble(editor.trouble().unwrap_or_default().into());
    ui.set_said(editor.said().unwrap_or_default().into());
    ui.set_unsaved(editor.unsaved());
    ui.set_outside_count(
        editor.document().outside_panes(home, dividers) as i32,
    );
}

/// How wide a page's edge is: the margin a subdiagram's page has either side
/// of its working panes, and the top page has not.
///
/// # Arguments
///
/// * `home` - The page: `None` for the top.
///
/// # Returns
///
/// The margin's width, in pixels.
fn edge_of(home: &Home) -> i32 {
    match home {
        Some(_) => style::EDGE as i32,
        None => 0,
    }
}

/// Where a page's working panes begin on the whole sheet, whose nought is
/// the Physical pane's left edge: past the Physical pane, and past the edge on
/// a subdiagram's page.
///
/// # Arguments
///
/// * `dividers` - Where the panes are.
/// * `home`     - The page: `None` for the top.
///
/// # Returns
///
/// The working panes' left edge, in pixels.
fn sheet_left(dividers: Dividers, home: &Home) -> i32 {
    dividers.physical + edge_of(home)
}

/// Where what is inside a page begins and ends: see
/// `tcs_diagram::pane::inside_of`, which tcspecial's visual window draws by
/// too.
fn inside_of(dividers: Dividers) -> (i32, i32) {
    pane::inside_of(dividers)
}

/// [`inside_of`], as the drawing's arithmetic takes it.
fn inside_f(dividers: Dividers) -> (f32, f32) {
    let (left, right) = inside_of(dividers);
    (left as f32, right as f32)
}

/// A subdiagram's four edge terminals, as its window draws them.
///
/// # Arguments
///
/// * `dividers` - Where the panes are, which says where the edge is: see
///                [`inside_of`].
///
/// # Returns
///
/// Each terminal, where `tcs_diagram::style::edge_box` puts it.
fn edge_views(dividers: Dividers) -> Vec<EdgeView> {
    style::edge_terminals(inside_f(dividers))
        .into_iter()
        .map(|edge| EdgeView {
            terminal: edge.terminal.into(),
            x: edge.x,
            y: edge.y,
            rightward: edge.rightward,
        })
        .collect()
}

/// Reads a node as a rectangular wave, by tcsprotocol's own reading of one,
/// so that what the editor shows of it is what tcspecial will send.
///
/// # Arguments
///
/// * `node` - The node.
///
/// # Returns
///
/// The wave's settings; `None` for a node that is not a rectangular wave,
/// or one that cannot be read yet, what is wrong with it being said
/// elsewhere.
fn wave_of(node: &document::Node) -> Option<RectangularWaveParams> {
    if node.node_type != "compute"
        || node.function() != Some("rectangular_wave")
    {
        return None;
    }
    let said: BTreeMap<String, tcsprotocol::Scalar> = node
        .attributes
        .iter()
        .map(|(name, value)| {
            (name.clone(), tcsprotocol::Scalar::of(value.as_str()))
        })
        .collect();
    rectangular_wave::params_of(&said).ok()
}

/// How a rectangular wave's picture is drawn in its window: two cycles of
/// its outline, and a dotted line where it is when the node opens.
///
/// In a viewbox 200 wide and 40 tall, a cycle to each half, the high state
/// at 4 and the low at 36, so that the line is never drawn on the edge.
///
/// # Arguments
///
/// * `wave` - The wave.
///
/// # Returns
///
/// The line, as path data; and the dotted line, as path data for its dots.
fn wave_picture(wave: &RectangularWaveParams) -> (String, String) {
    let place = |cycle: usize, (share, level): (f64, f64)| {
        (100.0 * (cycle as f64 + share), 36.0 - 32.0 * level)
    };
    let mut line = String::new();
    for cycle in 0..2 {
        for corner in wave.outline() {
            let (x, y) = place(cycle, corner);
            let verb = if line.is_empty() { 'M' } else { 'L' };
            line.push_str(&format!("{verb} {x:.2} {y:.2} "));
        }
    }
    let x = 100.0 * wave.start_share();
    let dots: String = (0..10)
        .map(|dot| {
            format!("M {:.2} {} l 1 0 l 0 2 l -1 0 Z ", x - 0.5, 4 * dot)
        })
        .collect();
    (line.trim_end().to_string(), dots.trim_end().to_string())
}

/// Puts what a node says about itself into its own window.
///
/// Everything its type declares, whatever else it holds, and -- below a rule
/// -- the settings the simulator file gives it. See [`panel_of`], which builds
/// the rows; this is what hands them to a window.
///
/// # Arguments
///
/// * `window` - The node's window.
/// * `editor` - The session the node is in.
/// * `node`   - The node's qualified name.
fn put_node(window: &NodeWindow, editor: &Editor, node: &str) {
    let (name, node_type, comment, fields, about) = panel_of(
        editor,
        &Qualified::parse(node).in_,
        Some(&Qualified::parse(node).node),
    );

    // What is wrong with what it says, if anything: the same orange the canvas
    // draws, where somebody typing is looking.
    let fault = editor
        .faults()
        .iter()
        .find(|fault| fault.node() == Some(node))
        .map(|fault| fault.describe())
        .unwrap_or_default();

    window.set_node(name.into());
    window.set_name(Qualified::parse(node).node.into());
    // What a device is, beside its type: "Sensor (i2c_tmass)".
    let shown = match editor.document().role_of(node) {
        Some(role) => format!("{} ({node_type})", role.heading()),
        None => node_type,
    };
    window.set_node_type(shown.into());
    // Its part's datasheet, for a device's node: the parts table's, or the
    // one its file gives the part; and, where the table has none, the
    // address the file gives, to be typed over.
    let document = editor.document();
    let found = document.node(node);
    let part = found.and_then(|n| document.part_of(n));
    let (datasheet, takes, given) = match (found, &part) {
        (Some(found), Some(part)) => {
            let given = document.datasheet_given(found, part);
            (
                chip::datasheet(&part.manufacturer, &part.part, given)
                    .unwrap_or_default()
                    .to_string(),
                chip::known_datasheet(&part.manufacturer, &part.part).is_none(),
                given.unwrap_or_default().to_string(),
            )
        }
        _ => (String::new(), false, String::new()),
    };
    window.set_has_part(part.is_some());
    let (wave, start) = found
        .and_then(wave_of)
        .map(|wave| wave_picture(&wave))
        .unwrap_or_default();
    window.set_wave(wave.into());
    window.set_wave_start(start.into());
    window.set_part_shown(
        part.as_ref().map(part_shown).unwrap_or_default().into(),
    );
    window.set_datasheet(datasheet.into());
    window.set_datasheet_takes(takes);
    window.set_datasheet_given(given.into());
    window.set_comment(comment.into());
    window.set_about(about.into());
    // Where the simulator's settings, under the node's own, go on into
    // their second column: half of them in each, rounding up, so that the
    // window is as short as two columns make it and fits on a screen.
    let heading = fields.iter().position(|f| f.is_heading);
    let split = heading.map_or(fields.len(), |at| {
        at + 1 + (fields.len() - at - 1).div_ceil(2)
    });
    window.set_split(split as i32);
    if !refilled(&window.get_fields(), &fields) {
        window.set_fields(ModelRc::from(Rc::new(VecModel::from(fields))));
    }
    window.set_fault(fault.into());
    window.set_trouble(editor.trouble().unwrap_or_default().into());
    fit!(window);
}

/// A part as the node window's part line says it: its maker's and its own
/// names, what it is and whether it is read or driven, where TCS knows it;
/// the names it is written under, where it does not.
///
/// # Arguments
///
/// * `part` - The maker and part a node is written under.
///
/// # Returns
///
/// The line.
fn part_shown(part: &tcsprotocol::graph::PartOf) -> String {
    match chip::maker(&part.manufacturer)
        .and_then(|m| m.part(&part.part).map(|p| (m, p)))
    {
        Some((maker, known)) => described_part(maker, known),
        None => format!(
            "{} {}, which TCS does not know",
            part.manufacturer, part.part
        ),
    }
}

/// A part of the table in words, for the part line and the finder's rows:
/// "Texas Instruments TMP117, temperature sensor (sensor)".
///
/// # Arguments
///
/// * `maker` - Its maker.
/// * `part`  - The part.
///
/// # Returns
///
/// The words.
fn described_part(maker: &chip::Maker, part: &chip::Part) -> String {
    format!(
        "{} {}, {} ({})",
        maker.called,
        part.called,
        part.what,
        part.role.word()
    )
}

/// The parts the part finder finds for a node, as its rows: see
/// `chip::search`, which matches them.
///
/// # Arguments
///
/// * `node_type` - The node's type, as written: only parts a node of it
///                 can be are found, and none for a type that is not
///                 hardware.
/// * `role`      - The finder's role, as its list's index: 0 any, 1
///                 sensor, 2 actuator, 3 sensor/actuator.
/// * `kind`      - Text to find in what the part is.
/// * `maker`     - Text to find in its maker's names.
/// * `number`    - Text to find in its numbers.
///
/// # Returns
///
/// The rows, in the table's order.
fn parts_found(
    node_type: &str,
    role: i32,
    kind: &str,
    maker: &str,
    number: &str,
) -> Vec<PartFound> {
    use tcsprotocol::graph::role::Role;
    let Some(kind_of_node) = node_kind(node_type) else {
        return Vec::new();
    };
    let query = chip::PartQuery {
        role: match role {
            1 => Some(Role::Sensor),
            2 => Some(Role::Actuator),
            3 => Some(Role::SensorActuator),
            _ => None,
        },
        kind,
        maker,
        part: number,
    };
    chip::search(kind_of_node, query)
        .map(|(maker, part)| PartFound {
            maker: maker.name.into(),
            number: part.number.into(),
            shown: described_part(maker, part).into(),
        })
        .collect()
}

/// The kind of device a node's type is, where it is one.
///
/// # Arguments
///
/// * `node_type` - The node's type, as written.
///
/// # Returns
///
/// The kind, or `None` for a type that is not hardware's.
fn node_kind(node_type: &str) -> Option<tcsprotocol::types::DHType> {
    tcsprotocol::types::DHType::ALL
        .into_iter()
        .find(|t| t.spelling() == node_type)
}

/// The part a node is to be written under, from the maker and part number
/// typed in the part finder, for a part no search finds: a maker left
/// empty is `unknown`. Held to what the configuration's readers hold a
/// part's place to, so that nothing is written that the file would be
/// refused for.
///
/// # Arguments
///
/// * `node_type` - The node's type, as written.
/// * `maker`     - The maker typed.
/// * `number`    - The part number typed.
///
/// # Returns
///
/// The maker and part.
///
/// # Errors
///
/// What is wrong with what was typed, in words: no part number, a name
/// in capitals or with spaces, or a part TCS knows under another maker or
/// for another kind of node.
fn typed_part(
    node_type: &str,
    maker: &str,
    number: &str,
) -> Result<tcsprotocol::graph::PartOf, String> {
    let maker = match maker.trim() {
        "" => chip::UNKNOWN,
        maker => maker,
    };
    let number = number.trim();
    if number.is_empty() {
        return Err("Type the part number in Part, or press A new unknown \
                    part."
            .to_string());
    }
    if let Some(why) = chip::maker_refused(maker) {
        return Err(why);
    }
    let Some(kind) = node_kind(node_type) else {
        return Err(format!("a {node_type} node is not a device's"));
    };
    if let Some(why) = chip::part_refused(kind, maker, number) {
        return Err(why);
    }
    Ok(tcsprotocol::graph::PartOf {
        manufacturer: maker.to_string(),
        part: number.to_string(),
    })
}

/// Writes a node under a part, as one edit that Undo takes back; nothing,
/// where it is under that part already.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `node`   - The node's qualified name.
/// * `now`    - The part.
fn set_part(editor: &mut Editor, node: &str, now: tcsprotocol::graph::PartOf) {
    let Some(was) = editor.document().node(node).map(|n| n.part.clone()) else {
        return;
    };
    let now = Some(now);
    if was != now {
        editor.edit(Edit::SetPart {
            node: node.to_string(),
            was,
            now,
        });
    }
}

/// Gives a node's part the datasheet typed in its window, or takes it
/// away where the field was emptied: one edit that Undo takes back, and
/// none where the address is the one it has. A node not yet given a part
/// -- one placed in this session, numbered only as it is written -- is
/// given the one it is shown under in the same edit, so that the address
/// stays with that part.
///
/// # Arguments
///
/// * `editor`  - The session.
/// * `node`    - The node's qualified name.
/// * `address` - What was typed.
///
/// # Errors
///
/// What is wrong with the address, in words.
fn give_datasheet(
    editor: &mut Editor,
    node: &str,
    address: &str,
) -> Result<(), String> {
    let document = editor.document();
    let Some(found) = document.node(node) else {
        return Ok(());
    };
    let Some(part) = document.part_of(found) else {
        return Ok(());
    };
    let address = address.trim();
    let now = (!address.is_empty()).then(|| address.to_string());
    if let Some(now) = &now {
        if let Some(why) =
            chip::datasheet_refused(&part.manufacturer, &part.part, now)
        {
            return Err(why);
        }
    }
    let was = document.datasheet_given(found, &part).map(str::to_string);
    if was == now {
        return Ok(());
    }
    let given = Edit::SetDatasheet {
        home: found.home.clone(),
        part: part.clone(),
        was,
        now,
    };
    let edit = match &found.part {
        Some(_) => given,
        None => Edit::Group {
            edits: vec![
                Edit::SetPart {
                    node: node.to_string(),
                    was: None,
                    now: Some(part),
                },
                given,
            ],
        },
    };
    editor.edit(edit);
    Ok(())
}

/// Empties a node window's part finder and closes it, as it is when the
/// window is first made: what it asked belonged to the node being open.
///
/// # Arguments
///
/// * `window` - The node's window.
fn empty_finder(window: &NodeWindow) {
    window.set_finding(false);
    window.set_find_role(0);
    window.set_find_kind("".into());
    window.set_find_maker("".into());
    window.set_find_part("".into());
    window.set_found(ModelRc::default());
    window.set_searched(false);
    window.set_part_trouble("".into());
}

/// Shows what a node says about itself, making the window if there is not
/// one.
///
/// Made once per node and raised afterwards: pressing a node twice should
/// bring its window forward, not make a second one saying the same thing.
///
/// # Arguments
///
/// * `editor` - The session the node is in.
/// * `views`  - The windows, which keep the node's window once it is made.
/// * `node`   - The node's qualified name.
fn show_node(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    node: &str,
) {
    if !views.borrow().attributes.contains_key(node) {
        let window = match NodeWindow::new() {
            Ok(window) => {
                session!(&window);
                window
            }
            Err(e) => {
                eprintln!("tcs-cfge: {node} cannot be opened: {e}");
                return;
            }
        };
        wire_node(&window, editor, views, node);
        views
            .borrow_mut()
            .attributes
            .insert(node.to_string(), window);
    }

    // Through a weak handle, so nothing of `views` is borrowed while the
    // window is shown: showing one runs the toolkit, and the toolkit runs
    // handlers that borrow it.
    let window = views
        .borrow()
        .attributes
        .get(node)
        .map(|window| window.as_weak());
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        put_node(&window, &editor.borrow(), node);
        if let Err(e) = window.show() {
            eprintln!("tcs-cfge: {node} cannot be shown: {e}");
        }
    }
}

/// Wires one node's window to the one editor.
///
/// `node` is the name a link would use: a window belongs to the node it was
/// opened for, and goes on belonging to it however many others are opened
/// afterwards, and under its new name once it is renamed from here.
///
/// # Arguments
///
/// * `window` - The node's window.
/// * `editor` - The one editor every window edits.
/// * `views`  - The windows, redrawn after each edit and which forget the
///              node's window when it is closed.
/// * `node`   - The node's qualified name.
fn wire_node(
    window: &NodeWindow,
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    node: &str,
) {
    // Shared by the handlers below, so a rename made here is the name each
    // of them edits from then on: the window stays where it was put, with
    // whatever is in its other fields, rather than giving way to another.
    let node = Rc::new(RefCell::new(node.to_string()));
    {
        // Typing into a field. The old value comes from the document, so the
        // edit carries what it replaced and undo is a lookup.
        let editor = editor.clone();
        let views = views.clone();
        let node = node.clone();
        let weak = window.as_weak();
        window.on_attribute_set(move |attribute, value| {
            refuse_spaced!(weak, attribute, value);
            {
                let node = node.borrow().clone();
                let mut editor = editor.borrow_mut();
                let was = editor
                    .document()
                    .node(&node)
                    .and_then(|n| n.attributes.get(attribute.as_str()))
                    .cloned();
                // An empty field clears the attribute rather than setting it
                // to nothing: absent and empty are different things to a
                // configuration.
                let now = (!value.is_empty()).then(|| value.to_string());
                if was == now {
                    return;
                }
                editor.edit(Edit::SetAttribute {
                    node: node.clone(),
                    attribute: attribute.to_string(),
                    was,
                    now,
                });
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // And into one of the simulator's settings for it, which is a
        // different file and so a different edit.
        let editor = editor.clone();
        let views = views.clone();
        // By the node's own name, as the simulator's file keys it, which a
        // node in a subdiagram is not held under here.
        let node = node.clone();
        let weak = window.as_weak();
        window.on_sim_attribute_set(move |setting, value| {
            refuse_spaced!(weak, setting, value);
            {
                let node = sim::Simulator::key_of(&node.borrow());
                let mut editor = editor.borrow_mut();
                let setting = setting.to_string();
                let was = editor
                    .document()
                    .simulator
                    .as_ref()
                    .and_then(|simulator| simulator.devices.get(&node))
                    .and_then(|said| said.get(&setting).cloned());
                let now = (!value.is_empty()).then(|| value.to_string());
                if was == now {
                    return;
                }
                editor.edit(Edit::SetSimDevice {
                    device: node.clone(),
                    setting,
                    was,
                    now,
                });
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let node = node.clone();
        window.on_comment_set(move |text| {
            {
                let node = node.borrow().clone();
                let mut editor = editor.borrow_mut();
                let was = editor
                    .document()
                    .node(&node)
                    .and_then(|n| n.comment.clone());
                let now = (!text.trim().is_empty()).then(|| text.to_string());
                if was == now {
                    return;
                }
                editor.edit(Edit::SetNodeComment {
                    node: node.clone(),
                    was,
                    now,
                });
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // A name typed and done with: see the name field. Refused, with the
        // reason under the field, where another node has it or it is no
        // name: see `Document::rename_refused`. Made, as one edit that
        // carries the node's lines, simulator settings and showing at its
        // page's edge with it; and the window, where it is, is the renamed
        // node's from then on, so the name drawn on the canvas changes and
        // nothing else seems to.
        let editor = editor.clone();
        let views = views.clone();
        let node = node.clone();
        let weak = window.as_weak();
        window.on_renamed(move |now| {
            let now = now.trim().to_string();
            let was = node.borrow().clone();
            let refused = editor.borrow().document().rename_refused(&was, &now);
            if let Some(window) = weak.upgrade() {
                window.set_name_trouble(
                    refused.clone().unwrap_or_default().into(),
                );
            }
            if refused.is_some() || Qualified::parse(&was).node == now {
                return;
            }
            let renamed = Qualified {
                in_: Qualified::parse(&was).in_,
                node: now,
            }
            .absolute();
            editor.borrow_mut().edit(Edit::RenameNode {
                was: was.clone(),
                now: renamed.clone(),
            });
            *node.borrow_mut() = renamed.clone();
            let gone = {
                let mut views = views.borrow_mut();
                let window = views.attributes.remove(&was);
                // A window still open on a node of that name since removed,
                // which this one now speaks for.
                window
                    .and_then(|window| views.attributes.insert(renamed, window))
            };
            if let Some(gone) = gone {
                let _ = gone.hide();
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // A search in the part finder, among the parts a node of this one's
        // type can be. What was asked stays in the finder's fields.
        let editor = editor.clone();
        let node = node.clone();
        let weak = window.as_weak();
        window.on_find(move |role, kind, maker, number| {
            let node_type = editor
                .borrow()
                .document()
                .node(&node.borrow())
                .map(|n| n.node_type.clone())
                .unwrap_or_default();
            let found = parts_found(&node_type, role, &kind, &maker, &number);
            if let Some(window) = weak.upgrade() {
                window.set_found(ModelRc::from(Rc::new(VecModel::from(found))));
                window.set_searched(true);
            }
        });
    }
    {
        // A part chosen in the finder: the node is written under it, as one
        // edit that Undo takes back, spelled as the table spells it.
        let editor = editor.clone();
        let views = views.clone();
        let node = node.clone();
        let weak = window.as_weak();
        window.on_use_part(move |maker, number| {
            let now = tcsprotocol::graph::PartOf {
                manufacturer: maker.to_string(),
                part: number.to_string(),
            };
            set_part(&mut editor.borrow_mut(), &node.borrow(), now);
            if let Some(window) = weak.upgrade() {
                window.set_part_trouble("".into());
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // A part TCS does not know, given the next `unk-` number.
        let editor = editor.clone();
        let views = views.clone();
        let node = node.clone();
        let weak = window.as_weak();
        window.on_new_unknown_part(move || {
            let now = editor.borrow().document().new_unknown_part();
            set_part(&mut editor.borrow_mut(), &node.borrow(), now);
            if let Some(window) = weak.upgrade() {
                window.set_part_trouble("".into());
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // A part TCS does not know, by the maker and number typed in the
        // finder, held to what the file would be held to; what is wrong
        // with them is said under the finder, and nothing is written.
        let editor = editor.clone();
        let views = views.clone();
        let node = node.clone();
        let weak = window.as_weak();
        window.on_use_typed_part(move |maker, number| {
            let node_type = editor
                .borrow()
                .document()
                .node(&node.borrow())
                .map(|n| n.node_type.clone())
                .unwrap_or_default();
            let trouble = match typed_part(&node_type, &maker, &number) {
                Ok(now) => {
                    set_part(&mut editor.borrow_mut(), &node.borrow(), now);
                    String::new()
                }
                Err(why) => why,
            };
            if let Some(window) = weak.upgrade() {
                window.set_part_trouble(trouble.into());
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // A datasheet typed for a part the table has none for, or emptied.
        // An address refused is said under the field, which keeps what was
        // typed so that it can be put right.
        let editor = editor.clone();
        let views = views.clone();
        let node = node.clone();
        let weak = window.as_weak();
        window.on_give_datasheet(move |address| {
            let given = give_datasheet(
                &mut editor.borrow_mut(),
                &node.borrow(),
                &address,
            );
            if let Some(window) = weak.upgrade() {
                window.set_datasheet_trouble(
                    given.err().unwrap_or_default().into(),
                );
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    // The part's datasheet, in the desktop's browser, which tcs-cfge does
    // not wait for. Where none can be started, the terminal is told, as
    // for a printed PDF that cannot be shown.
    window.on_open_datasheet(|address| {
        if let Err(why) = print::open_in_viewer(address.as_str()) {
            eprintln!("tcs-cfge: {address} cannot be opened: {why}");
        }
    });
    {
        // Closing takes a press of its own, which is the point of a window
        // per node: one that closed itself when another node was pressed
        // would be the panel this replaced.
        let editor = editor.clone();
        let views = views.clone();
        let node = node.clone();
        let weak = window.as_weak();
        window.on_closed(move || {
            // Not while the name typed is refused, which would go unsaid:
            // it is put right or cleared first.
            if weak
                .upgrade()
                .is_some_and(|window| !window.get_name_trouble().is_empty())
            {
                return;
            }
            let window = views.borrow_mut().attributes.remove(&*node.borrow());
            if let Some(window) = window {
                let _ = window.hide();
            }
            // Checked again as it closes, so an error put right in it
            // leaves the errors button's list.
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // Closed by the window system rather than by Close: what was typed
        // and not yet taken is taken all the same, as Close takes it. A
        // value that vanished because the window was closed one way and not
        // the other would be a value nobody could trust to be there.
        let weak = window.as_weak();
        let editor = editor.clone();
        let views = views.clone();
        window.window().on_close_requested(move || {
            let refused = weak.upgrade().is_some_and(|window| {
                window.invoke_take();
                !window.get_name_trouble().is_empty()
            });
            // Hidden and kept, unlike a window Close drops, so its finder
            // is emptied here: a node opened again starts afresh.
            if !refused {
                if let Some(window) = weak.upgrade() {
                    empty_finder(&window);
                }
            }
            // And checked again, as Close checks it.
            views.borrow().refresh(&editor.borrow());
            // Kept open while the name typed is refused, as Close keeps it.
            if refused {
                slint::CloseRequestResponse::KeepWindowShown
            } else {
                slint::CloseRequestResponse::HideWindow
            }
        });
    }
}

/// Settles one divider where a gesture left it.
///
/// `which` is the pane on the divider's left -- `Pane::Devices` for the line
/// between the device pane and the vehicle's, `Pane::Vehicle` for the one
/// between the vehicle's and the gateway pane. Both gestures are the same work,
/// and writing it twice is two places for the clamping to be got wrong in.
///
/// The new place is snapped to the grid and kept inside [`divider_range`],
/// saved as a preference, and every window redrawn; a divider that did not
/// move writes and redraws nothing.
///
/// # Arguments
///
/// * `editor` - The session whose nodes the divider stops against.
/// * `views`  - The windows, which hold where the dividers are.
/// * `which`  - The pane on the divider's left.
/// * `dx`     - How far the gesture moved the divider, in working-pane
///              units, rightward positive.
fn drag_divider(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    which: Pane,
    dx: f32,
) {
    let dividers = views.borrow().divider.clone();
    {
        let editor = editor.borrow();
        let was = dividers.get();
        let (low, high) = divider_range(editor.document(), was, which);
        let from = if which == Pane::Devices {
            was.devices
        } else {
            was.vehicle
        };
        // On the grid, and inside what stops it: a node's edge is not always
        // a grid point, so the bounds are taken in to the nearest ones.
        let (low, high) = (pane::grid_ceil(low), pane::grid_floor(high));
        let now = snap((from + dx.round() as i32, 0))
            .0
            .clamp(low, high.max(low));
        if now == from {
            // It did not move, or it was already against what stops it.
            // Nothing to redraw and nothing to write: a settings file
            // rewritten on every press of a handle is a file written for
            // nothing.
            return;
        }
        dividers.set(if which == Pane::Devices {
            Dividers {
                devices: now,
                ..was
            }
        } else {
            Dividers {
                vehicle: now,
                ..was
            }
        });
    }

    remember(&views.borrow());
    views.borrow().refresh(&editor.borrow());
}

/// Moves one of the two lines between the selection lists where a gesture
/// dragged it.
///
/// `dy` is how far it moved and `tall` how tall the whole column is, both in
/// the window's own pixels: the share that changed is the one, over the other,
/// and the arithmetic is here rather than in the markup for the reason the
/// link routes are -- it can be read and tested here.
///
/// Each line moves the boundary between its own two neighbours and leaves the
/// third alone, which is what a person dragging it expects: the list above
/// grows by what the list below gives up. Nothing may be squeezed below
/// [`settings::LEAST`] per cent of the column, so a line dragged to the top or
/// the bottom stops a tenth short of it -- a list with nothing showing is
/// a list whose entries cannot be reached, and a line dragged to the edge is
/// easy to do by accident and hard to understand afterwards.
///
/// The arithmetic is [`list_shares_after`], which is the part worth testing.
/// The new shares are saved as a preference and every window redrawn; a line
/// that did not move writes and redraws nothing.
///
/// # Arguments
///
/// * `editor` - The session, for redrawing.
/// * `views`  - The windows, which hold the lists' shares.
/// * `which`  - The list above the line that moved.
/// * `dy`     - How far the line moved, in pixels, downward positive.
/// * `tall`   - How tall the whole column is, in pixels.
fn drag_list_divider(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    which: Pane,
    dy: f32,
    tall: f32,
) {
    let lists = views.borrow().lists.clone();
    let physical = views.borrow().physical_list.clone();
    let was = lists.get();
    let now = list_shares_after(was, physical.get(), which, dy, tall);
    if now == was {
        // It did not move, or it was already against what stops it: nothing
        // to redraw, and nothing to write.
        return;
    }
    lists.set(now);
    // The device list takes what the other three leave, so the physical list
    // gives way where the two below it have taken its room.
    physical.set(settings::list_shares(now.0, now.1, physical.get()).2);

    remember(&views.borrow());
    views.borrow().refresh(&editor.borrow());
}

/// Writes down how the panes and the lists are divided now, as the settings
/// keep them.
///
/// # Arguments
///
/// * `views` - The windows, which hold where every divider is.
fn remember(views: &Views) {
    let dividers = views.divider.get();
    let (gateway_percent, vehicle_percent) = percents_for(dividers);
    let (list_gateway_percent, list_vehicle_percent) = views.lists.get();
    settings::save(settings::Settings {
        gateway_percent,
        vehicle_percent,
        list_gateway_percent,
        list_vehicle_percent,
        physical_percent: pane::physical_percent(dividers.physical),
        list_physical_percent: views.physical_list.get(),
        autosave: views.autosave.get(),
    });
}

/// Moves the line between the Physical pane and the devices where a
/// gesture dragged it: the Physical pane grows as the line goes right, it
/// being the pane to the line's left.
///
/// Its width snapped to the grid and kept inside [`settings::LEAST`] to
/// [`settings::MOST`] per cent of the working width, saved as a preference
/// and every window redrawn; a line that did not move writes nothing.
///
/// # Arguments
///
/// * `editor` - The session, for redrawing.
/// * `views`  - The windows, which hold the Physical pane's width.
/// * `dx`     - How far the line moved, in pixels, rightward positive.
fn drag_physical_divider(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    dx: f32,
) {
    let dividers = views.borrow().divider.clone();
    let was = dividers.get();
    let now = pane::physical_width(pane::physical_percent(pane::grid_ceil(
        was.physical + dx.round() as i32,
    )));
    if now == was.physical {
        return;
    }
    dividers.set(Dividers {
        physical: now,
        ..was
    });
    remember(&views.borrow());
    views.borrow().refresh(&editor.borrow());
}

/// Moves the line under the physical list where a gesture dragged it: the
/// physical list grows by what the device list below it gives up.
///
/// # Arguments
///
/// * `editor` - The session, for redrawing.
/// * `views`  - The windows, which hold the lists' shares.
/// * `dy`     - How far the line moved, in pixels, downward positive.
/// * `tall`   - How tall the whole column is, in pixels.
fn drag_physical_list_divider(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    dy: f32,
    tall: f32,
) {
    if tall < 1.0 {
        return;
    }
    let (gateway, vehicle) = views.borrow().lists.get();
    let cell = views.borrow().physical_list.clone();
    let was = cell.get();
    let now = settings::physical_list_share(
        was + (dy / tall * 100.0).round() as i32,
        gateway,
        vehicle,
    );
    if now == was {
        return;
    }
    cell.set(now);
    remember(&views.borrow());
    views.borrow().refresh(&editor.borrow());
}

/// Works out what the two shares become when a line is dragged this far.
///
/// `was` is the gateway list's share and the vehicle list's, and `physical` the
/// physical list's at the top, the device list taking what is left; `which`
/// is the list above the line that moved -- the
/// device list for the upper line, the vehicle list for the lower one, the
/// lists running devices, vehicle, gateway down the column; `dy` is how far it
/// went and `tall` how tall the column is, both in pixels.
///
/// A share of the column, worked out here rather than in the markup: a
/// percentage is what somebody chose and what the settings file keeps, where a
/// pixel count is how this window happens to be sized today. And every share
/// comes back inside [`settings::LEAST`] however far the line was dragged,
/// which is the rule a test can hold this to and a markup cannot.
///
/// # Arguments
///
/// * `(gateway, vehicle)` - The gateway list's and the vehicle list's
///                          shares of the column now, in per cent.
/// * `physical`           - The physical list's share, which neither line
///                          moves but which the device list's room is
///                          what is left after.
/// * `which`              - The list above the line that moved:
///                          `Pane::Devices` for the upper line, anything else
///                          for the lower.
/// * `dy`                 - How far the line went, in pixels, downward
///                          positive.
/// * `tall`               - How tall the column is, in pixels; under one pixel
///                          changes nothing.
///
/// # Returns
///
/// The gateway list's and the vehicle list's new shares, in per cent.
fn list_shares_after(
    (gateway, vehicle): (i32, i32),
    physical: i32,
    which: Pane,
    dy: f32,
    tall: f32,
) -> (i32, i32) {
    if tall < 1.0 {
        return (gateway, vehicle);
    }
    let step = (dy / tall * 100.0).round() as i32;
    if step == 0 {
        return (gateway, vehicle);
    }
    // Each line moves only the boundary between its own two neighbours, so
    // the step is held to what both of them can give: the third list is not
    // touched however far the line goes.
    let device = 100 - gateway - vehicle - physical;
    let least = settings::LEAST;
    let asked = match which {
        // The upper line takes from the vehicle list and gives to the device
        // one, which is whatever is left.
        Pane::Devices => {
            let step = step.clamp(least - device, vehicle - least);
            (gateway, vehicle - step)
        }
        // The lower line takes from the gateway list and gives to the
        // vehicle's.
        _ => {
            let step = step.clamp(least - vehicle, gateway - least);
            (gateway - step, vehicle + step)
        }
    };
    let (gateway, vehicle, _) =
        settings::list_shares(asked.0, asked.1, physical);
    (gateway, vehicle)
}

/// Shows what might be wrong, with somewhere to go and something to decide.
///
/// `aside` says which of the two lists: what has not been looked at, or what
/// somebody looked at and left. One window, pointed at either -- two windows
/// saying almost the same thing would be two windows to keep in step -- so
/// pressing the other button points this one at the other list.
///
/// Rows are held by their place in the list, which is why the window is
/// refreshed after every decision: a row acted on changes the list under it,
/// and an index into a list that has moved is a decision about the wrong node.
///
/// # Arguments
///
/// * `editor` - The session whose concerns are listed and decided.
/// * `views`  - The windows, which keep the list's window once it is made.
/// * `aside`  - Whether to show what was set aside rather than what has not
///              been looked at.
fn show_concerns(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    aside: bool,
) {
    if views.borrow().concerns.is_none() {
        let window = match ConcernsWindow::new() {
            Ok(window) => {
                session!(&window);
                window
            }
            Err(e) => {
                eprintln!("tcs-cfge: the list cannot be shown: {e}");
                return;
            }
        };
        {
            let editor = editor.clone();
            let views = views.clone();
            window.on_go_to(move |which| {
                let node = {
                    let shown = views.borrow();
                    let Some(window) = shown.concerns.as_ref() else {
                        return;
                    };
                    let list =
                        listed(&editor.borrow(), &shown, window.get_aside());
                    match list.get(which as usize) {
                        Some(concern) => concern.node().to_string(),
                        None => return,
                    }
                };
                go_to(editor.clone(), views.clone(), &node);
            });
        }
        {
            let editor = editor.clone();
            let views = views.clone();
            window.on_decided(move |which| {
                let decision = {
                    let shown = views.borrow();
                    let Some(window) = shown.concerns.as_ref() else {
                        return;
                    };
                    let was_aside = window.get_aside();
                    let editor = editor.borrow();
                    let list = listed(&editor, &shown, was_aside);
                    list.get(which as usize).map(|concern| match concern {
                        // A terminal is marked optional, or its mark taken
                        // off, which is the decision tcs-verify reads.
                        Concern::Terminal {
                            node,
                            terminal,
                            optional,
                        } => {
                            let attribute = format!("{terminal}-optional");
                            Edit::SetAttribute {
                                node: node.clone(),
                                was: editor
                                    .document()
                                    .node(node)
                                    .and_then(|n| n.attributes.get(&attribute))
                                    .cloned(),
                                attribute,
                                now: (!optional).then(|| "true".to_string()),
                            }
                        }
                        _ => Edit::SetAside {
                            node: concern.node().to_string(),
                            kind: concern.kind(),
                            aside: !was_aside,
                        },
                    })
                };
                if let Some(edit) = decision {
                    editor.borrow_mut().edit(edit);
                    // The list has changed under the row that was pressed, so
                    // it is written again before anybody presses another: the
                    // refresh does that, as it does after every change.
                    views.borrow().refresh(&editor.borrow());
                }
            });
        }
        {
            let views = views.clone();
            window.on_closed(move || {
                let window = views.borrow_mut().concerns.take();
                if let Some(window) = window {
                    let _ = window.hide();
                }
            });
        }
        views.borrow_mut().concerns = Some(window);
    }

    list_concerns(&editor.borrow(), &views.borrow(), aside);
    let window = views
        .borrow()
        .concerns
        .as_ref()
        .map(|window| window.as_weak());
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        if let Err(e) = window.show() {
            eprintln!("tcs-cfge: the list cannot be shown: {e}");
        }
    }
}

/// Finds the concerns, the drawing's own and what `tcs-verify` warned of when
/// the errors were last worked out, apart from those set aside.
///
/// # Arguments
///
/// * `editor` - The session whose concerns are found.
/// * `views`  - The windows, which keep what tcs-verify warned of.
///
/// # Returns
///
/// What has not been looked at, and what was set aside: see
/// `Document::concerns_with`.
fn concerns_of(editor: &Editor, views: &Views) -> (Vec<Concern>, Vec<Concern>) {
    editor.document().concerns_with(&views.unfinished.borrow())
}

/// The concerns one of the two lists shows, in the order its rows number
/// them: what was set aside; or what has not been looked at, followed by the
/// terminals nothing is linked to that their nodes mark optional.
///
/// # Arguments
///
/// * `editor` - The session whose concerns are listed.
/// * `views`  - The windows, which keep what tcs-verify warned of.
/// * `aside`  - Whether it is the list of what was set aside.
///
/// # Returns
///
/// The concerns.
fn listed(editor: &Editor, views: &Views, aside: bool) -> Vec<Concern> {
    let (mut raised, set_aside) = concerns_of(editor, views);
    if aside {
        return set_aside;
    }
    raised.extend(
        editor
            .document()
            .marked_optional(&views.unfinished.borrow()),
    );
    raised
}

/// What a page is called in a heading of the concerns' list.
///
/// # Arguments
///
/// * `home` - The page: `None` for the top.
///
/// # Returns
///
/// Its heading.
fn page_heading(home: &Home) -> String {
    match home {
        None => "The top page".to_string(),
        Some(name) => format!("Subdiagram \"{name}\""),
    }
}

/// Makes the rows of one of the two lists of concerns: one for each, and
/// headings over the terminals nothing is linked to -- those not marked
/// optional, then those marked -- and over each page's among them.
///
/// # Arguments
///
/// * `shown` - The concerns, as [`listed`] gives them.
///
/// # Returns
///
/// The rows, each numbered by its concern's place in `shown`.
fn concern_rows(shown: &[Concern]) -> Vec<ConcernRow> {
    let mut rows = Vec::new();
    let heading = |said: String, depth: i32| ConcernRow {
        said: said.into(),
        node: Default::default(),
        heading: true,
        depth,
        which: -1,
        terminal: false,
        optional: false,
    };
    // Which section and which page the last row was in, so that a heading
    // is written where either changes.
    let mut was: Option<(bool, Home)> = None;
    for (which, concern) in shown.iter().enumerate() {
        let (depth, terminal, optional) = match concern {
            Concern::Terminal { optional, .. } => {
                let page = Qualified::parse(concern.node()).in_;
                let section = was.as_ref().map(|(marked, _)| *marked);
                if section != Some(*optional) {
                    rows.push(heading(
                        if *optional {
                            "Terminals marked optional, meant to be left \
                             unlinked"
                        } else {
                            "Terminals with nothing linked to them"
                        }
                        .to_string(),
                        0,
                    ));
                }
                if section != Some(*optional)
                    || was.as_ref().map(|(_, home)| home) != Some(&page)
                {
                    rows.push(heading(page_heading(&page), 1));
                }
                was = Some((*optional, page));
                (2, true, *optional)
            }
            _ => (0, false, false),
        };
        rows.push(ConcernRow {
            said: concern.describe().into(),
            node: concern.node().into(),
            heading: false,
            depth,
            which: which as i32,
            terminal,
            optional,
        });
    }
    rows
}

/// Writes one of the two lists of concerns into their window, if it is
/// open.
///
/// # Arguments
///
/// * `editor` - The session whose concerns are listed.
/// * `views`  - The windows, which hold the list's window.
/// * `aside`  - Whether to list what was set aside rather than what has not
///              been looked at.
fn list_concerns(editor: &Editor, views: &Views, aside: bool) {
    let rows = concern_rows(&listed(editor, views, aside));

    // What the Copy button copies: every row, one to a line, set in as far
    // as it is shown.
    let everything: Vec<String> = rows
        .iter()
        .map(|row| format!("{}{}", "  ".repeat(row.depth as usize), row.said))
        .collect();

    if let Some(window) = views.concerns.as_ref() {
        window.set_aside(aside);
        window.set_everything(everything.join("\n").into());
        window.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    }
}

/// Shows a node: chosen, in view, and with its window open.
///
/// What "go to it" means. The outline says which node the list was talking
/// about, the scroll puts it where it can be seen -- a node named in a list
/// and drawn eight hundred pixels below the fold is a list that points at
/// nothing -- and the window is what somebody went there to look at. On its
/// own page, which is opened if it is a subdiagram's, and a third of the way
/// down it where the sheet allows: in full view, with room below it for
/// the lines a concern is usually about.
///
/// # Arguments
///
/// * `editor` - The session the node is in.
/// * `views`  - The windows, one of which shows the node.
/// * `node`   - The node's qualified name, as a link would give it.
fn go_to(editor: Rc<RefCell<Editor>>, views: Rc<RefCell<Views>>, node: &str) {
    let (drawing, chosen) = {
        let views = views.borrow();
        (views.drawing.clone(), views.chosen.clone())
    };
    bring_into_view_at(&editor, &views, &drawing, &chosen, node, A_THIRD);
    show_node(&editor, &views, node);
}

/// Goes to one of the errors the errors button lists.
///
/// What choosing it from the button's menu does, by what kind of error it
/// is: a node's is shown in the middle of its page with its window open, so
/// its values can be put right, and checked again when that window closes;
/// a line's is shown in the middle of the page it is drawn on, and lit; a
/// group's opens the groups window on it, and the parameters' theirs. A name
/// two nodes share, or a node without one, is given a name nothing has
/// first, which is the one repair the editor makes by itself, so that its
/// window can be opened at all. An error put right leaves the list at the
/// next refresh: see `Views::refresh`.
///
/// # Arguments
///
/// * `editor`  - The session the error is in.
/// * `views`   - The windows.
/// * `drawing` - The gesture in hand, which a page opened is wired to.
/// * `chosen`  - Which node each window shows as chosen.
/// * `which`   - The error's place in the button's list.
fn go_to_error(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    drawing: &Rc<RefCell<Option<Drawing>>>,
    chosen: &Rc<RefCell<BTreeMap<String, String>>>,
    which: usize,
) {
    let trouble = views.borrow().errors.borrow().get(which).cloned();
    let Some(trouble) = trouble else { return };
    let node_at = |at: usize| {
        let editor = editor.borrow();
        let node = editor.document().nodes.get(at)?;
        Some(Qualified::of(&node.name, &node.home).absolute())
    };
    match trouble.fix {
        Fix::Line(line) => {
            // On the page both its ends are on; one between pages is drawn
            // on the top page, to its subdiagram's box.
            let from = Qualified::parse(&line.from).in_;
            let page = if from == Qualified::parse(&line.to).in_ {
                from
            } else {
                None
            };
            if let Some(name) = &page {
                open_page(editor, views, drawing, chosen, name);
            }
            *views.borrow().lit.borrow_mut() = Some(line.clone());
            views.borrow().refresh(&editor.borrow());
            let dividers = views.borrow().divider.get();
            let ends =
                ends_of(editor.borrow().document(), &line, &page, dividers);
            place_at(
                &views.borrow(),
                &page,
                (ends.from.1 + ends.to.1) / 2.0,
                HALF,
            );
        }
        Fix::Name => {
            let Some(at) = trouble.at else { return };
            let spare = editor.borrow().document().spare_name(at);
            editor.borrow_mut().settle_name(at, &spare);
            if let Some(node) = node_at(at) {
                go_to_node(editor, views, drawing, chosen, &node);
            }
        }
        Fix::Node => {
            if let Some(node) = trouble.at.and_then(node_at) {
                go_to_node(editor, views, drawing, chosen, &node);
            }
        }
        Fix::Group(group) => {
            *views.borrow().showing.borrow_mut() = group;
            show_group(editor, views);
        }
        Fix::Parameters => show_parameters(editor, views),
        // Nothing here to go to: the menu says what it is, which is all
        // there is.
        Fix::Nothing => {}
    }
}

/// Shows a node with an error: on its page, in the middle of the window,
/// chosen, and with its own window open.
///
/// # Arguments
///
/// * `editor`  - The session the node is in.
/// * `views`   - The windows.
/// * `drawing` - The gesture in hand, which a page opened is wired to.
/// * `chosen`  - Which node each window shows as chosen.
/// * `node`    - The node's qualified name.
fn go_to_node(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    drawing: &Rc<RefCell<Option<Drawing>>>,
    chosen: &Rc<RefCell<BTreeMap<String, String>>>,
    node: &str,
) {
    bring_into_view(editor, views, drawing, chosen, node);
    show_node(editor, views, node);
}

/// Shows a node on its page, in the middle of the window and chosen,
/// without opening its window: what Find does, which goes from node to
/// node, and what [`go_to_node`] does first.
///
/// # Arguments
///
/// * `editor`  - The session the node is in.
/// * `views`   - The windows.
/// * `drawing` - The gesture in hand, which a page opened is wired to.
/// * `chosen`  - Which node each window shows as chosen.
/// * `node`    - The node's qualified name.
fn bring_into_view(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    drawing: &Rc<RefCell<Option<Drawing>>>,
    chosen: &Rc<RefCell<BTreeMap<String, String>>>,
    node: &str,
) {
    bring_into_view_at(editor, views, drawing, chosen, node, HALF);
}

/// Where in a window [`bring_into_view`] puts a node: its middle halfway
/// down what the window shows.
const HALF: f32 = 0.5;

/// And where "go to it" from the concerns' list puts one: a third of the way
/// down, with room below it.
const A_THIRD: f32 = 1.0 / 3.0;

/// Shows a node on its page, chosen, with its middle at a share of the way
/// down the window, without opening its window.
///
/// # Arguments
///
/// * `editor`   - The session the node is in.
/// * `views`    - The windows.
/// * `drawing`  - The gesture in hand, which a page opened is wired to.
/// * `chosen`   - Which node each window shows as chosen.
/// * `node`     - The node's qualified name.
/// * `fraction` - How far down the window, from nought at the top to one at
///                the bottom.
fn bring_into_view_at(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    drawing: &Rc<RefCell<Option<Drawing>>>,
    chosen: &Rc<RefCell<BTreeMap<String, String>>>,
    node: &str,
    fraction: f32,
) {
    let home = Qualified::parse(node).in_;
    if let Some(name) = &home {
        open_page(editor, views, drawing, chosen, name);
    }
    // A node and not a line, so no line is lit.
    *views.borrow().lit.borrow_mut() = None;
    chosen
        .borrow_mut()
        .insert(home.clone().unwrap_or_default(), node.to_string());
    views.borrow().refresh(&editor.borrow());
    let middle = editor.borrow().document().node(node).map(|found| {
        let (_, tall) = pane::size_of(&found.node_type);
        found.at.1 as f32 + tall as f32 / 2.0
    });
    if let Some(middle) = middle {
        place_at(&views.borrow(), &home, middle, fraction);
    }
}

/// Scrolls a page's window so that a height on its sheet is a share of the
/// way down what it shows, or as near as the top of the sheet allows.
///
/// # Arguments
///
/// * `views`    - The windows.
/// * `home`     - The page: `None` for the top.
/// * `at`       - The height on the sheet, in the sheet's pixels.
/// * `fraction` - How far down the window, from nought at the top to one at
///                the bottom.
fn place_at(views: &Views, home: &Home, at: f32, fraction: f32) {
    let scroll = |window: &MainWindow| {
        let above = window.get_canvas_view_height() * fraction;
        // Negative as the view goes down the sheet: see `canvas-offset`.
        window.set_canvas_offset(-(at - above).max(0.0));
    };
    match home {
        None => {
            if let Some(top) = views.top.upgrade() {
                scroll(&top);
            }
        }
        Some(name) => {
            if let Some(window) = views.open.get(name) {
                scroll(window);
            }
        }
    }
}

/// The nodes a command given on one node is about: every node selected on
/// its page where it is one of them, and otherwise it alone.
///
/// # Arguments
///
/// * `views` - The windows, which hold the selection.
/// * `home`  - The node's page: `None` for the top.
/// * `name`  - The node's own name on the page.
///
/// # Returns
///
/// The nodes, each by its own name on the page.
fn selected_with(views: &Views, home: &Home, name: &str) -> Vec<String> {
    let all = views.selection(home);
    if all.iter().any(|one| one == name) {
        all
    } else {
        vec![name.to_string()]
    }
}

/// Asks whether a node, or several, should go, and takes them away if the
/// answer is yes.
///
/// A node's Delete asks first. It is next to Edit in a menu a click opens, so
/// a press meant for Edit is a press away from it -- and a node is not one
/// word: it is its attributes and every line that touches it, which go with
/// it. Undo would put all of that back, a removal being one edit, but an undo
/// somebody has to discover is no answer to a node that has already gone.
/// Several selected go together, by one answer and in one edit, as one Cut
/// takes them.
///
/// One window at a time, re-pointed at whatever was asked about: it names
/// what goes, and two of them would leave somebody answering whichever was
/// on top. Deleting is what the window's Delete does and nothing else here
/// does it, so a window that cannot be made is a node that cannot be
/// deleted -- said on the error output, rather than deleting it unasked.
///
/// # Arguments
///
/// * `editor` - The session the nodes are in.
/// * `views`  - The windows, which keep the question's window once it is
///              made.
/// * `home`   - The page the nodes are on: `None` for the top.
/// * `names`  - The nodes asked about, each by its own name on the page; a
///              node already gone is not asked about, and nothing is asked
///              where none is left.
fn confirm_delete(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    home: &Home,
    names: &[String],
) {
    // Nothing to ask about: nodes somebody deleted while the menu was open.
    let names: Vec<String> = names
        .iter()
        .filter(|name| {
            let whole = Qualified::of(name, home).absolute();
            editor.borrow().document().node(&whole).is_some()
        })
        .cloned()
        .collect();
    let Some(first) = names.first() else {
        return;
    };
    let node = match names.len() {
        1 => Qualified::of(first, home).absolute(),
        many => format!("{many} nodes"),
    };

    if views.borrow().deleting.is_none() {
        let window = match DeleteWindow::new() {
            Ok(window) => {
                session!(&window);
                window
            }
            Err(e) => {
                eprintln!("tcs-cfge: {node} cannot be asked about: {e}");
                return;
            }
        };
        {
            let editor = editor.clone();
            let views = views.clone();
            window.on_confirmed(move || {
                let asked = views.borrow().held.deleting.borrow_mut().take();
                if let Some((home, names)) = asked {
                    let removal = clipboard::removal(
                        editor.borrow().document(),
                        &home,
                        &names,
                    );
                    if let Some(removal) = removal {
                        editor.borrow_mut().edit(removal);
                    }
                }
                hide_deleting(&views);
                views.borrow().refresh(&editor.borrow());
            });
        }
        {
            let views = views.clone();
            window.on_cancelled(move || hide_deleting(&views));
        }
        views.borrow_mut().deleting = Some(window);
    }

    let lines = {
        let wholes: Vec<String> = names
            .iter()
            .map(|name| Qualified::of(name, home).absolute())
            .collect();
        editor.borrow().document().lines_touching(&wholes)
    };
    let them = if names.len() == 1 { "it" } else { "them" };
    let carries = match lines {
        0 => String::new(),
        1 => format!("One line is attached to {them} and goes with {them}."),
        many => {
            format!("{many} lines are attached to {them} and go with {them}.")
        }
    };
    let question = match names.len() {
        1 => format!("Delete \"{node}\"?"),
        _ => format!("Delete these {node}: {}?", names.join(", ")),
    };
    *views.borrow().held.deleting.borrow_mut() = Some((home.clone(), names));

    let window = views
        .borrow()
        .deleting
        .as_ref()
        .map(|window| window.as_weak());
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        window.set_node(node.as_str().into());
        window.set_question(question.into());
        window.set_carries(carries.into());
        if let Err(e) = ask!(&window) {
            eprintln!("tcs-cfge: {node} cannot be asked about: {e}");
        }
    }
}

/// What choosing an error from the errors button does.
///
/// One of these per problem, chosen by what kind of problem it is: there is no
/// use opening a node's window for a line that goes nowhere, and no use
/// showing a line for a node whose address is malformed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Fix {
    /// A name mends it: two nodes sharing one, or a node without one. The
    /// one kind of problem the editor can mend by itself, so choosing it
    /// gives the node a name nothing has and opens its window, where the
    /// name can be made a better one.
    Name,
    /// The node has to be looked at or taken out, which is somebody's
    /// decision: an address that is not an address, a group that is not
    /// declared, a device with no trigger, a type this build has not got.
    Node,
    /// A group nothing is in, which is shown in the groups window.
    Group(String),
    /// A line: one that goes nowhere, one that goes back where it came from,
    /// one of two into a single input. It is shown, lit, in the middle of
    /// the window it is drawn in.
    Line(Link),
    /// The `tcspecial` section, which is edited in its own window.
    Parameters,
    /// Nothing the editor can offer, beyond leaving it: a problem `tcs-verify`
    /// finds in the files that is about no node on the canvas -- a group's
    /// interval, the simulator file -- and has no window of its own here.
    Nothing,
}

/// One problem a configuration opened with, and what can be done about it.
///
/// Built from every fault the document reports -- see `Document::faults` --
/// so that nothing arrives in the alert with no offer beside it. What differs
/// between them is the offer: see [`Fix`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Trouble {
    /// Where the node is in the document, which is how a rename reaches the
    /// right one of two nodes that share a name: see
    /// `Document::rename_at`. Nothing for a problem that is not about a node.
    at: Option<usize>,
    /// The node it is about, or nothing where there is none.
    node: String,
    /// What is wrong, in the words the fault itself uses.
    said: String,
    /// And what is offered for it.
    fix: Fix,
}

/// Which of the startup alert's kinds of error a problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A node's attributes: a value a rule refuses, a name, a type.
    Attribute,
    /// A line between two nodes.
    Link,
    /// Anything else: a group, the parameters, the simulator file.
    Other,
}

impl Trouble {
    /// Says which kind of error this is, which is what the startup alert
    /// counts.
    ///
    /// # Returns
    ///
    /// The kind, by what choosing the error does.
    fn kind(&self) -> Kind {
        match self.fix {
            Fix::Name | Fix::Node => Kind::Attribute,
            Fix::Line(_) => Kind::Link,
            Fix::Group(_) | Fix::Parameters | Fix::Nothing => Kind::Other,
        }
    }

    /// Says what the errors button's menu calls this: the node it is about
    /// and what is wrong, cut short where it is long, a menu being one line
    /// to an item. The whole of it is in the node's own window, or on the
    /// line itself.
    ///
    /// # Returns
    ///
    /// The menu's line for it.
    fn label(&self) -> String {
        const LONGEST: usize = 100;
        let said = if self.node.is_empty() || self.said.contains(&self.node) {
            self.said.clone()
        } else {
            format!("{}: {}", self.node, self.said)
        };
        if said.chars().count() <= LONGEST {
            return said;
        }
        let mut short: String = said.chars().take(LONGEST - 1).collect();
        short.push('…');
        short
    }
}

/// Lists every problem a configuration opened with, and what is offered for
/// each.
///
/// In the order the document holds the nodes, so the list a person reads is
/// the order the file is in rather than the order the checks happen to run.
///
/// Every fault gets a row. That is the change from the first version of this:
/// a problem with no row went to the alert on its own, which says what is
/// wrong and offers nothing -- and an alert with nothing to press is a
/// complaint rather than a question. What differs between them is the offer:
/// a name for the ones a name mends, the node for the ones somebody has to
/// look at, the group, the line, or the parameters window for the rest.
///
/// # Arguments
///
/// * `document` - The configuration as it was read.
///
/// # Returns
///
/// One row per fault: the duplicate names first, one per node, and then the
/// rest in the order the document reports them. A node fault about a node
/// the document does not hold has no row.
fn troubles_of(document: &Document) -> Vec<Trouble> {
    let sharing = document.sharing_a_name();
    let mut out: Vec<Trouble> = Vec::new();

    // The duplicates first, by position, because a name two nodes share
    // cannot say which of them a row is about.
    for at in sharing {
        let Some(node) = document.nodes.get(at) else {
            continue;
        };
        out.push(Trouble {
            at: Some(at),
            node: node.name.clone(),
            said: format!(
                "\"{}\" is the name of two nodes, so a link to it does not say \
                 which one it means",
                node.name
            ),
            fix: Fix::Name,
        });
    }

    let at_of = |name: &str| {
        document.nodes.iter().position(|node| {
            Qualified::of(&node.name, &node.home).absolute() == name
        })
    };

    for fault in document.faults() {
        // The duplicates are above, one row per node rather than one per
        // name.
        if matches!(fault, Fault::DuplicateName { .. }) {
            continue;
        }
        let said = fault.describe();
        let (at, node, fix) = match &fault {
            Fault::DuplicateName { .. } => continue,
            // A node with no name at all: found by where it sits, because
            // there is no name to find it by.
            Fault::NamelessNode { at } => (
                document.nodes.iter().position(|node| node.at == *at),
                String::new(),
                Fix::Name,
            ),
            // The group ones. A node in a group nobody declared is the node's
            // to answer -- the group may be a misspelling -- and a group with
            // nothing in it is the group's.
            Fault::NoSuchGroup { node, .. } => {
                (at_of(node), node.clone(), Fix::Node)
            }
            Fault::EmptyGroup { group } => {
                (None, String::new(), Fix::Group(group.clone()))
            }
            // The lines.
            // The line the document actually holds, not one built from the
            // two names: a removal is matched by what a link joins, origin
            // and input included -- see `Link::same_connection`.
            Fault::DanglingLink { from, to } => {
                let line = document
                    .links
                    .iter()
                    .find(|link| link.from == *from && link.to == *to)
                    .cloned();
                match line {
                    Some(line) => (None, String::new(), Fix::Line(line)),
                    None => continue,
                }
            }
            Fault::SelfLink { node } => {
                let line = document
                    .links
                    .iter()
                    .find(|link| link.from == *node && link.to == *node)
                    .cloned();
                match line {
                    Some(line) => (None, String::new(), Fix::Line(line)),
                    None => continue,
                }
            }
            Fault::InputBoundTwice { node, input } => {
                // Either of the two lines into that input would do; the one
                // the document holds second is the one that made it a fault,
                // so that is the one offered.
                let line = document
                    .links
                    .iter()
                    .rfind(|link| {
                        link.to == *node
                            && link.input.as_deref() == Some(input.as_str())
                    })
                    .cloned();
                match line {
                    Some(line) => (None, String::new(), Fix::Line(line)),
                    None => (at_of(node), node.clone(), Fix::Node),
                }
            }
            // The configuration's own parameters.
            Fault::BadTcspecial { .. } => {
                (None, String::new(), Fix::Parameters)
            }
            // And everything else is a node somebody has to look at.
            Fault::UnknownType { node, .. }
            | Fault::BadNode { node, .. }
            | Fault::UntriggeredInput { node, .. } => {
                (at_of(node), node.clone(), Fix::Node)
            }
        };
        // A node fault naming a node the document does not hold has nothing
        // to offer and nothing to point at: it cannot happen from a file the
        // editor read, and if it did, the alert still says it.
        if matches!(fix, Fix::Node) && at.is_none() {
            continue;
        }
        out.push(Trouble {
            at,
            node,
            said,
            fix,
        });
    }
    out
}

/// Every error the configuration has now: the editor's own, with what
/// choosing each does, and then whatever else `tcs-verify` finds in the
/// files. What the startup alert counts and the errors button lists.
///
/// The second half is what makes the editor say what every other program
/// says. The editor's faults are its own checks of the drawing, made as it
/// changes, and deliberately lazy about what has not been typed yet; tcs-verify
/// is the rules tcspecial, tcs-moc and tcs-sim refuse a file by, asked of the
/// files as they are on the disk. A file the editor opened quietly and the
/// vehicle would refuse is the disagreement this is here to end, so the
/// errors the rules find are listed too, in tcs-verify's own words. Its
/// warnings are not errors -- a node not filled in yet, a node with no line
/// on it, which is how every node is placed -- and are counted with the
/// concerns instead: see [`verified`].
///
/// Of the files on the disk rather than the document, because the files are
/// what those programs read. They are the same thing here while Autosave is
/// on: every edit is written as it is made.
///
/// # Arguments
///
/// * `editor` - The session whose configuration is checked.
///
/// # Returns
///
/// The errors, the editor's own first; and what tcs-verify warned of, as
/// concerns.
fn errors_of(editor: &Editor) -> (Vec<Trouble>, Vec<Concern>) {
    // Nothing open, nothing wrong: see `Editor::closed`.
    if !editor.is_open() {
        return (Vec::new(), Vec::new());
    }
    let mut troubles = troubles_of(editor.document());
    let (errors, warnings) = verified(editor);
    troubles.extend(errors);
    (troubles, warnings)
}

/// Finds what `tcs-verify` says of the files that the editor's own faults do
/// not already say, its errors apart from its warnings.
///
/// Nothing for a file that is not there yet, which is how a new configuration
/// is begun: an empty session is not one with a problem.
///
/// # Arguments
///
/// * `editor` - The session whose files, as they are on the disk, are
///              checked.
///
/// # Returns
///
/// One row per error not already said, in the order tcs-verify found them;
/// and one concern per warning about a node, in the same order.
fn verified(editor: &Editor) -> (Vec<Trouble>, Vec<Concern>) {
    let (config, simulator) = editor.files();
    if !tcsos::fs::path_exists(config) {
        return (Vec::new(), Vec::new());
    }
    let simulator = simulator.filter(|path| tcsos::fs::path_exists(path));
    let report =
        tcsverify::verify(config, simulator, tcsverify::Limits::EVERYTHING);

    let document = editor.document();
    let faults = document.faults();
    let at_of = |name: &str| {
        document.nodes.iter().position(|node| {
            Qualified::of(&node.name, &node.home).absolute() == name
        })
    };

    // In the order found, as tcs-verify prints them.
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for finding in &report.findings {
        if finding
            .problem
            .as_ref()
            .is_some_and(|problem| said_already(problem, &faults))
        {
            continue;
        }
        let node = match finding.problem.as_ref().map(|problem| problem.about())
        {
            Some(tcsprotocol::About::Node(name)) => name,
            _ => String::new(),
        };
        let at = (!node.is_empty()).then(|| at_of(&node)).flatten();
        if finding.severity == Severity::Warning {
            // Every warning is a rule's about a node; one about a node the
            // drawing does not hold has nowhere to go and nothing to set
            // aside, and the file it is in is being rewritten as it is drawn.
            let said = finding.message.clone();
            match &finding.problem {
                _ if at.is_none() => {}
                // Each terminal is listed from the graph below, those marked
                // optional with them, which this warning does not say.
                Some(Problem::UnlinkedTerminal { .. }) => {}
                Some(Problem::NodeOnNoLink { .. })
                | Some(Problem::Unconnected { .. }) => {
                    warnings.push(Concern::Unlinked { node, said })
                }
                _ => warnings.push(Concern::Unfinished { node, said }),
            }
            continue;
        }
        let fix = match &finding.problem {
            _ if at.is_some() => Fix::Node,
            Some(Problem::NoTcspecial) | Some(Problem::BadTcspecial { .. }) => {
                Fix::Parameters
            }
            Some(Problem::EmptyGroup { group }) => Fix::Group(group.clone()),
            _ => Fix::Nothing,
        };
        errors.push(Trouble {
            at,
            node: if at.is_some() { node } else { String::new() },
            said: said_where(finding, at.is_some()),
            fix,
        });
    }
    warnings.extend(unlinked_terminals(document, config));
    (errors, warnings)
}

/// Finds every terminal of the configuration's nodes with nothing linked to
/// it, marked optional or not, as concerns.
///
/// tcsprotocol's rule, asked of the files as they are on the disk -- every
/// edit is saved as it is made -- so that the editor lists what tcs-verify
/// warns of and nothing else; and the terminals marked optional besides,
/// which tcs-verify has nothing to say about and the list shows after the
/// rest. Nothing for files that do not read: their errors say why.
///
/// # Arguments
///
/// * `document` - The drawing, whose nodes the concerns are about.
/// * `config`   - The configuration's top file.
///
/// # Returns
///
/// One [`Concern::Terminal`] for each, about a node the drawing holds, by
/// that node's absolute name.
fn unlinked_terminals(
    document: &Document,
    config: &std::path::Path,
) -> Vec<Concern> {
    let Ok(graph) = tcsprotocol::graph::Graph::load(config) else {
        return Vec::new();
    };
    graph
        .unlinked_terminals()
        .into_iter()
        .filter_map(|unlinked| {
            // A graph names a node by its bare name across every file, and
            // the drawing by its page as well: see `subdiagram`.
            let node = document
                .nodes
                .iter()
                .find(|node| node.name == unlinked.node)?;
            Some(Concern::Terminal {
                node: Qualified::of(&node.name, &node.home).absolute(),
                terminal: unlinked.terminal.to_string(),
                optional: unlinked.optional,
            })
        })
        .collect()
}

/// Says an error tcs-verify found as the errors button's menu says it.
///
/// Without the word "error", which is what the whole menu is, and without
/// the path the file was named by, which is the session's own file and
/// would fill a menu line before it said anything. An error about a node is
/// gone to by choosing it, so it needs no place in a file; any other starts
/// with the file's name and the line, which is the one way to find it.
///
/// # Arguments
///
/// * `finding` - What tcs-verify found.
/// * `on_node` - Whether it is about a node the drawing holds.
///
/// # Returns
///
/// The menu's words for it.
fn said_where(finding: &tcsverify::Finding, on_node: bool) -> String {
    if on_node {
        return finding.message.clone();
    }
    let file = finding.file.file_name().map_or_else(
        || finding.file.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    format!("{}: {}", finding.located(file), finding.message)
}

/// Tells whether one of the editor's own faults already says what this
/// problem says.
///
/// By what each is about rather than by its words: the editor's sentences
/// were written for a node's own window and the rules' for a file and a line,
/// and the same mistake is said both ways. Saying it twice in one list would
/// read as two mistakes.
///
/// # Arguments
///
/// * `problem` - What `tcs-verify` found.
/// * `faults`  - The editor's own faults in the same configuration.
///
/// # Returns
///
/// `true` if some fault is about the same thing as `problem`.
fn said_already(problem: &Problem, faults: &[Fault]) -> bool {
    faults.iter().any(|fault| match (problem, fault) {
        (
            Problem::DuplicateNode { name },
            Fault::DuplicateName { name: said },
        ) => name == said,
        (Problem::NamelessNode, Fault::NamelessNode { .. }) => true,
        (
            Problem::UnknownType { node, .. },
            Fault::UnknownType { node: said, .. },
        ) => node == said,
        (
            Problem::NoSuchNode { from, missing, .. },
            Fault::DanglingLink { from: f, to },
        ) => (from == f || missing == f) && (missing == to || from == to),
        (Problem::SelfLink { node }, Fault::SelfLink { node: said }) => {
            node == said
        }
        (
            Problem::NoSuchGroup { node, .. },
            Fault::NoSuchGroup { node: said, .. },
        ) => node == said,
        (Problem::EmptyGroup { group }, Fault::EmptyGroup { group: said }) => {
            group == said
        }
        (
            Problem::InputBoundTwice { node, input },
            Fault::InputBoundTwice {
                node: said,
                input: into,
            },
        ) => node == said && input == into,
        (Problem::BadNode { node, .. }, Fault::BadNode { node: said, .. })
        | (
            Problem::BadNode { node, .. },
            Fault::UnknownType { node: said, .. },
        ) => node == said,
        (Problem::BadTcspecial { .. }, Fault::BadTcspecial { .. }) => true,
        (
            Problem::UntriggeredInput { node, from },
            Fault::UntriggeredInput {
                node: said,
                from: by,
            },
        ) => node == said && from == by,
        _ => false,
    })
}

/// Says what kinds of error a configuration has, as the startup alert says
/// it: whether there are attribute errors, link errors, both, or others,
/// and where to find them. Not each error: they are in the errors button's
/// menu, and a list read once at startup is a list nobody has to hand when
/// they come to put the errors right.
///
/// # Arguments
///
/// * `troubles` - The errors, from [`errors_of`].
///
/// # Returns
///
/// The alert's words, empty for a configuration with no errors.
fn errors_said(troubles: &[Trouble]) -> String {
    let has = |kind| troubles.iter().any(|trouble| trouble.kind() == kind);
    let mut said = Vec::new();
    if has(Kind::Attribute) {
        said.push("Some nodes have attribute values that are not valid.");
    }
    if has(Kind::Link) {
        said.push("Some links are not valid.");
    }
    if has(Kind::Other) {
        said.push(if said.is_empty() {
            "The configuration has errors."
        } else {
            "There are other errors as well."
        });
    }
    if said.is_empty() {
        return String::new();
    }
    said.push(
        "Each is drawn in orange. Choose one from the errors button on the bar \
         to go to it.",
    );
    said.join("\n")
}

/// Warns, once, at startup, that the configuration has errors.
///
/// Inside the main window, in front of its drawing, rather than in a window
/// of its own: a window of its own cannot be kept in front of the main one
/// on every desktop, and a warning behind the window waiting for it is one
/// nobody finds. See ProblemsPanel in the markup.
///
/// It says what kinds of error there are and nothing more: each one is in
/// the errors button's menu, which goes to it. Ignore takes the warning
/// away and leaves the errors as they are -- orange on the canvas, listed by
/// the button, refused by `tcs-verify` -- and Quit leaves the editor.
///
/// # Arguments
///
/// * `editor` - The session just opened.
/// * `views`  - The windows, the main one of which warns.
fn warn_of_errors(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    let said = errors_said(&errors_of(&editor.borrow()).0);
    if said.is_empty() {
        return;
    }
    let top = views.borrow().top.upgrade();
    let Some(window) = top else {
        // Every one of these is still drawn and listed, so this failing is a
        // quieter editor rather than a broken one.
        eprintln!("tcs-cfge: the errors cannot be warned of: no main window");
        return;
    };
    {
        let editor = editor.clone();
        let views = views.clone();
        // The errors stay, drawn in orange and listed by the button, and none
        // of them is alerted again this session.
        window.on_problems_ignored(move || {
            ignore_faults(&editor, &views);
            hide_problems(&views);
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        // A way out of the editor, through the same path the menu's Exit
        // takes: nothing has been edited yet, so it ends there and then.
        window.on_problems_quit(move || leave(&editor, &views, Next::Exit));
    }
    window.set_problems_said(said.into());
    window.set_problems_up(true);
    views.borrow_mut().names = Some(window.as_weak());
}

/// Asks, as the editor starts, what to do about the two spellings of the
/// configuration saying different things, where it is kept in both and they
/// do; and otherwise, or once that is answered, warns of the errors it
/// opened with.
///
/// The differences are those `tcs-verify` finds in the two files, each at
/// its line, said in a panel in front of the drawing: see SpellingsPanel.
/// Rewrite writes the other spelling whole from the one opened, so that both
/// say the same; Keep both leaves them, every edit going to both and the
/// differences staying; Quit leaves, for the other to be opened instead
/// where it is the one that is right. A read-only session is told and not
/// asked: it may write nothing.
///
/// The warning about errors is asked for before this panel is taken down,
/// so that the main window, which takes no presses while either is up, is
/// not given them back between the two.
///
/// # Arguments
///
/// * `editor` - The session just opened.
/// * `views`  - The windows, the main one of which asks.
fn warn_of_spellings(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    let (said, opened, other) = {
        let editor = editor.borrow();
        let other = editor.other_spelling();
        let said = if other.is_some() {
            editor.spellings_differ()
        } else {
            Vec::new()
        };
        (said, editor.files().0.to_path_buf(), other)
    };
    let Some(other) = other.filter(|_| !said.is_empty()) else {
        warn_of_errors(editor, views);
        return;
    };
    let top = views.borrow().top.upgrade();
    let Some(window) = top else {
        // The differences are still there for tcs-verify to find, so this
        // failing is a quieter editor rather than a broken one.
        eprintln!("tcs-cfge: the spellings cannot be compared: no window");
        warn_of_errors(editor, views);
        return;
    };
    {
        let editor = editor.clone();
        let views = views.clone();
        window.on_spellings_rewrite(move || {
            editor.borrow_mut().rewrite_spellings();
            let trouble = editor.borrow().trouble().map(str::to_string);
            if let Some(trouble) = trouble {
                views.borrow().say(
                    "The other spelling could not be rewritten",
                    &trouble,
                    "Put the cause right and press Save, which writes both \
                     spellings, or open the other one instead.",
                );
            }
            warn_of_errors(&editor, &views);
            hide_spellings(&views);
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        window.on_spellings_kept(move || {
            warn_of_errors(&editor, &views);
            hide_spellings(&views);
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        // Through the same path the menu's Exit takes: nothing has been
        // edited yet, so it ends there and then.
        window.on_spellings_quit(move || leave(&editor, &views, Next::Exit));
    }
    window.set_spellings_opened(opened.display().to_string().into());
    window.set_spellings_other(other.display().to_string().into());
    window.set_spellings_said(said.join("\n").into());
    window.set_spellings_can_rewrite(!read_only());
    window.set_spellings_up(true);
}

/// Takes the question about the two spellings away, however it was
/// answered.
///
/// # Arguments
///
/// * `views` - The windows, the main one of which asks it.
fn hide_spellings(views: &Rc<RefCell<Views>>) {
    listen_when_read(views, Some(Startup::Spellings));
    let top = views.borrow().top.upgrade();
    if let Some(top) = top {
        top.set_spellings_up(false);
    }
}

/// Counts what the file arrived with as already said, so the alert leaves it
/// to the window that asks about it.
///
/// The same thing [`ignore_faults`] does, done before the first window is
/// shown rather than on a press: two windows about one set of problems, one
/// of them with nothing to press, is what this is for.
fn settled(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    ignore_faults(editor, views);
}

/// Says nothing further about what is wrong with the configuration as it
/// stands.
///
/// Every fault the document has now is counted as said, so the alert does not
/// raise it again -- and so the window that asked about them does not come
/// back. The configuration is not changed: the nodes stay as they are, on the
/// canvas in their own panes, drawn in orange, and `tcs-verify` still refuses
/// the file. What stops is the asking.
///
/// It is for the session rather than for the file, which is the distinction
/// worth stating. A decision about a *concern* is written into the file, that
/// being a judgement about the drawing somebody else should see -- see
/// `Document::aside`. A fault is an error; nobody should inherit somebody
/// else's decision to ignore one, so this is forgotten when the editor
/// closes.
///
/// A fault that goes away and comes back is said again: the set is kept by
/// what each one says, and `Views::alert_faults` drops what is no longer
/// there.
///
/// # Arguments
///
/// * `editor` - The session whose faults are counted as said.
/// * `views`  - The windows, which keep what has been said.
fn ignore_faults(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    let said: Vec<String> = editor
        .borrow()
        .faults()
        .iter()
        .map(|fault| fault.describe())
        .collect();
    let views = views.borrow();
    let mut faulted = views.faulted.borrow_mut();
    for fault in said {
        faulted.insert(fault);
    }
}

/// Takes the question about the problems away, however it was answered.
///
/// # Arguments
///
/// * `views` - The windows, the main one of which asks it.
fn hide_problems(views: &Rc<RefCell<Views>>) {
    listen_when_read(views, Some(Startup::Problems));
    let window = views.borrow_mut().names.take();
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        window.set_problems_up(false);
    }
}

/// Sets what the main window's close box does.
///
/// Closed by the window manager, which is the end of the session: the windows
/// that say what is wrong with the drawing go with it. Through the close box
/// rather than through `leave`, which is the menu's Exit: there is nothing to
/// ask about, every edit having been written as it was made, and a window
/// that asked would be a window somebody closed and then had to answer.
///
/// Its own function so that the tests close a window the way the window
/// manager closes it, rather than calling what the handler would have called.
///
/// # Arguments
///
/// * `ui`    - The main window.
/// * `views` - The windows taken down with it.
fn closing(ui: &MainWindow, views: &Rc<RefCell<Views>>) {
    let views = views.clone();
    ui.window().on_close_requested(move || {
        hide_what_is_wrong(&views);
        slint::CloseRequestResponse::HideWindow
    });
}

/// Takes down the windows that say what is wrong, whichever are up.
///
/// What closing the main window comes to: the question about the state the
/// file arrived in, the alert about something that failed, and the list of
/// concerns are all *about* the drawing, so none of them has anything to say
/// once the drawing has gone. A window left behind by a closed main window is
/// worse than untidy -- the toolkit stops when its last window closes, so one
/// still up is an editor still running with nothing to edit in, and the only
/// way out of it is to close that window as well.
///
/// Taken out of `Views` as each window's own answer does, so nothing holds a
/// window that is not there.
///
/// # Arguments
///
/// * `views` - The windows, which let go of the three taken down.
fn hide_what_is_wrong(views: &Rc<RefCell<Views>>) {
    let (names, alert, concerns) = {
        let mut views = views.borrow_mut();
        (
            views.names.take(),
            views.alert.take(),
            views.concerns.take(),
        )
    };
    // Each held only long enough to be hidden: the three are three types, so
    // they are hidden one at a time rather than walked over as one list. The
    // question, and an alert said as the editor started, are in the main
    // window itself, so they are taken down there.
    if let Some(window) = names.and_then(|window| window.upgrade()) {
        window.set_problems_up(false);
    }
    let top = views.borrow().top.upgrade();
    if let Some(top) = top {
        top.set_spellings_up(false);
        top.set_alert_up(false);
    }
    if let Some(window) = alert {
        let _ = window.hide();
    }
    if let Some(window) = concerns {
        let _ = window.hide();
    }
}

/// The windows that can come up as the editor starts, in front of the main
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Startup {
    /// The question about the two spellings saying different things.
    Spellings,
    /// The question about the problems the file opened with.
    Problems,
    /// The alert, about a file that could not be read or a simulator file
    /// that could not be used.
    Alert,
}

/// Tells whether any window that came up as the editor started is still
/// showing, leaving out `going`, which is on its way.
///
/// # Arguments
///
/// * `views` - The windows.
/// * `going` - The window on its way, which does not count; `None` counts
///             both.
///
/// # Returns
///
/// `true` while the question or the alert is still up.
fn startup_waiting(views: &Rc<RefCell<Views>>, going: Option<Startup>) -> bool {
    let views = views.borrow();
    let spellings = going != Some(Startup::Spellings)
        && views
            .top
            .upgrade()
            .is_some_and(|top| top.get_spellings_up());
    let problems = going != Some(Startup::Problems) && views.names.is_some();
    let alert = going != Some(Startup::Alert)
        && (views
            .alert
            .as_ref()
            .is_some_and(|window| window.window().is_visible())
            || views.top.upgrade().is_some_and(|top| top.get_alert_up()));
    spellings || problems || alert
}

/// Gives the main window its presses back, once what came up as the editor
/// started has been read and `going` was the last of it.
///
/// Called as each of those windows goes, and before it goes, `going` being
/// the one on its way: a window that is still up is still a question, and the
/// drawing behind it stays inert until the last of them has been answered.
///
/// The main window is up throughout -- it is shown before any of them, so
/// they are in front of it -- so this is about presses and not about showing.
/// After the start it does nothing: nothing sets `inert` again, and the
/// windows that come up while somebody works are their own business.
///
/// # Arguments
///
/// * `views` - The windows.
/// * `going` - The window on its way, if any.
fn listen_when_read(views: &Rc<RefCell<Views>>, going: Option<Startup>) {
    if startup_waiting(views, going) {
        return;
    }
    // Through a weak handle, so nothing of `views` is borrowed while the
    // window is touched: a handler that borrowed it is what runs next.
    let top = views.borrow().top.clone();
    if let Some(top) = top.upgrade() {
        top.set_inert(false);
    }
    on_top(views, false);
}

/// Keeps the windows that came up as the editor started in front of the
/// main window, or lets them go.
///
/// Shown after the main window, which puts them on top by the usual rule --
/// but the rule is the window manager's, and one that gives the focus to the
/// larger window or the one that finished drawing last puts a question behind
/// the drawing that is waiting for it, where nobody can find it and nothing
/// in front of them takes a press. So for as long as the main window waits,
/// they are asked to stay on top; once it takes presses again they are
/// ordinary windows, the alert coming back later as one among the others.
///
/// # Arguments
///
/// * `views`  - The windows, whose alert window is kept on top or let go.
/// * `wanted` - Whether to keep it on top.
fn on_top(views: &Rc<RefCell<Views>>, wanted: bool) {
    let views = views.borrow();
    if let Some(window) = views.alert.as_ref() {
        window.set_on_top(wanted);
    }
}

/// Takes the question about deleting a node away, whichever way it was
/// answered.
///
/// # Arguments
///
/// * `views` - The windows, which let go of the question's window.
fn hide_deleting(views: &Rc<RefCell<Views>>) {
    views.borrow().held.deleting.borrow_mut().take();
    let window = views.borrow_mut().deleting.take();
    if let Some(window) = window {
        let _ = window.hide();
    }
}

/// Makes ready the window that says what went wrong, before anything does.
///
/// Made once and kept hidden, rather than made when it is needed: the moment
/// it is needed is the moment something has already failed, and a window that
/// could not be made then would leave nothing to say it with. Hidden and shown
/// again, so acknowledging one thing does not throw away the means of saying
/// the next.
///
/// Without a window there is still the orange line in the bar and the error
/// output, so this failing is a quieter editor and not a broken one.
///
/// # Arguments
///
/// * `views` - The windows, which keep the alert window.
fn alerting(views: &Rc<RefCell<Views>>) {
    let window = match AlertWindow::new() {
        Ok(window) => {
            session!(&window);
            window
        }
        Err(e) => {
            eprintln!("tcs-cfge: errors cannot be shown in a window: {e}");
            return;
        }
    };
    {
        let views = views.clone();
        window.on_acknowledged(move || {
            listen_when_read(&views, Some(Startup::Alert));
            // Hidden and kept, not dropped: see above.
            let window =
                views.borrow().alert.as_ref().map(|window| window.as_weak());
            if let Some(window) = window.and_then(|window| window.upgrade()) {
                let _ = window.hide();
            }
        });
    }
    {
        // Closed by the window manager rather than by OK, which is the same
        // answer -- and as the editor starts, the main window behind it is
        // taking no presses until it is answered.
        let views = views.clone();
        window.window().on_close_requested(move || {
            listen_when_read(&views, Some(Startup::Alert));
            slint::CloseRequestResponse::HideWindow
        });
    }
    views.borrow_mut().alert = Some(window);

    // And the same answer to the alert the main window shows in front of
    // itself as the editor starts: see `Views::say`.
    let top = views.borrow().top.upgrade();
    if let Some(top) = top {
        let views = views.clone();
        top.on_alert_acknowledged(move || {
            listen_when_read(&views, Some(Startup::Alert));
            let top = views.borrow().top.upgrade();
            if let Some(top) = top {
                top.set_alert_up(false);
            }
        });
    }
}

/// Leaves the configuration -- the editor, or only the configuration --
/// offering first to write anything the files do not have.
///
/// Normally there is nothing to offer: every edit is written as it is made, so
/// the files are already the configuration in the window, and this goes
/// straight on to `next`. What it catches is the session where a write failed
/// -- a full device, a directory made read-only -- or where Autosave is off,
/// because leaving a session's work behind is the one way this editor could
/// lose anything.
///
/// The offer and not the saving: somebody who has been told the device is full
/// may want to leave and deal with it, and a program that insisted on writing
/// first would be a program they cannot get out of.
///
/// # Arguments
///
/// * `editor` - The session left.
/// * `views`  - The windows, which keep the offer's window once it is made.
/// * `next`   - What to do once the offer is answered, or at once where none
///              is made: see [`Next`]. It replaces whatever an offer still
///              open was to be followed by.
fn leave(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>, next: Next) {
    // The words of the offer, which say what it is the way into.
    let going = match next {
        Next::Exit => "leave",
        Next::Close | Next::Open(_) => "close",
    };
    *views.borrow().held.next.borrow_mut() = Some(next);
    if !editor.borrow().unsaved() {
        carry_on(editor, views);
        return;
    }

    if views.borrow().leaving.is_none() {
        let window = match LeaveWindow::new() {
            Ok(window) => {
                session!(&window);
                window
            }
            Err(e) => {
                // Nothing to ask with. The work is still on the disk as of
                // the last write that succeeded, and refusing to go on would
                // trap somebody in an editor they asked to leave -- but a
                // configuration is only let go of here for the way out, which
                // tries to write it once more.
                eprintln!("tcs-cfge: the offer to save cannot be shown: {e}");
                let next = views.borrow().held.next.borrow_mut().take();
                if matches!(next, Some(Next::Exit)) {
                    slint::quit_event_loop().ok();
                }
                return;
            }
        };
        {
            let editor = editor.clone();
            let views = views.clone();
            window.on_saved(move || {
                editor.borrow_mut().save();
                match editor.borrow().trouble() {
                    None => (),
                    // Still not written. Said again, and the way out left
                    // open: the one thing not to do is go on quietly.
                    Some(why) => {
                        eprintln!("tcs-cfge: still not saved: {why}");
                        views.borrow().refresh(&editor.borrow());
                        return;
                    }
                }
                carry_on(&editor, &views);
            });
        }
        {
            // Where the files cannot be written where they are: somewhere
            // else, and then on. See save_as.
            let editor = editor.clone();
            let views = views.clone();
            window.on_saved_as(move || {
                save_as(&editor, &views, true);
            });
        }
        {
            // Leaving without saving is leaving without saving: what the
            // files do not have is let go, so that the way out, which writes
            // anything unsaved, writes nothing.
            let editor = editor.clone();
            let views = views.clone();
            window.on_left(move || {
                editor.borrow_mut().abandon_unsaved();
                carry_on(&editor, &views);
            });
        }
        {
            let views = views.clone();
            window.on_stayed(move || {
                views.borrow().held.next.borrow_mut().take();
                let window = views.borrow_mut().leaving.take();
                if let Some(window) = window {
                    let _ = window.hide();
                }
            });
        }
        views.borrow_mut().leaving = Some(window);
    }

    let window = views
        .borrow()
        .leaving
        .as_ref()
        .map(|window| window.as_weak());
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        window.set_going(going.into());
        window
            .set_trouble(editor.borrow().trouble().unwrap_or_default().into());
        if let Err(e) = ask!(&window) {
            eprintln!("tcs-cfge: the offer to save cannot be shown: {e}");
            let next = views.borrow().held.next.borrow_mut().take();
            if matches!(next, Some(Next::Exit)) {
                slint::quit_event_loop().ok();
            }
        }
    }
}

/// Does what the offer to save was the way into, now that nothing is owed:
/// leaves the editor, closes the configuration, or opens another.
///
/// The offer's window, where one was made, goes first. Nothing at all where
/// nothing was asked for, which is a second answer to an offer already
/// answered.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `views`  - The windows, which hold what was asked for: see [`Held`].
fn carry_on(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    let window = views.borrow_mut().leaving.take();
    if let Some(window) = window {
        let _ = window.hide();
    }
    let next = views.borrow().held.next.borrow_mut().take();
    match next {
        None => (),
        Some(Next::Exit) => {
            slint::quit_event_loop().ok();
        }
        Some(Next::Close) => replace_session(editor, views, Editor::closed()),
        Some(Next::Open(opened)) => replace_session(editor, views, *opened),
    }
}

/// Puts another session in the window in place of the one there: what Open
/// and Close come to, once the one there owes nothing.
///
/// The one there ends as the way out of the editor ends it, its history
/// thrown away, that being a close somebody asked for. Every window about it
/// goes -- its subdiagrams' pages, its nodes' attributes, its groups, the
/// questions and lists about it -- and with them whatever was selected or
/// half drawn on its pages. What was copied stays, which is what lets nodes
/// copied from one configuration be pasted into the next. The new one is
/// then started as `main` starts one: its history read back, its first
/// nodes given where it is new, and what is wrong with it asked about in
/// front of its drawing.
///
/// # Arguments
///
/// * `editor` - The session, whose contents are replaced: every window's
///              handlers hold this one.
/// * `views`  - The windows.
/// * `next`   - The session put in its place, its files read; one that is
///              [`Editor::closed`] leaves the window empty.
fn replace_session(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    mut next: Editor,
) {
    editor.borrow().forget_history();

    // Every window about the configuration that is going. Hidden now and
    // let go of after this press is over, rather than dropped here: the
    // press may have come from one of them -- Close in a subdiagram's
    // window -- and a window dropped inside its own handler is a handler
    // whose captures are gone while it is still running.
    let mut going: Vec<Box<dyn std::any::Any>> = Vec::new();
    {
        let mut views = views.borrow_mut();
        for (_, window) in std::mem::take(&mut views.open) {
            let _ = window.hide();
            going.push(Box::new(window));
        }
        for (_, window) in std::mem::take(&mut views.attributes) {
            let _ = window.hide();
            going.push(Box::new(window));
        }
        if let Some(window) = views.group.take() {
            let _ = window.hide();
            going.push(Box::new(window));
        }
        if let Some(window) = views.parameters.take() {
            let _ = window.hide();
            going.push(Box::new(window));
        }
        for window in [views.sim_groups.take(), views.physical.take()]
            .into_iter()
            .flatten()
        {
            let _ = window.hide();
            going.push(Box::new(window));
        }
        if let Some(window) = views.concerns.take() {
            let _ = window.hide();
            going.push(Box::new(window));
        }
        if let Some(window) = views.deleting.take() {
            let _ = window.hide();
            going.push(Box::new(window));
        }
        if let Some(window) = views.replacing.take() {
            let _ = window.hide();
            going.push(Box::new(window));
        }
        // The alert is kept, hidden, for the next thing to go wrong: see
        // `alerting`.
        if let Some(window) = views.alert.as_ref() {
            let _ = window.hide();
        }
        views.names = None;
        views.chosen.borrow_mut().clear();
        views.picked.borrow_mut().clear();
        views.drawing.borrow_mut().take();
        views.lit.borrow_mut().take();
        views.held.also.borrow_mut().clear();
        views.held.deleting.borrow_mut().take();
        views.alerted.borrow_mut().clear();
        views.faulted.borrow_mut().clear();
        views.showing.borrow_mut().clear();
        views.showing_sim_group.borrow_mut().clear();
        views.showing_physical.borrow_mut().clear();
    }
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        drop(going);
    });

    // Started as `main` starts the session it is given, Autosave as the
    // setting says, the history after every file is open and the seeding
    // after the history.
    if next.is_open() {
        next.set_autosave(views.borrow().autosave.get());
        next.recover();
        seed(&mut next);
    }
    *editor.borrow_mut() = next;

    let top = views.borrow().top.upgrade();
    let Some(top) = top else {
        return;
    };
    top.set_spellings_up(false);
    top.set_problems_up(false);
    top.set_alert_up(false);
    top.set_join_offers(ModelRc::default());
    top.set_join_hint("".into());
    top.set_joining("".into());
    top.set_drawing_route("".into());
    top.set_canvas_offset(0.0);
    // Inert until what the new configuration arrived with has been read, as
    // at startup: see `open_main`.
    top.set_inert(true);
    settled(editor, views);
    views.borrow().refresh(&editor.borrow());
    if editor.borrow().is_open() {
        warn_of_spellings(editor, views);
    }
    let waiting = startup_waiting(views, None);
    top.set_inert(waiting);
    on_top(views, waiting);
    remembered(editor, views);
}

/// Puts the session open now first in File > Open recent, and shows every
/// window the list as it then is: as a session is opened, begun or saved
/// somewhere else. Nothing for a window with nothing open.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `views`  - The windows.
fn remembered(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    let list = {
        let editor = editor.borrow();
        if !editor.is_open() {
            return;
        }
        let (configuration, simulator) = editor.files();
        recent::remember(configuration, simulator)
    };
    show_recent(views, &list);
}

/// Shows every window File > Open recent's list.
///
/// # Arguments
///
/// * `views` - The windows.
/// * `list`  - The sessions, newest first.
fn show_recent(views: &Rc<RefCell<Views>>, list: &[recent::Recent]) {
    let titles: Vec<slint::SharedString> =
        list.iter().map(|one| one.title().into()).collect();
    let model = ModelRc::from(Rc::new(VecModel::from(titles)));
    let views = views.borrow();
    if let Some(top) = views.top.upgrade() {
        top.set_recent(model.clone());
    }
    for window in views.open.values() {
        window.set_recent(model.clone());
    }
}

/// Opens one of File > Open recent's sessions, as Open would open its
/// files; one whose configuration is no longer there is said, and taken
/// off the list.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `views`  - The windows.
/// * `which`  - Its place in the list the menu shows.
fn open_recent(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    which: usize,
) {
    let Some(chosen) = recent::load().into_iter().nth(which) else {
        return;
    };
    if !tcsos::fs::path_exists(&chosen.configuration) {
        let list = recent::forget(&chosen.configuration);
        show_recent(views, &list);
        views.borrow().say(
            "The configuration is not there any more.",
            &format!("{} cannot be found.", chosen.configuration.display()),
            "It has been taken off File > Open recent. Nothing else has \
             changed: the configuration open before is still open.",
        );
        return;
    }
    let mut paths = vec![chosen.configuration];
    paths.extend(chosen.simulator);
    open_chosen(editor, views, &paths);
}

/// Asks which configuration to open, in the desktop's own Open dialog, and
/// opens it in this window: File > Open.
///
/// The dialog starts where the configuration open now is. One configuration
/// is chosen, and with it, where it is to be edited too, the simulator's
/// file: the two are named together on the command line, and are chosen
/// together here. The dialog runs while the editor goes on drawing; what it
/// answers is opened by [`open_chosen`].
///
/// # Arguments
///
/// * `editor` - The session.
/// * `views`  - The windows.
fn open_asked(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("Open a configuration, and its simulator file if wanted")
        .add_filter("tcspecial configuration", &["ytcs", "xtcs", "yaml"]);
    if editor.borrow().is_open() {
        let now = editor.borrow().files().0.to_path_buf();
        if let Some(directory) = std::path::absolute(&now)
            .ok()
            .and_then(|now| now.parent().map(|parent| parent.to_path_buf()))
        {
            dialog = dialog.set_directory(directory);
        }
    }
    let editor = editor.clone();
    let views = views.clone();
    let asked = slint::spawn_local(async move {
        let Some(chosen) = dialog.pick_files().await else {
            return;
        };
        let paths: Vec<std::path::PathBuf> = chosen
            .iter()
            .map(|file| file.path().to_path_buf())
            .collect();
        open_chosen(&editor, &views, &paths);
    });
    if let Err(e) = asked {
        eprintln!("tcs-cfge: the Open dialog cannot be shown: {e}");
    }
}

/// Asks what to call a new configuration, in the desktop's own Save dialog,
/// and begins it in this window: File > New.
///
/// The dialog starts where the configuration open now is. What it answers
/// is begun by [`begun`], and opened once the configuration open now owes
/// nothing, as Open's is: see [`leave`].
///
/// # Arguments
///
/// * `editor` - The session.
/// * `views`  - The windows.
fn new_asked(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("Name a new configuration")
        .add_filter("tcspecial configuration", &["ytcs", "xtcs"])
        .set_file_name("new.ytcs");
    if editor.borrow().is_open() {
        let now = editor.borrow().files().0.to_path_buf();
        if let Some(directory) = std::path::absolute(&now)
            .ok()
            .and_then(|now| now.parent().map(|parent| parent.to_path_buf()))
        {
            dialog = dialog.set_directory(directory);
        }
    }
    let editor = editor.clone();
    let views = views.clone();
    let asked = slint::spawn_local(async move {
        let Some(chosen) = dialog.save_file().await else {
            return;
        };
        let dividers = views.borrow().divider.get();
        match begun(chosen.path(), dividers) {
            Ok(next) => leave(&editor, &views, Next::Open(Box::new(next))),
            Err(why) => views.borrow().say(
                "The new configuration could not be begun.",
                &why,
                "Nothing has changed: the configuration open before is \
                 still open.",
            ),
        }
    });
    if let Err(e) = asked {
        eprintln!("tcs-cfge: the New dialog cannot be shown: {e}");
    }
}

/// Where tcs-cfge's source is published, for Help > About.
const SOURCE: &str = "https://github.com/vomlehn/tcspecial";

/// Where the manual is published, for a tcs-cfge with no copy beside it.
const MANUAL: &str = "https://vomlehn.github.io/tcspecial/docs/tcs-cfge.html";

/// Where Help's manual is: the copy in the checkout this tcs-cfge was built
/// in, or run from, so that it is the manual of this build and is there
/// without a network; and otherwise the published one.
///
/// # Returns
///
/// A path or an address, for the desktop's opener.
fn manual_place() -> String {
    let mut tried = Vec::new();
    // A build's program is in target/debug or target/release of its
    // checkout.
    if let Some(checkout) = std::env::current_exe()
        .ok()
        .and_then(|exe| tcsos::fs::canonicalize(exe).ok())
        .and_then(|exe| Some(exe.parent()?.parent()?.parent()?.to_path_buf()))
    {
        tried.push(checkout.join("docs/tcs-cfge.html"));
    }
    tried.push(std::path::PathBuf::from("docs/tcs-cfge.html"));
    manual_among(&tried)
}

/// The first of some places a manual may be that it is, or the published
/// one: [`manual_place`]'s choice, apart from where it looks.
///
/// # Arguments
///
/// * `tried` - The places, in the order to try them.
///
/// # Returns
///
/// The first that is there, as a full path, or [`MANUAL`].
fn manual_among(tried: &[std::path::PathBuf]) -> String {
    tried
        .iter()
        .find(|path| tcsos::fs::path_exists(path))
        .map(|path| {
            std::path::absolute(path)
                .unwrap_or_else(|_| path.clone())
                .display()
                .to_string()
        })
        .unwrap_or_else(|| MANUAL.to_string())
}

/// Begins a new configuration of the name given, as the command line
/// begins one it names that is not there.
///
/// A name with no extension is given `.ytcs`. A file that is there already
/// is refused rather than opened or written over: New that opened it would
/// be Open under another name, and New that replaced it would lose it.
///
/// # Arguments
///
/// * `path`     - What the new configuration is to be called.
/// * `dividers` - Where the working panes meet.
///
/// # Returns
///
/// The session, nothing in it and nothing yet written.
///
/// # Errors
///
/// A sentence saying what is wrong: a file of that name already there, an
/// extension that is not a configuration's, or one the editor cannot
/// begin.
fn begun(path: &std::path::Path, dividers: Dividers) -> Result<Editor, String> {
    let mut path = path.to_path_buf();
    match path.extension().and_then(|e| e.to_str()) {
        None => {
            path.set_extension("ytcs");
        }
        Some("ytcs" | "xtcs") => {}
        Some(other) => {
            return Err(format!(
                "{} ends in .{other}, and a configuration ends in .ytcs or \
                 .xtcs",
                path.display()
            ));
        }
    }
    if tcsos::fs::exists(&path).unwrap_or(true) {
        return Err(format!(
            "{} is there already: choose another name, or File > Open to \
             edit it",
            path.display()
        ));
    }
    let mut next = Editor::open(&path, dividers)?;
    next.set_read_only(read_only());
    Ok(next)
}

/// Opens the files chosen in the Open dialog, in place of the configuration
/// open now, once that owes nothing: see [`leave`].
///
/// They are read before anything else happens, so that files that cannot be
/// opened are said with the configuration open now still open, as it was.
/// The same checks as the command line's: one configuration, and at most one
/// simulator file, which is YAML and joins that configuration.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `views`  - The windows.
/// * `paths`  - The files chosen.
fn open_chosen(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    paths: &[std::path::PathBuf],
) {
    // Read apart from the match, so that the borrow is over before `leave`
    // borrows the views again: a temporary in a match's scrutinee lives to
    // the end of the match.
    let dividers = views.borrow().divider.get();
    match opened(paths, dividers) {
        Ok(next) => leave(editor, views, Next::Open(Box::new(next))),
        Err(why) => views.borrow().say(
            "The configuration could not be opened.",
            &why,
            "Nothing has changed: the configuration open before is still \
             open. Choose one configuration, ending in .ytcs or .xtcs, and \
             at most one simulator file, ending in .yaml.",
        ),
    }
}

/// Reads the files chosen to open into a session of their own, as `main`
/// reads the ones the command line names.
///
/// # Arguments
///
/// * `paths`    - The files chosen: one configuration, and the simulator's
///                file or nothing.
/// * `dividers` - Where the working panes meet, which a node read in the
///                wrong one is brought into its own by.
///
/// # Returns
///
/// The session, its files read and its history not yet: see
/// `Editor::recover`, which [`replace_session`] calls.
///
/// # Errors
///
/// A sentence saying what is wrong: no configuration chosen, or two, or
/// two simulator files, or a file that cannot be read or joined.
fn opened(
    paths: &[std::path::PathBuf],
    dividers: Dividers,
) -> Result<Editor, String> {
    let is = |path: &std::path::Path, extensions: &[&str]| {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extensions.contains(&extension))
    };
    let (configurations, others): (Vec<_>, Vec<_>) =
        paths.iter().partition(|path| is(path, &["ytcs", "xtcs"]));
    let configuration = match configurations.as_slice() {
        [one] => *one,
        [] => {
            return Err("no configuration was chosen; one ends in .ytcs or \
                        .xtcs"
                .to_string());
        }
        _ => {
            return Err(format!(
                "{} configurations were chosen, and one is opened at a time",
                configurations.len()
            ));
        }
    };
    let simulator = match others.as_slice() {
        [] => None,
        [one] => {
            sim::must_be_yaml(one)?;
            Some(*one)
        }
        _ => {
            return Err(format!(
                "{} simulator files were chosen, and a configuration is \
                 simulated by one",
                others.len()
            ));
        }
    };
    let mut next = Editor::open(configuration, dividers)?;
    next.set_read_only(read_only());
    if let Some(simulator) = simulator {
        next.open_simulator(simulator)?;
    }
    Ok(next)
}

/// Takes what is selected on a page into the clipboard: Edit > Copy, and
/// Edit > Cut, which takes it off the page as well.
///
/// What cannot be copied is said in the window's line for what the last
/// command did, and nothing is taken: see `clipboard::copy`.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `views`  - The windows, which keep the clipboard.
/// * `home`   - The page: `None` for the top.
/// * `cut`    - Whether the nodes are taken away too, in one edit.
fn copy_selection(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    home: &Home,
    cut: bool,
) {
    let names = views.borrow().selection(home);
    let copied = clipboard::copy(editor.borrow().document(), home, &names);
    match copied {
        Ok(clipping) => {
            *views.borrow().held.clipping.borrow_mut() = Some(clipping);
            if cut {
                let removal = clipboard::removal(
                    editor.borrow().document(),
                    home,
                    &names,
                );
                if let Some(removal) = removal {
                    editor.borrow_mut().edit(removal);
                }
                views.borrow().select(home, None, None);
            }
        }
        Err(why) => editor.borrow_mut().tell(why),
    }
    views.borrow().refresh(&editor.borrow());
}

/// Puts what was copied on a page, in one edit, and selects what was put
/// there: Edit > Paste.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `views`  - The windows, which keep the clipboard.
/// * `home`   - The page: `None` for the top.
fn paste_clipping(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    home: &Home,
) {
    let clipping = views.borrow().held.clipping.borrow().clone();
    let Some(clipping) = clipping else {
        return;
    };
    let pasted = clipboard::paste(
        editor.borrow().document(),
        &clipping,
        home,
        views.borrow().divider.get(),
    );
    let Some((edit, names)) = pasted else {
        return;
    };
    editor.borrow_mut().edit(edit);
    // Selected only where the paste was made: a read-only session takes no
    // edit, and has nothing new to select.
    let made = names.iter().all(|name| {
        let whole = Qualified::of(name, home).absolute();
        editor.borrow().document().node(&whole).is_some()
    });
    views.borrow().refresh(&editor.borrow());
    if made {
        views.borrow().gather(home, names, false);
    }
}

/// Asks where to write the configuration, and writes it there: Save as.
///
/// In the desktop's own Save dialog, which starts at the file the session
/// writes now. The dialog runs while the editor goes on drawing; what it
/// answers is written by [`write_as`]. A name given without an extension
/// takes the current file's, the format being one the session already
/// writes.
///
/// # Arguments
///
/// * `editor`  - The session.
/// * `views`   - The windows.
/// * `leaving` - Whether this is the way out of the configuration: what the
///               offer to save was the way into follows once the files are
///               written. See `carry_on`.
fn save_as(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    leaving: bool,
) {
    let now = editor.borrow().files().0.to_path_buf();
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("Save the configuration as")
        .add_filter("tcspecial configuration", &["ytcs", "xtcs"]);
    if let Some(directory) = std::path::absolute(&now)
        .ok()
        .and_then(|now| now.parent().map(|parent| parent.to_path_buf()))
    {
        dialog = dialog.set_directory(directory);
    }
    if let Some(name) = now.file_name() {
        dialog = dialog.set_file_name(name.to_string_lossy());
    }

    let editor = editor.clone();
    let views = views.clone();
    let asked = slint::spawn_local(async move {
        let Some(chosen) = dialog.save_file().await else {
            return;
        };
        let mut to = chosen.path().to_path_buf();
        if to.extension().is_none() {
            if let Some(extension) = now.extension() {
                to.set_extension(extension);
            }
        }
        write_as(&editor, &views, &to, false, leaving);
    });
    if let Err(e) = asked {
        eprintln!("tcs-cfge: the Save as dialog cannot be shown: {e}");
    }
}

/// Writes the configuration to `to`, asking first about any file there
/// already: see `Editor::save_as`.
///
/// # Arguments
///
/// * `editor`  - The session.
/// * `views`   - The windows.
/// * `to`      - The new top file.
/// * `replace` - Whether replacing files already there has been agreed.
/// * `leaving` - Whether to go on once the files are written: see `carry_on`.
fn write_as(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    to: &std::path::Path,
    replace: bool,
    leaving: bool,
) {
    let replacing = editor.borrow_mut().save_as(to, replace);
    if !replacing.is_empty() {
        ask_replace(editor, views, to, &replacing, leaving);
        return;
    }
    // Remembered where the session went, which is the file it now is.
    let moved = editor.borrow().files().0 == to;
    if moved {
        remembered(editor, views);
    }
    views.borrow().refresh(&editor.borrow());
    if !leaving {
        return;
    }
    if !editor.borrow().unsaved() {
        // On to what the offer was the way into: out, or another
        // configuration. See carry_on.
        carry_on(editor, views);
        return;
    }
    // Still not written. Said in the offer to leave, which is still open:
    // the one thing not to do is quit quietly.
    let trouble = editor.borrow().trouble().unwrap_or_default().to_string();
    eprintln!("tcs-cfge: still not saved: {trouble}");
    if let Some(window) = views.borrow().leaving.as_ref() {
        window.set_trouble(trouble.into());
    }
}

/// Asks whether Save as may write over files that are there already.
///
/// # Arguments
///
/// * `editor`    - The session.
/// * `views`     - The windows, which keep the question while it is asked.
/// * `to`        - The new top file.
/// * `replacing` - The files that would be written over.
/// * `leaving`   - Whether to go on once the files are written.
fn ask_replace(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    to: &std::path::Path,
    replacing: &[std::path::PathBuf],
    leaving: bool,
) {
    let window = match ReplaceWindow::new() {
        Ok(window) => {
            session!(&window);
            window
        }
        Err(e) => {
            // Nothing written, and nothing to ask with: said, rather than
            // writing over the files unasked.
            eprintln!("tcs-cfge: replacing files cannot be asked about: {e}");
            return;
        }
    };
    let files: Vec<String> = replacing
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    window.set_files(files.join("\n").into());
    {
        let editor = editor.clone();
        let views = views.clone();
        let to = to.to_path_buf();
        window.on_confirmed(move || {
            hide_replacing(&views);
            write_as(&editor, &views, &to, true, leaving);
        });
    }
    {
        let views = views.clone();
        window.on_cancelled(move || hide_replacing(&views));
    }
    if let Err(e) = ask!(&window) {
        eprintln!("tcs-cfge: replacing files cannot be asked about: {e}");
        return;
    }
    if let Some(old) = views.borrow_mut().replacing.replace(window) {
        let _ = old.hide();
    }
}

/// Takes away the question about replacing files, answered either way.
///
/// # Arguments
///
/// * `views` - The windows, which hold the question.
fn hide_replacing(views: &Rc<RefCell<Views>>) {
    let window = views.borrow_mut().replacing.take();
    if let Some(window) = window {
        let _ = window.hide();
    }
}

/// Puts a group's state into its window.
///
/// What a group is: a name, how often it is read, and the devices that are in
/// it. The fields below those are the attributes every one of those devices
/// declares -- see [`Document::group_fields`] -- which are the ones a value
/// set here can mean anything on.
///
/// # Arguments
///
/// * `window` - The group's window.
/// * `editor` - The session the group is in.
/// * `group`  - The group's name.
fn put_group(window: &GroupWindow, editor: &Editor, group: &str) {
    let document = editor.document();

    let members: Vec<slint::SharedString> = document
        .devices_of(group)
        .iter()
        .map(|node| Qualified::of(&node.name, &node.home).absolute().into())
        .collect();
    let said: Vec<String> = members.iter().map(|m| m.to_string()).collect();

    let fields: Vec<GroupFieldView> = document
        .group_fields(group)
        .into_iter()
        .map(|field| GroupFieldView {
            name: field.attribute.into(),
            value: field.value.unwrap_or_default().into(),
            differs: field.differs,
        })
        .collect();

    // The choices before the choice: a ComboBox given a value that is not in
    // its model clears the selection, and says so on the error output.
    window.set_choices(ModelRc::from(Rc::new(VecModel::from(
        document
            .groups
            .keys()
            .map(|name| slint::SharedString::from(name.clone()))
            .collect::<Vec<_>>(),
    ))));
    window.set_group(group.into());
    window.set_interval(
        document
            .groups
            .get(group)
            .cloned()
            .unwrap_or_default()
            .into(),
    );
    window.set_members_text(said.join(", ").into());
    window.set_members(ModelRc::from(Rc::new(VecModel::from(members))));
    if !refilled(&window.get_fields(), &fields) {
        window.set_fields(ModelRc::from(Rc::new(VecModel::from(fields))));
    }
    // The same orange the main window shows, because somebody typing in here
    // should not have to look at the other one to find out that nothing is
    // reaching the disk.
    window.set_trouble(editor.trouble().unwrap_or_default().into());
}

/// What tells one row of a window's fields from another.
///
/// The name and whether it is a heading, which is what says two lists are the
/// same list: a list with the same names in the same order is the one a
/// repeater has already built elements for, and those elements are what the
/// cursor lives in. See [`refilled`].
trait Named {
    /// Names a row.
    ///
    /// # Returns
    ///
    /// The row's name, and whether it is a heading.
    fn named(&self) -> (String, bool);
}

impl Named for FieldView {
    fn named(&self) -> (String, bool) {
        (self.name.to_string(), self.is_heading)
    }
}

impl Named for GroupFieldView {
    fn named(&self) -> (String, bool) {
        (self.name.to_string(), false)
    }
}

/// Puts these rows into a window's fields without replacing the model.
///
/// Replacing it destroys every element the repeater built from it -- which
/// includes the field somebody is typing in, and the cursor goes with it. That
/// was the bug: every character was an edit, every edit a refresh, and every
/// refresh a new text box, so a value had to be typed one character and one
/// click at a time.
///
/// So a model of the same shape is updated row by row, and only where a row
/// has actually changed: setting a row that already says what it says would
/// still move the cursor to the end of it. A list that is a different list --
/// a different length, or different names in a different order -- is replaced,
/// because then the elements are not the same elements anyway.
///
/// # Arguments
///
/// * `model` - The window's fields as they are.
/// * `rows`  - The rows they are to hold.
///
/// # Returns
///
/// Whether it managed it: `false` when the model is not a `VecModel` or is
/// a different list, and the caller replaces the model.
fn refilled<Row>(model: &ModelRc<Row>, rows: &[Row]) -> bool
where
    Row: Clone + PartialEq + Named + 'static,
{
    use slint::Model;
    let Some(held) = model.as_any().downcast_ref::<VecModel<Row>>() else {
        return false;
    };
    if held.row_count() != rows.len() {
        return false;
    }
    for (at, row) in rows.iter().enumerate() {
        let Some(had) = held.row_data(at) else {
            return false;
        };
        if had.named() != row.named() {
            return false;
        }
    }
    for (at, row) in rows.iter().enumerate() {
        if held.row_data(at).as_ref() != Some(row) {
            held.set_row_data(at, row.clone());
        }
    }
    true
}

/// Puts the tcspecial parameters into their window.
///
/// Every attribute the section may have, in the order `tcsprotocol` lists
/// them -- the ones that must be stated first -- with the empty required ones
/// marked. Built from that list rather than from what the document happens to
/// hold, so that a section somebody has never filled in shows nine fields to
/// fill rather than nothing at all.
///
/// # Arguments
///
/// * `window` - The parameters' window.
/// * `editor` - The session whose parameters are shown.
fn put_parameters(window: &ParametersWindow, editor: &Editor) {
    let said = &editor.document().tcspecial;
    // Which must be stated depends on what the vehicle answers to, which
    // decides how its links are written: until it says, only what every
    // configuration needs is marked.
    let kind = said
        .get("gateway")
        .and_then(|said| tcsprotocol::gateway::GatewayKind::of(said).ok());
    let fields: Vec<FieldView> = tcsprotocol::graph::parameters::ATTRIBUTES
        .iter()
        .map(|(attribute, needed)| {
            let value = said.get(*attribute).cloned().unwrap_or_default();
            FieldView {
                // Described by the configuration's schema, the tree being
                // about node types: see `about`.
                about: about::parameter(attribute).unwrap_or_default().into(),
                name: (*attribute).into(),
                value: value.clone().into(),
                required: needed.required(kind),
                is_heading: false,
                simulated: false,
                // Nor does the tree say what kind each takes: each is a box
                // to write in until something says otherwise.
                kind: nodes::TEXT.into(),
                derived: Default::default(),
            }
        })
        .collect();

    if !refilled(&window.get_fields(), &fields) {
        window.set_fields(ModelRc::from(Rc::new(VecModel::from(fields))));
    }
    window.set_trouble(editor.trouble().unwrap_or_default().into());
    // What is wrong with what has been entered, which belongs to no node and
    // so has nowhere else to be shown.
    window.set_complaint(
        editor
            .faults()
            .iter()
            .find_map(|fault| match fault {
                document::Fault::BadTcspecial { why } => Some(why.clone()),
                _ => None,
            })
            .unwrap_or_default()
            .into(),
    );
}

/// Puts one of the simulator's groups of settings into its window.
///
/// # Arguments
///
/// * `window` - The simulator groups' window.
/// * `editor` - The session whose simulator file is shown.
/// * `group`  - The name of the group shown; one the file does not hold
///              shows every setting empty.
fn put_sim_groups(window: &SimWindow, editor: &Editor, group: &str) {
    let document = editor.document();
    let choices: Vec<slint::SharedString> = document
        .simulator
        .as_ref()
        .map(|simulator| {
            simulator
                .groups
                .keys()
                .map(|name| name.clone().into())
                .collect()
        })
        .unwrap_or_default();

    let empty = BTreeMap::new();
    let said = document
        .simulator
        .as_ref()
        .and_then(|simulator| simulator.groups.get(group))
        .unwrap_or(&empty);

    window.set_editing("Simulator sensor/actuator groups".into());
    window.set_about(
        "Settings several simulated devices share. A device names a group \
         and overrides whatever it wants for itself, so what is here is what \
         they have in common -- a rate, a segmentation, a fault to inject. A \
         device's own settings are in its panel on the canvas."
            .into(),
    );
    window.set_can_add(true);
    window.set_choices(ModelRc::from(Rc::new(VecModel::from(choices))));
    window.set_chosen(group.into());
    window.set_fields(settings_shown(
        &crate::sim::Simulator::fields(false),
        said,
        &about::group_setting,
    ));
    window.set_trouble(editor.trouble().unwrap_or_default().into());
    fit!(window);
}

/// The fields a simulator window shows: every setting there is, filled in or
/// not.
///
/// Built from the list of settings rather than from what the file happens to
/// hold, so that an entry nobody has touched shows what it could be asked
/// rather than nothing at all. Nothing is marked: every one of these is
/// optional -- a device that says nothing takes everything from its group --
/// so an empty field is a question not yet answered and not a fault.
///
/// # Arguments
///
/// * `fields` - Every setting there is, in the order shown.
/// * `said`   - What the simulator file gives, by setting.
/// * `about`  - What each setting is, as its schema says: see [`about`].
///
/// # Returns
///
/// The rows, as the window's model.
fn settings_shown(
    fields: &[&'static str],
    said: &BTreeMap<String, String>,
    about: &dyn Fn(&str) -> Option<&'static str>,
) -> ModelRc<FieldView> {
    ModelRc::from(Rc::new(VecModel::from(settings_of(fields, said, about))))
}

/// Lists the fields a simulator window shows, as [`settings_shown`] does,
/// but as rows rather than as a model, for the panel to append to a node's
/// own.
///
/// # Arguments
///
/// * `fields` - Every setting there is, in the order shown.
/// * `said`   - What the simulator file gives, by setting.
/// * `about`  - What each setting is, as its schema says: see [`about`].
///
/// # Returns
///
/// A row for each of `fields`, then one for each setting in `said` that is
/// not among them.
fn settings_of(
    fields: &[&'static str],
    said: &BTreeMap<String, String>,
    about: &dyn Fn(&str) -> Option<&'static str>,
) -> Vec<FieldView> {
    let mut shown: Vec<FieldView> = fields
        .iter()
        .map(|setting| FieldView {
            about: about(setting).unwrap_or_default().into(),
            name: (*setting).into(),
            value: said.get(*setting).cloned().unwrap_or_default().into(),
            required: false,
            is_heading: false,
            simulated: true,
            // The simulator's settings are described by
            // `tcsprotocol::sim_config` rather than by the tree, so they
            // are boxes to write in until that says what each takes.
            kind: nodes::TEXT.into(),
            derived: Default::default(),
        })
        .collect();

    // And anything the file holds that this build does not know about, after
    // them: a setting nobody can see is one that gets written back out
    // without anybody knowing it is there.
    for (setting, value) in said {
        if fields.contains(&setting.as_str()) {
            continue;
        }
        shown.push(FieldView {
            about: Default::default(),
            name: setting.clone().into(),
            value: value.clone().into(),
            required: false,
            is_heading: false,
            simulated: true,
            kind: nodes::TEXT.into(),
            derived: Default::default(),
        });
    }
    shown
}

/// Shows the tcspecial parameters, making the window if there is not one.
///
/// # Arguments
///
/// * `editor` - The session whose parameters are shown and edited.
/// * `views`  - The windows, which keep the parameters' window once it is
///              made.
fn show_parameters(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    if views.borrow().parameters.is_none() {
        let window = match ParametersWindow::new() {
            Ok(window) => {
                session!(&window);
                window
            }
            Err(e) => {
                eprintln!(
                    "tcs-cfge: the tcspecial parameters cannot be opened: {e}"
                );
                return;
            }
        };
        {
            let editor = editor.clone();
            let views = views.clone();
            let weak = window.as_weak();
            window.on_parameter_set(move |attribute, value| {
                refuse_spaced!(weak, attribute, value);
                {
                    let mut editor = editor.borrow_mut();
                    let attribute = attribute.to_string();
                    let was =
                        editor.document().tcspecial.get(&attribute).cloned();
                    // An empty field clears the parameter rather than setting
                    // it to nothing: the line comes out of the file, which is
                    // what somebody would have written.
                    let now =
                        (!value.trim().is_empty()).then(|| value.to_string());
                    if was == now {
                        return;
                    }
                    editor.edit(Edit::SetTcspecial {
                        attribute,
                        was,
                        now,
                    });
                }
                views.borrow().refresh(&editor.borrow());
            });
        }
        views.borrow_mut().parameters = Some(window);
    }

    // Through a weak handle, so nothing of `views` is borrowed while the
    // window is shown.
    let window = views
        .borrow()
        .parameters
        .as_ref()
        .map(|window| window.as_weak());
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        put_parameters(&window, &editor.borrow());
        if let Err(e) = window.show() {
            eprintln!(
                "tcs-cfge: the tcspecial parameters cannot be shown: {e}"
            );
        }
    }
}

/// Shows the simulator's groups of settings, making the window if there is
/// not one.
///
/// # Arguments
///
/// * `editor` - The session whose simulator file is shown and edited.
/// * `views`  - The windows, which keep the simulator groups' window once it
///              is made.
fn show_sim_groups(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    if views.borrow().sim_groups.is_none() {
        let window = match SimWindow::new() {
            Ok(window) => {
                session!(&window);
                window
            }
            Err(e) => {
                eprintln!("tcs-cfge: a simulator window cannot be opened: {e}");
                return;
            }
        };
        wire_sim_groups(&window, editor, views);
        take_when_closed(&window);
        views.borrow_mut().sim_groups = Some(window);

        // Something chosen to begin with, so the window opens on a form
        // rather than on an invitation to choose.
        let first = editor
            .borrow()
            .document()
            .simulator
            .as_ref()
            .and_then(|simulator| simulator.groups.keys().next().cloned());
        if let Some(first) = first {
            *views.borrow().showing_sim_group.borrow_mut() = first;
        }
    }

    // Through a weak handle, so nothing of `views` is borrowed while the
    // window is shown.
    let window = views
        .borrow()
        .sim_groups
        .as_ref()
        .map(|window| window.as_weak());
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        {
            let editor = editor.borrow();
            let views = views.borrow();
            put_sim_groups(&window, &editor, &views.showing_sim_group.borrow());
        }
        if let Err(e) = window.show() {
            eprintln!("tcs-cfge: a simulator window cannot be shown: {e}");
        }
    }
}

/// Wires the simulator groups window's four callbacks to the one editor.
///
/// # Arguments
///
/// * `window` - The simulator groups' window.
/// * `editor` - The one editor every window edits.
/// * `views`  - The windows, which say which group the window shows and are
///              redrawn after each edit.
fn wire_sim_groups(
    window: &SimWindow,
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
) {
    let showing = views.borrow().showing_sim_group.clone();

    {
        // Choosing which group the window is showing. Nothing is recorded:
        // what somebody is looking at is not something the vehicle flies.
        let editor = editor.clone();
        let views = views.clone();
        let showing = showing.clone();
        window.on_choose(move |chosen| {
            *showing.borrow_mut() = chosen.to_string();
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // A new group, which is this file's to make -- unlike a simulated
        // device, whose name is the configuration's.
        let editor = editor.clone();
        let views = views.clone();
        let showing = showing.clone();
        window.on_add(move || {
            let name = {
                let mut editor = editor.borrow_mut();
                let taken = |name: &str| {
                    editor.document().simulator.as_ref().is_some_and(
                        |simulator| simulator.groups.contains_key(name),
                    )
                };
                let name = if !taken("group") {
                    "group".to_string()
                } else {
                    (2..)
                        .map(|n| format!("group-{n}"))
                        .find(|name| !taken(name))
                        .expect("a free name exists")
                };
                editor.edit(Edit::AddSimGroup { name: name.clone() });
                name
            };
            *showing.borrow_mut() = name;
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let showing = showing.clone();
        window.on_remove(move || {
            let name = showing.borrow().clone();
            {
                let mut editor = editor.borrow_mut();
                let settings: Vec<(String, String)> = match editor
                    .document()
                    .simulator
                    .as_ref()
                    .and_then(|simulator| simulator.groups.get(&name))
                {
                    // Carried whole, so that undoing the removal puts back
                    // the group that was there and not an empty one of the
                    // same name.
                    Some(said) => said
                        .iter()
                        .map(|(a, b)| (a.clone(), b.clone()))
                        .collect(),
                    None => return,
                };
                editor.edit(Edit::RemoveSimGroup { name, settings });
            }
            // Nothing chosen, rather than a group that is gone.
            showing.borrow_mut().clear();
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let weak = window.as_weak();
        window.on_setting_set(move |setting, value| {
            refuse_spaced!(weak, setting, value);
            let group = showing.borrow().clone();
            if group.is_empty() {
                return;
            }
            {
                let mut editor = editor.borrow_mut();
                let setting = setting.to_string();
                let was = editor
                    .document()
                    .simulator
                    .as_ref()
                    .and_then(|simulator| simulator.groups.get(&group))
                    .and_then(|said| said.get(&setting).cloned());
                // An empty field clears the setting rather than setting it to
                // nothing: absent is what the simulator's own reader means by
                // "not stated".
                let now = (!value.is_empty()).then(|| value.to_string());
                if was == now {
                    return;
                }
                editor.edit(Edit::SetSimGroup {
                    group,
                    setting,
                    was,
                    now,
                });
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
}

/// Shows a group in the group window, making the window if there is not
/// one: the group `Views::showing` names if the configuration declares it,
/// and otherwise the first it declares.
///
/// Made once and re-pointed afterwards, so choosing a second group does not
/// leave a window per group behind. The handlers are wired when the window is
/// made and read the group out of `Views::showing` as they run, which is what
/// lets the same handlers go on working after the window is re-pointed -- or
/// after the group it is showing is renamed from inside it.
///
/// # Arguments
///
/// * `editor` - The session whose groups are shown and edited.
/// * `views`  - The windows, which keep the group window once it is made
///              and say which group it shows.
fn show_group(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    // Whichever group was last looked at, or the first the configuration
    // declares: a window that opened on an invitation to choose would make
    // every visit two presses when there is only one group, which is what
    // most configurations have.
    {
        let views = views.borrow();
        let mut showing = views.showing.borrow_mut();
        let known = editor.borrow().document().groups.contains_key(&*showing);
        if !known {
            *showing = editor
                .borrow()
                .document()
                .groups
                .keys()
                .next()
                .cloned()
                .unwrap_or_default();
        }
    }

    if views.borrow().group.is_none() {
        let window = match GroupWindow::new() {
            Ok(window) => {
                session!(&window);
                window
            }
            Err(e) => {
                eprintln!("tcs-cfge: a group window cannot be opened: {e}");
                return;
            }
        };
        wire_group(&window, editor, views);
        views.borrow_mut().group = Some(window);
    }

    // Through a weak handle, so nothing of `views` is borrowed while the
    // window is shown: showing one runs the toolkit, and the toolkit runs
    // handlers that borrow it.
    let window = views.borrow().group.as_ref().map(|window| window.as_weak());
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        let group = views.borrow().showing.borrow().clone();
        put_group(&window, &editor.borrow(), &group);
        if let Err(e) = window.show() {
            eprintln!("tcs-cfge: a group window cannot be shown: {e}");
        }
    }
}

/// Wires the group window's four callbacks to the one editor.
///
/// Every one of them is an ordinary edit: recorded in the history, written as
/// it is made, and taken back by Undo in the main window. The last is the one
/// worth reading twice -- it sets one value on every device of the group as a
/// single edit, so that undo takes back the gesture rather than the first of a
/// dozen consequences.
///
/// # Arguments
///
/// * `window` - The group window.
/// * `editor` - The one editor every window edits.
/// * `views`  - The windows, which say which group the window shows and are
///              redrawn after each edit.
fn wire_group(
    window: &GroupWindow,
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
) {
    {
        // Choosing which group the window is showing. Nothing is recorded:
        // what somebody is looking at is not something the vehicle flies.
        let editor = editor.clone();
        let views = views.clone();
        let showing = views.borrow().showing.clone();
        window.on_choose(move |chosen| {
            *showing.borrow_mut() = chosen.to_string();
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // A new group, with an interval, because a group without one is a
        // group that reads nothing: a value to change is a better start than
        // a blank to fill in.
        let editor = editor.clone();
        let views = views.clone();
        let showing = views.borrow().showing.clone();
        window.on_add(move || {
            let name = {
                let mut editor = editor.borrow_mut();
                let name = fresh_group(editor.document());
                editor.edit(Edit::AddGroup {
                    name: name.clone(),
                    interval: FIRST_INTERVAL.to_string(),
                });
                name
            };
            *showing.borrow_mut() = name;
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let showing = views.borrow().showing.clone();
        window.on_renamed(move |now| {
            let was = showing.borrow().clone();
            let now = now.trim().to_string();

            // A group with no name is a group nothing can be in, and a name
            // another group already has would make membership ambiguous.
            // Refused quietly rather than reported: the refresh below puts
            // the field back to the name the group has, which is an answer a
            // person can see without reading anything.
            let allowed = {
                let editor = editor.borrow();
                let groups = &editor.document().groups;
                !now.is_empty()
                    && now != was
                    && groups.contains_key(&was)
                    && !groups.contains_key(&now)
            };
            if allowed {
                editor.borrow_mut().edit(Edit::RenameGroup {
                    was,
                    now: now.clone(),
                });
                *showing.borrow_mut() = now;
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let showing = views.borrow().showing.clone();
        let weak = window.as_weak();
        window.on_interval_set(move |value| {
            refuse_spaced!(weak, "interval", value);
            let group = showing.borrow().clone();
            {
                let mut editor = editor.borrow_mut();
                let was = match editor.document().groups.get(&group) {
                    Some(was) => was.clone(),
                    None => return,
                };
                let now = value.trim().to_string();
                if now == was {
                    return;
                }
                editor.edit(Edit::SetGroupInterval { group, was, now });
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let showing = views.borrow().showing.clone();
        let weak = window.as_weak();
        window.on_attribute_set(move |attribute, value| {
            refuse_spaced!(weak, attribute, value);
            let group = showing.borrow().clone();
            {
                let mut editor = editor.borrow_mut();
                let attribute = attribute.to_string();
                // What each device has now, by name, so that undo puts back
                // exactly what was there -- including the ones that had
                // nothing, which get the attribute taken off again rather
                // than emptied.
                let was: Vec<(String, Option<String>)> = editor
                    .document()
                    .devices_of(&group)
                    .iter()
                    .map(|node| {
                        (
                            Qualified::of(&node.name, &node.home).absolute(),
                            node.attributes.get(&attribute).cloned(),
                        )
                    })
                    .collect();
                if was.is_empty() {
                    return;
                }
                let now = (!value.is_empty()).then(|| value.to_string());
                // Nothing to do where they all have it already.
                if was.iter().all(|(_, had)| *had == now) {
                    return;
                }
                editor.edit(Edit::SetGroupAttribute {
                    group,
                    attribute,
                    was,
                    now,
                });
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        let showing = views.borrow().showing.clone();
        window.on_removed(move || {
            let group = showing.borrow().clone();
            {
                let mut editor = editor.borrow_mut();
                let Some(interval) =
                    editor.document().groups.get(&group).cloned()
                else {
                    return;
                };
                editor.edit(Edit::RemoveGroup {
                    name: group,
                    interval,
                });
            }
            // The window goes with it. The devices that named it are left
            // saying so, which the canvas marks: taking the group off a dozen
            // nodes is a different edit from removing the group, and not one
            // somebody asked for.
            if let Some(window) = &views.borrow().group {
                let _ = window.hide();
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
}

/// Gathers what a node's panel shows: the chosen node, its type, its
/// comment, its fields.
///
/// The fields are the ones the type declares rather than the ones the node
/// happens to hold, so a node just placed asks for what it needs instead of
/// showing nothing -- and an attribute the configuration does not know about,
/// which a file written by a later build may carry, is shown after them rather
/// than hidden.
///
/// # Arguments
///
/// * `editor` - The session the node is in.
/// * `home`   - The group the node is in: `None` for the top of the
///              configuration.
/// * `chosen` - The node's name within `home`, if one is chosen.
///
/// # Returns
///
/// The node's name, its type, its comment, its fields (followed, for a
/// device where there is a simulator file, by a heading row and the
/// simulator's settings for it), and what its description says of it. All
/// empty when nothing is chosen or the node is not there.
fn panel_of(
    editor: &Editor,
    home: &Home,
    chosen: Option<&str>,
) -> (String, String, String, Vec<FieldView>, String) {
    let empty = (
        String::new(),
        String::new(),
        String::new(),
        Vec::new(),
        String::new(),
    );
    let chosen = match chosen {
        Some(chosen) if !chosen.is_empty() => chosen,
        _ => return empty,
    };
    let absolute = Qualified::of(chosen, home).absolute();
    let node = match editor.document().node(&absolute) {
        Some(node) => node,
        // Chosen and then removed: the panel empties rather than showing a
        // node that is not there.
        None => return empty,
    };

    // What this node is asked for. The description tree first, where it
    // describes this node: a compute node whose function is `vote` is a vote,
    // and a vote is asked for a vote's attributes rather than for every
    // attribute any computation has. See nodes::matching.
    //
    // Otherwise the type's own list, which is what every node was asked for
    // before there was a tree and what a device is asked for still.
    // Each with what it takes, which decides the control it is offered with:
    // see `nodes::KINDS`. A type the tree does not describe falls back to its
    // own list, which says what is asked for and not what kind it is, so
    // those are text -- and every type has a description, which is what
    // `nodes::tests::every_description_has_its_rust` is for.
    let described =
        nodes::matching(descriptions(), &node.node_type, &node.attributes);
    let declared: Vec<nodes::Attribute> = match described {
        Some(described) => described.fields(),
        None => NodeType::ALL
            .iter()
            .find(|t| t.spelling() == node.node_type)
            .map(|t| {
                t.attributes()
                    .iter()
                    .map(|(name, required)| nodes::Attribute {
                        name: (*name).to_string(),
                        required: *required,
                        about: String::new(),
                        kind: nodes::TEXT.to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };

    let mut fields: Vec<FieldView> = declared
        .iter()
        .map(|attribute| {
            let value = node
                .attributes
                .get(&attribute.name)
                .cloned()
                .unwrap_or_default();
            FieldView {
                about: attribute.about.clone().into(),
                name: attribute.name.clone().into(),
                value: value.clone().into(),
                required: attribute.required,
                is_heading: false,
                simulated: false,
                kind: attribute.kind.clone().into(),
                derived: Default::default(),
            }
        })
        .collect();

    // A rectangular wave states its pulse duration or its duty factor, each
    // fixing the other, and shows the one it does not state. Nothing where
    // the wave cannot be read yet: what is wrong with it is said elsewhere.
    if let Some(wave) = wave_of(node) {
        for field in fields.iter_mut().filter(|f| f.value.is_empty()) {
            field.derived = match field.name.as_str() {
                "duty_factor" => wave.duty_factor_text().into(),
                "pulse_duration" => wave.pulse_duration_text().into(),
                _ => continue,
            };
        }
    }

    // Each terminal the node has, and whether it is meant to be left with
    // nothing linked to it: the mark tcs-verify reads, offered here beside
    // what else the node says. Not one that is optional whatever is written,
    // which takes no mark, nor any of a node whose terminals are its own
    // rules' business -- a log's, most computations' -- which tcsprotocol
    // refuses a mark on: its terminals, and not the four the drawing gives
    // every computation. See `tcsprotocol::graph::terminals`.
    let marks: Vec<String> = tcsprotocol::graph::terminals::terminals_for(
        &node.node_type,
        node.function(),
    )
    .map(|has| {
        has.sinks
            .iter()
            .chain(has.sources)
            .filter(|terminal| {
                !tcsprotocol::graph::terminals::always_optional(
                    &node.node_type,
                    node.function(),
                    terminal,
                )
            })
            .map(|terminal| format!("{terminal}-optional"))
            .collect()
    })
    .unwrap_or_default();
    for mark in &marks {
        let terminal = mark.trim_end_matches("-optional");
        fields.push(FieldView {
            about: format!(
                "Whether the {terminal} is meant to be left with nothing \
                 linked to it. Left unlinked and not marked, it is a \
                 warning, and listed among the concerns."
            )
            .into(),
            name: mark.clone().into(),
            value: node
                .attributes
                .get(mark)
                .cloned()
                .unwrap_or_default()
                .into(),
            required: false,
            is_heading: false,
            simulated: false,
            kind: nodes::BOOLEAN.into(),
            derived: Default::default(),
        });
    }

    // Anything the node holds that its type does not declare. Shown rather
    // than dropped: a file from a later build is readable, and an attribute
    // nobody can see is one that gets written back out without anybody
    // knowing it is there.
    for (name, value) in &node.attributes {
        if declared.iter().any(|declared| &declared.name == name)
            || marks.contains(name)
        {
            continue;
        }
        fields.push(FieldView {
            about: Default::default(),
            name: name.clone().into(),
            value: value.clone().into(),
            required: false,
            is_heading: false,
            simulated: false,
            kind: nodes::TEXT.into(),
            derived: Default::default(),
        });
    }

    // And, below a rule, what the simulator's file says about this device.
    //
    // Here rather than in a window of its own, which is what it had: a
    // device's simulation settings are about a device that is already on the
    // canvas, and a second window would be a second place to look for what one
    // node says about itself. Two files, one panel, and a line to say where
    // one ends and the other begins.
    //
    // Only for a device, and only where this session was given the
    // simulator's file. A computation, a log and the ground link are not
    // simulated -- tcs-sim plays none of them -- so there is
    // nothing to show.
    if let Some(simulator) = &editor.document().simulator {
        if is_device(&node.node_type) {
            let empty = BTreeMap::new();
            // By its own name, as the simulator's file keys it: see
            // `sim::Simulator::key_of`.
            let said = simulator.devices.get(&node.name).unwrap_or(&empty);
            // Named for what the device is, where that can be told: a
            // simulated sensor, a simulated actuator.
            let role = editor
                .document()
                .role_of(&absolute)
                .unwrap_or(tcsprotocol::graph::role::Role::SensorActuator);
            fields.push(FieldView {
                about: Default::default(),
                name: format!("simulated {}", role.word()).into(),
                value: String::new().into(),
                required: false,
                is_heading: true,
                simulated: true,
                // A rule across the panel rather than a field: it takes
                // nothing, so what it would be typed with is not a question.
                kind: nodes::TEXT.into(),
                derived: Default::default(),
            });
            fields.extend(
                settings_of(
                    &crate::sim::Simulator::fields(true),
                    said,
                    &about::device_setting,
                )
                .into_iter()
                .map(|mut field| {
                    field.simulated = true;
                    field
                }),
            );
        }
    }

    (
        node.name.clone(),
        node.node_type.clone(),
        node.comment.clone().unwrap_or_default(),
        fields,
        described
            .map(|described| described.about.clone())
            .unwrap_or_default(),
    )
}

/// What an undo or redo will do, for the button to say.
fn label(edit: Option<&Edit>) -> slint::SharedString {
    edit.map(|e| e.describe()).unwrap_or_default().into()
}

/// The document's lines a page draws, in the order it draws them: each with
/// an end on the page, and on the top page each between two subdiagrams.
///
/// The order is the page's `links`, which is how a line is named by its
/// place there; the page draws after these the lines its edge has that no
/// link of the document is.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `home`     - The page: `None` for the top.
/// * `held`     - The link whose end is being dragged, which is left out.
///
/// # Returns
///
/// The lines, as the document holds them.
fn drawn_links<'a>(
    document: &'a Document,
    home: &Home,
    held: Option<&Link>,
) -> Vec<&'a Link> {
    // A line is drawn on a page where its two ends are drawn apart: one
    // with an end on the page, one between two of its boxes, and one between
    // a box and the page's edge; not one between two nodes inside one box,
    // nor one wholly outside the page.
    let seen = |name: &str| document.seen_on(&Qualified::parse(name).in_, home);
    let shown = |link: &Link| match (seen(&link.from), seen(&link.to)) {
        (Seen::Here, _) | (_, Seen::Here) => true,
        (Seen::Outside, Seen::Outside) => false,
        (from, to) => from != to,
    };
    document
        .links
        .iter()
        .filter(|link| shown(link))
        // Not the one whose end is in somebody's hand: a line that stayed put
        // while its end was being dragged away would say the gesture had not
        // started. It comes back where the hand put it down, or where it was.
        .filter(|link| !held.is_some_and(|held| held.same_connection(link)))
        .collect()
}

/// Where a selected line is among a page's lines, as the page's
/// `selected-link` says it.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `home`     - The page: `None` for the top.
/// * `held`     - The link whose end is being dragged, which is not drawn.
/// * `picked`   - What the page has selected, if anything.
///
/// # Returns
///
/// The line's place, or -1 when no line is selected or the one selected is
/// not drawn there any more.
fn picked_index(
    document: &Document,
    home: &Home,
    held: Option<&Link>,
    picked: Option<&Picked>,
) -> i32 {
    let Some(Picked::Link(picked)) = picked else {
        return -1;
    };
    drawn_links(document, home, held)
        .iter()
        .position(|link| *link == picked)
        .map_or(-1, |at| at as i32)
}

/// Builds what one window shows: the nodes that live in `home`, and the
/// links between them.
///
/// A link with one end outside this window is drawn to a stub at the canvas
/// edge, labelled with the far node's full name. It cannot be drawn to the
/// node itself -- that node is in another window -- and leaving it out
/// altogether would make a subdiagram look unconnected when it is not.
///
/// # Arguments
///
/// * `editor`   - The session drawn.
/// * `home`     - The group the window shows: `None` for the top of the
///                configuration.
/// * `dividers` - Where the panes are, which says where the page's edge is.
/// * `held`     - The link whose end is being dragged, which is left out.
/// * `lit`      - The link chosen from the errors button, which is drawn lit.
///
/// # Returns
///
/// The nodes in `home`, and the lines with an end in it.
fn views_of(
    editor: &Editor,
    home: &Home,
    dividers: Dividers,
    held: Option<&Link>,
    lit: Option<&Link>,
) -> (Vec<NodeView>, Vec<LinkView>) {
    let document = editor.document();
    let faults = editor.faults();

    let nodes: Vec<NodeView> = document
        .nodes_in(home)
        .iter()
        .map(|node| {
            let absolute = Qualified::of(&node.name, &node.home).absolute();
            let fault = faults
                .iter()
                .find(|f| f.node() == Some(absolute.as_str()))
                .map(|f| f.describe());

            // A subdiagram that is not open shows what is in it: see
            // tcs_diagram::view::box_summary.
            let summary = (node.node_type == "subdiagram").then(|| {
                tcs_diagram::view::box_summary(
                    document
                        .nodes
                        .iter()
                        .filter(|inner| {
                            inner.node_type != "subdiagram"
                                && document.is_inside(&inner.home, &node.name)
                        })
                        .count(),
                    document.crossings(&node.name),
                )
            });

            view_of(
                &node.name,
                &node.node_type,
                node.attributes.get("function").map(String::as_str),
                node.at,
                fault,
                false,
                summary.as_deref(),
            )
        })
        .collect();

    (nodes, lines_of(document, home, dividers, held, lit))
}

/// Builds the lines one window shows: those with an end on its page.
///
/// Apart from [`views_of`] so that the lines can be drawn again while a drag
/// is under way, from a document with the dragged nodes where the hand has
/// them, without the nodes being rebuilt under the hand: see
/// `on_node_dragging` in [`wire`].
///
/// # Arguments
///
/// * `document` - The configuration drawn.
/// * `home`     - The page: `None` for the top.
/// * `dividers` - Where the panes are, which says where the page's edge is.
/// * `held`     - The link whose end is being dragged, which is left out.
/// * `lit`      - The link chosen from the errors button, which is drawn lit.
///
/// # Returns
///
/// The lines with an end on the page.
fn lines_of(
    document: &Document,
    home: &Home,
    dividers: Dividers,
    held: Option<&Link>,
    lit: Option<&Link>,
) -> Vec<LinkView> {
    // Every node, whichever page it is on, because a line to one on another
    // page is drawn to a stub whose height is taken from it; and the lines
    // with an end on this one. The drawing is tcs-diagram's, which
    // tcspecial's visual window draws by too: see
    // tcs_diagram::view::link_looks.
    let mut sheet = on_sheet(document, home, dividers);
    // And on a subdiagram's page, each node it exports that no line joins
    // outside yet is drawn joined to the edge all the same: what the edge
    // shows is what may be joined there, and a node shown at it with
    // nothing drawn would look like one that is not.
    let unjoined = unjoined_exports(document, home);
    if !unjoined.is_empty() {
        sheet.push(tcs_diagram::view::OnSheet {
            name: NOT_JOINED_OUTSIDE.to_string(),
            node_type: "subdiagram",
            function: None,
            at: (0, 0),
            here: false,
            drawn: {
                let (left, right) = inside_of(dividers);
                tcs_diagram::view::Drawn::AtTheEdge(left, right)
            },
        });
    }
    let drawn: Vec<&Link> = drawn_links(document, home, held)
        .into_iter()
        .chain(&unjoined)
        .collect();
    let lines: Vec<tcs_diagram::view::LineOnSheet> =
        drawn.iter().map(|link| line_on_sheet(link)).collect();
    // The line chosen from the errors button is lit, as tcspecial's visual
    // window lights a line data crosses: a wide pale line under it, which
    // says which one it is by its width as well as its colour.
    tcs_diagram::view::link_looks(&sheet, &lines)
        .into_iter()
        .zip(&drawn)
        .map(|(look, link)| LinkView {
            lit: lit.is_some_and(|lit| lit.same_connection(link)),
            ..link_view(look)
        })
        .collect()
}

/// The simulator file's physical model, drawn: its components as nodes in the
/// Physical pane, its connections and each simulated device's `connects` as
/// links, in the coordinates of the whole canvas, whose nought is the
/// Physical pane's left edge. Nothing for a session with no simulator file.
///
/// A component the reader would refuse is drawn faulty, by what
/// [`crate::sim::World::problems`] says, which is the reader's own checking:
/// so a figure without its unit is orange on the canvas as well as in the
/// window it is typed in.
///
/// # Arguments
///
/// * `document` - The configuration drawn, its simulator file with it.
/// * `dividers` - Where the panes are, the Physical pane's width included.
/// * `home`     - The page the lines to devices are drawn on: `None` for
///                the top.
///
/// # Returns
///
/// The physical nodes, and the physical links.
fn physical_views_of(
    document: &Document,
    dividers: Dividers,
    home: &Home,
) -> (Vec<NodeView>, Vec<LinkView>) {
    let Some(simulator) = &document.simulator else {
        return (Vec::new(), Vec::new());
    };
    let world = &simulator.world;
    let problems = world.problems();
    let faulty = |name: &str| {
        problems
            .iter()
            .any(|(component, _)| component.as_deref() == Some(name))
    };
    // This page's components only: each is drawn on the page it was placed
    // on, and a connection or join to one on another page is drawn nowhere,
    // as one to a component the world has not.
    // Each one's terminals, as its settings make them: a selector switch's
    // outputs are named by its positions.
    let terminals: Vec<_> = world
        .components
        .iter()
        .filter(|(name, _)| world.on_page(name, home.as_deref()))
        .map(|(name, component)| {
            (
                name,
                component,
                component_terminals(simulator, name, &component.kind),
            )
        })
        .collect();
    let components: Vec<tcs_diagram::physical::Component> = terminals
        .iter()
        .map(
            |(name, component, terminals)| tcs_diagram::physical::Component {
                name,
                kind: &component.kind,
                faulty: faulty(name),
                placed: world.placed.get(*name).copied(),
                terminals,
            },
        )
        .collect();
    let connections: Vec<(&str, &str)> = world
        .connections
        .iter()
        .map(|(from, to)| (from.as_str(), to.as_str()))
        .collect();
    // Each simulated device's own connects, or else its group's, drawn to
    // where its node is on this page: the node itself, or on the top page
    // the box of the subdiagram it is in, which is all of a subdiagram the
    // top page shows; and nowhere on a page it is not on. The file names the
    // device by its own name wherever it is drawn (see
    // `sim::Simulator::key_of`), and the page by its name qualified by its
    // page, which is where `on_sheet` draws it.
    let mut said: Vec<(String, String)> = Vec::new();
    for (device, settings) in &simulator.devices {
        let drawn = document
            .nodes
            .iter()
            .find(|node| &node.name == device)
            .map(|node| Qualified::of(&node.name, &node.home).absolute())
            .unwrap_or_else(|| device.clone());
        let connects = settings
            .get("connects")
            .filter(|said| !said.trim().is_empty())
            .or_else(|| {
                let group = settings.get("group")?;
                simulator.groups.get(group)?.get("connects")
            });
        if let Some(connects) = connects {
            for terminal in tcsprotocol::sim_config::terminals_of(connects) {
                said.push((drawn.clone(), terminal.to_string()));
            }
        }
    }
    let joins: Vec<tcs_diagram::physical::Join> = said
        .iter()
        .map(|(device, terminal)| tcs_diagram::physical::Join {
            device,
            terminal,
        })
        .collect();
    // Drawn from where the working panes begin on the whole sheet, the
    // Physical pane being just left of them, inside a subdiagram's edge as on
    // the top page.
    let sheet = on_sheet(document, home, dividers);
    let (nodes, links) = tcs_diagram::physical::looks(
        &components,
        &connections,
        &joins,
        &sheet,
        dividers,
        sheet_left(dividers, home),
    );
    (
        nodes
            .into_iter()
            .map(|look| node_view(look, false))
            .collect(),
        links.into_iter().map(link_view).collect(),
    )
}

/// Adds a physical component of this type, under a name nothing has, with
/// nothing stated, and opens its window, so that its figures are the next
/// thing typed.
///
/// What clicking an entry of the physical list and carrying one out to the
/// sheet both do, once. Nothing, in a session with no simulator file.
///
/// # Arguments
///
/// * `editor` - The one editor every window edits.
/// * `views`  - The windows, redrawn after the edit.
/// * `kind`   - The component's type.
/// * `home`   - The page it was placed from, which is the one it is drawn on:
///              `None` for the top.
/// * `at`     - Where it goes, on the grid and in the Physical pane; `None`
///              leaves it to be laid out with the others.
fn add_physical(
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    kind: &str,
    home: &Home,
    at: Option<(i32, i32)>,
) {
    let name = {
        let mut editor = editor.borrow_mut();
        let Some(simulator) = &editor.document().simulator else {
            return;
        };
        let world = &simulator.world;
        let name = world.fresh_name(kind);
        // Its page always said, the top's as well: a page kept for a
        // component removed, for undo, would otherwise be taken by a new one
        // given its name.
        let mut edits = vec![
            Edit::AddPhysical {
                name: name.clone(),
                kind: kind.to_string(),
            },
            Edit::PagePhysical {
                component: name.clone(),
                was: world.pages.get(&name).cloned(),
                now: home.clone(),
            },
        ];
        if let Some(at) = at {
            edits.push(Edit::MovePhysical {
                component: name.clone(),
                was: None,
                now: Some(at),
            });
        }
        // One edit, so that one Undo takes the component away, wherever it
        // was put.
        editor.edit(Edit::Group { edits });
        name
    };
    take_physical_draft(views);
    *views.borrow().showing_physical.borrow_mut() = name;
    show_physical(editor, views);
    views.borrow().refresh(&editor.borrow());
}

/// Takes what was typed into the physical window and not yet taken, for the
/// component it shows, before it is made to show another: the window is one,
/// reused, and a value typed for one component is that one's.
///
/// # Arguments
///
/// * `views` - The windows, which keep the physical window once it is made.
fn take_physical_draft(views: &Rc<RefCell<Views>>) {
    let window = views
        .borrow()
        .physical
        .as_ref()
        .and_then(|window| window.as_weak().upgrade());
    if let Some(window) = window {
        window.invoke_take();
    }
}

/// Has a settings window take what was typed and not yet taken when the
/// window system closes it, as leaving a field takes it: a value that
/// vanished because the window was closed one way and not another would be
/// a value nobody could trust to be there.
///
/// # Arguments
///
/// * `window` - The window.
fn take_when_closed(window: &SimWindow) {
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        if let Some(window) = weak.upgrade() {
            window.invoke_take();
        }
        slint::CloseRequestResponse::HideWindow
    });
}

/// Wires what the main window does with physical: placing a component from
/// the physical list, editing and deleting one on the canvas, and moving the
/// Physical pane's line and the physical list's.
///
/// Every page's window has the Physical pane, a subdiagram's too: the world
/// is one, the simulator file's, and each page joins its own devices to it.
///
/// # Arguments
///
/// * `window` - The page's window.
/// * `editor` - The one editor every window edits.
/// * `views`  - The windows, redrawn after each edit.
/// * `home`   - The page the window shows: `None` for the top.
fn wire_physical(
    window: &MainWindow,
    editor: &Rc<RefCell<Editor>>,
    views: &Rc<RefCell<Views>>,
    home: &Home,
) {
    {
        // Clicked in the physical list: laid out with the others. See
        // add_physical.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_place_physical(move |kind| {
            add_physical(&editor, &views, &kind, &home, None);
        });
    }
    {
        // Carried out of the list and let go: where it was let go, on the
        // grid and inside the Physical pane, as a component dragged there
        // would be. A component's place is kept from where the working
        // panes begin, which is left of nought, and the sheet's point is
        // made one.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_drop_physical(move |kind, x, y| {
            let dividers = views.borrow().divider.get();
            let at = tcs_diagram::physical::confine(
                snap((
                    x.round() as i32 - sheet_left(dividers, &home),
                    y.round() as i32,
                )),
                dividers,
            );
            add_physical(&editor, &views, &kind, &home, Some(at));
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        window.on_physical_edit(move |name| {
            take_physical_draft(&views);
            *views.borrow().showing_physical.borrow_mut() = name.to_string();
            show_physical(&editor, &views);
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        window.on_physical_delete(move |name| {
            remove_physical(&editor, &name);
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        window.on_physical_divider_moved(move |dx: f32| {
            drag_physical_divider(&editor, &views, dx);
        });
    }
    {
        let editor = editor.clone();
        let views = views.clone();
        window.on_physical_list_divider_moved(move |dy: f32, tall: f32| {
            drag_physical_list_divider(&editor, &views, dy, tall);
        });
    }
    {
        // A component dragged: put where it was let go of, on the grid and
        // inside the Physical pane, as a node is. A drag that ends where it
        // started records nothing; a press that did not move never gets
        // here, the markup offering its menu instead.
        let editor = editor.clone();
        let views = views.clone();
        let home = home.clone();
        window.on_physical_moved(move |name, dx, dy| {
            let dividers = views.borrow().divider.get();
            {
                let mut editor = editor.borrow_mut();
                let Some((was, drawn)) =
                    physical_places(&editor, dividers, &home)
                        .into_iter()
                        .find(|(component, ..)| name == component.as_str())
                        .map(|(_, _, place)| place.at)
                        .and_then(|drawn| {
                            let world =
                                &editor.document().simulator.as_ref()?.world;
                            Some((
                                world.placed.get(name.as_str()).copied(),
                                drawn,
                            ))
                        })
                else {
                    return;
                };
                let now = tcs_diagram::physical::confine(
                    snap((
                        drawn.0 + dx.round() as i32,
                        drawn.1 + dy.round() as i32,
                    )),
                    dividers,
                );
                if now != drawn {
                    editor.edit(Edit::MovePhysical {
                        component: name.to_string(),
                        was,
                        now: Some(now),
                    });
                }
            }
            views.borrow().refresh(&editor.borrow());
        });
    }

    // A line taken from a component's terminal: which component and which
    // way while it is in hand, and what it can be made into, while that is
    // being asked. The same three clicks as a configuration's node: see
    // `offered`.
    let drawing: Rc<RefCell<Option<PhysicalEnd>>> = Rc::new(RefCell::new(None));
    let asking: Rc<RefCell<Vec<Offer>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let drawing = drawing.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        window.on_physical_link_started(move |name, terminal| {
            let output = terminal.as_str() == "moc-out";
            if let Some(window) = weak.upgrade() {
                window.set_join_offers(ModelRc::default());
                window.set_join_hint(physical_in_hand(&name, output).into());
                window.set_joining("physical".into());
            }
            asking.borrow_mut().clear();
            *drawing.borrow_mut() = Some(PhysicalEnd {
                component: name.to_string(),
                output,
            });
        });
    }
    {
        // The line follows the hand, from the terminal pressed, as a line
        // drawn from a node's does. Drawn on the configuration's canvas,
        // which starts at the Physical pane's right edge.
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let weak = window.as_weak();
        let home = home.clone();
        window.on_physical_link_moved(move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let dividers = views.borrow().divider.get();
            let shift = sheet_left(dividers, &home) as f32;
            let route = drawing
                .borrow()
                .as_ref()
                .and_then(|end| {
                    let (_, _, place) =
                        physical_places(&editor.borrow(), dividers, &home)
                            .into_iter()
                            .find(|(name, ..)| *name == end.component)?;
                    let (tx, ty) =
                        physical::terminal_at(place.size, end.output);
                    let anchor = (
                        (place.at.0 + tx) as f32 + physical::TERMINAL_RIGHT,
                        (place.at.1 + ty) as f32 + physical::TERMINAL_MIDDLE,
                    );
                    Some(tcs_diagram::route::drawing(anchor, (x - shift, y)))
                })
                .unwrap_or_default();
            window.set_drawing_route(route.into());
        });
    }
    {
        // Clicked down: over another component, a connection between the
        // two; over a device, or the box of a subdiagram holding devices, a
        // simulated device's connects; each offered, and asked about where
        // the click was. Over bare sheet the line is put down; over a shape
        // that can take nothing of it, it stays in hand and the window says
        // so.
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        let home = home.clone();
        window.on_physical_link_clicked(move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.set_join_offers(ModelRc::default());
            asking.borrow_mut().clear();
            let Some(end) = drawing.borrow().clone() else {
                stop_joining(&window, &drawing);
                return;
            };
            let dividers = views.borrow().divider.get();
            let meant =
                physical_joins(&editor.borrow(), dividers, &home, &end, (x, y));
            let Some(meant) = meant else {
                stop_joining(&window, &drawing);
                views.borrow().refresh(&editor.borrow());
                return;
            };
            if meant.is_empty() {
                window.set_join_hint(
                    format!(
                        "Nothing there can join this line. {}",
                        physical_in_hand(&end.component, end.output)
                    )
                    .into(),
                );
                return;
            }
            let offers = physical_offers(&editor.borrow(), &meant);
            window.set_join_heading("Join which?".into());
            window.set_join_offers(offers_model(&offers));
            *asking.borrow_mut() = offers;
        });
    }
    {
        // The answer: the one chosen is made, and the line is put down
        // whatever it was.
        let editor = editor.clone();
        let views = views.clone();
        let drawing = drawing.clone();
        let asking = asking.clone();
        let weak = window.as_weak();
        window.on_physical_chosen(move |chosen| {
            let offers = std::mem::take(&mut *asking.borrow_mut());
            if let Some(window) = weak.upgrade() {
                stop_joining(&window, &drawing);
            }
            let edit = usize::try_from(chosen)
                .ok()
                .and_then(|chosen| offers.into_iter().nth(chosen))
                .and_then(|offer| offer.edit);
            if let Some(edit) = edit {
                editor.borrow_mut().edit(edit);
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
    {
        // Put down with nothing made of it.
        let editor = editor.clone();
        let views = views.clone();
        let weak = window.as_weak();
        window.on_physical_link_stopped(move || {
            asking.borrow_mut().clear();
            if let Some(window) = weak.upgrade() {
                stop_joining(&window, &drawing);
            }
            views.borrow().refresh(&editor.borrow());
        });
    }
}

/// What the window says while a line from a physical component is in hand.
///
/// # Arguments
///
/// * `component` - The component it was taken from.
/// * `output`    - Whether it was taken from the component's output.
///
/// # Returns
///
/// The words.
fn physical_in_hand(component: &str, output: bool) -> String {
    let way = if output { "output" } else { "input" };
    format!(
        "A line from {component}'s {way} is in hand: click a component or a \
         device to join it. Escape, or a click on bare sheet, puts it down."
    )
}

/// One end of a line being drawn from a physical component: the component,
/// and whether it was drawn from its output rather than its input.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PhysicalEnd {
    component: String,
    output: bool,
}

/// One thing a line drawn from a physical component can mean.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PhysicalJoin {
    /// A connection, from an output to an input, as the file writes them:
    /// `heater_1.heat` and `zone.heat`.
    Connection { from: String, to: String },
    /// A simulated device joined to a terminal: the device, as the
    /// simulator file keys it, and the terminal, as `heater_1.on`.
    Device { device: String, terminal: String },
}

impl PhysicalJoin {
    /// How it is offered, where a line could mean more than one thing:
    /// what is joined to what, in the words a file uses.
    ///
    /// # Returns
    ///
    /// The words.
    fn said(&self) -> String {
        match self {
            PhysicalJoin::Connection { from, to } => format!("{from} to {to}"),
            PhysicalJoin::Device { device, terminal } => {
                format!("{device} with {terminal}")
            }
        }
    }
}

/// Where each physical component is drawn, by name, with its type, in the
/// order the Physical pane draws them: the one layout, which the drawing and
/// a drag both take.
///
/// # Arguments
///
/// * `editor`   - The session.
/// * `dividers` - Where the panes are.
/// * `home`     - The page: `None` for the top. Only its own components
///                are drawn on a page: see `sim::World::pages`.
///
/// # Returns
///
/// Each component's name, type and place; nothing without a simulator file.
fn physical_places(
    editor: &Editor,
    dividers: Dividers,
    home: &Home,
) -> Vec<(String, String, tcs_diagram::physical::Place)> {
    let Some(simulator) = &editor.document().simulator else {
        return Vec::new();
    };
    let world = &simulator.world;
    let here: Vec<(&String, &crate::sim::PhysicalComponent)> = world
        .components
        .iter()
        .filter(|(name, _)| world.on_page(name, home.as_deref()))
        .collect();
    let placed: Vec<Option<(i32, i32)>> = here
        .iter()
        .map(|(name, _)| world.placed.get(*name).copied())
        .collect();
    here.into_iter()
        .zip(physical::layout(&placed, dividers))
        .map(|((name, component), place)| {
            (name.clone(), component.kind.clone(), place)
        })
        .collect()
}

/// A physical component's terminals, as its own settings make them: a
/// selector switch's outputs named by its positions, and a control's
/// terminals carrying the type it states. See
/// `tcsprotocol::node::physical::terminals_stated`.
///
/// # Arguments
///
/// * `simulator` - The simulator file being edited.
/// * `component` - The component's name.
/// * `kind`      - Its type.
///
/// # Returns
///
/// Its terminals; its type's where the file has no component of that name.
fn component_terminals(
    simulator: &crate::sim::Simulator,
    component: &str,
    kind: &str,
) -> Vec<tcsprotocol::node::physical::terminal::Terminal> {
    let settings = simulator
        .world
        .components
        .get(component)
        .map(|c| &c.settings);
    tcsprotocol::node::physical::terminals_stated(
        kind,
        component,
        settings
            .into_iter()
            .flatten()
            .map(|(setting, value)| (setting.as_str(), value.as_str())),
    )
}

/// Everything a line in hand from a physical component, clicked down at a
/// point, can mean.
///
/// Over another component, each pair of terminals the two can be connected by,
/// the way the line was drawn: `tcsprotocol::node::physical::connectable`
/// says which. Over a device on the top page, or the box of a subdiagram,
/// which is all of a subdiagram the top page shows, each device there and each
/// terminal of the component, the way the line was drawn, its simulated device
/// may be joined to: `tcsprotocol::sim_config::may_join` says which. A join
/// already made is offered too, marked as made, so that the menu says why it
/// cannot be chosen rather than leaving somebody to wonder where it went.
///
/// # Arguments
///
/// * `editor`   - The session.
/// * `dividers` - Where the panes are.
/// * `home`     - The page clicked on: `None` for the top.
/// * `end`      - The component the line was drawn from, and which way.
/// * `at`       - Where it was let go of, in the coordinates of the whole
///                canvas, whose nought is the Physical pane's left edge.
///
/// # Returns
///
/// Each thing it can mean, in the order the types list their terminals, and
/// whether it is made already; `None` over bare sheet, where there is
/// nothing to ask about.
fn physical_joins(
    editor: &Editor,
    dividers: Dividers,
    home: &Home,
    end: &PhysicalEnd,
    at: (f32, f32),
) -> Option<Vec<(PhysicalJoin, bool)>> {
    let (x, y) = at;
    let document = editor.document();
    let simulator = document.simulator.as_ref()?;
    let places = physical_places(editor, dividers, home);
    let Some(kind) = places
        .iter()
        .find(|(name, ..)| *name == end.component)
        .map(|(_, kind, _)| kind.clone())
    else {
        return Some(Vec::new());
    };

    let over = places.iter().find(|(_, _, place)| {
        let left = (place.at.0 + sheet_left(dividers, home)) as f32;
        let top = place.at.1 as f32;
        x >= left
            && x <= left + place.size.0 as f32
            && y >= top
            && y <= top + place.size.1 as f32
    });
    if let Some((other, their_kind, _)) = over {
        if *other == end.component {
            return Some(Vec::new());
        }
        let (from, to, outputs_of, inputs_of) = if end.output {
            (&end.component, other, &kind, their_kind)
        } else {
            (other, &end.component, their_kind, &kind)
        };
        let outputs = component_terminals(simulator, from, outputs_of);
        let inputs = component_terminals(simulator, to, inputs_of);
        return Some(
            tcsprotocol::node::physical::connectable_terminals(
                &outputs, &inputs,
            )
            .into_iter()
            .map(|(output, input)| {
                let (from, to) =
                    (format!("{from}.{output}"), format!("{to}.{input}"));
                let made = simulator
                    .world
                    .connections
                    .contains(&(from.clone(), to.clone()));
                (PhysicalJoin::Connection { from, to }, made)
            })
            .collect(),
        );
    }

    // The page's node under the point, in the configuration's own
    // coordinates; and the devices it is, or on the top page holds.
    let left = sheet_left(dividers, home) as f32;
    let under = node_under(document, home, (x - left, y))?;
    let terminals = component_terminals(simulator, &end.component, &kind);
    let way = if end.output {
        tcsprotocol::node::physical::terminal::Direction::Out
    } else {
        tcsprotocol::node::physical::terminal::Direction::In
    };
    let mut meant = Vec::new();
    for node in &document.nodes {
        let itself = Qualified::of(&node.name, &node.home).absolute() == under;
        // Or a device inside a box on this page, at any depth.
        let boxed = document.seen_on(&node.home, home)
            == Seen::InBox(Qualified::parse(&under).node);
        if !(itself || boxed) || pane::pane_of(&node.node_type) != Pane::Devices
        {
            continue;
        }
        let device = crate::sim::Simulator::key_of(&node.name);
        let said = simulator
            .devices
            .get(&device)
            .and_then(|settings| settings.get("connects"))
            .map(String::as_str)
            .unwrap_or_default();
        let joined: Vec<&str> =
            tcsprotocol::sim_config::terminals_of(said).collect();
        let watches = watches_lines(&node.node_type);
        for terminal in &terminals {
            let named = format!("{}.{}", end.component, terminal.name);
            if terminal.direction == way
                && tcsprotocol::sim_config::may_join(watches, terminal)
            {
                let made = joined.contains(&named.as_str());
                meant.push((
                    PhysicalJoin::Device {
                        device: device.clone(),
                        terminal: named,
                    },
                    made,
                ));
            }
        }
    }
    Some(meant)
}

/// What a line drawn from a device's terminal can mean, clicked down on a
/// physical component: each terminal of the component the device's
/// simulation may be joined to, as a line drawn the other way would offer.
///
/// Which way the terminal faces settles which of the component's terminals:
/// the `moc` terminals carry what drives a device, which drives an input
/// of the component -- a heater's switch, a zone's own heater -- and the
/// `world` ones what it reports, which is an output it reports -- a zone's
/// temperature. `tcsprotocol::sim_config::may_join` says which of those a
/// device may join, as it does for a line drawn from the component.
///
/// # Arguments
///
/// * `editor`   - The session.
/// * `dividers` - Where the panes are.
/// * `home`     - The page clicked on: `None` for the top.
/// * `from`     - The terminal the line was drawn from.
/// * `at`       - Where it was clicked down, in the configuration's own
///                coordinates, the Physical pane's being negative.
///
/// # Returns
///
/// The component clicked on and what the line can mean there, each with
/// whether it is made already; `None` where no component is there, or the
/// line is not from a device with a simulator file to join it in.
fn device_joins(
    editor: &Editor,
    dividers: Dividers,
    home: &Home,
    from: &Drawing,
    at: (f32, f32),
) -> Option<(String, Vec<(PhysicalJoin, bool)>)> {
    let (x, y) = at;
    let document = editor.document();
    let simulator = document.simulator.as_ref()?;
    let node = document.node(&from.node)?;
    if pane::pane_of(&node.node_type) != Pane::Devices {
        return None;
    }
    let (component, kind) = physical_places(editor, dividers, home)
        .into_iter()
        .find(|(_, _, place)| {
            let (left, top) = (place.at.0 as f32, place.at.1 as f32);
            x >= left
                && x <= left + place.size.0 as f32
                && y >= top
                && y <= top + place.size.1 as f32
        })
        .map(|(name, kind, _)| (name, kind))?;
    let way = if from.terminal.starts_with("moc-") {
        tcsprotocol::node::physical::terminal::Direction::In
    } else {
        tcsprotocol::node::physical::terminal::Direction::Out
    };
    let device = crate::sim::Simulator::key_of(&node.name);
    let said = simulator
        .devices
        .get(&device)
        .and_then(|settings| settings.get("connects"))
        .map(String::as_str)
        .unwrap_or_default();
    let joined: Vec<&str> =
        tcsprotocol::sim_config::terminals_of(said).collect();
    let watches = watches_lines(&node.node_type);
    let meant = component_terminals(simulator, &component, &kind)
        .iter()
        .filter(|terminal| {
            terminal.direction == way
                && tcsprotocol::sim_config::may_join(watches, terminal)
        })
        .map(|terminal| {
            let named = format!("{component}.{}", terminal.name);
            let made = joined.contains(&named.as_str());
            (
                PhysicalJoin::Device {
                    device: device.clone(),
                    terminal: named,
                },
                made,
            )
        })
        .collect();
    Some((component, meant))
}

/// What the menu offers for each thing a physical line can mean: its edit,
/// or, for one made already, the reason it cannot be chosen.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `meant`  - Each thing it can mean, and whether it is made already.
///
/// # Returns
///
/// The offers, in the same order.
fn physical_offers(
    editor: &Editor,
    meant: &[(PhysicalJoin, bool)],
) -> Vec<Offer> {
    meant
        .iter()
        .map(|(join, made)| match physical_edit(editor, join) {
            Some(edit) if !made => Offer {
                said: join.said(),
                edit: Some(edit),
            },
            _ => Offer {
                said: format!("{} (joined already)", join.said()),
                edit: None,
            },
        })
        .collect()
}

/// Whether a device is a GPIO node watching lines, rather than only
/// driving them: whose simulated device is pulled to a decision for each
/// line it watches.
///
/// # Arguments
///
/// * `node_type` - The device's type, which says: see
///                 `tcsprotocol::node::device::gpio::Kind`.
///
/// # Returns
///
/// Whether it watches lines.
fn watches_lines(node_type: &str) -> bool {
    tcsprotocol::node::device::gpio::Kind::of(node_type)
        .is_some_and(|kind| kind.watches())
}

/// The edit that makes a join.
///
/// A connection is added. A simulated device's `connects` is set to the
/// terminal, or, for a device watching lines, given the terminal after
/// those it names already, one decision for each line in the order of its
/// lines.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `join`   - What to make.
///
/// # Returns
///
/// The edit; `None` without a simulator file.
fn physical_edit(editor: &Editor, join: &PhysicalJoin) -> Option<Edit> {
    let document = editor.document();
    let simulator = document.simulator.as_ref()?;
    match join {
        PhysicalJoin::Connection { from, to } => Some(Edit::AddConnection {
            from: from.clone(),
            to: to.clone(),
        }),
        PhysicalJoin::Device { device, terminal } => {
            let was = simulator
                .devices
                .get(device)
                .and_then(|settings| settings.get("connects"))
                .filter(|said| !said.trim().is_empty())
                .cloned();
            let watches = document
                .nodes
                .iter()
                .find(|node| {
                    crate::sim::Simulator::key_of(&node.name) == *device
                })
                .is_some_and(|node| watches_lines(&node.node_type));
            let now = match (&was, watches) {
                (Some(was), true) => format!("{was}, {terminal}"),
                _ => terminal.clone(),
            };
            Some(Edit::SetSimDevice {
                device: device.clone(),
                setting: "connects".to_string(),
                was,
                now: Some(now),
            })
        }
    }
}

/// Removes a physical component, with the connections that join it, in one
/// edit that carries both, so that one undo puts them back.
///
/// # Arguments
///
/// * `editor` - The session.
/// * `name`   - The component.
fn remove_physical(editor: &Rc<RefCell<Editor>>, name: &str) {
    let mut editor = editor.borrow_mut();
    let Some(edit) = editor.document().simulator.as_ref().and_then(|s| {
        let component = s.world.components.get(name)?;
        Some(Edit::RemovePhysical {
            name: name.to_string(),
            kind: component.kind.clone(),
            settings: component
                .settings
                .iter()
                .map(|(a, b)| (a.clone(), b.clone()))
                .collect(),
            connections: s.world.connections_of(name),
            joins: s.joins_of(name),
        })
    }) else {
        return;
    };
    editor.edit(edit);
}

/// Shows the physical components' window, on the component
/// `Views::showing_physical` names, making it if there is not one.
///
/// The simulator groups' window, pointed at the world's components: a
/// component is a set of settings with a name, as a group is. Its type's
/// settings are offered whether stated or not, and what the reader would
/// refuse about the one shown is said under them, in the reader's words, as
/// it is typed.
///
/// # Arguments
///
/// * `editor` - The session whose simulator file's world is shown and
///              edited.
/// * `views`  - The windows, which keep the window once it is made.
fn show_physical(editor: &Rc<RefCell<Editor>>, views: &Rc<RefCell<Views>>) {
    if views.borrow().physical.is_none() {
        let window = match SimWindow::new() {
            Ok(window) => {
                session!(&window);
                window
            }
            Err(e) => {
                eprintln!(
                    "tcs-cfge: the physical window cannot be opened: {e}"
                );
                return;
            }
        };
        let showing = views.borrow().showing_physical.clone();
        {
            let editor = editor.clone();
            let views = views.clone();
            let showing = showing.clone();
            window.on_choose(move |chosen| {
                *showing.borrow_mut() = chosen.to_string();
                views.borrow().refresh(&editor.borrow());
            });
        }
        {
            // A new name for the component shown, refused as a node's is
            // where another component or any node has it: see
            // `Document::rename_physical_refused`. One edit, and the window
            // goes on showing it under its new name.
            let editor = editor.clone();
            let views = views.clone();
            let showing = showing.clone();
            let weak = window.as_weak();
            window.on_renamed(move |now| {
                let was = showing.borrow().clone();
                let now = now.trim().to_string();
                let refused = editor
                    .borrow()
                    .document()
                    .rename_physical_refused(&was, &now);
                if let Some(window) = weak.upgrade() {
                    window.set_name_trouble(
                        refused.clone().unwrap_or_default().into(),
                    );
                }
                if refused.is_some() || now == was {
                    return;
                }
                editor.borrow_mut().edit(Edit::RenamePhysical {
                    was,
                    now: now.clone(),
                });
                *showing.borrow_mut() = now;
                views.borrow().refresh(&editor.borrow());
            });
        }
        {
            let editor = editor.clone();
            let views = views.clone();
            let weak = window.as_weak();
            window.on_setting_set(move |setting, value| {
                refuse_spaced!(weak, setting, value);
                let component = showing.borrow().clone();
                {
                    let mut editor = editor.borrow_mut();
                    let setting = setting.to_string();
                    let Some(said) = editor
                        .document()
                        .simulator
                        .as_ref()
                        .and_then(|s| s.world.components.get(&component))
                    else {
                        return;
                    };
                    let was = said.settings.get(&setting).cloned();
                    let now =
                        (!value.trim().is_empty()).then(|| value.to_string());
                    if was == now {
                        return;
                    }
                    editor.edit(Edit::SetPhysical {
                        component,
                        setting,
                        was,
                        now,
                    });
                }
                views.borrow().refresh(&editor.borrow());
            });
        }
        take_when_closed(&window);
        views.borrow_mut().physical = Some(window);
    }
    let window = views
        .borrow()
        .physical
        .as_ref()
        .map(|window| window.as_weak());
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        put_physical(
            &window,
            &editor.borrow(),
            &views.borrow().showing_physical.borrow(),
        );
        if let Err(e) = window.show() {
            eprintln!("tcs-cfge: the physical window cannot be shown: {e}");
        }
        fit!(&window);
    }
}

/// Puts one physical component into the physical window.
///
/// # Arguments
///
/// * `window`    - The physical window.
/// * `editor`    - The session whose simulator file's world is shown.
/// * `component` - The component shown; one the world has not shows
///                 nothing chosen.
fn put_physical(window: &SimWindow, editor: &Editor, component: &str) {
    let world = editor
        .document()
        .simulator
        .as_ref()
        .map(|simulator| simulator.world.clone())
        .unwrap_or_default();
    let choices: Vec<slint::SharedString> =
        world.components.keys().map(|name| name.into()).collect();
    let chosen = world.components.get(component);
    window.set_editing("Physical components".into());
    window.set_about(
        "The simulator file's world: each component is a part of the \
         vehicle simulated alone, and a simulated device is joined to one \
         of its terminals by its connects. Every figure is written with its \
         unit. A component is placed from the physical list."
            .into(),
    );
    window.set_can_add(false);
    window.set_can_rename(true);
    window.set_choices(ModelRc::from(Rc::new(VecModel::from(choices))));
    window.set_chosen(chosen.map_or("", |_| component).into());
    let fields: Vec<&'static str> = chosen
        .and_then(|c| tcsprotocol::node::physical::settings_of(&c.kind))
        .map(|settings| settings.to_vec())
        .unwrap_or_default();
    let empty = BTreeMap::new();
    let kind = chosen.map_or("", |c| c.kind.as_str());
    window.set_fields(settings_shown(
        &fields,
        chosen.map_or(&empty, |c| &c.settings),
        &|name| about::component_setting(kind, name),
    ));
    // What the reader says of this component, or of the world it is in.
    let said: Vec<String> = world
        .problems()
        .into_iter()
        .filter(|(about, _)| about.as_deref().is_none_or(|a| a == component))
        .map(|(_, why)| why)
        .collect();
    window.set_trouble(
        editor
            .trouble()
            .map(str::to_string)
            .unwrap_or_else(|| said.join("\n"))
            .into(),
    );
    fit!(window);
}

/// The physical list: every type of physical component, under its family's
/// heading, in alphabetical order within it.
///
/// # Returns
///
/// The entries, each drawn as a component of that type is drawn on the
/// canvas, named after its type.
fn physical_palette() -> ModelRc<PaletteEntry> {
    let mut entries: Vec<PaletteEntry> = Vec::new();
    for (family, kinds) in PHYSICAL_FAMILIES {
        entries.push(PaletteEntry {
            heading: (*family).into(),
            node: view_of("", "", None, (0, 0), None, false, None),
            is_heading: true,
            sets: "".into(),
        });
        let mut kinds: Vec<&str> = kinds.to_vec();
        kinds.sort_unstable();
        for kind in kinds {
            let look = tcs_diagram::physical::node_look(
                &tcs_diagram::physical::Component {
                    name: kind,
                    kind,
                    faulty: false,
                    placed: None,
                    terminals: tcs_diagram::physical::of_type(kind),
                },
                (8, 2),
                tcs_diagram::physical::SIZE,
            );
            entries.push(PaletteEntry {
                heading: "".into(),
                node: node_view(look, false),
                is_heading: false,
                sets: "".into(),
            });
        }
    }
    ModelRc::from(Rc::new(VecModel::from(entries)))
}

/// The physical component types by family, as the physical list heads them:
/// every one of `tcsprotocol::node::physical::TYPES` once, which a test holds
/// it to.
const PHYSICAL_FAMILIES: &[(&str, &[&str])] = &[
    (
        "Thermal",
        &[
            "heater",
            "structure",
            "surface",
            "thermal_link",
            "thermal_mass",
        ],
    ),
    ("Power", &["battery", "bus", "load", "solar_array", "sun"]),
    ("Motion", &["body", "engine", "joystick_3_4", "lander"]),
    // Worked and watched by a person, in tcs-sim's Controls and displays
    // pane.
    (
        "Controls and displays",
        &[
            "bar_graph",
            "constant",
            "indicator_light",
            "selector_switch",
            "slider",
            "toggle_switch",
        ],
    ),
];

/// Where a link's line starts and finishes, and which way it points at each
/// end.
///
/// Each end at the terminal it is attached to, which is where the line has to
/// start and finish now that a link is drawn from a terminal: a line that left
/// the middle of a node's right edge while its arrow sat in the lower left
/// corner would be two statements about one link. See [`style::attachment`].
///
/// The direction comes with the point, and that is the other half of it. A
/// vehicleward link leaves a node's left side and arrives at the next one's
/// right side, so "out of the source, across, into the target" is no longer
/// always left to right -- see [`route::Ends`].
///
/// One function because two callers must agree: the canvas draws this, and the
/// test that no line runs through a node asks about the same geometry. Two
/// copies of it would be a test of a drawing nobody sees.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `link`     - The link.
/// * `home`     - The page drawn: `None` for the top.
/// * `dividers` - Where the panes are, which says where the page's edge is.
///
/// # Returns
///
/// The line's two ends, each with which way it points.
fn ends_of(
    document: &Document,
    link: &Link,
    home: &Home,
    dividers: Dividers,
) -> route::Ends {
    tcs_diagram::view::ends(
        &on_sheet(document, home, dividers),
        &line_on_sheet(link),
    )
}

/// Lists every node of the document as tcs-diagram draws it, each saying
/// whether it is on `home`'s page.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `home`     - The page drawn: `None` for the top of the configuration.
/// * `dividers` - Where the panes are, which says where a node outside a
///                subdiagram's page is drawn: at its edge.
///
/// # Returns
///
/// One entry per node, in the document's order, named as a line names it.
fn on_sheet<'a>(
    document: &'a Document,
    home: &Home,
    dividers: Dividers,
) -> Vec<tcs_diagram::view::OnSheet<'a>> {
    use tcs_diagram::view::{Drawn, OnSheet};
    document
        .nodes
        .iter()
        .map(|node| {
            // As a line names it: qualified by its page. See Document::node.
            let name = Qualified::of(&node.name, &node.home).absolute();
            let seen = document.seen_on(&node.home, home);
            let here = seen == Seen::Here;
            // A node inside a box on this page, however deep, is drawn at
            // the box, whose terminals are the subdiagram's edge.
            let boxed = match &seen {
                Seen::InBox(inside) => document.nodes.iter().find(|box_| {
                    &box_.name == inside && box_.node_type == "subdiagram"
                }),
                _ => None,
            };
            if let Some(box_) = boxed {
                return OnSheet {
                    name,
                    node_type: &box_.node_type,
                    function: None,
                    at: box_.at,
                    here: true,
                    drawn: Drawn::AtItsBox,
                };
            }
            // And a node outside this page is drawn at its own edge.
            let drawn = if seen == Seen::Outside {
                let (left, right) = inside_of(dividers);
                Drawn::AtTheEdge(left, right)
            } else {
                Drawn::Itself
            };
            OnSheet {
                name,
                node_type: &node.node_type,
                function: node.function(),
                at: node.at,
                here,
                drawn,
            }
        })
        .collect()
}

/// What the line from a subdiagram's edge to a node it exports is drawn
/// from, where no line joins the node there yet: see
/// [`unjoined_exports`].
const NOT_JOINED_OUTSIDE: &str = "not joined outside";

/// The lines a subdiagram's page draws from its edge to each node it exports
/// that no line from another file joins there yet.
///
/// Drawn so that the edge shows everything that may be joined at it: a node
/// shown at the edge with no line to it would look like a node that is not.
/// Each line runs between the node and [`NOT_JOINED_OUTSIDE`], which is
/// drawn at the edge, the way the stream at that terminal runs.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `home`     - The page drawn: none for the top page, which has no edge.
///
/// # Returns
///
/// The lines, as links.
fn unjoined_exports(document: &Document, home: &Home) -> Vec<Link> {
    let Some(exports) = document.exports_written(home) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for (terminal, nodes) in exports.each() {
        let Some((sink, _)) =
            tcsprotocol::graph::terminals::stream_of(terminal)
        else {
            continue;
        };
        for node in nodes {
            // On the page it is on, which may be a subdiagram's inside this
            // one: a file may export a node of one.
            let absolute = document.absolute_of(node).unwrap_or_else(|| {
                Qualified {
                    in_: home.clone(),
                    node: node.clone(),
                }
                .absolute()
            });
            let at = Drawing {
                node: absolute,
                terminal: terminal.to_string(),
                holding: None,
            };
            // Joined outside already: a line to a node outside this page,
            // at any depth.
            let crossing = attached(document, &at, sink).into_iter().any(|l| {
                let far = if sink { &l.from } else { &l.to };
                home.as_ref().is_some_and(|page| {
                    !document.is_inside(&Qualified::parse(far).in_, page)
                })
            });
            if crossing {
                continue;
            }
            let outside = tcsprotocol::graph::terminals::answers(terminal)
                .unwrap_or_default();
            lines.push(if sink {
                Link::joining(NOT_JOINED_OUTSIDE, Some(outside), &at.node, None)
            } else {
                Link::joining(
                    &at.node,
                    Some(terminal),
                    NOT_JOINED_OUTSIDE,
                    None,
                )
            });
        }
    }
    lines
}

/// Gives one of the document's links as tcs-diagram draws it.
///
/// # Arguments
///
/// * `link` - The link.
///
/// # Returns
///
/// The link's ends, origin, input and comment, borrowed from it.
fn line_on_sheet(link: &Link) -> tcs_diagram::view::LineOnSheet<'_> {
    tcs_diagram::view::LineOnSheet {
        from: &link.from,
        origin: link.origin.as_deref(),
        to: &link.to,
        input: link.input.as_deref(),
        comment: link.comment.as_deref(),
    }
}

/// Which input of `node` a new link should arrive at.
///
/// A node that names its inputs gets the first one nothing is bound to, so
/// drawing three links into a mean fills in0, in1 and in2 without anybody
/// typing them. A node that names none takes a link with no input at all.
/// Half a link gesture: the node a line was dragged from, and the terminal.
///
/// The terminal is what the gesture is about. A node has two of them per
/// stream and the one pressed says which stream the link carries and which way
/// -- so a gesture that remembered only the node would have thrown away the
/// thing it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Drawing {
    node: String,
    terminal: String,
    /// The link this gesture took hold of, where the terminal had one.
    ///
    /// A terminal with a link on it is a line somebody can pick up by its end:
    /// dragging it away takes that end off, and where it is let go of decides
    /// what happens to the link -- see [`dropped`]. A terminal with none is a
    /// line about to be drawn, and one with several is as well, because
    /// nothing says which of them was meant.
    ///
    /// Which is the common case for a data source, a source being allowed to
    /// reach several sinks: so a second line out of one is drawn from the
    /// *sink* end, the gesture working either way about.
    holding: Option<Link>,
}

/// One thing a line in hand can be made into at the node it was taken to, as
/// the menu there offers it.
///
/// What cannot be done is offered as well, greyed and saying why. A menu that
/// left out the input somebody was looking for would leave them wondering
/// whether they had the right node; one that says `in0 (fed by temp1)`
/// answers the question they were about to ask.
#[derive(Debug, Clone, PartialEq)]
struct Offer {
    /// What the menu says: what choosing it does, and where it cannot be
    /// chosen, why not.
    said: String,
    /// The edit choosing it makes, or `None` for one offered greyed.
    edit: Option<Edit>,
}

impl Offer {
    /// An offer of this edit, greyed where there is a reason it cannot be
    /// made.
    ///
    /// # Arguments
    ///
    /// * `said` - What choosing it does.
    /// * `why`  - Why it cannot be chosen, where it cannot.
    /// * `edit` - The edit it makes.
    ///
    /// # Returns
    ///
    /// The offer.
    fn of(said: String, why: Option<String>, edit: Edit) -> Offer {
        match why {
            Some(why) => Offer {
                said: format!("{said} ({why})"),
                edit: None,
            },
            None => Offer {
                said,
                edit: Some(edit),
            },
        }
    }
}

/// What a window a line can be drawn on is told about the line in hand.
///
/// The main window and a subdiagram's are two types with the same
/// properties, so the one way of putting a line down is said once, here.
trait Joins {
    /// Puts the line in hand down: no line, no menu, nothing said about it.
    fn put_down(&self);
}

macro_rules! joins {
    ($window:ty) => {
        impl Joins for $window {
            fn put_down(&self) {
                self.set_joining("".into());
                self.set_join_hint("".into());
                self.set_join_offers(ModelRc::default());
                self.set_drawing_route(Default::default());
            }
        }
    };
}
joins!(MainWindow);

/// Puts the line in hand down, in the window and in the gesture both.
///
/// # Arguments
///
/// * `window`  - The window the line was in hand in.
/// * `drawing` - Where the gesture keeps the end the line was taken from.
fn stop_joining<T>(window: &impl Joins, drawing: &RefCell<Option<T>>) {
    window.put_down();
    drawing.borrow_mut().take();
}

/// What the window says while a line is in hand: what to click next, and
/// how to put it down.
///
/// # Arguments
///
/// * `terminal` - The terminal the line was taken from.
/// * `held`     - Whether it was a line already there, picked up by its end.
///
/// # Returns
///
/// The words.
fn in_hand(terminal: &str, held: bool) -> String {
    let what = if held {
        format!(
            "The line at {terminal} is in hand: click a node to move it or \
             to draw another, or press Delete to take it out."
        )
    } else {
        format!("A line from {terminal} is in hand: click a node to join it.")
    };
    format!("{what} Escape, or a click on bare sheet, puts it down.")
}

/// The offers, as the menu shows them.
///
/// # Arguments
///
/// * `offers` - What can be made of the line at the node clicked.
///
/// # Returns
///
/// A row for each, greyed where it cannot be chosen.
fn offers_model(offers: &[Offer]) -> ModelRc<JoinOffer> {
    let rows: Vec<JoinOffer> = offers
        .iter()
        .map(|offer| JoinOffer {
            said: offer.said.clone().into(),
            open: offer.edit.is_some(),
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(rows)))
}

/// Lists what a line in hand can be made into at this node.
///
/// `from` is the terminal the line was taken from, and the link picked up
/// there if one was; `node` is the node clicked, which may be clicked
/// anywhere: which terminal the line reaches is a choice from this list, not
/// a small box to hit. Three kinds of offer, in this order:
///
/// a new line, from `from` to each terminal of the node it pairs with -- a
/// `world-out` with a `world-in` and a `moc-out` with a `moc-in`, which is
/// `tcsprotocol::graph::terminals::pairs_with`, the rule the checking holds
/// a written-out configuration to. A line may be drawn from either end, so
/// pressed on a sink this offers the node's source. Into a node that declares
/// its inputs, as a mean does, one for each input, because which input a
/// reading is, is the whole of what such a line says;
///
/// where a line was picked up, its pressed end moved to this node's terminal
/// of the same kind, the far end staying where it is: one edit, so one undo
/// puts it back;
///
/// and on the node it was picked up from, the line taken out, which is the
/// menu's way of removing one beside the Delete key.
///
/// Greyed rather than left out: anything from a node to itself, a line the
/// document has already, and a second line into an input something else feeds,
/// unless the node takes several -- the ground's: see
/// `tcsprotocol::graph::terminals::merges`. An editor that cannot make a
/// bad link is worth more than one that makes it and explains afterwards.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `from`     - The node and terminal the line was taken from, and the
///                line picked up there if one was.
/// * `node`     - The node clicked, as `node_under` names it.
///
/// # Returns
///
/// Each offer, in the order the menu shows them; none for a node with
/// nothing that suits the line, and for a node or type this build cannot
/// find.
fn offered(document: &Document, from: &Drawing, node: &str) -> Vec<Offer> {
    // A line from a subdiagram's own edge, on its page: the node clicked
    // shown or hidden there.
    if is_box(document, &from.node)
        && Qualified::parse(node).in_.as_deref() == Some(from.node.as_str())
    {
        let mut offers =
            edge_offers(document, &from.node, node, &from.terminal);
        offers.extend(outside_offers(
            document,
            &from.node,
            node,
            &from.terminal,
        ));
        return offers;
    }
    // A box at either end, on the top page: the nodes its file exports.
    if is_box(document, &from.node) || is_box(document, node) {
        return box_offers(document, from, node);
    }
    let Some((sink_pressed, _)) =
        tcsprotocol::graph::terminals::stream_of(&from.terminal)
    else {
        return Vec::new();
    };
    let Some(wanted) = tcsprotocol::graph::terminals::answers(&from.terminal)
    else {
        return Vec::new();
    };
    let Some(terminals) = document.node(node).and_then(|found| {
        style::terminals_for(&found.node_type, found.function())
    }) else {
        return Vec::new();
    };
    let mut offers = Vec::new();

    // A new line, between two nodes: a line from a node to itself is a loop
    // and not a link.
    if node != from.node {
        if sink_pressed {
            if terminals.sources.contains(&wanted) {
                let input = arriving_at(document, &from.node, &from.terminal);
                let link = Link::joining(
                    node,
                    Some(wanted),
                    &from.node,
                    input.as_deref(),
                );
                let why = repeated(document, &link, None).or_else(|| {
                    fed(
                        document,
                        &from.node,
                        input.as_deref(),
                        &from.terminal,
                        None,
                    )
                });
                offers.push(Offer::of(
                    format!("New line from {wanted}"),
                    why,
                    Edit::AddLink { link },
                ));
            }
        } else if terminals.sinks.contains(&wanted) {
            for (said, input) in inputs_at(document, node, wanted) {
                let link = Link::joining(
                    &from.node,
                    leaving_by(from).as_deref(),
                    node,
                    input.as_deref(),
                );
                let why = repeated(document, &link, None).or_else(|| {
                    fed(document, node, input.as_deref(), wanted, None)
                });
                offers.push(Offer::of(
                    format!("New line to {said}"),
                    why,
                    Edit::AddLink { link },
                ));
            }
        }
    }

    let Some(held) = &from.holding else {
        return offers;
    };
    // The end not in hand, which the end in hand is not moved onto: that
    // would be a line from a node to itself.
    let far = if sink_pressed { &held.from } else { &held.to };
    let pressed = from.terminal.as_str();
    if node != far {
        if sink_pressed && terminals.sinks.contains(&pressed) {
            for (said, input) in inputs_at(document, node, pressed) {
                let mut now = held.clone();
                now.to = node.to_string();
                now.input = input.clone();
                let why = if now.same_connection(held) {
                    Some("this line".to_string())
                } else {
                    repeated(document, &now, Some(held)).or_else(|| {
                        fed(
                            document,
                            node,
                            input.as_deref(),
                            pressed,
                            Some(held),
                        )
                    })
                };
                offers.push(Offer::of(
                    format!("Move the line's end to {said}"),
                    why,
                    Edit::MoveLink {
                        was: held.clone(),
                        now,
                    },
                ));
            }
        } else if !sink_pressed && terminals.sources.contains(&pressed) {
            let mut now = held.clone();
            now.from = node.to_string();
            now.origin = leaving_by(from);
            let why = if now.same_connection(held) {
                Some("this line".to_string())
            } else {
                repeated(document, &now, Some(held))
            };
            offers.push(Offer::of(
                format!("Move the line's start to {pressed}"),
                why,
                Edit::MoveLink {
                    was: held.clone(),
                    now,
                },
            ));
        }
    }
    if node == from.node {
        offers.push(Offer {
            said: "Remove this line".to_string(),
            edit: Some(Edit::RemoveLink { link: held.clone() }),
        });
    }
    offers
}

/// Lists the inputs a line may arrive at on this terminal of this node, each
/// as the menu names it and as the link records it.
///
/// A node that declares its inputs -- a mean's `in0`, `in1` -- has those at
/// its `world-in`, which is where a reading arrives and where a line to a
/// named input is drawn. Otherwise the terminal is the one input, recorded by
/// name where the type has more than one sink and so the file must say which,
/// and not otherwise: see [`arriving_at`].
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `node`     - The node's qualified name.
/// * `terminal` - The sink the line arrives at.
///
/// # Returns
///
/// Each input's name for the menu, and what the link records for it.
fn inputs_at(
    document: &Document,
    node: &str,
    terminal: &str,
) -> Vec<(String, Option<String>)> {
    let declared = (terminal == "world-in")
        .then(|| document.node(node)?.attributes.get("inputs"))
        .flatten();
    if let Some(inputs) = declared {
        return inputs
            .split(',')
            .map(str::trim)
            .filter(|input| !input.is_empty())
            .map(|input| (input.to_string(), Some(input.to_string())))
            .collect();
    }
    let named = must_name(document, node, true).then(|| terminal.to_string());
    vec![(terminal.to_string(), named)]
}

/// Says why a link cannot be made where the document has it already.
///
/// A second line on top of the first would be two deliveries of every datum.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `link`     - The link that would be made.
/// * `except`   - A link to leave out of the question: the one being moved,
///                which is about to stop being where it is.
///
/// # Returns
///
/// The reason, as the menu says it, or `None` where there is none.
fn repeated(
    document: &Document,
    link: &Link,
    except: Option<&Link>,
) -> Option<String> {
    document
        .links
        .iter()
        .filter(|theirs| {
            except.is_none_or(|held| !theirs.same_connection(held))
        })
        .any(|theirs| theirs.same_connection(link))
        .then(|| "joined already".to_string())
}

/// Says which node feeds an input already, where another line into it would
/// be one too many.
///
/// A sink is fed by one source: two would interleave two streams that
/// nothing downstream could tell apart. The ground's is the exception, and
/// takes as many as the configuration gives it: see
/// `tcsprotocol::graph::terminals::merges`.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `node`     - The node the line would arrive at.
/// * `input`    - What the line would record there: see [`inputs_at`].
/// * `terminal` - The sink it would arrive at.
/// * `except`   - A link to leave out of the question: the one being moved.
///
/// # Returns
///
/// The reason, naming the node that feeds it, or `None` where it is free.
fn fed(
    document: &Document,
    node: &str,
    input: Option<&str>,
    terminal: &str,
    except: Option<&Link>,
) -> Option<String> {
    let found = document.node(node)?;
    if tcsprotocol::graph::terminals::merges(&found.node_type) {
        return None;
    }
    // A declared input is told apart by its name, and a terminal by where the
    // drawing puts the lines arriving at it.
    let declared = input.filter(|input| {
        tcsprotocol::graph::terminals::stream_of(input).is_none()
    });
    document
        .links
        .iter()
        .filter(|theirs| {
            except.is_none_or(|held| !theirs.same_connection(held))
        })
        .filter(|theirs| theirs.to == node)
        .find(|theirs| match declared {
            Some(declared) => theirs.input.as_deref() == Some(declared),
            None => {
                style::terminal_for(
                    &found.node_type,
                    found.function(),
                    theirs.input.as_deref(),
                    true,
                ) == Some(terminal)
            }
        })
        .map(|theirs| format!("fed by {}", Qualified::parse(&theirs.from).node))
}

/// Finds which node is under this point, where one is.
///
/// For telling "let go of over a node" from "let go of over the canvas", which
/// are two different things: the first is a gesture that missed a terminal and
/// the second is one that meant to put the line down.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `home`     - The page looked at: `None` for the top.
/// * `(x, y)`   - The point, in the canvas's own coordinates; a node's edges
///                count as on it.
///
/// # Returns
///
/// The node's absolute name -- see `Document::node` -- or `None` over the
/// bare canvas.
fn node_under(
    document: &Document,
    home: &Home,
    (x, y): (f32, f32),
) -> Option<String> {
    document
        .nodes_in(home)
        .into_iter()
        .find(|node| {
            let (width, height) = size_of(&node.node_type);
            x >= node.at.0 as f32
                && x <= (node.at.0 + width as i32) as f32
                && y >= node.at.1 as f32
                && y <= (node.at.1 + height as i32) as f32
        })
        // Qualified by its page, as a line names it: a node of a
        // subdiagram's page is that page's, and its bare name could be
        // another node's on the top page.
        .map(|node| Qualified::of(&node.name, home).absolute())
}

/// Lists the links attached to this terminal of this node.
///
/// Both ends are asked: a line may be picked up by either of them.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `at`       - The node and terminal.
/// * `sink`     - Whether the terminal is one a line arrives at rather than
///                one it leaves by.
///
/// # Returns
///
/// Every link with that end at that terminal, in the document's order.
fn attached(document: &Document, at: &Drawing, sink: bool) -> Vec<Link> {
    document
        .links
        .iter()
        .filter(|link| {
            // The terminal this end of the link is at, asked of the node at
            // that end: none where the node is not there.
            let at_end = |name: &str, named: Option<&str>| {
                document.node(name).and_then(|node| {
                    style::terminal_for(
                        &node.node_type,
                        node.function(),
                        named,
                        sink,
                    )
                })
            };
            if sink {
                link.to == at.node
                    && at_end(&link.to, link.input.as_deref())
                        == Some(at.terminal.as_str())
            } else {
                link.from == at.node
                    && at_end(&link.from, link.origin.as_deref())
                        == Some(at.terminal.as_str())
            }
        })
        .cloned()
        .collect()
}

/// Finds where the line a gesture is drawing is anchored: the end that stays
/// put.
///
/// The terminal the gesture started at, where a line is being drawn from
/// nothing. The *far* end of the line, where one is being carried by its end:
/// that end is in somebody's hand and the other one is what it still hangs
/// from, so a line anchored at the pressed terminal would be drawn from the
/// end that is moving.
///
/// `None` for a node or a terminal this page does not draw, which is what a
/// gesture on another page looks like from here: no line, rather than a line
/// from a guess.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `home`     - The page the gesture is on: `None` for the top.
/// * `dividers` - Where the panes are, which says where the page's edge is.
/// * `from`     - The terminal the gesture started at, and the link it took
///                hold of if any.
///
/// # Returns
///
/// The anchoring point, in the canvas's own coordinates.
fn anchored(
    document: &Document,
    home: &Home,
    dividers: Dividers,
    from: &Drawing,
) -> Option<(f32, f32)> {
    if let Some(held) = &from.holding {
        let ends = ends_of(document, held, home, dividers);
        let (sink_pressed, _) =
            tcsprotocol::graph::terminals::stream_of(&from.terminal)?;
        // The end that is not the one in hand.
        return Some(if sink_pressed { ends.from } else { ends.to });
    }

    // Taken from the page's own edge, which is the subdiagram's box seen
    // from inside: see `tcs_diagram::style::edge_box`.
    if home.as_deref() == Some(from.node.as_str()) {
        let (at, _) =
            style::edge_attachment(&from.terminal, inside_f(dividers))?;
        return Some(at);
    }
    let node = document.node(&from.node)?;
    let (at, _) = style::attachment(&node.node_type, node.at, &from.terminal)?;
    Some(at)
}

/// Finds which of a subdiagram's edge terminals is under this point, where
/// one is.
///
/// # Arguments
///
/// * `home`     - The page: none for the top page, which has no edge.
/// * `dividers` - Where the panes are, which says where the edge is.
/// * `(x, y)`   - The point, in the working panes' own coordinates, which
///                are left of the Physical pane in the left margin.
///
/// # Returns
///
/// The terminal's name.
fn edge_under(
    home: &Home,
    dividers: Dividers,
    (x, y): (f32, f32),
) -> Option<&'static str> {
    home.as_ref()?;
    ["world-in", "world-out", "moc-in", "moc-out"]
        .into_iter()
        .find(|terminal| {
            let inside = inside_f(dividers);
            style::edge_box(terminal, inside).is_some_and(|(l, t, w, h)| {
                x >= l && x <= l + w && y >= t && y <= t + h
            })
        })
}

/// Whether this is a subdiagram's box: a node, on the page of the file that
/// includes it, that stands for that file.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `name`     - The node's name.
///
/// # Returns
///
/// `true` for a box.
fn is_box(document: &Document, name: &str) -> bool {
    document
        .node(name)
        .is_some_and(|node| node.node_type == "subdiagram")
}

/// Lists what can be made of a subdiagram's edge and one of its nodes, at
/// one terminal: the node shown outside there, or hidden again.
///
/// Hiding is offered greyed while a line from another file joins the node
/// there, saying which: hiding it would leave a line the checking refuses.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `home`     - The subdiagram.
/// * `node`     - The node, by its qualified name.
/// * `terminal` - The terminal.
///
/// # Returns
///
/// The one offer, or none for a node without that terminal.
fn edge_offers(
    document: &Document,
    home: &str,
    node: &str,
    terminal: &str,
) -> Vec<Offer> {
    let Some(found) = document.node(node) else {
        return Vec::new();
    };
    let has = style::terminals_for(&found.node_type, found.function())
        .is_some_and(|t| t.has(terminal));
    let Some((sink, _)) = tcsprotocol::graph::terminals::stream_of(terminal)
    else {
        return Vec::new();
    };
    if !has || found.home.as_deref() != Some(home) {
        return Vec::new();
    }
    let bare = Qualified::parse(node).node;
    let exported = document
        .exports
        .get(home)
        .is_some_and(|exports| exports.exports(&bare, terminal));
    let edit = Edit::SetExport {
        home: home.to_string(),
        terminal: terminal.to_string(),
        node: bare.clone(),
        exported: !exported,
    };
    if !exported {
        return vec![Offer {
            said: format!("Show {bare}'s {terminal} outside"),
            edit: Some(edit),
        }];
    }
    let at = Drawing {
        node: node.to_string(),
        terminal: terminal.to_string(),
        holding: None,
    };
    let crossing = attached(document, &at, sink).into_iter().find(|l| {
        let far = if sink { &l.from } else { &l.to };
        Qualified::parse(far).in_.as_deref() != Some(home)
    });
    let why = crossing.map(|l| {
        let far = if sink { &l.from } else { &l.to };
        format!(
            "a line from outside joins it: {}",
            Qualified::parse(far).node
        )
    });
    vec![Offer::of(
        format!("Hide {bare}'s {terminal} from outside"),
        why,
        edit,
    )]
}

/// Lists the lines a node of a subdiagram can be joined by to each node
/// outside it, at one terminal of its page's edge: what a gateway's data and
/// the MOC's commands reach it by, drawn from inside.
///
/// Each node outside the subdiagram, at any depth, that has the terminal
/// answering this one, and that the files around it let be joined there: a
/// node of the top file always, and one inside other subdiagrams where each
/// of them the line would enter exports it at that terminal. Each line is
/// offered as [`offered`] offers a line between two nodes, greyed where it
/// cannot be made. Where the node is not shown outside at this terminal yet,
/// at this subdiagram's edge or at the edge of any subdiagram around it the
/// line leaves, choosing the line shows it there as well, in the same edit,
/// so one undo takes it all back: a line crossing an edge at a node that is
/// not shown there is one the checking refuses.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `home`     - The subdiagram.
/// * `node`     - Its node, by its qualified name.
/// * `terminal` - The node's terminal, which is the edge's terminal of the
///                same name.
///
/// # Returns
///
/// Each offer, named by the node outside.
fn outside_offers(
    document: &Document,
    home: &str,
    node: &str,
    terminal: &str,
) -> Vec<Offer> {
    let Some(found) = document.node(node) else {
        return Vec::new();
    };
    if found.home.as_deref() != Some(home) {
        return Vec::new();
    }
    let Some(wanted) = tcsprotocol::graph::terminals::answers(terminal) else {
        return Vec::new();
    };
    let bare = Qualified::parse(node).node;
    let exported = |at: &str, name: &str, terminal: &str| {
        document
            .exports
            .get(at)
            .is_some_and(|exports| exports.exports(name, terminal))
    };
    let near = document.subdiagrams_around(&Some(home.to_string()));
    let from = Drawing {
        node: node.to_string(),
        terminal: terminal.to_string(),
        holding: None,
    };

    let mut offers = Vec::new();
    for outside in &document.nodes {
        if outside.node_type == "subdiagram"
            || document.is_inside(&outside.home, home)
        {
            continue;
        }
        let far_around = document.subdiagrams_around(&outside.home);
        // A node inside other subdiagrams is joined only where every one the
        // line would enter to reach it shows it.
        let shown = far_around
            .iter()
            .filter(|name| !near.contains(name))
            .all(|name| exported(name, &outside.name, wanted));
        if !shown {
            continue;
        }
        // And this node shown at every edge the line leaves by on its way
        // out, where it is not yet.
        let showing: Vec<Edit> = near
            .iter()
            .filter(|name| !far_around.contains(name))
            .filter(|name| !exported(name, &bare, terminal))
            .map(|name| Edit::SetExport {
                home: name.clone(),
                terminal: terminal.to_string(),
                node: bare.clone(),
                exported: true,
            })
            .collect();
        let far = Qualified::of(&outside.name, &outside.home).absolute();
        for offer in offered(document, &from, &far) {
            let edit = offer.edit.map(|edit| {
                if showing.is_empty() {
                    edit
                } else {
                    Edit::Group {
                        edits: showing
                            .iter()
                            .cloned()
                            .chain(std::iter::once(edit))
                            .collect(),
                    }
                }
            });
            // Said with the node outside named, as the line it makes reads.
            let name = &outside.name;
            let said = match (
                offer.said.strip_prefix("New line to "),
                offer.said.strip_prefix("New line from "),
            ) {
                (Some(rest), _) => format!("New line to {name}'s {rest}"),
                (_, Some(rest)) => format!("New line from {name}'s {rest}"),
                _ => format!("{name}: {}", offer.said),
            };
            offers.push(Offer { said, edit });
        }
    }
    offers
}

/// The nodes a line may reach at one terminal of a node of the top page:
/// the node itself, or for a subdiagram's box, each node its file exports
/// there, each by its qualified name and what a menu calls it.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `node`     - The node.
/// * `terminal` - The terminal.
///
/// # Returns
///
/// Each node, and its name for the menu: empty for the node itself.
fn reached_at(
    document: &Document,
    node: &str,
    terminal: &str,
) -> Vec<(String, String)> {
    if !is_box(document, node) {
        return vec![(node.to_string(), String::new())];
    }
    document
        .exports_written(&Some(node.to_string()))
        .map(|exports| {
            exports
                .each()
                .iter()
                .filter(|(at, _)| *at == terminal)
                .flat_map(|(_, nodes)| nodes.iter())
                .map(|inner| {
                    // On the page it is on, which may be a subdiagram's
                    // inside this one: a file may export a node of one.
                    let absolute =
                        document.absolute_of(inner).unwrap_or_else(|| {
                            Qualified {
                                in_: Some(node.to_string()),
                                node: inner.clone(),
                            }
                            .absolute()
                        });
                    (absolute, inner.clone())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Lists the new lines a line in hand can be made into where one end or the
/// other is a subdiagram's box, on the top page: a line to or from each node
/// the box's file exports at the terminal it reaches.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `from`     - The terminal the line was taken from: of a node, or of a
///                box.
/// * `node`     - The node clicked: a node, or a box.
///
/// # Returns
///
/// Each offer, greyed where it cannot be made, as `offered` greys them.
fn box_offers(document: &Document, from: &Drawing, node: &str) -> Vec<Offer> {
    let Some((sink_pressed, _)) =
        tcsprotocol::graph::terminals::stream_of(&from.terminal)
    else {
        return Vec::new();
    };
    let Some(wanted) = tcsprotocol::graph::terminals::answers(&from.terminal)
    else {
        return Vec::new();
    };
    if node == from.node {
        return Vec::new();
    }
    let has = |name: &str, terminal: &str| {
        is_box(document, name)
            || document.node(name).is_some_and(|found| {
                style::terminals_for(&found.node_type, found.function())
                    .is_some_and(|t| t.has(terminal))
            })
    };
    if !has(node, wanted) {
        return Vec::new();
    }
    // The leaving end and the arriving end, each a node and its terminal.
    let ((source, leaves), (sink, arrives)) = if sink_pressed {
        ((node, wanted), (from.node.as_str(), from.terminal.as_str()))
    } else {
        ((from.node.as_str(), from.terminal.as_str()), (node, wanted))
    };
    let mut offers = Vec::new();
    for (leaving, leaving_said) in reached_at(document, source, leaves) {
        for (arriving, arriving_said) in reached_at(document, sink, arrives) {
            for (input_said, input) in inputs_at(document, &arriving, arrives) {
                let link = Link::joining(
                    &leaving,
                    Some(leaves),
                    &arriving,
                    input.as_deref(),
                );
                let why = repeated(document, &link, None).or_else(|| {
                    fed(document, &arriving, input.as_deref(), arrives, None)
                });
                // Named by what is behind each box, and by the input where it
                // is one a node declares.
                let to = match (arriving_said.is_empty(), &input) {
                    (false, Some(input))
                        if tcsprotocol::graph::terminals::stream_of(input)
                            .is_none() =>
                    {
                        format!("{arriving_said}.{input}")
                    }
                    (false, _) => arriving_said.clone(),
                    (true, _) => input_said,
                };
                let said = if leaving_said.is_empty() {
                    format!("New line to {to}")
                } else {
                    format!("New line from {leaving_said} to {to}")
                };
                offers.push(Offer::of(said, why, Edit::AddLink { link }));
            }
        }
    }
    offers
}

/// Decides what to record about the end a line arrives at.
///
/// Three answers, and the order is the order of authority:
///
/// a computation that declares its inputs gets the next free one. That is
/// what a mean is: `in0`, `in1`, `in2`, filled as the lines are drawn, and
/// the terminal the line was dropped on is not what distinguishes them;
///
/// a type with more than one data sink gets the terminal, because the file
/// has to say which -- the `null` node and nothing else today;
///
/// and everything else gets nothing, because there is nothing to say: a
/// device has one way in, and the schema reads an unnamed end as that one.
/// Which is also what keeps the editor from writing a terminal into every
/// link of every file it saves.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `node`     - The qualified name of the node the line arrives at.
/// * `terminal` - The terminal it was dropped on.
///
/// # Returns
///
/// The input to record, or `None` to record nothing.
fn arriving_at(
    document: &Document,
    node: &str,
    terminal: &str,
) -> Option<String> {
    // Declared inputs are a reading's, at `world-in`: see [`inputs_at`].
    if terminal == "world-in" {
        if let Some(input) = free_input(document, node) {
            return Some(input);
        }
    }
    must_name(document, node, true).then(|| terminal.to_string())
}

/// And about the end it leaves by, which is always the terminal pressed.
///
/// Always, because a link *is* an attribute of the node it leaves, named after
/// that terminal: `world-out: k_1` is where the link is written, so there is
/// no such thing as a link whose source terminal the file does not say.
fn leaving_by(from: &Drawing) -> Option<String> {
    Some(from.terminal.clone())
}

/// Tells whether a link at this end of this node has to name its terminal.
///
/// The type's own answer -- see [`NodeType::must_name`] -- and `false` for a
/// node that is not there or a type this build does not know: a name written
/// on a type nothing can describe would be a guess recorded in a file.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `node`     - The node's qualified name.
/// * `sink`     - Whether the end is the one a link arrives at.
///
/// # Returns
///
/// `true` if the terminal must be named.
fn must_name(document: &Document, node: &str, sink: bool) -> bool {
    document
        .node(node)
        .and_then(|node| {
            NodeType::ALL
                .iter()
                .find(|t| t.spelling() == node.node_type)
        })
        .is_some_and(|t| t.must_name(sink))
}

/// Whether this node is a computation that declares its inputs.
///
/// Which is the one kind of destination whose arriving end is named by
/// something that is not a terminal: a mean's `in0`. See `arriving_at`.
#[cfg(test)]
fn declares_inputs(document: &Document, node: &str) -> bool {
    document
        .node(node)
        .is_some_and(|node| node.attributes.contains_key("inputs"))
}

/// Finds the first of a node's declared inputs that no link arrives at yet.
///
/// # Arguments
///
/// * `document` - The configuration.
/// * `node`     - The node's qualified name.
///
/// # Returns
///
/// The input's name, from the comma-separated list in the node's `inputs`
/// attribute, or `None` for a node with no such attribute, or none free.
fn free_input(document: &Document, node: &str) -> Option<String> {
    let inputs = document.node(node)?.attributes.get("inputs")?.clone();
    let taken: Vec<&str> = document
        .links
        .iter()
        .filter(|l| l.to == node)
        .filter_map(|l| l.input.as_deref())
        .collect();
    inputs
        .split(',')
        .map(|i| i.trim())
        .find(|i| !i.is_empty() && !taken.contains(i))
        .map(|i| i.to_string())
}

/// Puts the ground station into a configuration that has nothing in it.
///
/// Every graph has one: a vehicle whose telemetry reaches nobody is a vehicle
/// nobody is operating, so the ground link is the one node a configuration
/// cannot be without. Placing it is work the editor can do rather than work it
/// can wait for, and a canvas that opens with the thing everything else
/// connects to is a canvas that says where to start.
///
/// Through the journal like any other edit, so it can be undone by somebody
/// who is drawing a page of a bigger configuration and does not want a second
/// ground station on it.
///
/// Only for a configuration that is genuinely new. A document with nodes in it
/// has its own, and one with a history behind it is a session being recovered:
/// an empty one there means somebody deleted what was in it. A file that could
/// not be read is never opened at all: see `Editor::open`.
///
/// # Arguments
///
/// * `editor` - The session just opened.
fn seed(editor: &mut Editor) {
    let fresh = editor.document().nodes.is_empty()
        && editor.undo_depth() == 0
        && editor.journal().redoable() == 0;
    if !fresh {
        return;
    }

    // What tcspecial is configured with, which every configuration must say.
    //
    // The attributes and no values: a new configuration is given the questions
    // and answers none of them. It was given three -- a protocol, a beacon
    // interval, a segment size -- on the grounds that they are the same on
    // every vehicle until somebody has a reason, and that is the argument the
    // schema itself refuses: a configuration that was silently given an answer
    // looks as answered as one somebody thought about. So the fields are there
    // to be filled, empty, and marked until they are.
    //
    // One group with the ground link below, so that the new configuration is
    // one Undo deep rather than one per parameter: what was seeded was one
    // thing, and nobody asked for it a field at a time.
    let mut edits = Vec::new();
    for (attribute, _) in tcsprotocol::graph::parameters::ATTRIBUTES {
        // Empty, with one exception the schema itself names: the beacon's
        // interval has an answer that is right until somebody has a reason,
        // where a socket has none. See `parameters::default_of`.
        let now = tcsprotocol::graph::parameters::default_of(attribute)
            .unwrap_or_default()
            .to_string();
        edits.push(Edit::SetTcspecial {
            attribute: (*attribute).to_string(),
            was: None,
            now: Some(now),
        });
    }

    // Two edits, as placing one by hand is: a node exists, and then it is
    // somewhere. And named as one placed by hand is -- `gateway-1`, from
    // `fresh_name` -- because a name the editor chose should look the same
    // whichever of its hands chose it. First in the group, so that the
    // group is described by it: see `Edit::describe`.
    let name = fresh_name(editor.document(), "gateway", &None);
    let placed = [
        Edit::AddNode {
            name: name.clone(),
            node_type: "gateway_radio".to_string(),
            home: None,
        },
        Edit::MoveNode {
            node: name,
            was: (0, 0),
            now: GATEWAY_PLACE,
        },
    ];
    edits.splice(0..0, placed);
    editor.edit(Edit::Group { edits });
}

/// Makes up a name no node in the document has yet.
///
/// The type's own spelling, a hyphen, and the first number that is free: a
/// person who places three i2c nodes gets i2c-1, i2c-2 and i2c-3 and renames
/// them, rather than being made to name each one before it can exist.
///
/// Numbered from the first one rather than from the second. The first used to
/// be the bare type -- i2c, then i2c-2 -- which reads as two kinds of name for
/// one kind of thing: a person with one of each ends up with a diagram of
/// types rather than of nodes, and the moment a second one is placed the first
/// one's name is the odd one out. A number on every one of them also says
/// plainly that the name is the editor's suggestion and not a description.
///
/// # Arguments
///
/// * `document`  - The configuration.
/// * `node_type` - The new node's type, as spelled in a file.
/// * `home`      - The group the node goes in: `None` for the top.
///
/// # Returns
///
/// The name, unqualified.
fn fresh_name(document: &Document, node_type: &str, home: &Home) -> String {
    let taken = |name: &str| {
        document
            .node(&Qualified::of(name, home).absolute())
            .is_some()
    };
    (1..)
        .map(|n| format!("{node_type}-{n}"))
        .find(|name| !taken(name))
        .expect("a free name exists")
}

/// How often a group reads until somebody says otherwise.
///
/// A second: slow enough for anything, fast enough to be obviously a value
/// somebody should look at rather than a default that happens to work.
const FIRST_INTERVAL: &str = "1 s";

/// Makes up a name no group in the document has yet.
///
/// The word itself, numbered if that is taken, as a node's fresh name is: a
/// person who makes two groups gets `group` and `group-2` and renames them,
/// rather than being made to name one before it can exist.
///
/// # Arguments
///
/// * `document` - The configuration.
///
/// # Returns
///
/// `group`, or `group-` and the first number from 2 that is free.
fn fresh_group(document: &Document) -> String {
    if !document.groups.contains_key("group") {
        return "group".to_string();
    }
    (2..)
        .map(|n| format!("group-{n}"))
        .find(|name| !document.groups.contains_key(name))
        .expect("a free name exists")
}

/// Finds where the next node placed should go.
///
/// Counted within the home being edited and within the pane it is going into,
/// so a subdiagram's first node lands where the top diagram's first one does
/// rather than wherever the whole document's count happens to have reached --
/// and a device placed after three computations lands at the top of its own
/// pane rather than three steps down a pane it was never in.
///
/// # Arguments
///
/// * `document`  - The configuration.
/// * `home`      - The group the node goes in: `None` for the top.
/// * `node_type` - The new node's type, which decides its pane and size.
/// * `dividers`  - Where the working pane's dividers are.
/// * `visible`   - The part of the sheet in view: see `pane::place_in`.
///
/// # Returns
///
/// The node's upper left corner, on the grid.
fn next_place(
    document: &Document,
    home: &Home,
    node_type: &str,
    dividers: Dividers,
    visible: (i32, i32),
) -> (i32, i32) {
    // Every box already on this page, whichever pane it is in: a node drawn
    // over another is unreadable wherever the two came from.
    let taken: Vec<(i32, i32, u32, u32)> = document
        .nodes_in(home)
        .iter()
        .map(|node| {
            let (width, height) = size_of(&node.node_type);
            (node.at.0, node.at.1, width, height)
        })
        .collect();

    snap(pane::place_in(&taken, node_type, dividers, visible))
}

/// Adds a node from a list's entry, on a page, at a place.
///
/// What clicking an entry and carrying one out to the sheet both do, once:
/// the two differ only in where the node goes.
///
/// # Arguments
///
/// * `editor`    - The one editor every window edits.
/// * `home`      - The page the node goes on: `None` for the top.
/// * `called`    - What the entry is called, which names the node.
/// * `node_type` - The node's type, as spelled in a file.
/// * `sets`      - What the entry answers for it, as `name=value` pairs.
/// * `at`        - Where its upper left corner goes, in the working panes'
///                 coordinates, already on the grid and in its pane.
fn add_node(
    editor: &Rc<RefCell<Editor>>,
    home: &Home,
    called: &str,
    node_type: &str,
    sets: &str,
    at: (i32, i32),
) {
    let mut editor = editor.borrow_mut();
    // Named after what was pressed rather than after the type: a described
    // node is "mean" and not "compute-3", which is what a reader of the
    // configuration will be looking for.
    let name = fresh_name(editor.document(), called, home);
    // A node exists, and then it is somewhere: two edits, recorded as one
    // group so that one Undo takes the node away and one Redo puts it back
    // where it was placed. A drag afterwards is a move of its own, so
    // undoing that still leaves the node.
    let mut edits = vec![Edit::AddNode {
        name: name.clone(),
        node_type: node_type.to_string(),
        home: home.clone(),
    }];
    // What the description answers for it, before it is placed: a compute
    // node from the `mean` entry is a mean from the moment it exists, so the
    // panel asks for a mean's attributes and the checking holds it to a
    // mean's rules.
    for (attribute, value) in stated(sets) {
        edits.push(Edit::SetAttribute {
            node: Qualified::of(&name, home).absolute(),
            attribute,
            was: None,
            now: Some(value),
        });
    }
    edits.push(Edit::MoveNode {
        node: Qualified::of(&name, home).absolute(),
        was: (0, 0),
        now: at,
    });
    editor.edit(Edit::Group { edits });
}

/// The nearest point on the grid.
///
/// A node's upper left corner sits on the millimetre grid, in steps of five
/// millimetres so that its terminals are on lines five millimetres apart --
/// see `pane::PX_PER_MM` and `pane::NODE_STEP_MM`. Three things come of it
/// and none is merely decorative: a diagram stops looking approximate, nodes
/// line up without anybody nudging them, and the positions written to the
/// file are points a person can name, so a file edited by hand and a file
/// written by the editor differ in what was meant rather than in a pixel.
fn snap((x, y): (i32, i32)) -> (i32, i32) {
    (pane::on_node_grid(x), pane::on_node_grid(y))
}

/// Builds the palette for one side of the canvas: one of every node type
/// there, under its family's heading.
///
/// Built from the same table the canvas uses, so a shape in the list is the
/// shape on the canvas rather than a picture of one that may drift away from
/// it. Grouped because the families *are* the shape grammar -- square is
/// hardware, rounded is software aboard, a rounded end is an end of the graph
/// -- and a flat list of fifteen shapes hides the pattern that would make
/// them learnable.
///
/// Three lists rather than one, because there are three working panes and a
/// shape's pane follows from the list it came from. A single list would leave
/// the rule to be found out by placing something and watching where it went.
///
/// # Arguments
///
/// * `pane`      - The working pane whose types are listed.
/// * `described` - The description tree's entries, each offered in place of
///                 the bare type it describes.
///
/// # Returns
///
/// The entries, each family's in alphabetical order under its heading.
fn palette_of(
    pane: Pane,
    described: &[nodes::Described],
) -> ModelRc<PaletteEntry> {
    let mut entries: Vec<PaletteEntry> = Vec::new();
    let mut family = "";

    for t in NodeType::ALL
        .iter()
        .copied()
        .filter(|t| pane_of(t.spelling()) == pane)
    {
        // What the description tree says about this type, where it says
        // anything. A type the tree describes is offered as its descriptions
        // and not as itself: `compute` is one node type, and the tree turns it
        // into `mean`, `thermostat`, `to_kelvin` and `process` -- four things
        // to place, each a compute node with its function already answered. A
        // bare `compute` would be a fifth entry that is refused until somebody
        // types the function in by hand.
        //
        // And a type the tree says nothing about is offered as itself, which
        // is what every type was before there was a tree and what they all are
        // again if the tree cannot be found.
        let theirs: Vec<&nodes::Described> = described
            .iter()
            .filter(|one| one.node_type == t.spelling())
            .collect();

        if t.family() != family {
            family = t.family();
            entries.push(PaletteEntry {
                heading: family.into(),
                node: view_of("", "", None, (0, 0), None, false, None),
                is_heading: true,
                sets: "".into(),
            });
        }

        if theirs.is_empty() {
            entries.push(PaletteEntry {
                heading: "".into(),
                node: view_of(
                    t.spelling(),
                    t.spelling(),
                    None,
                    (8, 2),
                    None,
                    false,
                    None,
                ),
                is_heading: false,
                sets: "".into(),
            });
            continue;
        }
        for one in theirs {
            entries.push(PaletteEntry {
                heading: "".into(),
                node: view_of(
                    &one.node,
                    t.spelling(),
                    one.sets.get("function").map(String::as_str),
                    (8, 2),
                    None,
                    false,
                    None,
                ),
                is_heading: false,
                sets: written(&one.sets).into(),
            });
        }
    }

    alphabetical(&mut entries);
    ModelRc::from(Rc::new(VecModel::from(entries)))
}

/// Puts each heading's entries in alphabetical order.
///
/// Within a heading and not across the panel, because a heading is a statement
/// about the entries under it -- "Sensors/actuators", "Ends of the graph" --
/// and a list sorted past its headings would file a device under whichever
/// heading its first letter landed in.
///
/// Alphabetical because a palette is a thing people look *in*, not a thing
/// they read: the order it had was the order the table happens to declare the
/// types in, which is no order at all to somebody hunting for `rpmsg`. The
/// headings themselves keep the order they are declared in, which is the one
/// place the table's own order says something -- devices before the things
/// that are driven, and the ends of the graph last.
///
/// # Arguments
///
/// * `entries` - The palette, sorted in place, ignoring case.
fn alphabetical(entries: &mut [PaletteEntry]) {
    let mut at = 0;
    while at < entries.len() {
        if entries[at].is_heading {
            at += 1;
            continue;
        }
        let from = at;
        while at < entries.len() && !entries[at].is_heading {
            at += 1;
        }
        entries[from..at].sort_by(|one, two| {
            one.node
                .name
                .to_lowercase()
                .cmp(&two.node.name.to_lowercase())
        });
    }
}

/// Gives every description the editor found, read once.
///
/// Once because the tree is data on the disk and the same for every window:
/// re-reading it per window would mean two windows of one session could offer
/// different things. What is wrong with the tree goes to the error output, as a
/// preferences file that cannot be read does -- an editor that refused to start
/// because one description has a typo in it would be an editor a typo turns
/// off.
///
/// # Returns
///
/// The descriptions, kept for as long as the program runs.
fn descriptions() -> &'static [nodes::Described] {
    static FOUND: std::sync::OnceLock<Vec<nodes::Described>> =
        std::sync::OnceLock::new();
    FOUND.get_or_init(|| {
        // A loop in the tree is the one thing about it that stops the
        // editor: what it would offer from a tree read round and round is
        // not the tree anyone wrote.
        let (described, trouble) = nodes::described().unwrap_or_else(|why| {
            eprintln!("tcs-cfge: {why}");
            std::process::exit(1)
        });
        for said in trouble {
            eprintln!("tcs-cfge: {said}");
        }
        described
    })
}

/// Writes what a palette entry fills in as the one string a callback can
/// carry.
///
/// `name=value`, several of them separated by semicolons. Neither character
/// can appear in an attribute's name, and a value that held one would be a
/// value this could not carry -- so the pairs are the ones a *description*
/// states, which are the ones that pick a variant of a type: a function's
/// name, not a path or a program's arguments.
///
/// # Arguments
///
/// * `sets` - The attributes the entry fills in, by name.
///
/// # Returns
///
/// The pairs, in name order.
fn written(sets: &BTreeMap<String, String>) -> String {
    sets.iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<String>>()
        .join(";")
}

/// Reads back what [`written`] wrote: what a placed node is given.
///
/// # Arguments
///
/// * `sets` - The `name=value` pairs, separated by semicolons.
///
/// # Returns
///
/// Each pair, trimmed, in the order given; a piece with no `=` is dropped.
fn stated(sets: &str) -> Vec<(String, String)> {
    sets.split(';')
        .filter(|pair| !pair.trim().is_empty())
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| {
            (name.trim().to_string(), value.trim().to_string())
        })
        .collect()
}

/// Draws a node of this type as the window wants it.
///
/// The look is tcs-diagram's, which tcspecial's visual window draws from
/// too; this adds what only the editor has, which is whether it is selected.
///
/// # Arguments
///
/// * `name`      - The node's name, as drawn.
/// * `node_type` - Its type, as spelled in a file.
/// * `function`  - Its `function`, where it states one: a compute node's
///                 type line names it. See tcs_diagram::view::type_line.
/// * `at`        - Its upper left corner.
/// * `fault`     - What is wrong with it, if anything; only whether there is
///                 something is drawn.
/// * `selected`  - Whether it is drawn as chosen.
/// * `summary`   - What a closed subdiagram holds, and nothing for any other
///                 type.
///
/// # Returns
///
/// The node's look.
fn view_of(
    name: &str,
    node_type: &str,
    function: Option<&str>,
    at: (i32, i32),
    fault: Option<String>,
    selected: bool,
    // What a closed subdiagram holds, and nothing for any other type: see
    // `NodeView::summary`. A node's own comment is in its window.
    summary: Option<&str>,
) -> NodeView {
    node_view(
        tcs_diagram::view::node_look(
            name,
            node_type,
            function,
            at,
            fault.is_some(),
            summary,
        ),
        selected,
    )
}

/// Turns a node's look into what this window's markup takes.
///
/// # Arguments
///
/// * `look`     - The look tcs-diagram gives the node.
/// * `selected` - Whether it is drawn as chosen.
///
/// # Returns
///
/// The look, as the markup's `NodeView`.
fn node_view(look: tcs_diagram::view::NodeLook, selected: bool) -> NodeView {
    let terminal = |look: tcs_diagram::view::TerminalLook| TerminalView {
        shown: look.shown,
        x: look.x,
        y: look.y,
        rightward: look.rightward,
        // Marked after the drawing, from what tcs-verify warned of: see
        // `Views::mark_unlinked`.
        unlinked: false,
    };
    NodeView {
        name: look.name.into(),
        node_type: look.node_type.into(),
        type_line: look.type_line.into(),
        x: look.x,
        y: look.y,
        width: look.width,
        height: look.height,
        outline: look.outline.into(),
        shape: look.shape.into(),
        edge: look.edge.into(),
        inner: look.inner.into(),
        border: look.border,
        face: look.face.into(),
        label_size: look.label_size,
        label_weight: look.label_weight,
        label_italic: look.label_italic,
        tint: colour(&look.tint),
        mark: colour(look.mark),
        faulty: look.faulty,
        selected,
        summary: look.summary.into(),
        openable: look.openable,
        moc_in: terminal(look.moc_in),
        moc_out: terminal(look.moc_out),
        world_in: terminal(look.world_in),
        world_out: terminal(look.world_out),
        terminal_column: look.terminal_column,
        inset: look.inset,
        terminal_row: look.terminal_row,
        type_left: look.type_band.0,
        type_right: look.type_band.1,
        type_size: tcs_diagram::style::TYPE_SIZE as f32,
    }
}

/// Turns a line's look into what this window's markup takes.
///
/// Not lit: here a line is lit only when it is chosen from the errors
/// button, which `views_of` says. See tcspecial's visual window, which lights
/// a line while data crosses it.
///
/// # Arguments
///
/// * `look` - The look tcs-diagram gives the line.
///
/// # Returns
///
/// The look, as the markup's `LinkView`.
fn link_view(look: tcs_diagram::view::LinkLook) -> LinkView {
    LinkView {
        // Lighter than the line as it is shown, which in the dark theme is
        // the dark palette's.
        glow: colour(&look::lighter(&look::shown(scheme(), &look.ink))),
        ink: colour(&look.ink),
        lit: false,
        route: look.route.into(),
        head: look.head.into(),
        marker: look.marker.into(),
        label_x: look.label_x,
        label_y: look.label_y,
        wide: look.wide,
        label: look.label.into(),
        comment: look.comment.into(),
        tip: look.tip.into(),
    }
}

/// Which line a point is on: the nearest within a few pixels of its edge,
/// so a line is as easy to hit as it is wide. The one rule for a click on a
/// line and for a pointer resting on one, so the line a tip is about is the
/// line a click there would select.
///
/// # Arguments
///
/// * `links` - The lines, as the markup draws them.
/// * `rows`  - How many of them, from the first, may be found.
/// * `at`    - The point, in the lines' own coordinates.
///
/// # Returns
///
/// The line's place in `links`, or `None` for no line near enough.
fn line_under(
    links: &impl Model<Data = LinkView>,
    rows: usize,
    at: (f32, f32),
) -> Option<usize> {
    /// How far outside a line's edge a point is still on it.
    const SLACK: f32 = 4.0;
    (0..links.row_count().min(rows))
        .filter_map(|row| {
            let line = links.row_data(row)?;
            let away = route::distance_to(&line.route, at)?;
            let reach = tcs_diagram::view::line_width(line.wide) / 2.0 + SLACK;
            (away <= reach).then_some((row, away))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(row, _)| row)
}

/// What a pointer resting on the sheet is told: the tip of the line under
/// it, found as a click finds a line. Every line of the page, the edge's as
/// well, a line to a node on another page being one somebody may well ask
/// about; and the physical lines, which are drawn under them.
///
/// # Arguments
///
/// * `window` - The window, whose lines are asked.
/// * `at`     - The point, in the working panes' coordinates.
/// * `page_x` - The point's x across the whole sheet, for physical lines.
///
/// # Returns
///
/// The line's tip, or nothing for no line there.
fn tip_at(
    window: &MainWindow,
    at: (f32, f32),
    page_x: f32,
) -> slint::SharedString {
    let tip = |links: ModelRc<LinkView>, at| {
        line_under(&links, links.row_count(), at)
            .and_then(|row| links.row_data(row))
            .map(|line| line.tip)
    };
    tip(window.get_links(), at)
        .or_else(|| tip(window.get_physical_links(), (page_x, at.1)))
        .unwrap_or_default()
}

/// Where on the sheet the drawing is, every node and component of it, or
/// only what is selected: what the View menu zooms to.
///
/// # Arguments
///
/// * `window`    - The window, whose nodes, lines and selection are asked.
/// * `selection` - Whether only the selected node, line or component.
///
/// # Returns
///
/// The smallest box round them, in the whole sheet's coordinates, the
/// working panes' shifted past the margin and the Physical pane as the markup
/// draws them; a width of nought for nothing.
fn extent_of(window: &MainWindow, selection: bool) -> Extent {
    let left = window.get_physical_width() + window.get_edge_width();
    let node_box = |node: &NodeView, shift: f32| {
        (
            node.x + shift,
            node.y,
            node.x + shift + node.width,
            node.y + node.height,
        )
    };
    let selected = window.get_selected();
    let physical = window.get_selected_physical();
    let mut boxes: Vec<(f32, f32, f32, f32)> = window
        .get_nodes()
        .iter()
        .filter(|node| !selection || node.name == selected)
        .map(|node| node_box(&node, left))
        .chain(
            window
                .get_physical_nodes()
                .iter()
                .filter(|node| !selection || node.name == physical)
                .map(|node| node_box(&node, 0.0)),
        )
        .collect();
    if selection {
        let line = usize::try_from(window.get_selected_link())
            .ok()
            .and_then(|row| window.get_links().row_data(row))
            .and_then(|line| route::bounds_of(&line.route));
        boxes.extend(line.map(|(l, t, r, b)| (l + left, t, r + left, b)));
    }
    boxes
        .into_iter()
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .map_or_else(Extent::default, |(l, t, r, b)| Extent {
            x: l,
            y: t,
            width: r - l,
            height: b - t,
        })
}

/// Draws a page of the configuration in a window, for a print: nothing
/// selected or lit, and the subdiagram's name in the bar where the page is
/// one.
///
/// # Arguments
///
/// * `window`   - The window drawn in.
/// * `editor`   - The session drawn.
/// * `home`     - The page: `None` for the top.
/// * `dividers` - Where the working panes' dividers are.
/// * `lists`    - The gateway and vehicle selection lists' shares of their
///                column, in per cent.
///
/// # Returns
///
/// Where on the sheet the page's drawing is: see [`drawing_extent`].
fn show_page(
    window: &MainWindow,
    editor: &Editor,
    home: &Home,
    dividers: Dividers,
    lists: (i32, i32),
) -> Extent {
    window.set_editing(home.clone().unwrap_or_default().into());
    put(
        window,
        editor,
        home,
        (None, None),
        dividers,
        lists,
        (None, None),
    );
    window.set_also_chosen(ModelRc::default());
    drawing_extent(window)
}

/// Where on the sheet everything drawn is: every node and component, and
/// every line, which can reach past the nodes it joins. What Print trims the
/// sheet to.
///
/// # Arguments
///
/// * `window` - The window, whose nodes and lines are asked.
///
/// # Returns
///
/// The smallest box round them, in the whole sheet's coordinates; a width
/// of nought for nothing.
fn drawing_extent(window: &MainWindow) -> Extent {
    let left = window.get_physical_width() + window.get_edge_width();
    let nodes = extent_of(window, false);
    let mut boxes: Vec<(f32, f32, f32, f32)> = window
        .get_links()
        .iter()
        .filter_map(|line| route::bounds_of(&line.route))
        .map(|(l, t, r, b)| (l + left, t, r + left, b))
        .collect();
    if nodes.width > 0.0 {
        boxes.push((
            nodes.x,
            nodes.y,
            nodes.x + nodes.width,
            nodes.y + nodes.height,
        ));
    }
    // A subdiagram's page has a margin either side, its "outside", where a
    // line from another file arrives or leaves: a line that reaches one
    // takes in the whole of it, the terminals it ends at and the word
    // that names it, rather than cutting it through.
    let edge = window.get_edge_width();
    let right_edge = left + window.get_working_width();
    boxes
        .into_iter()
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .map(|(l, t, r, b)| {
            if edge <= 0.0 {
                return (l, t, r, b);
            }
            // A line leaving the page ends where the margin begins, so
            // reaching it is touching it.
            let l = if l <= edge + 1.0 { 0.0 } else { l };
            let r = if r >= right_edge - 1.0 {
                right_edge + edge
            } else {
                r
            };
            (l, t, r, b)
        })
        .map_or_else(Extent::default, |(l, t, r, b)| Extent {
            x: l,
            y: t,
            width: r - l,
            height: b - t,
        })
}

/// Gives the hue each family of colours is built around, in degrees of the
/// CIE wheel.
///
/// Declared rather than read off the pane, which is the change the lilac-grey
/// device pane forced and an improvement on its own: the rule is that a
/// node's colour says which pane it belongs in, and a pane with a chroma of
/// 1.8 has no hue to be said with -- the number its hue comes out as is
/// arithmetic on a rounding error. The family is the thing that has a hue, and
/// the bodies and the line of a family are held to it.
///
/// The blue the ground station is drawn in, the green of the vehicle's own
/// graph, and the teal of what it carries. Kept far apart from each other --
/// the test below says 60 degrees at least -- because two families a reader
/// cannot tell apart are two families that say nothing about where a node
/// belongs.
///
/// For the tests, which hold the palette to these hues: the colours
/// themselves are written down, in `tint_of` and `ground_of`.
///
/// # Arguments
///
/// * `pane` - The pane whose family is asked about.
///
/// # Returns
///
/// The family's hue, in degrees.
#[cfg(test)]
fn family_hue(pane: Pane) -> f64 {
    match pane {
        Pane::Gateway => 265.0,
        Pane::Vehicle => 118.0,
        Pane::Devices => 200.0,
        // Okabe and Ito's reddish purple.
        Pane::Physical => 326.0,
    }
}

/// The physical list offers every type of physical component the reader
/// knows, once each.
#[cfg(test)]
#[test]
fn the_physical_list_offers_every_type_once() {
    let mut offered: Vec<&str> = PHYSICAL_FAMILIES
        .iter()
        .flat_map(|(_, kinds)| kinds.iter().copied())
        .collect();
    offered.sort_unstable();
    let mut known: Vec<&str> = tcsprotocol::node::physical::TYPES.to_vec();
    known.sort_unstable();
    assert_eq!(offered, known);
}

/// The drawing's palette for the person's theme: the dark one on a dark
/// window, the light one on a white window, high contrast's included. See
/// tcs_diagram::look::Scheme.
///
/// # Returns
///
/// The scheme the drawing is shown in.
fn scheme() -> look::Scheme {
    match tcs_ui::settings::theme() {
        tcs_ui::settings::Theme::Dark => look::Scheme::Dark,
        tcs_ui::settings::Theme::Light
        | tcs_ui::settings::Theme::HighContrast => look::Scheme::Light,
    }
}

/// A hex string as a Slint colour, as the person's theme shows it.
///
/// Every colour tcs-diagram gives is its light palette's, and every one
/// reaches the window through here, so this is the one place it is turned
/// into the dark palette's on a dark window. A colour in neither palette
/// is shown as it is. See tcs_diagram::look::shown and look::rgb.
///
/// # Arguments
///
/// * `hex` - The colour, `#rrggbb`.
///
/// # Returns
///
/// The colour as Slint draws it.
fn colour(hex: &str) -> slint::Color {
    let (red, green, blue) = look::rgb(&look::shown(scheme(), hex));
    slint::Color::from_argb_u8(0xff, red, green, blue)
}

#[cfg(test)]
mod tests {
    /// Reads the markup this binary was built from: its own window's, and
    /// the drawing it shares with tcspecial's visual window, which the
    /// window imports. One text, because a rule about the window is a rule
    /// about what the two say together.
    ///
    /// # Returns
    ///
    /// The two files' text, the window's first.
    ///
    /// # Panics
    ///
    /// If either file cannot be read.
    fn markup() -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |path: std::path::PathBuf| {
            std::fs::read_to_string(&path)
                .unwrap_or_else(|why| panic!("{}: {why}", path.display()))
        };
        read(root.join("ui/main.slint"))
            + &read(root.join("../tcs-diagram/ui/diagram.slint"))
    }

    // The palette, which moved to tcs-diagram with the drawing and is held
    // to its rules here, where sight.rs is.
    use super::*;
    use document::Document;
    use slint::Model;
    use style::ERROR_TINT;
    use tcs_diagram::look::{
        came_later, ramp_order, shown, tint_of, Scheme, DEVICE_LINE,
        DEVICE_RUNGS, GATEWAY_LINE, GATEWAY_RUNGS, MARK, VEHICLE_RUNGS,
    };

    /// How much further from the window one colour stands than another, in
    /// CIE lightness: how much darker on the light palette's white window,
    /// how much lighter on the dark palette's dark one. The palette's tiers
    /// run away from the window in both, and this is the one statement of
    /// which way that is.
    ///
    /// # Arguments
    ///
    /// * `scheme` - The palette, and so the window, asked about.
    /// * `near`   - The colour nearer the window.
    /// * `far`    - The colour that should be further from it.
    ///
    /// # Returns
    ///
    /// How far `far` is beyond `near`; negative if it is nearer.
    fn beyond(scheme: Scheme, near: (u8, u8, u8), far: (u8, u8, u8)) -> f64 {
        let darker = sight::lightness(near) - sight::lightness(far);
        match scheme {
            Scheme::Light => darker,
            Scheme::Dark => -darker,
        }
    }

    /// Where the dividers sit until somebody moves them.
    ///
    /// Most of what follows is about the panes rather than about moving the
    /// lines between them, so it is worked in the division the editor opens
    /// with.
    fn dividers() -> Dividers {
        dividers_for(settings::DEFAULT_GATEWAY, settings::DEFAULT_VEHICLE)
    }

    /// Help's manual is the first copy that is there, and the published one
    /// where none is.
    #[test]
    fn the_manual_is_the_nearest_copy() {
        let dir = tempfile::tempdir().expect("a directory");
        let missing = dir.path().join("missing.html");
        let there = dir.path().join("tcs-cfge.html");
        std::fs::write(&there, "<html/>").expect("written");
        assert_eq!(manual_among(std::slice::from_ref(&missing)), MANUAL);
        assert_eq!(
            manual_among(&[missing, there.clone()]),
            there.display().to_string()
        );
    }

    /// New begins a configuration of a name not there, giving a name with
    /// no extension `.ytcs`, and refuses a file that is there, or a name
    /// that is not a configuration's, writing nothing.
    #[test]
    fn new_begins_only_what_is_not_there() {
        let dir = tempfile::tempdir().expect("a directory");
        let bare = dir.path().join("orbit");
        let next = begun(&bare, dividers()).expect("begun");
        assert_eq!(next.files().0, dir.path().join("orbit.ytcs"));
        assert!(
            !tcsos::fs::exists(dir.path().join("orbit.ytcs")).expect("asked"),
            "nothing written"
        );

        let there = dir.path().join("there.ytcs");
        std::fs::write(&there, "x").expect("written");
        let why = begun(&there, dividers()).err().expect("refused");
        assert!(why.contains("there already"), "{why}");
        assert_eq!(std::fs::read_to_string(&there).expect("read"), "x");

        let why = begun(&dir.path().join("a.yaml"), dividers())
            .err()
            .expect("refused");
        assert!(why.contains(".ytcs or .xtcs"), "{why}");
    }

    /// The physical list's share the list tests take, which neither line
    /// between the other lists moves.
    const PHYSICAL: i32 = settings::DEFAULT_LIST_PHYSICAL;

    /// And how the selection column is divided, until somebody drags a line.
    ///
    /// # Returns
    ///
    /// The gateway list's share and the vehicle list's, in per cent.
    fn lists() -> (i32, i32) {
        (
            settings::DEFAULT_LIST_GATEWAY,
            settings::DEFAULT_LIST_VEHICLE,
        )
    }

    /// A screenful at the top of the sheet, which is what a window shows when
    /// a configuration is opened: the top of the view and how much of it
    /// there is.
    const IN_VIEW: (i32, i32) = (0, 700);

    /// Every row of one selection pane.
    fn rows_of(pane: Pane) -> Vec<PaletteEntry> {
        rows_from(pane, descriptions())
    }

    /// Lists every row of one selection pane, as [`rows_of`] does, from a
    /// tree given rather than found.
    ///
    /// # Arguments
    ///
    /// * `pane`      - The pane whose palette is listed.
    /// * `described` - The description tree to build it from.
    ///
    /// # Returns
    ///
    /// The palette's rows, headings included, in order.
    fn rows_from(
        pane: Pane,
        described: &[nodes::Described],
    ) -> Vec<PaletteEntry> {
        let palette = palette_of(pane, described);
        (0..palette.row_count())
            .map(|i| palette.row_data(i).unwrap())
            .collect()
    }

    /// The palette runs from the pane, through the line, to the bodies.
    ///
    /// Three tiers of one hue family, lightest first: the working pane is the
    /// palest shade of it, a link line carrying that family's data is darker,
    /// and the node bodies are darker still. It is what makes a diagram read
    /// as one picture -- a pale sheet with lines drawn on it and solid blocks
    /// sitting on top -- rather than as three unrelated colour choices, and it
    /// is why a body is painted in its own tint and written on in white.
    ///
    /// The step between tiers is at least eight CIE units, which is "clearly
    /// lighter" rather than "possibly lighter"; what the whole scheme is held
    /// to as a floor is a separate question, asked by
    /// `no_two_colours_of_the_scheme_look_alike`.
    #[test]
    fn the_palette_runs_from_the_pane_through_the_line_to_the_bodies() {
        for scheme in Scheme::ALL {
            use sight::{contrast, hue, hue_apart, lightness};

            let painted = |hex: &str| {
                let c = colour(&shown(scheme, hex));
                (c.red(), c.green(), c.blue())
            };

            let panes = [Pane::Gateway, Pane::Vehicle, Pane::Devices];
            let lines = [DEVICE_LINE, GATEWAY_LINE];
            let mark = painted(MARK);

            // Every pane is lighter than every line. Every line crosses every
            // pane -- a device's data is drawn from the device pane to the
            // ground one -- so this is asked of all six pairs rather than of each
            // line against the pane it belongs to.
            for pane in panes {
                let ground = painted(&ground_of(style::ground_of(pane)));
                for line in lines {
                    let step = beyond(scheme, ground, painted(line));
                    assert!(
                        step >= 8.0,
                        "{scheme:?}: a line on the {} pane is only {step:.1} \
                     further from the window than the pane",
                        pane.label()
                    );
                }
            }

            // And each line is a shade of the pane its data comes from. A
            // device's readings start in the device pane and generally end at
            // the ground; what the ground sends starts in the gateway pane and ends
            // at a device. So the line's colour says which end of the canvas its
            // data started at, without a reader following it back.
            //
            // Twenty degrees, which is "the same colour, darker" rather than "a
            // related colour": a pane and its line have to be recognisably one
            // family, and the hue of a wash is a little unsteady -- at a chroma of
            // 9 a step of one in a channel moves it several degrees.
            for (what, line, pane) in [
                ("device", DEVICE_LINE, Pane::Devices),
                ("gateway", GATEWAY_LINE, Pane::Gateway),
            ] {
                let ground = painted(&ground_of(style::ground_of(pane)));
                let apart = hue_apart(hue(painted(line)), hue(ground));
                assert!(
                apart <= 20.0,
                "the {what} line is {apart:.0} degrees from the {} pane it is \
                 a shade of",
                pane.label()
            );
                // Darker than it, and by more than the tier asks: these two are
                // as light as a line can be and still be seen on a pane, which is
                // further down than "a bit" -- see DEVICE_LINE.
                let step = beyond(scheme, ground, painted(line));
                assert!(
                step >= 8.0,
                "{scheme:?}: the {what} line is only {step:.1} beyond its own \
                 pane"
            );
            }

            // And every line is lighter than every body, for the same reason: a
            // line arrives at nodes of both other panes.
            for t in NodeType::ALL {
                let body = painted(&tint_of(t.spelling()));
                for line in lines {
                    let step = beyond(scheme, painted(line), body);
                    assert!(
                        step >= 8.0,
                        "{scheme:?}: {} is only {step:.1} beyond a line that \
                     reaches it",
                        t.spelling()
                    );
                }

                // What is written on a body has to be readable on it: a name is
                // text, and four and a half to one is the threshold for text.
                let against = contrast(mark, body);
                assert!(
                    against >= 4.5,
                    "{}'s name is {against:.2} against its own body",
                    t.spelling()
                );
            }

            // And the bodies are a range of shades rather than one shade: the
            // tier is "darker still", and a tier of fifteen colours all at one
            // darkness would not read as the bottom of a scale.
            //
            // The span, and not a ladder of one body per rung. A rung per body
            // was tried: ten device bodies, each a step darker than the last and
            // each far enough from the rest to be told apart by a reader with a
            // dichromacy, does not exist. Under protanopia and deuteranopia a
            // single hue family is very nearly a lightness scale, so ten bodies
            // at the floor below would want ten steps of fourteen -- a hundred and
            // forty units of lightness out of the eighty-seven there are. What a
            // ladder costs is measured: forcing one drops the floor from 12 to
            // about 10, and re-fitting the family to get it back leaves each
            // colour's name describing a colour it no longer is.
            let bodies: Vec<f64> = NodeType::ALL
                .iter()
                .map(|t| lightness(painted(&tint_of(t.spelling()))))
                .collect();
            let span = bodies.iter().cloned().fold(f64::MIN, f64::max)
                - bodies.iter().cloned().fold(f64::MAX, f64::min);
            assert!(
            span >= 25.0,
            "the bodies span {span:.1} of lightness, which is not a range of \
             shades"
        );

            // And the two lines are told apart by anybody: the whole point of
            // colouring them is that a reader can see which stream a line
            // carries without tracing it to its corner.
            use sight::{difference, seen, Sight};
            let device = painted(DEVICE_LINE);
            let gateway = painted(GATEWAY_LINE);
            for sight in Sight::ALL {
                let apart =
                    difference(seen(device, sight), seen(gateway, sight));
                assert!(
                apart >= 14.0,
                "the two lines are {apart:.1} apart under {sight:?}, which is \
                 the floor the palette is held to"
            );
            }
        }
    }

    /// How much a selection list spends above its first node.
    ///
    /// Its own heading and the padding and spacing around it, and the family
    /// heading the first entry sits under where there is one -- the numbers
    /// the markup lays a `SelectionPane` out with: eight of padding, an
    /// eighteen-pixel heading, eight of spacing, a twenty-two-pixel family
    /// heading, and eight of row padding.
    ///
    /// Here so that the rule below can be a test rather than a hope. It is a
    /// claim about the markup, and a markup changed without this is a list
    /// whose first node is a pixel off the bottom of it -- which is why the
    /// test reads the numbers out of `main.slint` and holds them against this.
    const ABOVE_THE_FIRST: f32 = 8.0 + 18.0 + 8.0 + 22.0 + 8.0;

    /// Every selection list shows a node when the window opens.
    ///
    /// Asked for, and the thing a share of a column cannot be trusted to do
    /// by itself: a list given a twentieth of an 820-pixel window has
    /// forty-one pixels, which is its own heading and nothing else -- a list
    /// somebody has to discover is there by dragging a line they cannot see
    /// the point of.
    ///
    /// So the three default shares are checked against what the three lists
    /// actually have to draw, at the height the window opens at. The window's
    /// own preferred height is read out of the markup rather than written
    /// here twice, and so is the padding above the first row: a rule about
    /// what fits is a rule about numbers in two files, and a test that
    /// restated them would pass while the window showed nothing.
    #[test]
    fn every_selection_list_shows_a_node_when_the_window_opens() {
        let markup = markup();

        // The main window's preferred height, which is what it opens at.
        let tall: f32 = markup
            .split("export component MainWindow")
            .nth(1)
            .and_then(|from| from.split("preferred-height:").nth(1))
            .and_then(|said| said.split(';').next())
            .and_then(|said| said.trim().strip_suffix("px"))
            .and_then(|said| said.trim().parse().ok())
            .expect("the markup says what height the window opens at");

        // And what it spends above the first row, which this test's own
        // constant claims: the padding, the headings and the spacing.
        for said in ["out property <length> step: 8px;", "height: 18px;"] {
            assert!(
                markup.contains(said),
                "the markup no longer says {said:?}, so ABOVE_THE_FIRST is \
                 out of date"
            );
        }

        for (pane, share) in [
            (Pane::Gateway, settings::DEFAULT_LIST_GATEWAY),
            (Pane::Vehicle, settings::DEFAULT_LIST_VEHICLE),
            (
                Pane::Devices,
                100 - settings::DEFAULT_LIST_GATEWAY
                    - settings::DEFAULT_LIST_VEHICLE
                    - settings::DEFAULT_LIST_PHYSICAL,
            ),
        ] {
            let rows = rows_of(pane);
            let first = rows
                .iter()
                .find(|row| !row.is_heading)
                .expect("every list offers something");
            // At the size the list draws it, which the markup says.
            let shrink: f32 = markup
                .split("property <float> shrink:")
                .nth(1)
                .and_then(|rest| rest.split(';').next())
                .and_then(|said| said.trim().parse().ok())
                .expect("the markup says how small a list draws its shapes");
            let wanted = ABOVE_THE_FIRST + first.node.height * shrink;
            let got = tall * share as f32 / 100.0;
            assert!(
                got >= wanted,
                "the {} list opens {got:.0} pixels tall and its first node \
                 wants {wanted:.0}",
                pane.label()
            );
        }

        // And the physical list, whose rows are physical components, under a
        // family's heading, as the others' are.
        let shrink = 0.75;
        assert!(markup.contains("property <float> shrink: 0.75;"));
        let wanted =
            ABOVE_THE_FIRST + tcs_diagram::physical::SIZE.1 as f32 * shrink;
        let got = tall * settings::DEFAULT_LIST_PHYSICAL as f32 / 100.0;
        assert!(
            got >= wanted,
            "the physical list opens {got:.0} pixels tall and its first node \
             wants {wanted:.0}"
        );
    }

    /// Every example has its configuration printed beside it, from its files
    /// as they are now, and linked from the examples' README.
    ///
    /// An example is a directory of `examples` with a configuration of its
    /// own name, as `make example-pdfs` takes it. Its PDF records a digest
    /// of the files it was printed from, which must be the digest they have
    /// now: a configuration, a file it includes, or its simulator file
    /// changed without the picture being printed again fails here.
    #[test]
    fn every_example_is_printed_from_its_files_as_they_are() {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples");
        let readme = std::fs::read_to_string(examples.join("README.md"))
            .expect("the examples' README");
        let mut seen = 0;
        let mut wrong = Vec::new();
        let mut names: Vec<String> = std::fs::read_dir(&examples)
            .expect("the examples")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into()
            })
            .collect();
        names.sort();
        for name in names {
            let dir = examples.join(&name);
            let top = dir.join(format!("{name}.ytcs"));
            if !tcsos::fs::metadata(&top).is_ok_and(|m| m.is_file()) {
                continue;
            }
            seen += 1;
            let mut editor = Editor::open(&top, dividers()).expect("it opens");
            let simulator = dir.join(format!("{name}-sim.yaml"));
            if tcsos::fs::path_exists(&simulator) {
                editor.open_simulator(&simulator).expect("its simulator");
            }
            let now = print::sources_digest(editor.document(), &top)
                .expect("its files read");
            let pdf = dir.join(format!("{name}.pdf"));
            let said = format!("examples/{name}/{name}.pdf");
            match std::fs::read(&pdf) {
                Err(_) => wrong.push(format!("{said} is not there")),
                Ok(bytes) => match print::recorded_sources(&bytes) {
                    None => wrong.push(format!(
                        "{said} does not say what it was printed from"
                    )),
                    Some(recorded) if recorded != now => wrong.push(format!(
                        "{said} was printed from files that have changed since"
                    )),
                    Some(_) => (),
                },
            }
            let link = format!("({name}/{name}.pdf)");
            if !readme.contains(&link) {
                wrong.push(format!(
                    "examples/README.md does not link {name}/{name}.pdf"
                ));
            }
        }
        assert!(seen > 10, "the examples were found: {seen}");
        assert!(
            wrong.is_empty(),
            "{}; run make example-pdfs in the top directory, and link each \
             PDF from its example's part of examples/README.md",
            wrong.join("; ")
        );
    }

    /// The read-only flag is taken in all three spellings and anywhere on the
    /// line, and nothing else that looks like a flag is taken at all.
    #[test]
    fn the_command_line_takes_the_read_only_flag() {
        let said =
            |words: &[&str]| command_line(words.iter().map(|w| w.to_string()));
        let asked = |files: &[&str], read_only: bool, help: bool| {
            Ok(Asked {
                files: files.iter().map(|f| f.to_string()).collect(),
                read_only,
                help,
                print: None,
                if_changed: false,
                provisional: false,
            })
        };
        assert_eq!(said(&["a.ytcs"]), asked(&["a.ytcs"], false, false));
        assert_eq!(
            said(&["--provisional-physical", "a.ytcs"]).map(|a| a.provisional),
            Ok(true)
        );
        for flag in ["-r", "--read-only", "--readonly"] {
            assert_eq!(
                said(&[flag, "a.ytcs"]),
                asked(&["a.ytcs"], true, false)
            );
            assert_eq!(
                said(&["a.ytcs", "a-sim.yaml", flag]),
                asked(&["a.ytcs", "a-sim.yaml"], true, false)
            );
        }
        // No file at all, which opens a window with nothing in it; and the
        // usage asked for.
        assert_eq!(said(&[]), asked(&[], false, false));
        for flag in ["-h", "--help"] {
            assert_eq!(said(&[flag]), asked(&[], false, true));
        }
        // A print, the PDF's name following the flag; and one without it,
        // or with one that is not a PDF's, refused rather than taken for
        // the configuration and written over.
        assert_eq!(
            said(&["--print", "a.pdf", "a.ytcs"]).map(|a| (a.print, a.files)),
            Ok((Some("a.pdf".to_string()), vec!["a.ytcs".to_string()]))
        );
        assert!(said(&["--print"]).is_err());
        assert!(said(&["--print", "a.ytcs"]).is_err());
        assert!(said(&["--print", "-r", "a.ytcs"]).is_err());
        // Only if it has changed, which is said of a print and nothing else.
        assert_eq!(
            said(&["--print", "a.pdf", "--if-changed", "a.ytcs"])
                .map(|a| a.if_changed),
            Ok(true)
        );
        assert!(said(&["--if-changed", "a.ytcs"]).is_err());
        assert!(
            said(&["--readonley", "a.ytcs"]).is_err(),
            "a misspelled flag"
        );
        assert!(said(&["-x", "a.ytcs"]).is_err());
        assert!(said(&["a.ytcs", "b.ytcs", "c.ytcs"]).is_err());
    }

    /// Says whether the main window's bar has a line of text saying exactly
    /// this.
    ///
    /// # Arguments
    ///
    /// * `window` - The main window.
    /// * `said`   - The words.
    ///
    /// # Returns
    ///
    /// `true` if some element of the window is labelled with them.
    fn bar_says(window: &MainWindow, said: &str) -> bool {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            window, said,
        )
        .next()
        .is_some()
    }

    /// The bar counts the edits that can be undone in words that agree with
    /// the count: one edit, two edits, no edits.
    #[test]
    fn the_bar_counts_edits_in_the_singular_and_the_plural() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().expect("a window");
        for (depth, said) in [
            (0, "0 edits can be undone"),
            (1, "1 edit can be undone"),
            (2, "2 edits can be undone"),
        ] {
            window.set_undo_depth(depth);
            assert!(bar_says(&window, said), "the bar should say {said:?}");
        }
        assert!(!bar_says(&window, "1 edits can be undone"));
    }

    /// With Autosave off an edit is not on the disk until Save, and the bar
    /// says so rather than "saved"; Save writes it, and the bar says saved
    /// again.
    #[test]
    fn the_bar_says_when_edits_are_not_saved() {
        i_slint_backend_testing::init_no_event_loop();
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let mut editor = Editor::open(&path, dividers()).expect("it opens");
        editor.set_autosave(false);
        let window = MainWindow::new().expect("a window");
        let shown = |editor: &Editor| {
            put(
                &window,
                editor,
                &None,
                (None, None),
                dividers(),
                (20, 35),
                (None, None),
            );
        };
        shown(&editor);
        assert!(bar_says(&window, "saved"), "nothing has been changed yet");

        editor.edit(Edit::AddNode {
            name: "log-1".to_string(),
            node_type: "log".to_string(),
            home: None,
        });
        shown(&editor);
        assert!(editor.unsaved(), "Autosave is off");
        assert!(bar_says(&window, "not saved"), "the edit is not written");
        assert!(!bar_says(&window, "saved"), "and the bar must not say so");

        editor.save();
        shown(&editor);
        assert!(!editor.unsaved(), "Save writes it: {:?}", editor.trouble());
        assert!(bar_says(&window, "saved"));
        assert!(!bar_says(&window, "not saved"));
    }

    /// A window too narrow for the whole sheet draws it smaller, so that
    /// some of every pane is in view, and never so small, nor the window so
    /// narrow, that the sheet does not fit; a window wide enough draws it
    /// whole.
    #[test]
    fn a_narrow_window_draws_the_sheet_smaller_to_show_every_pane() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().expect("a window");
        let physical = pane::physical_width(settings::DEFAULT_PHYSICAL);
        window.set_physical_width(physical as f32);
        window.set_working_width(WORKING_WIDTH as f32);
        window.set_working_height(pane::WORKING_HEIGHT as f32);
        window.show().expect("the window shows");
        let sheet = (physical + WORKING_WIDTH) as f32;

        window
            .window()
            .set_size(slint::LogicalSize::new(2000.0, 800.0));
        assert_eq!(window.get_sheet_zoom(), 1.0);

        // Narrower than the sheet: drawn smaller, all of it beside the
        // selection panes.
        window
            .window()
            .set_size(slint::LogicalSize::new(900.0, 800.0));
        let zoom = window.get_sheet_zoom();
        assert!((0.5..1.0).contains(&zoom), "drawn at {zoom}");
        assert!(sheet * zoom <= 900.0 - 180.0, "drawn at {zoom}");

        // And at the narrowest the window may be, the sheet at a half or
        // more still fits.
        let width = window.get_narrowest();
        window
            .window()
            .set_size(slint::LogicalSize::new(width, 800.0));
        let zoom = window.get_sheet_zoom();
        assert!(zoom >= 0.5, "drawn at {zoom}");
        assert!(sheet * zoom <= width - 180.0, "drawn at {zoom} in {width}");
    }

    /// A pointer resting on a line is told that line's tip -- a working
    /// pane's line before a physical line under it, a physical line where it
    /// is alone -- and nothing off every line.
    #[test]
    fn a_resting_pointer_is_told_the_tip_of_the_line_under_it() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().expect("a window");
        let line = |tip: &str, points: &[(f32, f32)]| LinkView {
            route: route::drawn_route(points).into(),
            tip: tip.into(),
            ..Default::default()
        };
        let model = |lines: Vec<LinkView>| {
            ModelRc::from(Rc::new(VecModel::from(lines)))
        };
        window.set_links(model(vec![line(
            "a \u{2192} b",
            &[(0.0, 50.0), (200.0, 50.0)],
        )]));
        window.set_physical_links(model(vec![line(
            "zone.heater_1",
            &[(100.0, 0.0), (100.0, 300.0)],
        )]));
        // The working panes start 100 pixels into the sheet.
        assert_eq!(tip_at(&window, (50.0, 52.0), 150.0), "a \u{2192} b");
        assert_eq!(tip_at(&window, (0.0, 200.0), 101.0), "zone.heater_1");
        assert_eq!(tip_at(&window, (50.0, 200.0), 150.0), "");
    }

    /// The View menu zooms to every node and component, or to the one node,
    /// line or component selected, in the whole sheet's coordinates; to
    /// nothing, with nothing there.
    #[test]
    fn the_view_menu_zooms_to_the_drawing_or_the_selection() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().expect("a window");
        let model =
            |rows: Vec<NodeView>| ModelRc::from(Rc::new(VecModel::from(rows)));
        let node = |name: &str, x, y| NodeView {
            name: name.into(),
            x,
            y,
            width: 100.0,
            height: 50.0,
            ..Default::default()
        };
        assert_eq!(extent_of(&window, false).width, 0.0, "an empty sheet");
        window.set_physical_width(200.0);
        window.set_nodes(model(vec![
            node("a", 10.0, 20.0),
            node("b", 300.0, 400.0),
        ]));
        window.set_physical_nodes(model(vec![node("zone", 5.0, 600.0)]));
        let all = extent_of(&window, false);
        assert_eq!(
            (all.x, all.y, all.width, all.height),
            (5.0, 20.0, 595.0, 630.0)
        );

        assert_eq!(extent_of(&window, true).width, 0.0, "nothing selected");
        window.set_selected("b".into());
        let b = extent_of(&window, true);
        assert_eq!((b.x, b.y, b.width, b.height), (500.0, 400.0, 100.0, 50.0));

        window.set_selected("".into());
        window.set_links(ModelRc::from(Rc::new(VecModel::from(vec![
            LinkView {
                route: route::drawn_route(&[
                    (0.0, 10.0),
                    (50.0, 10.0),
                    (50.0, 90.0),
                ])
                .into(),
                ..Default::default()
            },
        ]))));
        window.set_selected_link(0);
        let line = extent_of(&window, true);
        assert_eq!(
            (line.x, line.y, line.width, line.height),
            (200.0, 10.0, 50.0, 80.0)
        );
    }

    /// In a read-only session the startup warning's two ways out are not
    /// greyed: quitting and ignoring change nothing in the files.
    #[test]
    fn a_read_only_session_greys_what_would_edit() {
        use i_slint_backend_testing::ElementQuery;

        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().expect("a window");
        window.global::<Session>().set_read_only(true);
        window.set_problems_said("Some links are not valid.".into());
        window.set_problems_up(true);
        window.show().expect("the window shows");

        let enabled = |label: &str| {
            let wanted = label.to_string();
            ElementQuery::from_root(&window)
                .match_inherits("ProblemsPanel")
                .match_descendants()
                .match_predicate(move |e| {
                    e.accessible_label().as_deref() == Some(wanted.as_str())
                })
                .find_first()
                .unwrap_or_else(|| panic!("there is no {label} button"))
                .accessible_enabled()
        };
        for label in ["Quit", "Ignore"] {
            assert_eq!(enabled(label), Some(true), "{label} is greyed");
        }
    }

    /// Every popup says what it says in text that can be copied, and has a
    /// button that copies all of it.
    ///
    /// Asked of the markup, as the other rules about the window are: a
    /// `Text` in one of these is a message somebody would have to type out
    /// again to pass it on. Each question and notice is a `Dialog`, which
    /// says it all, so each is held to say nothing beside it; the list of
    /// concerns, which is not one, is held to the rule itself, as the
    /// dialog's own file is. And the alert's own window can still be held in
    /// front.
    #[test]
    fn every_popup_can_be_copied_from() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let markup = std::fs::read_to_string(ui.join("ui/main.slint"))
            .expect("the markup");
        let dialog =
            std::fs::read_to_string(ui.join("../tcs-verify/ui/dialog.slint"))
                .expect("the dialog's markup");
        let component = |name: &str| -> &str {
            let start = markup
                .find(&format!("component {name} inherits "))
                .unwrap_or_else(|| panic!("there is no {name}"));
            let rest = &markup[start..];
            &rest[..rest.find("\n}\n").expect("the end of it")]
        };
        for (name, said) in [
            ("ConcernsWindow", component("ConcernsWindow")),
            ("Dialog", &dialog),
        ] {
            assert!(
                !said.contains("Text {"),
                "{name} says something that cannot be copied"
            );
            assert!(said.contains("Copyable {"), "{name} says nothing");
            assert!(said.contains("CopyButton {"), "{name} has no Copy button");
        }
        for name in [
            "AlertPanel",
            "DeleteWindow",
            "LeaveWindow",
            "ProblemsPanel",
            "ReplaceWindow",
            "SpellingsPanel",
        ] {
            let said = component(name);
            assert!(
                said.contains("inherits Dialog {")
                    || said.contains("ask := Dialog {"),
                "{name} is not a Dialog"
            );
            assert!(
                !said.contains("Text {") && !said.contains("Copyable {"),
                "{name} says something the Copy button does not copy"
            );
        }
        let alert = component("AlertWindow");
        assert!(
            alert.contains("AlertPanel {"),
            "the alert's window does not show what it says"
        );
        assert!(
            alert.contains("always-on-top: root.on-top;"),
            "AlertWindow cannot be held in front of the main window"
        );
    }

    /// A question's window opens tall enough for what it says, a wrapped
    /// line included: every button of it is whole, inside the window.
    ///
    /// Each was opened at the height of its lines before they were wrapped,
    /// so that Delete's buttons were cut off at the foot; and the offer to
    /// save narrower than its row of buttons.
    #[test]
    fn a_question_opens_with_its_buttons_whole() {
        use i_slint_backend_testing::ElementHandle;
        use slint::ComponentHandle;

        /// Checks one window, as it has opened.
        ///
        /// # Arguments
        ///
        /// * `name`   - Which it is.
        /// * `window` - The window, with what it says set.
        fn check<W: ComponentHandle + 'static>(name: &str, window: &W) {
            let size = window
                .window()
                .size()
                .to_logical(window.window().scale_factor());
            let mut seen = 0;
            for button in
                ElementHandle::find_by_element_type_name(window, "Button")
            {
                let (at, its) = (button.absolute_position(), button.size());
                let (side, foot) = (at.x + its.width, at.y + its.height);
                assert!(
                    side <= size.width + 0.5 && foot <= size.height + 0.5,
                    "{name}: a button ends at {side} across and {foot} down, \
                     outside the window's {size:?}"
                );
                assert!(button.size().height >= 20.0, "{name}: a flat button");
                seen += 1;
            }
            assert!(seen > 0, "{name} has no button");
            window.hide().expect("the window hides");
        }

        i_slint_backend_testing::init_no_event_loop();
        // Long enough to be wrapped, whatever the font.
        let long = "Nothing that was typed has been thrown away. ".repeat(6);

        let window = AlertWindow::new().expect("a window");
        window.set_trouble(long.as_str().into());
        window.set_advice(long.as_str().into());
        ask!(&window).expect("the window shows");
        check("AlertWindow", &window);
        let window = DeleteWindow::new().expect("a window");
        window.set_node("bay".into());
        window.set_carries(long.as_str().into());
        ask!(&window).expect("the window shows");
        check("DeleteWindow", &window);
        let window = LeaveWindow::new().expect("a window");
        window.set_trouble(long.as_str().into());
        ask!(&window).expect("the window shows");
        check("LeaveWindow", &window);
        let window = ReplaceWindow::new().expect("a window");
        window.set_files(long.as_str().into());
        ask!(&window).expect("the window shows");
        check("ReplaceWindow", &window);
    }

    /// A line between two lists cannot squeeze either of them away.
    ///
    /// The floor asked for: a tenth of the column, whichever line is
    /// dragged and however far. A list squeezed to nothing is a list whose
    /// entries cannot be reached, and a line dragged to the end of its travel
    /// is easy to do by accident and hard to understand afterwards -- so the
    /// drag stops rather than the list disappearing.
    #[test]
    fn a_line_between_the_lists_cannot_squeeze_one_away() {
        // A column 800 pixels tall, and each line dragged a long way past
        // either end of its travel.
        for (which, dy) in [
            (Pane::Devices, -4000.0),
            (Pane::Devices, 4000.0),
            (Pane::Vehicle, -4000.0),
            (Pane::Vehicle, 4000.0),
        ] {
            let (gateway, vehicle) =
                list_shares_after(lists(), PHYSICAL, which, dy, 800.0);
            let device = 100 - gateway - vehicle - PHYSICAL;
            for (name, share) in [
                ("gateway", gateway),
                ("vehicle", vehicle),
                ("device", device),
            ] {
                assert!(
                    share >= settings::LEAST,
                    "dragging the {which:?} line by {dy} would leave the \
                     {name} list {share}% of the column"
                );
            }
        }

        // An ordinary drag moves the two it is between and leaves the third
        // alone: the list above grows by what the list below gives up. The
        // upper line gives the device list, which has no share of its own,
        // what it takes from the vehicle list.
        let (was_gateway, was_vehicle) = lists();
        let (gateway, vehicle) =
            list_shares_after(lists(), PHYSICAL, Pane::Devices, 80.0, 800.0);
        assert_eq!((gateway, vehicle), (was_gateway, was_vehicle - 10));

        // And the lower line takes from the gateway list and gives to the
        // vehicle's, leaving the device list alone.
        let (gateway, vehicle) =
            list_shares_after(lists(), PHYSICAL, Pane::Vehicle, 80.0, 800.0);
        assert_eq!((gateway, vehicle), (was_gateway - 10, was_vehicle + 10));
        assert_eq!(
            100 - gateway - vehicle,
            100 - was_gateway - was_vehicle,
            "the third list is left alone"
        );

        // A gesture that worked out to nothing changes nothing, so nothing is
        // redrawn and no settings file is written: a line nudged by a pixel on
        // a tall column is not a preference.
        assert_eq!(
            list_shares_after(lists(), PHYSICAL, Pane::Devices, 2.0, 800.0),
            lists()
        );
    }

    /// Every problem is offered, with what can be done about that kind of it.
    ///
    /// The list the startup window is built from. Every fault gets a row --
    /// a row that offers nothing is what the alert used to be, and an alert
    /// with nothing to press is a complaint rather than a question -- and
    /// what differs is the offer: a name, the node, the group, the line, or
    /// the parameters window.
    #[test]
    fn every_problem_is_offered_the_fix_its_kind_has() {
        let mut document = Document::new();
        // A node named twice, a node of a type this build does not know, a
        // line to a node that is not there, and a group nothing is in.
        for (name, node_type) in
            [("i2c", "i2c"), ("i2c", "i2c"), ("odd", "contraption")]
        {
            document.apply(&Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
        }
        document.apply(&Edit::AddLink {
            link: Link::new("i2c", "nowhere", None),
        });
        document.apply(&Edit::AddGroup {
            name: "every_second".to_string(),
            interval: "1 s".to_string(),
        });

        let troubles = troubles_of(&document);
        let fix_for = |which: &str| {
            troubles
                .iter()
                .find(|t| t.said.contains(which))
                .map(|t| t.fix.clone())
        };

        // Both nodes of the shared name, because the file does not say which
        // of them was meant, and each by its own position so a rename can
        // reach it.
        let shared: Vec<&Trouble> =
            troubles.iter().filter(|t| t.node == "i2c").collect();
        assert_eq!(shared.len(), 2, "{troubles:?}");
        assert_eq!((shared[0].at, shared[1].at), (Some(0), Some(1)));
        assert!(
            shared.iter().all(|t| t.fix == Fix::Name),
            "a name is the fix"
        );

        // The unknown type: the node has to be looked at or taken out.
        assert_eq!(fix_for("contraption"), Some(Fix::Node));

        // The line that goes nowhere: deleting it is the fix, and the line
        // offered is the one the document holds -- a removal is matched by
        // what a link joins.
        match fix_for("one of them is not here") {
            Some(Fix::Line(line)) => {
                assert_eq!(
                    (line.from.as_str(), line.to.as_str()),
                    ("i2c", "nowhere")
                );
            }
            other => panic!(
                "the dangling line should offer its own removal: {other:?}"
            ),
        }

        // And the group nothing is in, which offers its own deletion.
        assert_eq!(
            fix_for("has no nodes in it"),
            Some(Fix::Group("every_second".to_string()))
        );

        // Every fault has a row, which is the rule: nothing reaches the alert
        // with no offer beside it.
        assert_eq!(
            troubles.len(),
            document.faults().len() + 1,
            "one row per fault, and one extra because a shared name is two \
             rows: {troubles:?} against {:?}",
            document.faults()
        );
        // And every row says something, and is one of the kinds the
        // startup warning counts.
        for trouble in &troubles {
            assert!(!trouble.said.is_empty(), "{trouble:?}");
        }
        let kind_of = |which: &str| {
            troubles
                .iter()
                .find(|t| t.said.contains(which))
                .map(Trouble::kind)
        };
        assert_eq!(kind_of("contraption"), Some(Kind::Attribute));
        assert_eq!(kind_of("one of them is not here"), Some(Kind::Link));
        assert_eq!(kind_of("has no nodes in it"), Some(Kind::Other));
    }

    /// A component's terminals are its settings' as well as its type's: a
    /// line from a device's terminal to a selector switch offers each of its
    /// positions by name, which its type alone does not know, and a line
    /// from a constant to it is offered only where the two state one type.
    #[test]
    fn a_selectors_positions_and_type_are_its_own() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let sim = where_.path().join("vehicle-sim.yaml");
        std::fs::write(
            &sim,
            "world:\n  physical:\n    components:\n      \
             - type selector_switch:\n          - component: fan\n            \
             value_type: boolean\n            \
             positions: { low: false, high: false }\n      \
             - type constant:\n          - component: narrow\n            \
             value_type: boolean\n            value: true\n          \
             - component: wide\n            value_type: u8\n            \
             value: 1\n",
        )
        .expect("written");
        let mut editor = Editor::open(&path, dividers()).expect("it opens");
        editor.open_simulator(&sim).expect("it opens");
        editor.edit(Edit::AddNode {
            name: "reader".into(),
            node_type: "network".into(),
            home: None,
        });
        editor.edit(Edit::MoveNode {
            node: "reader".into(),
            was: (0, 0),
            now: (34, 34),
        });

        let dividers = dividers();
        let place_of = |name: &str| {
            physical_places(&editor, dividers, &None)
                .into_iter()
                .find(|(component, ..)| component == name)
                .expect("drawn")
                .2
        };
        let fan = place_of("fan");
        let said = |meant: Vec<(PhysicalJoin, bool)>| -> Vec<String> {
            meant.iter().map(|(join, _)| join.said()).collect()
        };
        let to_fan = |component: &str| {
            said(
                physical_joins(
                    &editor,
                    dividers,
                    &None,
                    &PhysicalEnd {
                        component: component.into(),
                        output: true,
                    },
                    (
                        (fan.at.0 + dividers.physical) as f32 + 20.0,
                        fan.at.1 as f32 + 20.0,
                    ),
                )
                .expect("a shape"),
            )
        };
        assert_eq!(
            to_fan("narrow"),
            [PhysicalJoin::Connection {
                from: "narrow.moc-out".into(),
                to: "fan.moc-in".into(),
            }
            .said()]
        );
        assert!(
            to_fan("wide").is_empty(),
            "a u8 constant is not offered to a boolean selector"
        );

        let (_, meant) = device_joins(
            &editor,
            dividers,
            &None,
            &Drawing {
                node: "reader".into(),
                terminal: "world-out".into(),
                holding: None,
            },
            (fan.at.0 as f32 + 20.0, fan.at.1 as f32 + 20.0),
        )
        .expect("a component there");
        assert_eq!(
            said(meant),
            ["reader with fan.low", "reader with fan.high"]
        );
    }

    /// A line from a physical component means what its terminals and the
    /// thing clicked allow: from a heater's output to a zone, its heat into
    /// the zone's; to a GPIO device watching lines, only its heating, which
    /// is added after the decisions the device names already; to a sensor,
    /// each output, which is asked about; and from the zone's output back to
    /// itself, or to a heater, nothing. A join already made is offered marked
    /// as made, and bare sheet is nothing to ask about at all.
    #[test]
    fn a_line_from_a_physical_component_means_what_its_terminals_allow() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let sim = where_.path().join("vehicle-sim.yaml");
        std::fs::write(
            &sim,
            "world:\n  ambient_temp: \"283.15 K\"\n  physical:\n    \
             components:\n      - type heater:\n          \
             - component: heater_1\n          - component: heater_2\n      \
             - type thermal_mass:\n          - component: zone\n",
        )
        .expect("written");
        let mut editor = Editor::open(&path, dividers()).expect("it opens");
        editor.open_simulator(&sim).expect("it opens");
        for (name, kind, at) in [
            ("lines-in", "gpio_in", (34, 34)),
            ("lines-out", "gpio_out", (34, 166)),
            ("temp_1", "network", (34, 280)),
        ] {
            editor.edit(Edit::AddNode {
                name: name.into(),
                node_type: kind.into(),
                home: None,
            });
            editor.edit(Edit::MoveNode {
                node: name.into(),
                was: (0, 0),
                now: at,
            });
        }
        editor.edit(Edit::SetSimDevice {
            device: "lines-in".into(),
            setting: "connects".into(),
            was: None,
            now: Some("heater_2.heating".into()),
        });

        let dividers = dividers();
        let shift = dividers.physical as f32;
        let middle_of = |name: &str| {
            let (_, _, place) = physical_places(&editor, dividers, &None)
                .into_iter()
                .find(|(component, ..)| component == name)
                .expect("drawn");
            (
                (place.at.0 + dividers.physical) as f32 + 20.0,
                place.at.1 as f32 + 20.0,
            )
        };
        let over =
            |at: (i32, i32)| (at.0 as f32 + shift + 40.0, at.1 as f32 + 20.0);
        let from = |component: &str, output: bool| PhysicalEnd {
            component: component.into(),
            output,
        };
        let joins = |end: PhysicalEnd, at| {
            physical_joins(&editor, dividers, &None, &end, at).expect("a shape")
        };
        let joined = |device: &str, terminal: &str| PhysicalJoin::Device {
            device: device.into(),
            terminal: terminal.into(),
        };

        assert_eq!(
            joins(from("heater_1", true), middle_of("zone")),
            [
                (
                    PhysicalJoin::Connection {
                        from: "heater_1.heat".into(),
                        to: "zone.heat".into(),
                    },
                    false
                ),
                // And whether it is heating, into one of the zone's own
                // heaters' switches, a decision for a decision.
                (
                    PhysicalJoin::Connection {
                        from: "heater_1.heating".into(),
                        to: "zone.heater_1".into(),
                    },
                    false
                ),
                (
                    PhysicalJoin::Connection {
                        from: "heater_1.heating".into(),
                        to: "zone.heater_2".into(),
                    },
                    false
                )
            ]
        );
        assert!(joins(from("zone", true), middle_of("zone")).is_empty());
        assert!(joins(from("zone", true), middle_of("heater_1")).is_empty());

        let pulled = joins(from("heater_1", true), over((34, 34)));
        assert_eq!(pulled, [(joined("lines-in", "heater_1.heating"), false)]);
        assert_eq!(
            physical_edit(&editor, &pulled[0].0),
            Some(Edit::SetSimDevice {
                device: "lines-in".into(),
                setting: "connects".into(),
                was: Some("heater_2.heating".into()),
                now: Some("heater_2.heating, heater_1.heating".into()),
            })
        );
        assert_eq!(
            joins(from("heater_2", true), over((34, 34))),
            [(joined("lines-in", "heater_2.heating"), true)],
            "a decision the device names already is offered as made"
        );
        assert_eq!(
            joins(from("heater_1", false), over((34, 166))),
            [
                (joined("lines-out", "heater_1.on"), false),
                (joined("lines-out", "heater_1.supply"), false)
            ]
        );
        assert_eq!(
            joins(from("heater_1", true), over((34, 280))).len(),
            3,
            "heat, current and heating, asked about"
        );
        assert_eq!(
            physical_joins(
                &editor,
                dividers,
                &None,
                &from("heater_1", true),
                (shift + 900.0, 900.0)
            ),
            None,
            "bare sheet is nothing to ask about"
        );

        // And the other way about: a line from a device's terminal,
        // clicked on a component. What drives the device drives an input
        // there -- the zone's own heaters among them -- and what a watched
        // line reports is a decision the component gives.
        let on = |name: &str| {
            let (_, _, place) = physical_places(&editor, dividers, &None)
                .into_iter()
                .find(|(component, ..)| component == name)
                .expect("drawn");
            (place.at.0 as f32 + 20.0, place.at.1 as f32 + 20.0)
        };
        let line = |node: &str, terminal: &str| Drawing {
            node: node.into(),
            terminal: terminal.into(),
            holding: None,
        };
        let (component, meant) = device_joins(
            &editor,
            dividers,
            &None,
            &line("lines-out", "moc-out"),
            on("zone"),
        )
        .expect("a component there");
        assert_eq!(component, "zone");
        let offered: Vec<String> =
            meant.iter().map(|(join, _)| join.said()).collect();
        assert_eq!(
            offered,
            [
                "lines-out with zone.heat",
                "lines-out with zone.heater_1",
                "lines-out with zone.heater_2"
            ]
        );
        let (_, meant) = device_joins(
            &editor,
            dividers,
            &None,
            &line("lines-in", "world-out"),
            on("heater_2"),
        )
        .expect("a component there");
        assert_eq!(meant, [(joined("lines-in", "heater_2.heating"), true)]);
        assert_eq!(
            device_joins(
                &editor,
                dividers,
                &None,
                &line("lines-out", "moc-out"),
                (900.0, 900.0)
            ),
            None,
            "no component there"
        );
    }

    /// Doing nothing leaves the node on the canvas, in its own working pane.
    ///
    /// The offer the window closes with, and the reason it can be offered: a
    /// node the editor cannot make sense of is still drawn, still in the pane
    /// its type belongs to, and still marked. An editor that would not show a
    /// configuration until it was correct could not be used to correct one.
    #[test]
    fn a_node_nobody_fixed_is_still_drawn_in_its_pane() {
        // Made in the editor rather than read: a file naming a type no
        // section has is refused as it is read, but a document can still
        // come to hold one, and has to be drawn while it does.
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let mut editor = Editor::open(&path, dividers()).expect("it opens");
        editor.edit(Edit::AddNode {
            name: "odd".into(),
            node_type: "contraption".into(),
            home: None,
        });
        editor.arrange(dividers());
        assert!(
            !troubles_of(editor.document()).is_empty(),
            "the unknown type should be a problem"
        );

        // On the canvas, in the vehicle pane -- which is where a type nothing
        // knows goes, because the two other panes mean something about what a
        // node is and this says nothing.
        let (nodes, _) = views_of(&editor, &None, dividers(), None, None);
        let drawn = nodes
            .iter()
            .find(|view| view.name == "odd")
            .expect("the node should be drawn");
        assert!(drawn.faulty, "and marked as the problem it is");
        assert_eq!(pane_of("contraption"), Pane::Vehicle);
        let (left, right) = pane::pane_for("contraption", dividers());
        let at = editor.document().node("odd").expect("the node").at;
        assert!(
            at.0 >= left && at.0 <= right,
            "a node nobody fixed should sit in its own pane: {at:?} against \
             {left}..{right}"
        );
    }

    /// What tcs-verify finds is listed as the editor starts, and what the
    /// editor already marks is not listed twice.
    ///
    /// The editor is lazy about a node that is not finished; the rules are
    /// not, and a vehicle would refuse the file. So the startup list says what
    /// tcs-verify says about it -- in its words -- beside the editor's own
    /// rows: its errors among the errors, and its warnings, which are what an
    /// unfinished drawing looks like, among the concerns.
    #[test]
    fn the_startup_list_says_what_tcs_verify_says() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "device_groups:\n  - name: idle\n    polling_interval: 3 s\n\
             devices:\n  - type i2c:\n      - manufacturer unknown:\n          \
             - part unk-1:\n              - device: a\n                \
             world-out: gateway.a\n\
             gateways:\n  - type gateway_radio:\n      - gateway: gateway\n        \
             world-in: [a]\n",
        )
        .expect("a configuration with an empty group and an unfinished node");

        let editor = Editor::open(&path, dividers()).expect("it opens");
        let (troubles, unfinished) = errors_of(&editor);
        let said: Vec<&str> =
            troubles.iter().map(|t| t.said.as_str()).collect();

        // The empty group is the editor's own fault and the rules' too: one
        // row, the editor's, which offers to delete it.
        assert_eq!(
            said.iter().filter(|said| said.contains("\"idle\"")).count(),
            1,
            "{said:#?}"
        );

        // The unfinished node is the rules' alone, and it is a concern about
        // the node, said as tcs-verify says it, and not an error.
        let report =
            tcsverify::verify(&path, None, tcsverify::Limits::EVERYTHING);
        // Not a terminal's: those are listed from the graph, with the ones
        // marked optional, as the test below says.
        let warning = report
            .findings
            .iter()
            .find(|f| {
                f.severity == Severity::Warning
                    && !matches!(
                        f.problem,
                        Some(Problem::UnlinkedTerminal { .. })
                    )
            })
            .expect("tcs-verify should warn about the unfinished node");
        assert!(
            unfinished.iter().any(|concern| matches!(concern,
                Concern::Unfinished { node, said }
                    if node == "a" && *said == warning.message)),
            "{warning} should be a concern: {unfinished:#?}"
        );
        assert!(
            !troubles.iter().any(|t| t.said.contains(&warning.message)),
            "{warning} is not an error: {said:#?}"
        );

        // And every error tcs-verify reports is in the list, in its words.
        for finding in &report.findings {
            if finding.severity == Severity::Warning {
                continue;
            }
            let listed =
                troubles.iter().any(|t| t.said.ends_with(&finding.message))
                    || finding
                        .problem
                        .as_ref()
                        .is_some_and(|p| said_already(p, &editor.faults()));
            assert!(listed, "{finding} is not listed: {said:#?}");
        }
    }

    /// The concerns' list puts its terminals under headings: those not
    /// marked optional, then those marked, and each page's under its own;
    /// each row numbered by its concern's place, and offering to mark or
    /// unmark it.
    #[test]
    fn the_concerns_list_heads_the_terminals_by_page() {
        let terminal = |node: &str, optional: bool| Concern::Terminal {
            node: node.to_string(),
            terminal: "moc-in".to_string(),
            optional,
        };
        let zone = Qualified::of("probe", &Some("zone".to_string())).absolute();
        let shown = vec![
            Concern::NothingLeaves {
                node: "k".to_string(),
            },
            terminal("sensor", false),
            terminal(&zone, false),
            terminal("ground", true),
        ];
        let rows = concern_rows(&shown);
        let said: Vec<(String, bool, i32, i32)> = rows
            .iter()
            .map(|r| (r.said.to_string(), r.heading, r.depth, r.which))
            .collect();
        let heading = |said: &str, depth| (said.to_string(), true, depth, -1);
        assert_eq!(
            said,
            vec![
                (shown[0].describe(), false, 0, 0),
                heading("Terminals with nothing linked to them", 0),
                heading("The top page", 1),
                (shown[1].describe(), false, 2, 1),
                heading("Subdiagram \"zone\"", 1),
                (shown[2].describe(), false, 2, 2),
                heading(
                    "Terminals marked optional, meant to be left unlinked",
                    0
                ),
                heading("The top page", 1),
                (shown[3].describe(), false, 2, 3),
            ]
        );
        assert!(rows[3].terminal && !rows[3].optional);
        assert!(rows[8].terminal && rows[8].optional);
        assert!(!rows[0].terminal);
    }

    /// A node just placed is not an error: the errors button counts what is
    /// wrong, and a node with no line on it and its fields still empty is
    /// what every node is when it is placed. Both of tcs-verify's warnings
    /// about it are concerns instead, and no line of the errors' menu starts
    /// with the path the session was given.
    #[test]
    fn a_node_just_placed_is_a_concern_and_not_an_error() {
        let where_ = tempfile::tempdir().expect("a directory");
        let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/battery");
        for file in ["battery.ytcs", "battery.xtce"] {
            std::fs::copy(example.join(file), where_.path().join(file))
                .expect("the battery example is copied");
        }
        let path = where_.path().join("battery.ytcs");
        let mut editor = Editor::open(&path, dividers()).expect("it opens");
        let (troubles, _) = errors_of(&editor);
        assert!(troubles.is_empty(), "{troubles:#?}");

        editor.edit(Edit::AddNode {
            name: "log-1".to_string(),
            node_type: "log".to_string(),
            home: None,
        });
        let (troubles, unfinished) = errors_of(&editor);
        assert!(troubles.is_empty(), "nothing is wrong yet: {troubles:#?}");
        let kinds: Vec<String> = unfinished
            .iter()
            .filter(|concern| concern.node() == "log-1")
            .map(|concern| concern.kind())
            .collect();
        assert!(
            kinds.contains(&"unfinished".to_string())
                && kinds.contains(&"unlinked".to_string()),
            "both warnings should be concerns: {unfinished:#?}"
        );
        let (raised, _) = editor.document().concerns_with(&unfinished);
        assert!(
            raised.iter().any(|concern| concern.node() == "log-1"),
            "and counted on the concerns button: {raised:#?}"
        );
        assert!(
            raised
                .iter()
                .all(|concern| !concern.describe().starts_with('/')),
            "{raised:#?}"
        );
    }

    /// An error tcs-verify finds that is not about a node starts with the
    /// file's name and the line, and not with the path the session was
    /// given, which would fill the menu's line before it said anything.
    #[test]
    fn an_error_in_a_file_is_said_by_the_file_name() {
        let finding = tcsverify::Finding {
            file: std::path::PathBuf::from(
                "/home/someone/battery/battery-sim.yaml",
            ),
            line: 97,
            message: "\"shunt\" cannot be simulated".to_string(),
            severity: Severity::Error,
            problem: None,
        };
        assert_eq!(
            said_where(&finding, false),
            "battery-sim.yaml:97: \"shunt\" cannot be simulated"
        );
        assert_eq!(said_where(&finding, true), "\"shunt\" cannot be simulated");
    }

    /// A configuration that is not there yet has nothing wrong with it.
    #[test]
    fn a_new_configuration_starts_with_nothing_to_say() {
        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Editor::open(&where_.path().join("new.ytcs"), dividers())
            .expect("it opens");
        let (errors, warnings) = verified(&editor);
        assert!(errors.is_empty() && warnings.is_empty());
    }

    /// The startup warning says which kinds of error there are, and not
    /// each error: attribute errors, link errors, both, or others alone.
    #[test]
    fn the_startup_warning_says_only_what_kinds_of_error_there_are() {
        let trouble = |fix: Fix, said: &str| Trouble {
            at: None,
            node: String::new(),
            said: said.to_string(),
            fix,
        };
        let node = trouble(Fix::Node, "\"a\": address 0x999 is too big");
        let line = trouble(
            Fix::Line(Link::new("a", "nowhere", None)),
            "a line to nowhere",
        );
        let group = trouble(Fix::Group("idle".into()), "idle is empty");

        assert_eq!(errors_said(&[]), "", "nothing to warn of");
        let said = errors_said(std::slice::from_ref(&node));
        assert!(said.contains("attribute values"), "{said}");
        assert!(!said.contains("links"), "{said}");
        assert!(!said.contains("0x999"), "not the error itself: {said}");
        let said = errors_said(std::slice::from_ref(&line));
        assert!(said.contains("links") && !said.contains("attribute"));
        let said = errors_said(&[node, line, group.clone()]);
        assert!(said.contains("attribute values") && said.contains("links"));
        assert!(said.contains("other errors"), "{said}");
        let said = errors_said(&[group]);
        assert!(said.contains("has errors"), "{said}");
        assert!(said.contains("errors button"), "where to find them: {said}");
    }

    /// Each heading of each selection panel is in alphabetical order.
    ///
    /// A palette is a thing people look in rather than read, and the order it
    /// had was the order the type table happens to declare things in -- which
    /// is no order at all to somebody hunting for `rpmsg`. Within a heading
    /// and not across the panel: a heading is a statement about the entries
    /// under it, and a list sorted past its headings would file a device under
    /// whichever heading its first letter landed in.
    #[test]
    fn every_panel_is_in_alphabetical_order_under_each_heading() {
        for pane in [Pane::Gateway, Pane::Vehicle, Pane::Devices] {
            let rows = rows_from(pane, descriptions());
            let mut heading = String::new();
            let mut under: Vec<String> = Vec::new();
            let check = |heading: &str, under: &mut Vec<String>| {
                let mut sorted = under.clone();
                sorted.sort_by_key(|name| name.to_lowercase());
                assert_eq!(
                    *under,
                    sorted,
                    "{}, under \"{heading}\", is not in alphabetical order",
                    pane.label()
                );
                under.clear();
            };

            for row in &rows {
                if row.is_heading {
                    check(&heading, &mut under);
                    heading = row.heading.to_string();
                    continue;
                }
                under.push(row.node.name.to_string());
            }
            check(&heading, &mut under);
            assert!(!rows.is_empty(), "{} offers nothing", pane.label());
        }
    }

    /// The three selection panes offer every type the editor can place, and
    /// each type in exactly one of them.
    ///
    /// A type missing from all three is a type nobody can place, which is a
    /// failure a person would find only by going looking for it. A type in two
    /// of them would be a type whose pane depends on which list it was pressed
    /// in, and the pane is what says what the node is allowed to be.
    #[test]
    fn the_selection_panes_offer_every_node_type_once() {
        let mut offered: Vec<String> = Vec::new();
        for pane in [Pane::Gateway, Pane::Vehicle, Pane::Devices] {
            let rows = rows_of(pane);

            // Grouped, and every shape sits under a heading rather than above
            // the first one.
            assert!(
                rows[0].is_heading,
                "a selection pane does not start with a family"
            );
            let headings: Vec<String> = rows
                .iter()
                .filter(|r| r.is_heading)
                .map(|r| r.heading.to_string())
                .collect();
            // No family twice, which would mean the table had gone out of
            // family order and the pane was showing one group as two.
            let mut once = headings.clone();
            once.sort();
            once.dedup();
            assert_eq!(once.len(), headings.len(), "a family is listed twice");

            for row in rows.iter().filter(|r| !r.is_heading) {
                let spelling = row.node.node_type.to_string();
                let t = NodeType::ALL
                    .iter()
                    .find(|t| t.spelling() == spelling)
                    .copied()
                    .unwrap_or_else(|| panic!("{spelling} is not a type"));
                assert_eq!(
                    pane_of(t.spelling()),
                    pane,
                    "{spelling} is offered in the wrong selection pane"
                );
                assert!(
                    headings.contains(&t.family().to_string()),
                    "{spelling} has no heading above it"
                );
                offered.push(spelling);
            }
        }

        // Every type is offered somewhere, and a type the description tree
        // says nothing about is offered exactly once -- as itself. A type the
        // tree describes is offered once per description instead, which is
        // what the test below is about.
        for t in NodeType::ALL {
            let how_many =
                offered.iter().filter(|said| *said == t.spelling()).count();
            let described = descriptions()
                .iter()
                .filter(|one| one.node_type == t.spelling())
                .count();
            assert_eq!(
                how_many,
                described.max(1),
                "{} is offered {how_many} times and has {described} \
                 descriptions",
                t.spelling()
            );
        }
    }

    /// The description tree is what each pane offers.
    ///
    /// A type the tree describes is offered as its descriptions and not as
    /// itself: `compute` is one node type, and the tree turns it into `mean`,
    /// `thermostat`, `to_kelvin` and `process`. Each entry is named after the
    /// description and carries what the description answers for it, so placing
    /// one puts down a compute node that is already a mean.
    ///
    /// Every pane, now that every type is described: a device kind and the
    /// ground link have a description apiece, which is where their terminals
    /// are declared, and each is offered in its own pane under its own name.
    #[test]
    fn the_vehicle_pane_offers_what_the_tree_describes() {
        let tree = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("share/nodes");
        let (described, trouble) =
            nodes::read_tree(&tree).expect("the tree has no loop");
        assert_eq!(trouble, Vec::<String>::new());

        // Every description is offered, in whichever pane its type belongs to.
        let everywhere: Vec<String> =
            [Pane::Gateway, Pane::Vehicle, Pane::Devices]
                .into_iter()
                .flat_map(|pane| {
                    rows_from(pane, &described)
                        .into_iter()
                        .filter(|row| !row.is_heading)
                        .map(|row| row.node.name.to_string())
                        .collect::<Vec<String>>()
                })
                .collect();
        for one in &described {
            assert!(
                everywhere.contains(&one.node),
                "{} is not offered: {everywhere:?}",
                one.node
            );
        }

        let rows = rows_from(Pane::Vehicle, &described);
        let named: Vec<String> = rows
            .iter()
            .filter(|row| !row.is_heading)
            .map(|row| row.node.name.to_string())
            .collect();
        // And the bare type is not offered beside them: a compute node with no
        // function is refused until somebody types one in.
        assert!(!named.contains(&"compute".to_string()), "{named:?}");
        // A page of its own is in no description -- what a page holds is what
        // has terminals -- so it is still offered as itself.
        assert!(named.contains(&"subdiagram".to_string()), "{named:?}");

        // What a placed node is given, as the one string a callback carries.
        let voter = rows
            .iter()
            .find(|row| row.node.name == "vote")
            .expect("the vote entry");
        assert_eq!(voter.node.node_type, "compute");
        assert_eq!(voter.sets, "function=vote");
        assert_eq!(
            stated(&voter.sets),
            vec![("function".to_string(), "vote".to_string())]
        );

        // With no tree at all the pane is what it was before there was one:
        // every type offered as itself. An editor whose descriptions are not
        // installed is an editor, not a blank palette.
        let bare: Vec<String> = rows_from(Pane::Vehicle, &[])
            .iter()
            .filter(|row| !row.is_heading)
            .map(|row| row.node.name.to_string())
            .collect();
        assert!(bare.contains(&"compute".to_string()), "{bare:?}");
        assert!(bare.contains(&"null-gateway".to_string()), "{bare:?}");
        assert!(bare.contains(&"tee-device".to_string()), "{bare:?}");
        assert!(!bare.contains(&"mean".to_string()), "{bare:?}");
    }

    /// Every outline the views carry is one the markup draws.
    ///
    /// The word is the whole of the agreement between `style` and the markup:
    /// an outline spelled one way here and another way there is drawn as a
    /// plain square, silently, because the markup's last branch is the one
    /// with no test on it. A path for the shapes a corner radius cannot draw
    /// is the same seam twice over -- the word and the data have to arrive
    /// together -- so both are checked here, against the markup itself.
    #[test]
    fn every_outline_is_one_the_markup_knows() {
        let markup = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("ui/main.slint"),
        )
        .expect("the markup this binary was built from");

        for kind in style::NodeType::ALL {
            let view =
                view_of("n", kind.spelling(), None, (0, 0), None, false, None);
            let outline = view.outline.to_string();
            // One of three means, and exactly one. A path is how the markup
            // asks about a shape a corner radius cannot draw, so a type
            // carrying one is drawn whatever its word says. Square is the
            // branch with nothing to test: the markup asks about every other
            // radius outline and draws a square when none of them answers, so
            // it is the one word agreed to by being absent. Everything else
            // has to be asked about by name.
            let shaped = !view.shape.is_empty()
                || outline == "square"
                || markup.contains(&format!("node.outline == \"{outline}\""));
            assert!(
                shaped,
                "{} is drawn as {outline:?} with no path, and the markup never \
                 asks about that word",
                kind.spelling()
            );
            // And the path the view carries is the one the table drew. Which
            // outlines need a path is style's own question, asked by its own
            // test; this is the handover, which is the part that can go wrong
            // here -- a shape left out of the view is an outline drawn as a
            // plain square with nothing to say so.
            let drawn = kind.appearance();
            assert_eq!(
                view.shape.to_string(),
                style::shape_of(drawn.outline, drawn.size),
                "{}'s path did not reach its view",
                kind.spelling()
            );
        }
    }

    /// Nothing in the palette is the error colour.
    ///
    /// Orange is reserved for faults, and the palette holds no faults, so an
    /// orange swatch in it would be the reservation being broken. Checked
    /// against the colours the window is actually given rather than against
    /// the table, so that a mistake in `tint_of` is caught too.
    #[test]
    fn the_palette_holds_no_error_colour() {
        let error = colour(ERROR_TINT);
        for pane in [Pane::Gateway, Pane::Vehicle, Pane::Devices] {
            for row in rows_of(pane) {
                if row.is_heading {
                    continue;
                }
                let view = row.node;
                assert!(!view.faulty, "a palette entry is marked faulty");
                assert_ne!(
                    view.tint, error,
                    "{} is painted the error colour",
                    view.node_type
                );
            }
        }
    }

    /// The apps take the device colours again from the top, and the other
    /// devices keep the colours they had before there were apps.
    #[test]
    fn the_apps_reuse_the_device_colours_in_order() {
        let devices = [
            "can",
            "device-file",
            "gpio_in",
            "hdlc",
            "i2c",
            "iio",
            "network",
            "rpmsg",
            "serial",
            "spi",
        ];
        for (rung, name) in devices.iter().enumerate() {
            assert_eq!(tint_of(name), DEVICE_RUNGS[rung], "{name}");
        }
        assert_eq!(tint_of("app_all_dev"), DEVICE_RUNGS[0]);
        assert_eq!(tint_of("app_dev"), DEVICE_RUNGS[1]);
        // And the two kinds of discrete lines that came when the one was
        // split, after the sensors on a thermal mass: colours in use, and
        // gpio_in keeping the one gpio had.
        assert_eq!(tint_of("gpio_inout"), DEVICE_RUNGS[4]);
        assert_eq!(tint_of("gpio_out"), DEVICE_RUNGS[5]);
    }

    /// Every tint is a colour, and no two types share one closely enough to
    /// be mistaken.
    ///
    /// Colour is the redundant channel rather than the distinguishing one, so
    /// this is not a requirement -- two types may share a tint and still be
    /// told apart. What it does catch is a typo in a hex value that makes a
    /// tint black or invisible.
    #[test]
    fn every_tint_is_a_visible_colour() {
        for t in NodeType::ALL {
            let hex = tint_of(t.spelling());
            assert!(hex.starts_with('#') && hex.len() == 7, "{hex}");
            let c = colour(&hex);
            assert_ne!(
                (c.red(), c.green(), c.blue()),
                (0xff, 0xff, 0xff),
                "{} is painted white on a white canvas",
                t.spelling()
            );
        }
    }

    /// A node is drawn with the terminals its type has and no others.
    ///
    /// What the canvas says about what may be linked to what, which is the one
    /// thing a reader of a diagram cannot work out from the shapes: a device
    /// is the left-hand end of both streams, so both of its terminals are on
    /// its right, and the ground is the right-hand end, so both of its are on
    /// its left. Checked at the view, which is what the markup draws from.
    #[test]
    fn a_node_is_drawn_with_the_terminals_its_type_has() {
        // Where a node may be, which is where the terminals' places are
        // worked out from: see `style::terminal_at`.
        let at = (pane::node_ceil(0), pane::node_ceil(0));
        let view = |node_type: &str| {
            view_of("x", node_type, None, at, None, false, None)
        };

        // A device: what the ground sends arrives, and its readings leave.
        let sensor = view("i2c");
        assert!(sensor.moc_in.shown && sensor.world_out.shown);
        assert!(!sensor.moc_out.shown && !sensor.world_in.shown);
        // Both on its right, and the arrows point the way the data travels:
        // its own readings leave along the top going right, and what asks for
        // them arrives along the bottom going left.
        assert!(sensor.moc_in.x > sensor.width / 2.0);
        assert!(sensor.world_out.x > sensor.width / 2.0);
        assert!(sensor.world_out.y < sensor.moc_in.y);
        assert!(!sensor.moc_in.rightward && sensor.world_out.rightward);

        // The ground: the other end of both, and both on its left.
        let gateway = view("gateway_radio");
        assert!(gateway.moc_out.shown && gateway.world_in.shown);
        assert!(!gateway.moc_in.shown && !gateway.world_out.shown);
        assert!(gateway.moc_out.x < gateway.width / 2.0);
        assert!(gateway.world_in.x < gateway.width / 2.0);
        assert!(gateway.world_in.y < gateway.moc_out.y);

        // A page has all four: what is inside it may have any of them, and
        // nothing out here knows which -- so a line can be drawn to a page
        // either way on either stream.
        let page = view("subdiagram");
        for terminal in
            [&page.moc_in, &page.moc_out, &page.world_in, &page.world_out]
        {
            assert!(terminal.shown);
        }

        // A type this build does not know has none. The shape already says it
        // cannot be placed; four arrows on it would be four claims about a
        // type nothing here can describe -- and there is nothing to be gained
        // by letting a line be drawn to one.
        let unknown = view("contraption");
        assert!(!unknown.moc_in.shown && !unknown.world_out.shown);

        // Every terminal is drawn inside its node, which is what makes the box
        // a person presses and the box a link arrives at the same box.
        for (node, terminal) in [
            (&sensor, &sensor.moc_in),
            (&sensor, &sensor.world_out),
            (&gateway, &gateway.moc_out),
            (&gateway, &gateway.world_in),
        ] {
            assert!(terminal.x >= 0.0 && terminal.y >= 0.0);
            assert!(terminal.x + style::TERMINAL.0 as f32 <= node.width);
            assert!(terminal.y + style::TERMINAL.1 as f32 <= node.height);
        }
    }

    /// No line can be mistaken for something being wrong.
    ///
    /// Orange is reserved for faults, and a line is the one thing on the
    /// canvas drawn in a hue family's own colour at full strength across the
    /// whole sheet: a line in the fault's own corner of the colour space
    /// reads as a warning about the connection it draws. It was red once, and
    /// the device family, the reddish one, went to the mauves to stay clear
    /// of it; orange is further still from both lines.
    ///
    /// Thirty-five is the floor, where ten is "clearly two colours": a line
    /// has to be unmistakable rather than merely distinguishable, because
    /// nobody compares it with a fault side by side. Asked under each of the
    /// four ways of seeing, since a dichromacy is exactly what collapses a red
    /// and a green into one another.
    ///
    /// The node bodies are *not* held to this. A faulty node is drawn in the
    /// fault's colour and in the one shape no real type uses, so what says it
    /// is wrong is the shape as much as the colour -- which is the rule that
    /// lets a dark green body exist at all. A line has no second channel.
    #[test]
    fn no_line_is_mistakable_for_a_fault() {
        for scheme in Scheme::ALL {
            use sight::{difference, seen, Sight};

            let painted = |hex: &str| {
                let c = colour(&shown(scheme, hex));
                (c.red(), c.green(), c.blue())
            };
            let fault = painted(ERROR_TINT);

            for (what, line) in
                [("device", DEVICE_LINE), ("gateway", GATEWAY_LINE)]
            {
                for sight in Sight::ALL {
                    let apart = difference(
                        seen(painted(line), sight),
                        seen(fault, sight),
                    );
                    assert!(
                    apart >= 35.0,
                    "the {what} line is {apart:.1} from the fault orange under \
                     {sight:?}, which is close enough to read as one"
                );
                }
            }
        }
    }

    /// Each panel's nodes are a ramp from its own line, darkening down the
    /// panel in alphabetical order.
    ///
    /// The rule the body colours are derived by rather than chosen: a panel
    /// starts twelve CIE units below the line that carries its data -- the
    /// vehicle panel below both lines, having none of its own -- and steps
    /// darker for each node in turn. A reader finds a node in a panel by how
    /// dark it is, and a panel reads as one family.
    ///
    /// Twelve for the first step and not the eight the tiers ask, because the
    /// ground station's line and its bodies are the same hue: at one hue a
    /// step in lightness *is* the difference between two colours, and twelve
    /// is the floor this scheme holds.
    ///
    /// A panel with more nodes than rungs starts again at its first colour,
    /// so two nodes of one panel may share one -- which is allowed because
    /// colour is the redundant channel here. Nothing wraps today: the longest
    /// panel has ten nodes and ten rungs, and the test says so, so that the
    /// day an eleventh device kind is added somebody sees the wrap happen
    /// rather than discovering two identical swatches.
    #[test]
    fn every_panel_is_a_ramp_from_its_own_line() {
        for scheme in Scheme::ALL {
            use sight::{contrast, difference, lightness, seen, Sight};

            let painted = |hex: &str| {
                let c = colour(&shown(scheme, hex));
                (c.red(), c.green(), c.blue())
            };
            let mark = painted(MARK);

            for (pane, rungs, from) in [
                (Pane::Gateway, GATEWAY_RUNGS, GATEWAY_LINE),
                (Pane::Devices, DEVICE_RUNGS, DEVICE_LINE),
                // The vehicle panel has no line of its own, so it starts below
                // the darker of the two that cross it.
                (Pane::Vehicle, VEHICLE_RUNGS, DEVICE_LINE),
            ] {
                let order = ramp_order(pane);
                assert!(
                    !order.is_empty(),
                    "the {} panel offers nothing",
                    pane.label()
                );

                // Alphabetical, the rest, then the apps, then the types that came
                // after them, which is the order the ramp is walked in: see
                // ramp_order.
                let mut sorted = order.clone();
                sorted.sort_by_key(|name| {
                    let t = NodeType::ALL
                        .into_iter()
                        .find(|t| t.spelling() == *name)
                        .expect("a type of its own");
                    (came_later(t), *name)
                });
                assert_eq!(
                    order,
                    sorted,
                    "the {} panel is out of order",
                    pane.label()
                );

                // The first rung is darker than the line, by the eight the tiers
                // ask -- and twelve *apart* from it, which is the rule that
                // actually binds and the reason the first step is bigger than the
                // ones after it. Lightness carries the whole of that difference
                // for the ground station, whose line and body are one hue; for
                // the others the hue helps, so their first rung needs less
                // lightness to make the twelve.
                let first = beyond(scheme, painted(from), painted(rungs[0]));
                assert!(
                first >= 8.0,
                "{scheme:?}: the {} panel starts {first:.1} beyond its line, \
                 and the tier is 8",
                pane.label()
            );
                for sight in Sight::ALL {
                    let apart = difference(
                        seen(painted(rungs[0]), sight),
                        seen(painted(from), sight),
                    );
                    assert!(
                    apart >= 12.0,
                    "the {} panel's first node is {apart:.1} from the line it \
                     comes below, under {sight:?}",
                    pane.label()
                );
                }

                // And each rung is darker than the one before, by enough to be
                // seen beside it: two and a half units, where two is "the same
                // colour in two printings".
                for pair in rungs.windows(2) {
                    let step =
                        beyond(scheme, painted(pair[0]), painted(pair[1]));
                    assert!(
                        step >= 2.5,
                        "{scheme:?}: two rungs of the {} panel are {step:.1} \
                     apart in lightness",
                        pane.label()
                    );
                }

                // Every rung stays above the floor where the three families stop
                // being told apart, and every rung can be written on.
                for rung in rungs {
                    let body = painted(rung);
                    // At 13 of lightness on the light palette; at 87 on the
                    // dark, where the families converge towards white.
                    let bound = match scheme {
                        Scheme::Light => lightness(body) >= 13.0,
                        Scheme::Dark => lightness(body) <= 87.0,
                    };
                    assert!(
                        bound,
                        "{scheme:?}: a rung of the {} panel is at {:.1} of \
                     lightness, past where the families converge",
                        pane.label(),
                        lightness(body)
                    );
                    let legible = contrast(mark, body);
                    assert!(
                    legible >= 4.5,
                    "a rung of the {} panel reads {legible:.2} against its own \
                     label",
                    pane.label()
                );
                }

                // The ramp is walked in order, and wraps where it runs out.
                for (at, name) in order.iter().enumerate() {
                    assert_eq!(
                        tint_of(name),
                        rungs[at % rungs.len()],
                        "{name} should take rung {} of the {} panel",
                        at % rungs.len(),
                        pane.label()
                    );
                }
                // Two of the three panels wrap, and that is said here
                // deliberately, which is what this assertion is for. The vehicle
                // has seven types since the three apps joined the computation, the
                // pass-through and the log, and four rungs; the devices have
                // twelve since the two that are programs joined the ten kinds of
                // hardware, and ten rungs. The apps are the ones that wrap, taking
                // the top of the ramp again, so the types that were there first
                // keep the colours they had. Allowed because colour is the fourth
                // channel in this scheme and not the first -- every pair of types
                // differs in two things that are not colour, which
                // `every_pair_of_types_differs_in_two_things_that_are_not_colour`
                // in `style::tests` is the statement of -- so two nodes
                // sharing a tint are still two shapes nobody can confuse. The
                // ramp is walked in order either way, which the loop above is
                // what checks.
                // And the gateway panel, since the F´ gateway joined the ground
                // station: two types and one rung, the two being told apart by
                // their edge and their label rather than by colour.
                if !matches!(
                    pane,
                    Pane::Vehicle | Pane::Devices | Pane::Gateway
                ) {
                    assert!(
                    order.len() <= rungs.len(),
                    "the {} panel has {} nodes and {} rungs, so it wraps -- \
                     which is allowed, and this is where to say so \
                     deliberately",
                    pane.label(),
                    order.len(),
                    rungs.len()
                );
                }
            }
        }
    }

    /// No two colours of the whole scheme look alike to anybody.
    ///
    /// Every pair of it: the three working panes, the two link lines and the
    /// fifteen node bodies, under normal vision and under each of the three
    /// dichromacies. Twenty colours rather than the fifteen this used to ask
    /// about, because a line is a colour a reader has to tell from the bodies
    /// at either end of it and from the sheet it is drawn on -- and two of
    /// them did not: the ground station's body was nine and a half from the
    /// line arriving at it.
    ///
    /// Checked against the colours the window is actually given rather than
    /// against the intention. Twenty colours in three hue families is well
    /// past what care at the keyboard would keep true: a tint nudged by hand
    /// would be a near-copy of another under one of the three dichromacies,
    /// and nobody with normal vision would see it.
    ///
    /// The floor is twelve CIE units, where two or three is "the same colour
    /// in two printings" and ten is "clearly two colours". So a pair anybody
    /// can tell apart is a pair everybody can tell apart, with something in
    /// hand.
    ///
    /// Twelve, where the bodies alone managed fourteen, and the two units are
    /// what the three tiers cost. The bodies now have to be darker than the
    /// lines as well as apart from each other -- see
    /// `the_palette_runs_from_the_pane_through_the_line_to_the_bodies` -- which
    /// takes the top off the range they had: six of them moved down to make
    /// room, and the closest pair that is left is an olive and a gold at 12.2.
    /// A failure here means the search has to be run again rather than a value
    /// nudged.
    #[test]
    fn no_two_colours_of_the_scheme_look_alike() {
        for scheme in Scheme::ALL {
            use sight::{difference, seen, Sight};

            let painted = |hex: &str| {
                let c = colour(&shown(scheme, hex));
                (c.red(), c.green(), c.blue())
            };

            // Everything on the canvas, each tagged with the panel whose ramp it
            // belongs to -- or none, for the panes and the lines, which belong to
            // no ramp.
            type Rgb = (u8, u8, u8);
            let mut scheme: Vec<(String, Option<Pane>, Rgb)> = Vec::new();
            for pane in [Pane::Gateway, Pane::Vehicle, Pane::Devices] {
                scheme.push((
                    format!("the {} pane", pane.label()),
                    None,
                    painted(&ground_of(style::ground_of(pane))),
                ));
            }
            scheme.push((
                "the device line".to_string(),
                None,
                painted(DEVICE_LINE),
            ));
            scheme.push((
                "the gateway line".to_string(),
                None,
                painted(GATEWAY_LINE),
            ));
            for t in NodeType::ALL {
                scheme.push((
                    t.spelling().to_string(),
                    Some(pane_of(t.spelling())),
                    painted(&tint_of(t.spelling())),
                ));
            }

            let mut closest =
                (f64::MAX, Sight::Normal, String::new(), String::new());
            for (i, (one, mine, a)) in scheme.iter().enumerate() {
                for (two, theirs, b) in &scheme[i + 1..] {
                    // Two nodes of one panel are the exemption, and it is
                    // arithmetic rather than a relaxation somebody chose: a
                    // panel's bodies are a ramp down from its own line -- see
                    // `tint_of` -- so neighbours in it are three or four units
                    // apart by construction. Ten steps of twelve would want a
                    // hundred and twenty units of lightness out of the
                    // eighty-seven there are. What tells two nodes of one panel
                    // apart is the shape, the edge, the border width, the size
                    // and the label, two of which differ for every pair; what
                    // their colour says is which panel they are in and how far
                    // down it they sit.
                    if mine.is_some() && mine == theirs {
                        continue;
                    }
                    for sight in Sight::ALL {
                        let apart =
                            difference(seen(*a, sight), seen(*b, sight));
                        if apart < closest.0 {
                            closest = (apart, sight, one.clone(), two.clone());
                        }
                    }
                }
            }

            let (apart, sight, a, b) = closest;
            assert!(
                apart >= 12.0,
                "{a} and {b} are only {apart:.1} apart to a reader with \
             {sight:?}, and the floor is 12"
            );
        }
    }

    /// Every node is legible on its own pane, and is in that pane's family.
    ///
    /// Which is the other half of what a colour is for here. A node is drawn
    /// on a tinted ground rather than on white, so "is this colour usable" is
    /// a question about the pair: three to one is the threshold for something
    /// that is not text, and it is asked of the node against its own pane.
    ///
    /// And the hue says where the node belongs. A device is a dark teal on
    /// pale teal, a vehicle node a green on pale green, the ground
    /// link an azure on pale blue -- so somebody who has learned one pane's
    /// colour can tell at a glance when a node is drawn in the wrong one.
    #[test]
    fn every_node_is_legible_on_its_own_pane_and_in_its_family() {
        for scheme in Scheme::ALL {
            use sight::{chroma, contrast, hue, hue_apart, lightness};

            let painted = |hex: &str| {
                let c = colour(&shown(scheme, hex));
                (c.red(), c.green(), c.blue())
            };

            for t in NodeType::ALL {
                let node = painted(&tint_of(t.spelling()));
                let pane = pane_of(t.spelling());
                let ground = painted(&ground_of(style::ground_of(pane)));

                let against = contrast(node, ground);
                assert!(
                    against >= 3.0,
                    "{} has {against:.2} contrast against the {} pane",
                    t.spelling(),
                    pane.label()
                );
                // Darker than its ground, and by enough to read as something
                // drawn on it rather than as a hole in it.
                assert!(
                    beyond(scheme, ground, node) >= 25.0,
                    "{scheme:?}: {} is {:.0} and its pane is {:.0}",
                    t.spelling(),
                    lightness(node),
                    lightness(ground)
                );
                // And in its own family's hue, which is declared rather than
                // read off the pane: a pane may be near enough neutral to have no
                // hue worth measuring against. See `family_hue`.
                let apart = hue_apart(hue(node), family_hue(pane));
                assert!(
                    apart <= 40.0,
                    "{}'s hue is {apart:.0} degrees from the {} family's",
                    t.spelling(),
                    pane.label()
                );
            }

            // The three families, far enough apart that a reader can tell which
            // one a colour belongs to. Sixty degrees: a hue family spans forty on
            // either side of its own centre, so anything less would let two
            // families overlap and a node's colour would stop saying which pane
            // it belongs in -- which is the whole of what the rule above is for.
            for (one, two) in [
                (Pane::Gateway, Pane::Vehicle),
                (Pane::Gateway, Pane::Devices),
                (Pane::Vehicle, Pane::Devices),
            ] {
                let apart = hue_apart(family_hue(one), family_hue(two));
                assert!(
                    apart >= 60.0,
                    "the {} and {} families are {apart:.0} degrees apart",
                    one.label(),
                    two.label()
                );
            }

            // The three grounds: light, neutral, and far enough apart that
            // somebody with any of the three dichromacies can tell which pane
            // they are looking at.
            use sight::{difference, seen, Sight};
            let grounds: Vec<(Pane, (u8, u8, u8))> =
                [Pane::Gateway, Pane::Vehicle, Pane::Devices]
                    .into_iter()
                    .map(|pane| {
                        (pane, painted(&ground_of(style::ground_of(pane))))
                    })
                    .collect();
            for (pane, ground) in &grounds {
                // A light ground on the light palette; on the dark one, a dark
                // ground, yet lighter than the dark window (8 of lightness), so
                // that a pane is seen as a pane.
                let near = match scheme {
                    Scheme::Light => lightness(*ground) >= 82.0,
                    Scheme::Dark => (16.0..=30.0).contains(&lightness(*ground)),
                };
                assert!(
                    near,
                    "{scheme:?}: the {} pane is {:.0} light, too far from the \
                 window a working pane is a ground on",
                    pane.label(),
                    lightness(*ground)
                );
                assert!(
                chroma(*ground) <= 14.0,
                "the {} pane has a chroma of {:.0}, and a ground is neutral",
                pane.label(),
                chroma(*ground)
            );
            }
            for (i, (one, a)) in grounds.iter().enumerate() {
                for (two, b) in &grounds[i + 1..] {
                    for sight in Sight::ALL {
                        let apart =
                            difference(seen(*a, sight), seen(*b, sight));
                        assert!(
                        apart >= 14.0,
                        "the {} and {} panes are {apart:.1} apart to a reader \
                         with {sight:?}",
                        one.label(),
                        two.label()
                    );
                    }
                }
            }
        }
    }

    /// On a page, a compute node's type line names its function, and any
    /// other node's its type.
    #[test]
    fn a_page_calls_each_computation_by_its_function() {
        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor =
            Editor::open(&where_.path().join("graph.ytcs"), dividers())
                .expect("it opens");
        for (name, node_type, function) in [
            ("ambient", "compute", Some("vote")),
            ("thermostat", "compute", Some("thermostat")),
            ("unsure", "compute", None),
            ("hkeeping", "log", None),
        ] {
            editor.edit(Edit::AddNode {
                name: name.into(),
                node_type: node_type.into(),
                home: None,
            });
            if let Some(function) = function {
                editor.edit(Edit::SetAttribute {
                    node: name.into(),
                    attribute: "function".into(),
                    was: None,
                    now: Some(function.into()),
                });
            }
        }
        let (nodes, _) = views_of(&editor, &None, dividers(), None, None);
        let said: BTreeMap<String, String> = nodes
            .iter()
            .map(|n| (n.name.to_string(), n.type_line.to_string()))
            .collect();
        assert_eq!(said["ambient"], "vote");
        assert_eq!(said["thermostat"], "thermostat");
        assert_eq!(said["unsure"], "compute");
        assert_eq!(said["hkeeping"], "log");
    }

    /// On a subdiagram's page the left margin, its terminals and the lines
    /// that cross it are left of the Physical pane, which is inside the page
    /// beside the devices it joins; the right margin is past the gateway.
    #[test]
    fn a_pages_edge_is_outside_its_physical_pane() {
        let dividers = dividers();
        let physical_left = -dividers.physical as f32;
        let left: Vec<EdgeView> = edge_views(dividers)
            .into_iter()
            .filter(|edge| edge.x < 0.0)
            .collect();
        assert_eq!(left.len(), 2, "world-in and moc-out are on the left");
        for edge in &left {
            assert!(
                edge.x + style::TERMINAL.0 as f32 <= physical_left,
                "{} is in the left margin, past the Physical pane",
                edge.terminal
            );
            // And found there by a click.
            let sub = Some("zone".to_string());
            let middle = (edge.x + 4.0, edge.y + 4.0);
            assert_eq!(
                edge_under(&sub, dividers, middle),
                Some(edge.terminal.as_str()),
            );
        }
        // A line from outside is drawn to the margin's inner side, which is
        // the Physical pane's left edge.
        let (at, _) =
            style::edge_attachment("world-in", inside_f(dividers)).unwrap();
        assert_eq!(at.0, physical_left);
    }

    /// A type the build does not know is drawn, marked, and not crashed on.
    #[test]
    fn an_unknown_type_is_shown_as_a_fault() {
        let view = view_of(
            "mystery",
            "contraption",
            None,
            (0, 0),
            Some("unknown".into()),
            false,
            None,
        );
        assert!(view.faulty);
        assert_eq!(view.tint, colour(ERROR_TINT));
        assert_eq!(view.outline, "square");
        // A square polygon, one whole line, and no second line: the shape
        // nothing real wears, drawn as plainly as it can be.
        assert!(!view.shape.is_empty() && !view.edge.is_empty());
        assert!(view.inner.is_empty());
    }

    /// The panel asks for what a type needs, filled in or not.
    ///
    /// A node just placed holds no attributes at all, and a panel showing
    /// only what it holds would show nothing -- leaving the person who placed
    /// it to know that an I2C device wants a bus and an address.
    #[test]
    fn the_panel_asks_for_what_the_type_needs() {
        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor = Editor::new(&where_.path().join("v.ytcs"));
        editor.edit(Edit::AddNode {
            name: "temp_1".into(),
            node_type: "i2c".into(),
            home: None,
        });

        let (name, node_type, _, fields, _) =
            panel_of(&editor, &None, Some("temp_1"));
        assert_eq!(name, "temp_1");
        assert_eq!(node_type, "i2c");

        let shown: Vec<String> =
            fields.iter().map(|f| f.name.to_string()).collect();
        assert!(shown.contains(&"path".to_string()), "{shown:?}");
        assert!(shown.contains(&"address".to_string()), "{shown:?}");

        // The two it must have say so, and say it whether or not they are
        // filled in: the mark is what the configuration will need, not a
        // complaint about an empty field. The editor is lazy -- see
        // Document::faults -- so an empty one is a question not yet answered.
        for wanted in ["path", "address"] {
            let field = fields.iter().find(|f| f.name == wanted).unwrap();
            assert!(field.required, "{wanted} should be marked");
        }
        let optional = fields.iter().find(|f| f.name == "pec").unwrap();
        assert!(!optional.required);

        // And nothing is wrong with the node, which has nothing in it: the
        // one place that insists is the ground check, where the complaint can
        // name the file and the line.
        assert!(editor.faults().is_empty(), "{:?}", editor.faults());
    }

    /// A filled field shows what it was filled with.
    #[test]
    fn a_filled_field_shows_its_value() {
        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor = Editor::new(&where_.path().join("v.ytcs"));
        editor.edit(Edit::AddNode {
            name: "temp_1".into(),
            node_type: "i2c".into(),
            home: None,
        });
        editor.edit(Edit::SetAttribute {
            node: "temp_1".into(),
            attribute: "path".into(),
            was: None,
            now: Some("/dev/i2c-1".into()),
        });

        let (_, _, _, fields, _) = panel_of(&editor, &None, Some("temp_1"));
        let path = fields.iter().find(|f| f.name == "path").unwrap();
        assert_eq!(path.value, "/dev/i2c-1");
        assert!(path.required, "the bus is one the configuration must state");

        // Half filled in is still not a fault, and the address it has not been
        // given yet is the ground check's to insist on.
        assert!(editor.faults().is_empty(), "{:?}", editor.faults());
    }

    /// An attribute the build does not know about is shown, not dropped.
    ///
    /// A file written by a later build may carry one, and an attribute nobody
    /// can see is one that gets written back out without anybody knowing it is
    /// there.
    #[test]
    fn an_unrecognised_attribute_is_still_shown() {
        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor = Editor::new(&where_.path().join("v.ytcs"));
        editor.edit(Edit::AddNode {
            name: "temp_1".into(),
            node_type: "i2c".into(),
            home: None,
        });
        editor.edit(Edit::SetAttribute {
            node: "temp_1".into(),
            attribute: "future_thing".into(),
            was: None,
            now: Some("7".into()),
        });

        let (_, _, _, fields, _) = panel_of(&editor, &None, Some("temp_1"));
        let extra = fields
            .iter()
            .find(|f| f.name == "future_thing")
            .expect("the unknown attribute should be shown");
        assert_eq!(extra.value, "7");
        assert!(!extra.required);

        // After the declared ones, so the panel asks for what it needs first.
        let at = fields
            .iter()
            .position(|f| f.name == "future_thing")
            .unwrap();
        assert_eq!(at, fields.len() - 1, "it should come last");
    }

    /// The fields the description tree does not describe -- a simulated
    /// device's settings, the `tcspecial` section's parameters -- carry what
    /// the schemas say of them, which the windows show as each field's tip.
    #[test]
    fn the_schemas_describe_what_the_tree_does_not() {
        i_slint_backend_testing::init_no_event_loop();
        let where_ = tempfile::tempdir().expect("a directory");
        let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/battery");
        for file in ["battery.ytcs", "battery.xtce", "battery-sim.yaml"] {
            std::fs::copy(example.join(file), where_.path().join(file))
                .expect("the battery example is copied");
        }
        let mut editor =
            Editor::open(&where_.path().join("battery.ytcs"), dividers())
                .expect("it opens");
        editor
            .open_simulator(&where_.path().join("battery-sim.yaml"))
            .expect("and its simulator file");

        let (_, _, _, fields, _) = panel_of(&editor, &None, Some("monitor"));
        let noise = fields
            .iter()
            .find(|f| f.simulated && f.name == "noise")
            .expect("the simulator's settings are shown");
        assert_eq!(
            noise.about.as_str(),
            about::device_setting("noise").expect("described")
        );

        let window = ParametersWindow::new().expect("a window");
        put_parameters(&window, &editor);
        let shown = window.get_fields();
        let state = shown
            .iter()
            .find(|f| f.name == "state_file")
            .expect("the parameters are shown");
        assert_eq!(
            state.about.as_str(),
            about::parameter("state_file").expect("described")
        );
    }

    /// A node chosen and then removed leaves the panel empty.
    #[test]
    fn the_panel_empties_when_its_node_goes() {
        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor = Editor::new(&where_.path().join("v.ytcs"));
        editor.edit(Edit::AddNode {
            name: "a".into(),
            node_type: "i2c".into(),
            home: None,
        });
        assert_eq!(panel_of(&editor, &None, Some("a")).0, "a");

        editor.edit(Edit::RemoveNode {
            part: None,
            name: "a".into(),
            node_type: "i2c".into(),
            attributes: Vec::new(),
            links: Vec::new(),
            home: None,
        });
        let (name, _, _, fields, _) = panel_of(&editor, &None, Some("a"));
        assert!(name.is_empty(), "the panel showed a node that is not there");
        assert!(fields.is_empty());
    }

    /// Nothing chosen, nothing shown.
    #[test]
    fn the_panel_is_empty_until_something_is_chosen() {
        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Editor::new(&where_.path().join("v.ytcs"));
        for chosen in [None, Some(""), Some("nothing-here")] {
            let (name, _, _, fields, _) = panel_of(&editor, &None, chosen);
            assert!(name.is_empty(), "{chosen:?}");
            assert!(fields.is_empty(), "{chosen:?}");
        }
    }

    /// A node lands on the grid, wherever it was dragged to.
    ///
    /// A millimetre grid: 96/25.4 pixels a step, each point rounded to the
    /// nearest pixel -- 0, 4, 8, 11, 15, 19, 23, 26 and on -- and a node on
    /// every fifth of them, a millimetre short of each line its terminals are
    /// on: 4 mm, 9 mm, 14 mm, which are 15, 34 and 53 pixels.
    #[test]
    fn a_node_lands_on_the_grid() {
        for (dragged, expected) in [
            ((15, 15), (15, 15)),
            ((20, 30), (15, 34)),
            ((30, 40), (34, 34)),
            ((44, 50), (53, 53)),
        ] {
            assert_eq!(snap(dragged), expected, "{dragged:?}");
        }
        // And everything snapped is a place a node may be, and the nearest:
        // never more than half a step away.
        let half =
            (pane::NODE_STEP_MM as f64 * pane::PX_PER_MM / 2.0).ceil() as i32;
        for x in -40..400 {
            let at = snap((x, x)).0;
            assert!(pane::is_on_node_grid(at), "{x} snapped to {at}");
            assert!((at - x).abs() <= half, "{x} snapped to {at}");
        }
        // Every point is its own count of millimetres from the edge, to
        // within the half pixel it is rounded by, however far across the
        // sheet: a grid built by adding a rounded step would drift.
        for mm in 0..=635 {
            let at = pane::grid_point(mm);
            assert!(
                (at as f64 - mm as f64 * pane::PX_PER_MM).abs() <= 0.5,
                "{mm} mm is at {at}"
            );
            assert_eq!(pane::on_grid(at), at, "{mm} mm");
            assert_eq!(
                pane::grid_after(at),
                pane::grid_point(mm + 1),
                "{mm} mm"
            );
            assert_eq!(
                pane::grid_before(at),
                pane::grid_point(mm - 1),
                "{mm} mm"
            );
        }
        // The ground station a new configuration starts with is on it too.
        assert!(
            pane::is_on_node_grid(GATEWAY_PLACE.0)
                && pane::is_on_node_grid(GATEWAY_PLACE.1)
        );
        assert!(GATEWAY_PLACE.0 + style::WIDTH as i32 <= WORKING_WIDTH);
    }

    /// Drawing links into a node that names its inputs fills them in order.
    ///
    /// Which is what makes a mean over three sensors three gestures rather
    /// than three gestures and three pieces of typing.
    #[test]
    fn links_into_a_named_input_fill_the_free_ones() {
        let mut document = Document::new();
        for name in ["a", "b", "c"] {
            document.apply(&Edit::AddNode {
                name: name.into(),
                node_type: "i2c".into(),
                home: None,
            });
        }
        document.apply(&Edit::AddNode {
            name: "mean".into(),
            node_type: "compute".into(),
            home: None,
        });
        document.apply(&Edit::SetAttribute {
            node: "mean".into(),
            attribute: "inputs".into(),
            was: None,
            now: Some("in0,in1,in2".into()),
        });

        for (from, expected) in [("a", "in0"), ("b", "in1"), ("c", "in2")] {
            let input = free_input(&document, "mean");
            assert_eq!(input.as_deref(), Some(expected), "linking {from}");
            document.apply(&Edit::AddLink {
                link: Link::new(from, "mean", input.as_deref()),
            });
        }

        // Full: a fourth link has no free input to take, and the document
        // reports the fault rather than the editor inventing one.
        assert_eq!(free_input(&document, "mean"), None);

        // A node that names no inputs takes a link with none.
        assert_eq!(free_input(&document, "a"), None);
    }

    /// A window shows its own home's nodes and nobody else's.
    #[test]
    fn a_window_shows_only_what_lives_in_it() {
        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor = Editor::new(&where_.path().join("vehicle.ytcs"));

        editor.edit(Edit::AddNode {
            name: "zone".into(),
            node_type: "subdiagram".into(),
            home: None,
        });
        editor.edit(Edit::AddNode {
            name: "gateway".into(),
            node_type: "gateway_radio".into(),
            home: None,
        });
        editor.edit(Edit::AddNode {
            name: "temp_1".into(),
            node_type: "i2c".into(),
            home: Some("zone".into()),
        });

        let (top, _) = views_of(&editor, &None, dividers(), None, None);
        let names: Vec<String> =
            top.iter().map(|n| n.name.to_string()).collect();
        assert_eq!(names, vec!["zone".to_string(), "gateway".to_string()]);

        let (inside, _) =
            views_of(&editor, &Some("zone".into()), dividers(), None, None);
        let names: Vec<String> =
            inside.iter().map(|n| n.name.to_string()).collect();
        assert_eq!(names, vec!["temp_1".to_string()]);

        // The closed box says what is in it, rather than drawing it.
        let box_ = top.iter().find(|n| n.name == "zone").unwrap();
        assert!(box_.openable, "a subdiagram should be openable");
        assert!(
            box_.summary.contains("1 node"),
            "the closed box should say what is inside: {}",
            box_.summary
        );
    }

    /// A link that leaves the page is drawn to the subdiagram's edge, and
    /// says where it goes.
    ///
    /// Left out it would make a subdiagram look unconnected when it is not;
    /// drawn to the node itself it would have to reach into another window.
    #[test]
    fn a_crossing_link_is_drawn_to_the_edge_and_names_its_far_end() {
        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor = Editor::new(&where_.path().join("vehicle.ytcs"));

        editor.edit(Edit::AddNode {
            name: "zone".into(),
            node_type: "subdiagram".into(),
            home: None,
        });
        editor.edit(Edit::AddNode {
            name: "gateway".into(),
            node_type: "gateway_radio".into(),
            home: None,
        });
        editor.edit(Edit::AddNode {
            name: "temp_1".into(),
            node_type: "i2c".into(),
            home: Some("zone".into()),
        });
        editor.edit(Edit::AddLink {
            link: Link::new("zone/temp_1", "gateway", None),
        });

        // Seen from inside the subdiagram: one link, named for where it goes.
        let (_, inside) =
            views_of(&editor, &Some("zone".into()), dividers(), None, None);
        assert_eq!(inside.len(), 1);
        assert_eq!(inside[0].label, "gateway");

        // And seen from the top diagram, where its source is behind the
        // box: drawn from the box's world-out, and named by its own name,
        // the box already saying which file it is in.
        let (_, top) = views_of(&editor, &None, dividers(), None, None);
        assert_eq!(top.len(), 1);
        assert_eq!(top[0].label, "temp_1");
        let link = &editor.document().links[0];
        let at = editor.document().node("zone").expect("the box").at;
        let ((x, y), _) =
            style::attachment("subdiagram", at, "world-out").expect("it");
        assert_eq!(
            ends_of(editor.document(), link, &None, dividers()).from,
            (x, y)
        );
    }

    /// A name is the type, a hyphen and the first free number, and it is
    /// fresh within its own home.
    ///
    /// Two subdiagrams may each hold an i2c, so placing one in each gives
    /// both the first number rather than numbering the second one twice.
    #[test]
    fn a_fresh_name_is_numbered_from_one_and_fresh_where_it_is_placed() {
        let mut document = Document::new();
        assert_eq!(fresh_name(&document, "i2c", &None), "i2c-1");

        document.apply(&Edit::AddNode {
            name: "i2c-1".into(),
            node_type: "i2c".into(),
            home: None,
        });
        assert_eq!(fresh_name(&document, "i2c", &None), "i2c-2");

        // A gap is filled rather than stepped over: the number says which one
        // this is among the ones there are, not how many have ever been
        // placed.
        document.apply(&Edit::AddNode {
            name: "i2c-2".into(),
            node_type: "i2c".into(),
            home: None,
        });
        document.apply(&Edit::RemoveNode {
            part: None,
            name: "i2c-1".into(),
            node_type: "i2c".into(),
            home: None,
            attributes: Vec::new(),
            links: Vec::new(),
        });
        assert_eq!(fresh_name(&document, "i2c", &None), "i2c-1");

        // In a subdiagram, the first number is free again.
        let zone = Some("zone".to_string());
        assert_eq!(fresh_name(&document, "i2c", &zone), "i2c-1");
    }

    /// A link's ends are placed on the terminals it is attached to.
    ///
    /// Which is the drawing the canvas is for: the readings leave a device by
    /// its `world-out`, in its upper right corner, and arrive at the
    /// computation by its `world-in`, in that node's upper left -- so the
    /// line runs rightward along the top of both, the way the data goes and
    /// the way the panes are arranged. It used to leave the middle of the
    /// source's right edge and arrive at the middle of the target's left edge,
    /// which was the only thing a line could do before terminals.
    #[test]
    fn a_link_is_drawn_between_its_nodes() {
        use journal::{Edit, Link};

        let mut document = Document::new();
        document.apply(&Edit::AddNode {
            name: "a".into(),
            node_type: "i2c".into(),
            home: None,
        });
        document.apply(&Edit::AddNode {
            name: "b".into(),
            node_type: "compute".into(),
            home: None,
        });
        document.apply(&Edit::MoveNode {
            node: "a".into(),
            was: (0, 0),
            now: (10, 20),
        });
        document.apply(&Edit::MoveNode {
            node: "b".into(),
            was: (0, 0),
            now: (300, 40),
        });
        document.apply(&Edit::AddLink {
            link: Link::new("a", "b", Some("in0")),
        });

        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor = Editor::new(&where_.path().join("v.ytcs"));
        for edit in [
            Edit::AddNode {
                name: "a".into(),
                node_type: "i2c".into(),
                home: None,
            },
            Edit::AddNode {
                name: "b".into(),
                node_type: "compute".into(),
                home: None,
            },
            // The device to the left of the computation, which is where
            // the panes put it: devices are the leftmost working pane and
            // the vehicle's own graph is the middle one.
            Edit::MoveNode {
                node: "a".into(),
                was: (0, 0),
                now: (24, 24),
            },
            Edit::MoveNode {
                node: "b".into(),
                was: (0, 0),
                now: (400, 40),
            },
            Edit::AddLink {
                link: Link::new("a", "b", Some("in0")),
            },
        ] {
            editor.edit(edit);
        }

        let (_, links) = views_of(&editor, &None, dividers(), None, None);
        assert_eq!(links.len(), 1);
        let view = &links[0];

        // It starts on the device's own `world-out` terminal, which is the
        // right edge of its upper right corner, and finishes on the
        // computation's `world-in`, the left edge of its upper left
        // corner -- so the line touches both boxes it joins and crosses
        // neither shape.
        let ((start_x, start_y), leaves_right) =
            style::attachment("i2c", (24, 24), "world-out")
                .expect("a device's source");
        assert!(leaves_right, "the readings leave towards the ground");
        assert!(
            view.route
                .starts_with(&format!("M {start_x:.1} {start_y:.1}")),
            "{}",
            view.route
        );

        let ((end_x, end_y), _) =
            style::attachment("compute", (400, 40), "world-in")
                .expect("a sink");
        assert!(
            view.route.ends_with(&format!("{end_x:.1} {end_y:.1}")),
            "{}",
            view.route
        );
        assert!(view.head.ends_with('Z'), "there should be an arrowhead");
        assert!(view.wide, "a link into a named input is drawn wide");

        // And the whole of it is on the canvas. A line that leaves a node by
        // its left side has its stub to the left of that node, which runs off
        // the edge if the node is against it -- and a line that disappears
        // reads as a line that stops. No minus sign anywhere in the path is
        // the whole of the check, the canvas starting at nought.
        assert!(
            !view.route.contains('-'),
            "part of the route is off the canvas: {}",
            view.route
        );
    }

    /// A configuration of these nodes, for the tests of what a line in hand
    /// is offered: where they are does not matter, a node being clicked
    /// anywhere on it.
    ///
    /// # Arguments
    ///
    /// * `nodes` - Each node's name and type.
    ///
    /// # Returns
    ///
    /// The configuration, with no links.
    fn of_nodes(nodes: &[(&str, &str)]) -> Document {
        let mut document = Document::new();
        for (name, node_type) in nodes {
            document.apply(&Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
        }
        document
    }

    /// A line in hand from this terminal, picked up off it where `holding`
    /// says so.
    ///
    /// # Arguments
    ///
    /// * `node`     - The node the line was taken from.
    /// * `terminal` - The terminal it was taken from.
    /// * `holding`  - The line picked up there, if one was.
    ///
    /// # Returns
    ///
    /// The line in hand.
    fn in_hand_at(
        node: &str,
        terminal: &str,
        holding: Option<&Link>,
    ) -> Drawing {
        Drawing {
            node: node.to_string(),
            terminal: terminal.to_string(),
            holding: holding.cloned(),
        }
    }

    /// What each offer says, which is what a person reads in the menu.
    fn said(offers: &[Offer]) -> Vec<&str> {
        offers.iter().map(|offer| offer.said.as_str()).collect()
    }

    /// A line is offered to the inputs that pair with it, and nothing else.
    ///
    /// The gesture, without the window: the terminal the line was taken
    /// from and the node clicked are the whole of what it says, and
    /// `offered` is what turns those into a menu. What cannot be made is in
    /// the menu greyed, saying why -- which is worth more than a menu that
    /// leaves somebody looking for the input they expected, and far more
    /// than a link made and then marked orange.
    #[test]
    fn a_line_is_offered_to_the_inputs_that_pair_with_it() {
        let mut document = of_nodes(&[
            ("sensor", "i2c"),
            ("other", "i2c"),
            ("through", "app_all_veh"),
            ("ground", "gateway_radio"),
        ]);
        let drawn =
            |node: &str, terminal: &str| in_hand_at(node, terminal, None);

        // The readings, from the device to the ground: a world-out to a
        // world-in. Neither end names its input, both types having one --
        // which is what keeps a saved file saying `{ from: sensor, to:
        // ground }` -- and the terminal it leaves by is always named, a link
        // being written under it.
        let link = Link::joining("sensor", Some("world-out"), "ground", None);
        assert_eq!(
            offered(&document, &drawn("sensor", "world-out"), "ground"),
            [Offer {
                said: "New line to world-in".into(),
                edit: Some(Edit::AddLink { link: link.clone() }),
            }]
        );

        // And back the other way, which is the other stream: a moc-out to a
        // moc-in.
        assert_eq!(
            offered(&document, &drawn("ground", "moc-out"), "sensor"),
            [Offer {
                said: "New line to moc-in".into(),
                edit: Some(Edit::AddLink {
                    link: Link::joining(
                        "ground",
                        Some("moc-out"),
                        "sensor",
                        None
                    ),
                }),
            }]
        );

        // Drawn from the sink end, which is the same link: a person drawing a
        // diagram works in whichever direction they are reading it.
        assert_eq!(
            offered(&document, &drawn("ground", "world-in"), "sensor"),
            [Offer {
                said: "New line from world-out".into(),
                edit: Some(Edit::AddLink { link: link.clone() }),
            }]
        );

        // A null node has two data sinks, so a line into it says which: that
        // is the whole reason a terminal is written into a file.
        assert_eq!(
            offered(&document, &drawn("sensor", "world-out"), "through"),
            [Offer {
                said: "New line to world-in".into(),
                edit: Some(Edit::AddLink {
                    link: Link::joining(
                        "sensor",
                        Some("world-out"),
                        "through",
                        Some("world-in")
                    ),
                }),
            }]
        );

        // A node with no terminal of that stream is offered nothing: the
        // ground receives readings and is sent nothing.
        assert!(
            offered(&document, &drawn("through", "moc-out"), "ground")
                .is_empty(),
            "a gateway node has no moc-in to arrive at"
        );
        // Nor is the node the line was taken from, which would be a loop.
        assert!(
            offered(&document, &drawn("through", "world-out"), "through")
                .is_empty()
        );

        // A link that is already there is offered greyed: a second line on
        // top of the first would be two deliveries of every datum.
        document.apply(&Edit::AddLink { link: link.clone() });
        assert_eq!(
            offered(&document, &drawn("sensor", "world-out"), "ground"),
            [Offer {
                said: "New line to world-in (joined already)".into(),
                edit: None,
            }]
        );
        // The ground takes as many as the configuration gives it.
        assert!(
            offered(&document, &drawn("other", "world-out"), "ground")[0]
                .edit
                .is_some(),
            "every device aboard may report to one ground"
        );

        // And a sink anywhere else takes one: two streams into it could not
        // be told apart, so the menu says what feeds it already.
        document.apply(&Edit::AddLink {
            link: Link::joining(
                "sensor",
                Some("world-out"),
                "through",
                Some("world-in"),
            ),
        });
        assert_eq!(
            said(&offered(&document, &drawn("other", "world-out"), "through")),
            ["New line to world-in (fed by sensor)"]
        );
    }

    /// Into a node that declares its inputs, the line is offered each.
    ///
    /// Which input a reading arrives at is the whole of what a line into a
    /// mean says, so it is a choice and not a guess: the inputs in the order
    /// they are declared, the ones already fed greyed and naming what feeds
    /// them.
    #[test]
    fn a_line_into_a_mean_is_offered_each_of_its_inputs() {
        let mut document = of_nodes(&[
            ("sensor", "i2c"),
            ("other", "i2c"),
            ("zone_temp", "compute"),
        ]);
        document.apply(&Edit::SetAttribute {
            node: "zone_temp".into(),
            attribute: "inputs".into(),
            was: None,
            now: Some("in0, in1".into()),
        });
        document.apply(&Edit::AddLink {
            link: Link::joining(
                "sensor",
                Some("world-out"),
                "zone_temp",
                Some("in0"),
            ),
        });

        let offers = offered(
            &document,
            &in_hand_at("other", "world-out", None),
            "zone_temp",
        );
        assert_eq!(
            said(&offers),
            ["New line to in0 (fed by sensor)", "New line to in1"]
        );
        assert_eq!(
            offers[1].edit,
            Some(Edit::AddLink {
                link: Link::joining(
                    "other",
                    Some("world-out"),
                    "zone_temp",
                    Some("in1")
                ),
            })
        );
    }

    /// A node's comment may be several lines, and they reach the file.
    ///
    /// The comment field is at the bottom of a node's window and scrolls on
    /// its own, because a note is the field most likely to be long: "0x49
    /// after the rework" and the reason for it. The file writes it as a run of
    /// comment lines above the node and reads it back the same way, so the
    /// shape it is typed in is the shape it keeps.
    #[test]
    fn a_comment_of_several_lines_is_kept() {
        use journal::Edit;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let mut editor = Editor::open(&path, dividers()).expect("it opens");
        editor.edit(Edit::AddNode {
            name: "sensor".to_string(),
            node_type: "i2c".to_string(),
            home: None,
        });
        editor.edit(Edit::SetNodeComment {
            node: "sensor".to_string(),
            was: None,
            now: Some("0x49 after the rework.\nSee ECR-114.".to_string()),
        });

        let written = std::fs::read_to_string(&path).expect("the file");
        assert!(
            written.contains("  # 0x49 after the rework.\n"),
            "{written}"
        );
        assert!(written.contains("  # See ECR-114.\n"), "{written}");

        // And read back as the one note it is.
        let read = crate::read::read(&path).expect("it reads");
        assert_eq!(
            read.node("sensor").expect("the node").comment.as_deref(),
            Some("0x49 after the rework.\nSee ECR-114.")
        );
    }

    /// Subdiagrams nest: `heater` inside `zone`, each on the page of the file
    /// that includes it. Each page draws its own nodes, a node inside one
    /// of its boxes at the box however deep, and a node outside it at its
    /// edge; a line is on every page its ends are drawn apart on. A box
    /// offers what its file exports, a deep node `zone` passes outwards
    /// among it, and a line drawn out from deep inside shows its node at
    /// every edge it leaves by, in one edit.
    #[test]
    fn a_nested_subdiagram_is_drawn_and_joined_through_every_edge() {
        use tcs_diagram::view::Drawn;

        let mut document = of_nodes(&[
            ("zone", "subdiagram"),
            ("sensor", "i2c"),
            ("ground", "gateway_radio"),
        ]);
        for (name, node_type, home) in [
            ("heater", "subdiagram", "zone"),
            ("temp", "compute", "heater"),
        ] {
            document.apply(&Edit::AddNode {
                name: name.into(),
                node_type: node_type.into(),
                home: Some(home.into()),
            });
        }
        for home in ["zone", "heater"] {
            document.apply(&Edit::SetExport {
                home: home.into(),
                terminal: "world-in".into(),
                node: "temp".into(),
                exported: true,
            });
        }

        let drawn = |page: &Home, name: &str| {
            on_sheet(&document, page, pane::default_dividers())
                .into_iter()
                .find(|n| n.name == name)
                .map(|n| n.drawn)
                .unwrap_or_else(|| panic!("{name}"))
        };
        let (zone, heater) =
            (Some("zone".to_string()), Some("heater".to_string()));
        assert_eq!(drawn(&None, "heater/temp"), Drawn::AtItsBox);
        assert_eq!(drawn(&zone, "heater/temp"), Drawn::AtItsBox);
        assert_eq!(drawn(&heater, "heater/temp"), Drawn::Itself);
        assert!(matches!(drawn(&heater, "ground"), Drawn::AtTheEdge(..)));

        // From outside, at zone's box: the deep node it passes on.
        let offers = offered(
            &document,
            &in_hand_at("sensor", "world-out", None),
            "zone",
        );
        assert_eq!(said(&offers), ["New line to temp"]);
        document.apply(&offers[0].edit.clone().expect("it can be made"));
        assert!(document
            .links
            .iter()
            .any(|l| l.from == "sensor" && l.to == "heater/temp"));
        for page in [None, zone.clone(), heater.clone()] {
            assert_eq!(
                drawn_links(&document, &page, None).len(),
                1,
                "on {page:?}"
            );
        }

        // From inside, at heater's edge, to the top page: shown outside at
        // both edges the line leaves by.
        let offers =
            outside_offers(&document, "heater", "heater/temp", "world-out");
        let to_ground = offers
            .iter()
            .find(|o| o.said.contains("ground"))
            .expect("ground is offered");
        let Some(Edit::Group { edits }) = &to_ground.edit else {
            panic!("{:?}", to_ground.edit);
        };
        let shown: Vec<&str> = edits
            .iter()
            .filter_map(|e| match e {
                Edit::SetExport { home, .. } => Some(home.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(shown, ["heater", "zone"]);
    }

    /// A subdiagram is joined at its edge: from outside, at the box, to the
    /// nodes its file exports; and from inside, at the page's edge, where a
    /// node is shown outside or hidden again.
    #[test]
    fn a_subdiagram_is_joined_at_its_edge() {
        let mut document = of_nodes(&[
            ("zone", "subdiagram"),
            ("sensor", "i2c"),
            ("other", "i2c"),
            ("ground", "gateway_radio"),
        ]);
        for inner in ["temp1", "thermostat"] {
            document.apply(&Edit::AddNode {
                name: inner.into(),
                node_type: "compute".into(),
                home: Some("zone".into()),
            });
        }
        let export = |terminal: &str, node: &str| Edit::SetExport {
            home: "zone".into(),
            terminal: terminal.into(),
            node: node.into(),
            exported: true,
        };
        document.apply(&export("world-in", "temp1"));
        document.apply(&export("world-out", "temp1"));
        document.apply(&Edit::AddLink {
            link: Link::joining(
                "sensor",
                Some("world-out"),
                "zone/temp1",
                Some("world-in"),
            ),
        });

        // A node of the subdiagram's page is found by the name a line uses
        // for it, qualified by the page; its bare name is nobody's on the
        // top page.
        document.apply(&Edit::MoveNode {
            node: "zone/thermostat".into(),
            was: (0, 0),
            now: (400, 200),
        });
        assert_eq!(
            node_under(&document, &Some("zone".into()), (420.0, 220.0))
                .as_deref(),
            Some("zone/thermostat")
        );

        // From outside, at the box: the nodes it exports, and nothing else.
        assert_eq!(
            said(&offered(
                &document,
                &in_hand_at("other", "world-out", None),
                "zone"
            )),
            ["New line to temp1 (fed by sensor)"]
        );
        let offers = offered(
            &document,
            &in_hand_at("zone", "world-out", None),
            "ground",
        );
        assert_eq!(said(&offers), ["New line from temp1 to world-in"]);
        assert_eq!(
            offers[0].edit,
            Some(Edit::AddLink {
                link: Link::joining(
                    "zone/temp1",
                    Some("world-out"),
                    "ground",
                    None
                ),
            })
        );

        // From inside, at the edge: a node shown outside, and one hidden
        // again -- except while a line from outside joins it there.
        let offers = offered(
            &document,
            &in_hand_at("zone", "world-out", None),
            "zone/thermostat",
        );
        assert_eq!(
            said(&offers),
            [
                "Show thermostat's world-out outside",
                "New line to ground's world-in",
            ]
        );
        assert_eq!(offers[0].edit, Some(export("world-out", "thermostat")));
        assert_eq!(
            said(&offered(
                &document,
                &in_hand_at("zone", "world-in", None),
                "zone/temp1",
            )),
            [
                "Hide temp1's world-in from outside (a line from outside \
                 joins it: sensor)",
                "New line from sensor's world-out (joined already)",
                "New line from other's world-out (fed by sensor)",
            ]
        );

        // And from inside, a line to a node outside, made at the edge: the
        // node shown outside there in the same edit, where it was not yet,
        // so that the line is one the checking accepts.
        let offers = offered(
            &document,
            &in_hand_at("zone", "world-out", None),
            "zone/thermostat",
        );
        let made = offers[1].edit.clone().expect("it can be made");
        assert_eq!(
            made,
            Edit::Group {
                edits: vec![
                    export("world-out", "thermostat"),
                    Edit::AddLink {
                        link: Link::joining(
                            "zone/thermostat",
                            Some("world-out"),
                            "ground",
                            None
                        ),
                    },
                ],
            }
        );
        // Taken to the edge from the node's own terminal, the same.
        assert_eq!(
            outside_offers(&document, "zone", "zone/thermostat", "world-out")
                .into_iter()
                .map(|offer| offer.edit)
                .collect::<Vec<_>>(),
            [Some(made)]
        );
        // Where it is shown already, the line alone.
        assert_eq!(
            outside_offers(&document, "zone", "zone/temp1", "world-out")
                .into_iter()
                .map(|offer| offer.edit)
                .collect::<Vec<_>>(),
            [Some(Edit::AddLink {
                link: Link::joining(
                    "zone/temp1",
                    Some("world-out"),
                    "ground",
                    None
                ),
            })]
        );

        // And a node shown outside that nothing joins there yet is drawn
        // joined to the edge all the same.
        assert_eq!(
            unjoined_exports(&document, &Some("zone".into())),
            [Link::joining(
                "zone/temp1",
                Some("world-out"),
                NOT_JOINED_OUTSIDE,
                None
            )]
        );
    }

    /// A subdiagram opens in a window that is the main window drawing its
    /// page: its nodes and no others, its edge, the Physical pane and its
    /// list, and the counts on the bar -- the same window on every page, so
    /// that what one page can do every page can. Asked twice, it is the same
    /// window.
    #[test]
    fn a_subdiagram_opens_in_a_window_like_the_main_one() {
        i_slint_backend_testing::init_no_event_loop();
        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(Editor::new(
            &where_.path().join("vehicle.ytcs"),
        )));
        for (name, node_type, home) in [
            ("zone", "subdiagram", None),
            ("sensor", "i2c", None),
            ("temp1", "i2c", Some("zone")),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.into(),
                node_type: node_type.into(),
                home: home.map(str::to_string),
            });
        }
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        let drawing = Rc::new(RefCell::new(None));
        let chosen = Rc::new(RefCell::new(BTreeMap::new()));

        open_page(&editor, &views, &drawing, &chosen, "zone");
        open_page(&editor, &views, &drawing, &chosen, "zone");
        assert_eq!(views.borrow().open.len(), 1, "a second window");
        let page = views.borrow().open["zone"].as_weak().upgrade().unwrap();

        assert_eq!(page.get_editing(), "zone");
        let names: Vec<String> = page
            .get_nodes()
            .iter()
            .map(|n| n.name.to_string())
            .collect();
        assert_eq!(names, ["temp1"]);
        assert!(page.get_edge_width() > 0.0, "no edge to join outside at");
        assert!(page.get_physical_width() > 0.0, "no Physical pane");
        assert!(
            page.get_physical_palette().row_count() > 0,
            "no physical list"
        );
        assert!(
            page.get_gateway_palette().row_count() > 0
                && page.get_vehicle_palette().row_count() > 0
                && page.get_device_palette().row_count() > 0,
            "the selection lists are missing"
        );
        // The top page has no edge.
        views.borrow().refresh(&editor.borrow());
        assert_eq!(ui.get_edge_width(), 0.0);
    }

    /// A node is renamed from its own window, to a name no other node has
    /// in any file, and the name typed is refused, with the reason under the
    /// field, where another node has it.
    ///
    /// A node in a subdiagram keeps its own name -- the page is where it is
    /// drawn, not part of what it is called -- and takes its lines and its
    /// showing at the page's edge with it. A name a node of another file
    /// has is refused as one of its own page's is: the reader allows no two
    /// nodes one name across the files.
    #[test]
    fn a_node_is_renamed_from_its_window_to_a_name_nobody_has() {
        i_slint_backend_testing::init_no_event_loop();
        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(Editor::new(
            &where_.path().join("vehicle.ytcs"),
        )));
        for (name, node_type, home) in [
            ("zone", "subdiagram", None),
            ("sensor", "i2c", None),
            ("ground", "gateway_radio", None),
            ("temp1", "compute", Some("zone")),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.into(),
                node_type: node_type.into(),
                home: home.map(str::to_string),
            });
        }
        editor.borrow_mut().edit(Edit::SetExport {
            home: "zone".into(),
            terminal: "world-in".into(),
            node: "temp1".into(),
            exported: true,
        });
        editor.borrow_mut().edit(Edit::AddLink {
            link: Link::joining(
                "sensor",
                Some("world-out"),
                "zone/temp1",
                Some("world-in"),
            ),
        });

        // What is refused, and why.
        let refused = |node: &str, now: &str| {
            editor
                .borrow()
                .document()
                .rename_refused(node, now)
                .unwrap_or_default()
        };
        assert!(refused("zone/temp1", "sensor").contains("in the top file"));
        assert!(refused("sensor", "temp1").contains("in zone"));
        assert!(refused("sensor", " ").contains("has to have a name"));
        assert!(refused("sensor", "a.b").contains("dot"));
        assert!(refused("sensor", "a/b").contains("slash"));
        assert!(refused("zone", "sensor").contains("already the name"));
        assert_eq!(refused("zone", "room"), "", "a subdiagram is renamed too");
        assert_eq!(refused("sensor", "sensor"), "");
        assert_eq!(refused("zone/temp1", "probe"), "");

        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        show_node(&editor, &views, "zone/temp1");
        let window = |name: &str| {
            views
                .borrow()
                .attributes
                .get(name)
                .map(|window| window.as_weak())
                .and_then(|window| window.upgrade())
        };
        let open = window("zone/temp1").expect("its window");
        assert_eq!(open.get_name(), "temp1");

        // Refused: nothing changes, and the field says why. And the window
        // will not close on it, which would drop the name unsaid.
        let depth = editor.borrow().undo_depth();
        open.invoke_renamed("sensor".into());
        assert!(open.get_name_trouble().contains("already the name"));
        assert_eq!(editor.borrow().undo_depth(), depth);
        open.invoke_closed();
        assert!(window("zone/temp1").is_some(), "kept open");

        // The name it had, taken again, clears the complaint.
        open.invoke_renamed("temp1".into());
        assert_eq!(open.get_name_trouble(), "");
        assert_eq!(editor.borrow().undo_depth(), depth);

        // Made: one edit, its own name kept on its page, its line and its
        // showing at the edge with it, and the window the renamed node's.
        open.invoke_renamed(" probe ".into());
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        {
            let editor = editor.borrow();
            let document = editor.document();
            let probe = document.node("zone/probe").expect("renamed");
            assert_eq!(probe.name, "probe");
            assert_eq!(probe.home.as_deref(), Some("zone"));
            assert!(document.links.iter().any(|l| l.to == "zone/probe"));
            assert!(document.exports["zone"].exports("probe", "world-in"));
        }
        // The same window, where it was, under the new name, and what it
        // edits from now on is the renamed node.
        assert!(window("zone/temp1").is_none());
        let same = window("zone/probe").expect("its window");
        assert_eq!(same.get_name(), "probe");
        assert_eq!(same.get_node(), open.get_node());
        open.invoke_comment_set("the probe".into());
        assert_eq!(
            editor
                .borrow()
                .document()
                .node("zone/probe")
                .unwrap()
                .comment,
            Some("the probe".into())
        );
        assert!(editor.borrow_mut().undo(), "the comment");

        // And one undo puts the old name back.
        assert!(editor.borrow_mut().undo());
        assert!(editor.borrow().document().node("zone/temp1").is_some());
    }

    /// The end of a line picked up can be moved, or the line taken out.
    ///
    /// A terminal with one line on it hands that line over, and the node
    /// clicked next offers its end moved there -- the far end staying where it
    /// is, in one edit, so one undo puts it back -- beside whatever new line
    /// could be drawn from the terminal instead. The node it was picked up
    /// from offers to take it out.
    #[test]
    fn the_end_of_a_line_picked_up_can_be_moved_or_taken_out() {
        let mut document = of_nodes(&[
            ("ground", "gateway_radio"),
            ("through", "app_all_veh"),
            ("sensor", "i2c"),
            ("other", "i2c"),
        ]);
        // The readings of one sensor, reaching the ground.
        let held = Link::joining("sensor", Some("world-out"), "ground", None);
        document.apply(&Edit::AddLink { link: held.clone() });

        // Picked up by the end it arrives at.
        let pressed = in_hand_at("ground", "world-in", Some(&held));

        // Back on its own node: where it is already, greyed, and the offer
        // to take it out.
        assert_eq!(
            offered(&document, &pressed, "ground"),
            [
                Offer {
                    said: "Move the line's end to world-in (this line)".into(),
                    edit: None,
                },
                Offer {
                    said: "Remove this line".into(),
                    edit: Some(Edit::RemoveLink { link: held.clone() }),
                },
            ]
        );

        // On a node that can take it: moved there, the sensor staying where
        // it is; or a new line from that node's own data source into the
        // ground, which takes as many as it is given.
        assert_eq!(
            offered(&document, &pressed, "through"),
            [
                Offer {
                    said: "New line from world-out".into(),
                    edit: Some(Edit::AddLink {
                        link: Link::joining(
                            "through",
                            Some("world-out"),
                            "ground",
                            None
                        ),
                    }),
                },
                Offer {
                    said: "Move the line's end to world-in".into(),
                    edit: Some(Edit::MoveLink {
                        was: held.clone(),
                        now: Link::joining(
                            "sensor",
                            Some("world-out"),
                            "through",
                            Some("world-in")
                        ),
                    }),
                },
            ]
        );

        // Not onto the far node, which would be a line from a node to itself;
        // and the line it would draw instead is the one in hand.
        assert_eq!(
            said(&offered(&document, &pressed, "sensor")),
            ["New line from world-out (joined already)"]
        );

        // Picked up by the end it leaves by, and its start put on another
        // sensor's.
        let pressed = in_hand_at("sensor", "world-out", Some(&held));
        let moved = Link::joining("other", Some("world-out"), "ground", None);
        assert_eq!(
            offered(&document, &pressed, "other"),
            [Offer {
                said: "Move the line's start to world-out".into(),
                edit: Some(Edit::MoveLink {
                    was: held.clone(),
                    now: moved.clone(),
                }),
            }]
        );

        // And a move that would make a line the document already has is
        // greyed: two lines between one pair of terminals deliver twice.
        document.apply(&Edit::AddLink { link: moved });
        assert_eq!(
            said(&offered(&document, &pressed, "other")),
            ["Move the line's start to world-out (joined already)"]
        );
    }

    /// A second line out of a data source is drawn from that source.
    ///
    /// The gesture somebody tries first: a gateway node already feeding one
    /// device, its `moc-out` clicked and then a second device. That
    /// terminal has one line on it, so the click picks the line up -- and a
    /// device cannot be a data source, so there is nowhere for that end to
    /// go. What they meant is plain, and it is what the device offers: that
    /// node, fed from here.
    #[test]
    fn a_source_that_already_feeds_one_node_can_feed_another() {
        let mut document = of_nodes(&[
            ("ground", "gateway_radio"),
            ("i2c", "i2c"),
            ("spi", "spi"),
        ]);
        let held = Link::joining("ground", Some("moc-out"), "i2c", None);
        document.apply(&Edit::AddLink { link: held.clone() });

        assert_eq!(
            offered(
                &document,
                &in_hand_at("ground", "moc-out", Some(&held)),
                "spi"
            ),
            [Offer {
                said: "New line to moc-in".into(),
                edit: Some(Edit::AddLink {
                    link: Link::joining("ground", Some("moc-out"), "spi", None)
                }),
            }],
            "the second line was not offered"
        );
    }

    /// A terminal with one link on it hands it over; one with several does not.
    ///
    /// Which is the rule that lets one gesture mean two things. A data sink
    /// takes one source, so dragging from a sink is always "move this line".
    /// A data source may reach several sinks, and when it already has more
    /// than one nothing says which of them was meant -- so that gesture draws
    /// a new line instead, and a second line out of a source is drawn from the
    /// sink end.
    #[test]
    fn a_terminal_with_one_link_hands_it_over() {
        use journal::{Edit, Link};

        let mut document = Document::new();
        for (name, node_type) in [
            ("ground", "gateway_radio"),
            ("sensor", "i2c"),
            ("other", "i2c"),
            ("hkeeping", "log"),
        ] {
            document.apply(&Edit::AddNode {
                name: name.into(),
                node_type: node_type.into(),
                home: None,
            });
        }

        let at = |node: &str, terminal: &str| Drawing {
            node: node.to_string(),
            terminal: terminal.to_string(),
            holding: None,
        };

        // Nothing linked yet: nothing to hand over.
        assert!(
            attached(&document, &at("sensor", "world-out"), false).is_empty()
        );

        document.apply(&Edit::AddLink {
            link: Link::joining("sensor", Some("world-out"), "ground", None),
        });
        assert_eq!(
            attached(&document, &at("sensor", "world-out"), false).len(),
            1
        );
        // And the sink end of the same link, from the other side.
        assert_eq!(
            attached(&document, &at("ground", "world-in"), true).len(),
            1
        );

        // A second destination from the same source: now the source has two,
        // and nothing says which a drag meant.
        document.apply(&Edit::AddLink {
            link: Link::joining("sensor", Some("world-out"), "hkeeping", None),
        });
        assert_eq!(
            attached(&document, &at("sensor", "world-out"), false).len(),
            2
        );

        // The ground's sink takes many, and the same is true of it: every
        // device aboard reports to the one ground link.
        document.apply(&Edit::AddLink {
            link: Link::joining("other", Some("world-out"), "ground", None),
        });
        assert_eq!(
            attached(&document, &at("ground", "world-in"), true).len(),
            2
        );
    }

    /// A link to a terminal is recorded as the terminal that was pressed.
    ///
    /// The fault this is here for: a line dragged from the ground link's
    /// `moc-out` to the upper left corner of a computation -- its
    /// `moc-in` -- was recorded as a link naming no terminal at all, and
    /// then drawn arriving at the computation's lower right. Twice wrong: what
    /// somebody had just said was thrown away, and the drawing then guessed the
    /// other stream.
    ///
    /// Thrown away because the question had been put to the schema's table,
    /// which calls a computation's sinks its own business, rather than to the
    /// table the canvas drew from. The gesture is about the boxes on the
    /// screen.
    #[test]
    fn a_link_into_a_computation_remembers_which_terminal() {
        use journal::Edit;

        let mut document = Document::new();
        for (name, node_type, at) in [
            ("ground", "gateway_radio", (16, 120)),
            ("to_kelvin", "compute", (300, 120)),
        ] {
            document.apply(&Edit::AddNode {
                name: name.into(),
                node_type: node_type.into(),
                home: None,
            });
            document.apply(&Edit::MoveNode {
                node: name.into(),
                was: (0, 0),
                now: at,
            });
        }

        let link = offered(
            &document,
            &Drawing {
                node: "ground".to_string(),
                terminal: "moc-out".to_string(),
                holding: None,
            },
            "to_kelvin",
        )
        .into_iter()
        .find_map(|offer| match offer.edit {
            Some(Edit::AddLink { link }) => Some(link),
            _ => None,
        })
        .expect("the ground reaches a computation");

        assert_eq!(link.from, "ground");
        assert_eq!(link.origin.as_deref(), Some("moc-out"));
        assert_eq!(link.to, "to_kelvin");
        // The terminal that was pressed, which is the whole of what the
        // gesture said: a computation has two data sinks, so the file has to
        // say which.
        assert_eq!(link.input.as_deref(), Some("moc-in"));

        // And the line is drawn to that corner: the upper left, where what
        // the ground sends arrives.
        document.apply(&Edit::AddLink { link });
        let ends = ends_of(&document, &document.links[0], &None, dividers());
        let ((x, y), _) = style::attachment("compute", (300, 120), "moc-in")
            .expect("a terminal");
        assert_eq!(
            ends.to,
            (x, y),
            "the line arrives at the terminal it was drawn to"
        );

        // A mean is the one destination whose arriving end is named by
        // something that is not a terminal, and it still fills its inputs.
        document.apply(&Edit::AddNode {
            name: "zone_temp".into(),
            node_type: "compute".into(),
            home: None,
        });
        document.apply(&Edit::SetAttribute {
            node: "zone_temp".into(),
            attribute: "inputs".into(),
            was: None,
            now: Some("in0,in1".into()),
        });
        assert!(declares_inputs(&document, "zone_temp"));
        assert_eq!(
            arriving_at(&document, "zone_temp", "world-in").as_deref(),
            Some("in0"),
            "a mean is filled by name, not by terminal"
        );
    }

    /// A link the file does not name a sink for is drawn at the pairing one.
    ///
    /// A link leaving `moc-out` carries what the ground sends, so it
    /// arrives at a `moc-in`: the same stream, named at its other end. The
    /// drawing used to fall back to the groundward sink whatever the link
    /// carried, which drew a command from the ground arriving at the corner
    /// the readings leave by.
    #[test]
    fn an_unnamed_sink_is_drawn_where_its_stream_arrives() {
        use journal::{Edit, Link};

        let mut document = Document::new();
        for (name, node_type, at) in [
            ("ground", "gateway_radio", (16, 120)),
            ("through", "app_all_veh", (300, 120)),
        ] {
            document.apply(&Edit::AddNode {
                name: name.into(),
                node_type: node_type.into(),
                home: None,
            });
            document.apply(&Edit::MoveNode {
                node: name.into(),
                was: (0, 0),
                now: at,
            });
        }
        // Written by hand, naming the source and not the sink.
        document.apply(&Edit::AddLink {
            link: Link::joining("ground", Some("moc-out"), "through", None),
        });

        let ends = ends_of(&document, &document.links[0], &None, dividers());
        let ((x, y), _) =
            style::attachment("app_all_veh", (300, 120), "moc-in")
                .expect("the sink");
        assert_eq!(
            ends.to,
            (x, y),
            "what the ground sends arrives where that stream arrives"
        );
    }

    /// Every working pane has room for a node.
    ///
    /// Each pane is a share of the working area and every node is one width:
    /// a pane narrower than that width is a pane nothing fits in, and every
    /// node placed there would land in the same place because the clamp had
    /// nowhere to put it.
    #[test]
    fn every_pane_has_room_for_a_node() {
        let width = style::WIDTH as i32;
        let dividers = dividers();
        for pane in [Pane::Gateway, Pane::Vehicle, Pane::Devices] {
            let (left, right) = edges_of(pane, dividers);
            assert!(
                right - left >= width + 16,
                "the {} working pane is {}px wide and a node is {width}px",
                pane.label(),
                right - left
            );
        }

        // And the vehicle pane has room for several across, which is what it
        // is the largest of the three for.
        let (left, right) = edges_of(Pane::Vehicle, dividers);
        assert!(
            right - left >= width * 3,
            "the vehicle working pane is {}px wide and a node is {width}px",
            right - left
        );

        // On the grid, so that a node held against a divider is on it too.
        assert!(pane::is_on_grid(dividers.devices));
        assert!(pane::is_on_grid(dividers.vehicle));
    }

    /// A node is held in the pane its type belongs to.
    ///
    /// Both directions, because a clamp written one-sided is a clamp that
    /// looks right until somebody drags the other way: a device must not
    /// cross the divider rightwards and must not leave the working area
    /// leftwards.
    #[test]
    fn a_node_is_held_in_its_own_pane() {
        let width = style::WIDTH as i32;
        let d = dividers();
        let (devices, vehicle) = (d.devices, d.vehicle);
        // Every answer is a place a node may be as well as in the pane: the
        // edges are the places just inside them.
        let y = pane::on_node_grid(100);
        let device_left = pane::node_ceil(0);
        let device_right = pane::node_floor(devices - width);

        // A device: the leftmost pane, and nowhere right of its own divider.
        assert_eq!(confine("i2c", d, (0, 100)), (device_left, y));
        assert_eq!(confine("i2c", d, (-40, 100)), (device_left, y));
        assert_eq!(confine("i2c", d, (40, 100)), (pane::on_node_grid(40), y));
        assert_eq!(
            confine("i2c", d, (device_right + 1, 100)),
            (device_right, y)
        );
        assert_eq!(confine("i2c", d, (WORKING_WIDTH, 100)), (device_right, y));
        assert!(device_right + width <= devices);

        // The ground link: left to the vehicle divider, right to the far edge.
        assert_eq!(
            confine("gateway_radio", d, (0, 100)),
            (pane::node_ceil(vehicle), y)
        );
        assert_eq!(
            confine("gateway_radio", d, (vehicle - 1, 100)),
            (pane::node_ceil(vehicle), y)
        );
        assert_eq!(
            confine("gateway_radio", d, (WORKING_WIDTH, 100)),
            (pane::node_floor(WORKING_WIDTH - width), y)
        );

        // And the vehicle's own graph, between the two.
        assert_eq!(
            confine("compute", d, (0, 100)),
            (pane::node_ceil(devices), y)
        );
        assert_eq!(
            confine("compute", d, (-40, 100)),
            (pane::node_ceil(devices), y)
        );
        assert_eq!(
            confine("compute", d, (WORKING_WIDTH, 100)),
            (pane::node_floor(vehicle - width), y)
        );

        // A node is never dragged off the top, whichever pane it is in: a
        // negative y is a node nobody can reach to drag back.
        for node_type in ["i2c", "compute", "gateway_radio"] {
            assert_eq!(
                confine(node_type, d, (vehicle, -80)).1,
                pane::node_ceil(0),
                "{node_type}"
            );
        }

        // A type this build does not know goes in the vehicle pane, which is
        // where something that needs looking at should be.
        assert!(!is_device("contraption"));
        let (left, right) = pane::pane_for("contraption", d);
        assert_eq!(left, pane::node_ceil(devices));
        assert!(right < vehicle);
    }

    /// Every type is placed in the pane its list is in.
    ///
    /// The rule that was asked for: a device can only be created in the
    /// device working pane, the ground link only in the gateway working pane,
    /// and the rest of the graph only in the vehicle's. Checked for every
    /// type rather than for one of each, because the thing that would break
    /// it is a new type whose family says one thing and whose placement says
    /// another.
    #[test]
    fn every_type_is_placed_in_its_own_pane() {
        let document = Document::new();
        let d = dividers();
        for t in NodeType::ALL {
            let (x, y) = next_place(&document, &None, t.spelling(), d, IN_VIEW);
            let (width, _) = size_of(t.spelling());
            let right = x + width as i32;
            let pane = pane_of(t.spelling());
            let (left, edge) = edges_of(pane, d);
            assert!(
                x >= left && right <= edge,
                "{} is placed at {x} and reaches {right}, outside the {} \
                 working pane ({left}..{edge})",
                t.spelling(),
                pane.label()
            );
            assert!(y >= 0, "{} is placed off the top", t.spelling());
        }
    }

    /// Nodes placed in one pane do not move where the others go.
    ///
    /// A new node goes as high as it fits in its *own* pane, and what is in
    /// another pane cannot be in the way: three computations in the middle
    /// column leave the top of the device column empty, and a device that
    /// appeared three steps down one it had never been in would look like
    /// three nodes gone missing.
    #[test]
    fn placing_in_one_pane_does_not_move_the_other_along() {
        let mut document = Document::new();
        let d = dividers();
        let first_device = next_place(&document, &None, "i2c", d, IN_VIEW);

        for (name, at) in [("a", (0, 0)), ("b", (0, 60)), ("c", (0, 120))] {
            document.apply(&Edit::AddNode {
                name: name.into(),
                node_type: "compute".into(),
                home: None,
            });
            document.apply(&Edit::MoveNode {
                node: name.into(),
                was: (0, 0),
                now: (d.devices + 24, at.1),
            });
        }
        assert_eq!(
            next_place(&document, &None, "i2c", d, IN_VIEW),
            first_device,
            "three computations moved where the first device goes"
        );

        // And a device already placed is in the way, so the next one goes
        // beside it or below it rather than on top of it.
        document.apply(&Edit::AddNode {
            name: "temp_1".into(),
            node_type: "i2c".into(),
            home: None,
        });
        document.apply(&Edit::MoveNode {
            node: "temp_1".into(),
            was: (0, 0),
            now: first_device,
        });
        let second = next_place(&document, &None, "i2c", d, IN_VIEW);
        assert_ne!(second, first_device);
        let (width, height) = size_of("i2c");
        let clear = second.0 >= first_device.0 + width as i32
            || second.1 >= first_device.1 + height as i32;
        assert!(clear, "{second:?} covers {first_device:?}");
    }

    /// Neither line can squeeze a pane below a tenth of the working area.
    ///
    /// Both lines and all three panes, which is three rules in one place: the
    /// device line keeps the device pane and the vehicle's open, and the
    /// vehicle line keeps the vehicle's and the gateway pane open. A pane with
    /// nothing visible in it is a pane whose nodes cannot be reached, and the
    /// drag that does it is one press away.
    #[test]
    fn neither_divider_can_close_a_pane() {
        let document = Document::new();
        let least = WORKING_WIDTH * settings::LEAST / 100;

        for (which, dividers) in [
            (Pane::Devices, dividers()),
            (Pane::Vehicle, dividers()),
            // And from the ends of their travel, where an off-by-one would
            // show: a line already against what stops it.
            (
                Pane::Devices,
                Dividers {
                    devices: least,
                    vehicle: least * 2,
                    ..dividers()
                },
            ),
            (
                Pane::Vehicle,
                Dividers {
                    devices: least,
                    vehicle: WORKING_WIDTH - least,
                    ..dividers()
                },
            ),
        ] {
            let (low, high) = divider_range(&document, dividers, which);
            for at in [low, high] {
                let settled = if which == Pane::Devices {
                    Dividers {
                        devices: at,
                        ..dividers
                    }
                } else {
                    Dividers {
                        vehicle: at,
                        ..dividers
                    }
                };
                for pane in [Pane::Devices, Pane::Vehicle, Pane::Gateway] {
                    let (left, right) = edges_of(pane, settled);
                    assert!(
                        right - left >= least,
                        "{which:?} at {at} leaves the {} pane {} wide, and a \
                         tenth is {least}",
                        pane.label(),
                        right - left
                    );
                }
            }
        }
    }

    /// A node's window offers each attribute the control its kind takes.
    ///
    /// The kind comes from the description tree and reaches the window on the
    /// field, which is what decides whether the row is a box to write in or a
    /// control with two states: see `FieldView::kind` in the markup. So this
    /// asks what the window is given -- an app node's `restart` is a true or
    /// false, its `executable` a path, and its argument text -- and that the
    /// markup offers a two-state control for the one of those that is a true
    /// or false.
    #[test]
    fn a_fields_kind_reaches_the_window() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "devices:\n  - type app_dev:\n      - device: bay\n        \
             executable: /bin/true\n        app-device-arg: \"--bay\"\n",
        )
        .expect("a device that is a program");
        let editor = Editor::open(&path, dividers()).expect("it opens");

        let (_, _, _, fields, _) = panel_of(&editor, &None, Some("bay"));
        let kind = |name: &str| {
            fields
                .iter()
                .find(|field| field.name == name)
                .map(|field| field.kind.to_string())
                .unwrap_or_else(|| panic!("the window offers {name}"))
        };
        assert_eq!(kind("restart"), "boolean");
        assert_eq!(kind("executable"), "path");
        assert_eq!(kind("app-device-arg"), "text");

        // And what a boolean is offered with. The markup is read because the
        // control is in it: a kind that reached the window and chose the same
        // box as everything else would be a kind that did nothing.
        let markup = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("ui/main.slint"),
        )
        .expect("the markup this binary was built from");
        let tightened: String =
            markup.split_whitespace().collect::<Vec<&str>>().join(" ");
        assert!(
            tightened.contains("if root.field.kind == \"boolean\": CheckBox {"),
            "a boolean field is not offered with a control of two states"
        );
        assert!(
            tightened.contains("if root.field.kind != \"boolean\": Field {"),
            "the other kinds are not offered with a box to write in"
        );
    }

    /// The simulator's settings for a device are headed by what the device
    /// is, where that can be told: the thermostat's temperature sensors are
    /// simulated sensors, and the heaters' switches, which the thermostat
    /// drives and which report what they were told, sensor/actuators.
    #[test]
    fn the_simulators_settings_are_headed_by_what_the_device_is() {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples");
        let mut editor = Editor::open(
            &examples.join("thermostat/thermostat.ytcs"),
            dividers(),
        )
        .expect("the example opens");
        editor
            .open_simulator(&examples.join("thermostat/thermostat-sim.yaml"))
            .expect("its simulator file opens");
        let heading = |node: &str| {
            let (_, _, _, fields, _) = panel_of(&editor, &None, Some(node));
            fields
                .into_iter()
                .find(|field| field.is_heading && field.simulated)
                .map(|field| field.name.to_string())
        };
        assert_eq!(
            heading("thermostat-common/temp_1").as_deref(),
            Some("simulated sensor")
        );
        assert_eq!(
            heading("thermostat-common/gpio-out-tmass1").as_deref(),
            Some("simulated sensor/actuator")
        );
    }

    /// The part finder finds the parts a node of its type can be, by role,
    /// kind, maker and part, any left empty and none minding case; what
    /// it asked stays while the node is open; a part used is written as
    /// the table spells it, as one edit Undo takes back; and the finder is
    /// emptied for the node's next opening.
    #[test]
    fn the_part_finder_finds_and_uses_a_part() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "devices:\n  - type i2c:\n      - manufacturer unknown:\n          \
             - part unk-1:\n              - device: power\n                \
             address: \"0x40\"\n                path: /dev/i2c-1\n",
        )
        .expect("a configuration");
        let sim = where_.path().join("vehicle-sim.yaml");
        std::fs::write(
            &sim,
            "simulated_devices:\n  - type i2c:\n      \
             - manufacturer unknown:\n          - part unk-1:\n              \
             - device: power\n                simulate: true\n",
        )
        .expect("its simulated device");
        let mut opened = Editor::open(&path, dividers()).expect("it opens");
        opened.open_simulator(&sim).expect("it opens");
        let editor = Rc::new(RefCell::new(opened));
        i_slint_backend_testing::init_no_event_loop();
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        show_node(&editor, &views, "power");
        let window = views
            .borrow()
            .attributes
            .get("power")
            .map(|window| window.as_weak())
            .and_then(|window| window.upgrade())
            .expect("its window");
        assert!(window.get_has_part());
        assert!(
            window.get_part_shown().contains("which TCS does not know"),
            "{}",
            window.get_part_shown()
        );

        // Nothing asked: every part an i2c node can be.
        let search = |window: &NodeWindow| {
            window.invoke_find(
                window.get_find_role(),
                window.get_find_kind(),
                window.get_find_maker(),
                window.get_find_part(),
            );
            window
                .get_found()
                .iter()
                .map(|p| (p.maker.to_string(), p.number.to_string()))
                .collect::<Vec<_>>()
        };
        let i2c = chip::search(
            tcsprotocol::types::DHType::I2c,
            chip::PartQuery::default(),
        )
        .count();
        assert_eq!(search(&window).len(), i2c);
        assert!(window.get_searched());

        // Asked in any case, found as the table spells it.
        window.set_find_maker("TEXAS".into());
        window.set_find_part("INA226".into());
        window.set_find_role(1);
        assert_eq!(search(&window), [("ti".into(), "ina226".into())]);
        // An actuator it is not.
        window.set_find_role(2);
        assert_eq!(search(&window), []);
        window.set_find_role(1);
        search(&window);

        // Used: one edit, the node under ti and ina226, and the finder's
        // words still there for the next search.
        let depth = editor.borrow().undo_depth();
        window.invoke_use_part("ti".into(), "ina226".into());
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        let part = |editor: &Rc<RefCell<Editor>>| {
            editor
                .borrow()
                .document()
                .node("power")
                .and_then(|n| n.part.clone())
        };
        assert_eq!(
            part(&editor),
            Some(tcsprotocol::graph::PartOf {
                manufacturer: "ti".into(),
                part: "ina226".into(),
            })
        );
        assert!(
            window
                .get_part_shown()
                .starts_with("Texas Instruments INA226"),
            "{}",
            window.get_part_shown()
        );
        assert_eq!(window.get_find_part(), "INA226");
        assert_eq!(window.get_find_maker(), "TEXAS");
        // And both files, written after the edit, say so: the simulated
        // device goes under its node's part.
        for file in [&path, &sim] {
            let written = std::fs::read_to_string(file).expect("written");
            assert!(written.contains("- manufacturer ti:"), "{written}");
            assert!(written.contains("- part ina226:"), "{written}");
            assert!(!written.contains("unk-1"), "{written}");
        }
        // Used again, it is the same part, and no edit.
        window.invoke_use_part("ti".into(), "ina226".into());
        assert_eq!(editor.borrow().undo_depth(), depth + 1);

        // Undone, the node is back under the part the file wrote it under.
        assert!(editor.borrow_mut().undo());
        assert_eq!(
            part(&editor),
            Some(tcsprotocol::graph::PartOf {
                manufacturer: "unknown".into(),
                part: "unk-1".into(),
            })
        );

        // Emptied for the next opening.
        empty_finder(&window);
        assert_eq!(window.get_find_part(), "");
        assert_eq!(window.get_find_role(), 0);
        assert_eq!(window.get_found().row_count(), 0);
        assert!(!window.get_searched());
    }

    /// A part TCS does not know is chosen in the finder, as the next `unk-`
    /// number or as typed, held to what a file is held to; and a datasheet
    /// typed for such a part is given it, refused where it is no address,
    /// taken away when emptied, and given with the part it is shown under
    /// to a node placed new, all as edits Undo takes back.
    #[test]
    fn the_window_gives_parts_tcs_does_not_know_and_their_datasheets() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "devices:\n  - type i2c:\n      - manufacturer unknown:\n          \
             - part unk-1:\n              - device: power\n                \
             address: \"0x40\"\n                path: /dev/i2c-1\n          \
             - part unk-4:\n              - device: spare\n                \
             address: \"0x41\"\n                path: /dev/i2c-1\n",
        )
        .expect("a configuration");
        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));
        i_slint_backend_testing::init_no_event_loop();
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        let window_of = |node: &str| {
            show_node(&editor, &views, node);
            views
                .borrow()
                .attributes
                .get(node)
                .map(|window| window.as_weak())
                .and_then(|window| window.upgrade())
                .expect("its window")
        };
        let part_of = |node: &str| {
            let editor = editor.borrow();
            let document = editor.document();
            document.node(node).and_then(|n| document.part_of(n))
        };
        let of = |maker: &str, part: &str| {
            Some(tcsprotocol::graph::PartOf {
                manufacturer: maker.into(),
                part: part.into(),
            })
        };
        let window = window_of("power");
        let depth = editor.borrow().undo_depth();

        // A new unknown part: after the highest any node is under.
        window.invoke_new_unknown_part();
        assert_eq!(part_of("power"), of("unknown", "unk-5"));
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        assert!(editor.borrow_mut().undo());
        assert_eq!(part_of("power"), of("unknown", "unk-1"));

        // As typed: refused, saying why, and nothing written.
        for (maker, number, says) in [
            ("acme", " ", "Type the part number"),
            ("ACME", "x-100", "lower case"),
            ("acme", "ina226", "manufacturer ti"),
        ] {
            window.invoke_use_typed_part(maker.into(), number.into());
            let trouble = window.get_part_trouble().to_string();
            assert!(trouble.contains(says), "{maker} {number}: {trouble}");
            assert_eq!(part_of("power"), of("unknown", "unk-1"));
        }
        assert_eq!(editor.borrow().undo_depth(), depth);
        // And taken, a maker left empty being unknown.
        window.invoke_use_typed_part("".into(), "unk-7".into());
        assert_eq!(window.get_part_trouble(), "");
        assert_eq!(part_of("power"), of("unknown", "unk-7"));
        window.invoke_use_typed_part("acme".into(), "x-100".into());
        assert_eq!(part_of("power"), of("acme", "x-100"));
        assert!(window.get_part_shown().contains("which TCS does not know"));

        // A datasheet typed for it: one that is no address is refused and
        // nothing is written; one that is, is given, offered and saved.
        assert!(window.get_datasheet_takes());
        let depth = editor.borrow().undo_depth();
        window.invoke_give_datasheet("ftp://acme.example/x-100".into());
        assert!(
            window.get_datasheet_trouble().contains("https://"),
            "{}",
            window.get_datasheet_trouble()
        );
        assert_eq!(editor.borrow().undo_depth(), depth);
        let sheet = "https://acme.example/x-100.pdf";
        window.invoke_give_datasheet(format!(" {sheet} ").into());
        assert_eq!(window.get_datasheet_trouble(), "");
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        assert_eq!(window.get_datasheet(), sheet);
        assert_eq!(window.get_datasheet_given(), sheet);
        let written = std::fs::read_to_string(&path).expect("written");
        assert!(
            written.contains(&format!(
                "- part x-100:\n              - datasheet: \"{sheet}\"\n"
            )),
            "{written}"
        );
        // The same again is no edit; emptied, it is taken away; undone,
        // it is back.
        window.invoke_give_datasheet(sheet.into());
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        window.invoke_give_datasheet("".into());
        assert_eq!(window.get_datasheet(), "");
        assert!(editor.borrow_mut().undo());
        views.borrow().refresh(&editor.borrow());
        assert_eq!(window.get_datasheet(), sheet);

        // A part the table has an address for takes none typed.
        window.invoke_use_part("ti".into(), "ina226".into());
        assert!(!window.get_datasheet_takes());

        // A node placed new has no part until it is given one, and is
        // shown under the next `unk-` number; a datasheet given it gives it
        // that part too, in the same edit.
        editor.borrow_mut().edit(Edit::AddNode {
            name: "new".into(),
            node_type: "i2c".into(),
            home: None,
        });
        let shown = part_of("new");
        assert_eq!(
            editor
                .borrow()
                .document()
                .node("new")
                .and_then(|n| n.part.clone()),
            None
        );
        let window = window_of("new");
        let depth = editor.borrow().undo_depth();
        window.invoke_give_datasheet(sheet.into());
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        assert_eq!(
            editor
                .borrow()
                .document()
                .node("new")
                .and_then(|n| n.part.clone()),
            shown
        );
        assert_eq!(window.get_datasheet(), sheet);
        assert!(editor.borrow_mut().undo());
        assert_eq!(
            editor
                .borrow()
                .document()
                .node("new")
                .and_then(|n| n.part.clone()),
            None
        );
    }

    /// A device's node's window is given its part's datasheet from the parts
    /// table: the address for a part TCS knows one for, none for a part of
    /// the configuration's own, which takes one typed, and no part at all
    /// for a node that is not a device's.
    #[test]
    fn a_node_window_is_given_its_parts_datasheet() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "devices:\n  - type i2c:\n      - manufacturer ti:\n          \
             - part ina226:\n              - device: power\n      \
             - manufacturer unknown:\n          - part unk-1:\n              \
             - device: mystery\n  - type app_dev:\n      - device: bay\n        \
             executable: /bin/true\n",
        )
        .expect("a configuration");
        let editor = Editor::open(&path, dividers()).expect("it opens");
        let ina226 = chip::maker("ti")
            .and_then(|ti| ti.part("ina226"))
            .expect("the INA226 is in the parts table");
        assert!(!ina226.datasheet.is_empty());

        i_slint_backend_testing::init_no_event_loop();
        let window = NodeWindow::new().expect("a window");
        put_node(&window, &editor, "power");
        assert!(window.get_has_part());
        assert_eq!(window.get_datasheet(), ina226.datasheet);
        // Known to the table, so not one to type.
        assert!(!window.get_datasheet_takes());
        put_node(&window, &editor, "mystery");
        assert!(window.get_has_part());
        assert_eq!(window.get_datasheet(), "");
        assert!(window.get_datasheet_takes());
        assert_eq!(window.get_datasheet_given(), "");
        put_node(&window, &editor, "bay");
        assert!(!window.get_has_part());
        assert_eq!(window.get_datasheet(), "");
        assert!(!window.get_datasheet_takes());

        // Given one, it is offered, and saving keeps it, in both spellings.
        let sheet = "https://example.com/mystery.pdf";
        let given = std::fs::read_to_string(&path).expect("the file").replace(
            "- part unk-1:\n",
            &format!("- part unk-1:\n              - datasheet: {sheet}\n"),
        );
        std::fs::write(&path, given).expect("the datasheet written");
        let mut editor = Editor::open(&path, dividers()).expect("it opens");
        put_node(&window, &editor, "mystery");
        assert_eq!(window.get_datasheet(), sheet);
        assert_eq!(window.get_datasheet_given(), sheet);
        let files = editor
            .document()
            .files(&path.with_extension("xtcs"))
            .expect("the XML spelling");
        let xml = files
            .iter()
            .find(|(file, _)| file.extension().is_some_and(|e| e == "xtcs"))
            .expect("an XML file");
        assert!(
            xml.1.contains(&format!("datasheet=\"{sheet}\"")),
            "{}",
            xml.1
        );
        editor.save();
        let saved = Editor::open(&path, dividers()).expect("it opens again");
        put_node(&window, &saved, "mystery");
        assert_eq!(window.get_datasheet(), sheet);
    }

    /// What the description tree says about a node, and about each of its
    /// attributes, reaches the window, and the foot of the window shows the
    /// one for the field that has the focus -- the node's own while none has.
    #[test]
    fn what_is_said_about_a_field_is_shown_while_it_has_the_focus() {
        use i_slint_backend_testing::ElementHandle;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "devices:\n  - type app_dev:\n      - device: bay\n        \
             executable: /bin/true\n        app-device-arg: \"--bay\"\n",
        )
        .expect("a device that is a program");
        let editor = Editor::open(&path, dividers()).expect("it opens");

        let (_, _, _, fields, about) = panel_of(&editor, &None, Some("bay"));
        assert!(!about.is_empty(), "the node's own description says nothing");
        let executable = fields
            .iter()
            .find(|field| field.name == "executable")
            .expect("the window offers executable");
        assert!(
            !executable.about.is_empty(),
            "nothing is said about executable"
        );

        i_slint_backend_testing::init_no_event_loop();
        let window = NodeWindow::new().expect("a window");
        put_node(&window, &editor, "bay");
        window.show().expect("the window shows");
        assert_eq!(
            window.get_about_shown(),
            about.as_str(),
            "before any field"
        );

        // The first box to write in is the executable's: it is the first
        // attribute an app's description asks for that is not a true or false.
        let boxes =
            ElementHandle::find_by_element_type_name(&window, "LineEdit")
                .collect::<Vec<_>>();
        let named = fields
            .iter()
            .filter(|field| !field.is_heading && field.kind != "boolean")
            .collect::<Vec<_>>();
        let at = named
            .iter()
            .position(|field| field.name == "executable")
            .expect("executable is a box to write in");
        // Past the node's own name, which is the box at the top.
        boxes[at + 1]
            .mock_single_click(slint::platform::PointerEventButton::Left);
        assert_eq!(
            window.get_about_shown(),
            executable.about.as_str(),
            "the field with the focus"
        );
    }

    /// Whether each widget of some kinds is drawn with a black edge, read
    /// from the window as it is drawn: Slint's own edges, too faint for high
    /// contrast, are set where no property of ours shows them.
    ///
    /// # Arguments
    ///
    /// * `window` - The window, made on [`headless::Headless`].
    /// * `size`   - The size to draw it at, in pixels.
    /// * `kinds`  - The widgets' type names, Slint's own.
    ///
    /// # Returns
    ///
    /// For each widget in view, its kind, its label, and whether its left
    /// edge, halfway down, is black.
    fn black_edges<W: slint::ComponentHandle + 'static>(
        window: &W,
        size: (u32, u32),
        kinds: &[&'static str],
    ) -> Vec<(&'static str, String, bool)> {
        use i_slint_backend_testing::ElementHandle;

        window.show().expect("the window shows");
        // Once for the rows to be made, and once as they stand.
        headless::drawn(window.window(), size);
        let pixels = headless::drawn(window.window(), size);

        let mut found = Vec::new();
        for &kind in kinds {
            for widget in ElementHandle::find_by_element_type_name(window, kind)
            {
                let (at, its) = (widget.absolute_position(), widget.size());
                let (x, y) = (at.x.round(), at.y + its.height / 2.0);
                if its.width == 0.0 || x as u32 >= size.0 || y as u32 >= size.1
                {
                    continue;
                }
                let pixel = (y as usize * size.0 as usize + x as usize) * 4;
                found.push((
                    kind,
                    widget.accessible_label().unwrap_or_default().to_string(),
                    pixels[pixel..pixel + 3] == [0, 0, 0],
                ));
            }
        }
        found
    }

    /// In high contrast everything typed in or pressed has a black edge, and
    /// in the other themes the edge Slint gives it: a node's window's fields,
    /// its comment and its buttons, and a drop-down list.
    #[test]
    fn what_is_typed_in_or_pressed_has_a_black_edge_in_high_contrast() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "devices:\n  - type app_dev:\n      - device: bay\n        \
             executable: /bin/true\n",
        )
        .expect("a device that is a program");
        let editor = Editor::open(&path, dividers()).expect("it opens");

        // Slint keeps a platform for each thread, and a test has its own.
        slint::platform::set_platform(Box::new(headless::Headless))
            .expect("no other platform on this thread");
        for theme in [Theme::HighContrast, Theme::Light, Theme::Dark] {
            let node = NodeWindow::new().expect("a window");
            node.global::<Colors>().set_theme(theme);
            put_node(&node, &editor, "bay");
            let mut found = black_edges(
                &node,
                (600, 1000),
                &["LineEdit", "TextEdit", "Button"],
            );
            let group = SimWindow::new().expect("a window");
            group.global::<Colors>().set_theme(theme);
            found.extend(black_edges(&group, (600, 600), &["ComboBox"]));

            for (kind, least) in [
                ("LineEdit", 3),
                ("TextEdit", 1),
                ("Button", 2),
                ("ComboBox", 1),
            ] {
                let seen = found.iter().filter(|f| f.0 == kind).count();
                assert!(seen >= least, "{theme:?}: {seen} of {kind} drawn");
            }
            for (kind, label, black) in found {
                assert_eq!(
                    black,
                    theme == Theme::HighContrast,
                    "{theme:?}: the {kind} {label:?}"
                );
            }
        }
    }

    /// An inert main window has a veil over it that greys it and takes the
    /// presses, and the questions are in front of the veil.
    ///
    /// `inert` is set from Rust and what it does is in the markup, so this
    /// reads the markup: a veil over the whole window, after the surface,
    /// which is what puts it over the surface and over the menus. A menu is a
    /// way of editing too, and a window that stopped presses reaching the
    /// canvas but not the menus would be inert in the half nobody would test
    /// by hand. The question and the alert come after the veil, so they are
    /// in front of it and take their own presses.
    #[test]
    fn an_inert_main_window_has_an_area_over_it() {
        let markup = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("ui/main.slint"),
        )
        .expect("the markup this binary was built from");

        let window = markup
            .split("export component MainWindow inherits Window {")
            .nth(1)
            .expect("the markup has a main window");
        let body = window
            .split("\n}\n")
            .next()
            .expect("the main window has a body");

        let overlay = body
            .find("if root.inert: Rectangle {")
            .expect("an inert main window has a veil over it");
        let surface = body
            .find("surface := Surface {")
            .expect("the main window has its surface");
        assert!(
            overlay > surface,
            "the area that takes the presses is written before the surface, \
             so the surface is over it and takes them instead"
        );
        let veil = &body[overlay..];
        let veil =
            &veil[..veil.find("\n    }\n").expect("the end of the veil")];
        for said in [
            "width: 100%;",
            "height: 100%;",
            "background:",
            "TouchArea {",
        ] {
            assert!(
                veil.contains(said),
                "the veil over an inert window does not say {said:?}, so it \
                 does not grey all of it and take its presses"
            );
        }
        for dialog in [
            "if root.problems-up: ProblemsPanel {",
            "if root.alert-up: AlertPanel {",
        ] {
            let at = body.find(dialog).unwrap_or_else(|| {
                panic!("the main window does not ask {dialog:?}")
            });
            assert!(at > overlay, "{dialog:?} is behind the veil");
        }
    }

    /// Nothing the editor places itself covers a pane's own name.
    ///
    /// Each pane has a band at its top with its name in it -- "Gateway",
    /// "Vehicle", "Sensors/actuators" -- painted in that pane's own tint, and
    /// the band is what a pane has to say when it is empty or when somebody has
    /// lost their bearings. A node somebody *drags* there is their own
    /// business; one the editor put there would be the editor covering a name
    /// nobody asked it to cover.
    ///
    /// The bands are written down in `pane::NAMES` and drawn in
    /// tcs-diagram's `diagram.slint`, so this reads the markup and holds the
    /// two against each other: a band made deeper in the window without this
    /// would leave the row reserved shallower than the row that is drawn, and a
    /// node would be placed over a name.
    #[test]
    fn nothing_placed_by_the_editor_covers_a_panes_name() {
        let markup = markup();
        // The same markup with its line breaks and indentation taken out, so
        // that what is asked of it is what it says rather than how it is laid
        // out.
        let tightened: String =
            markup.split_whitespace().collect::<Vec<&str>>().join(" ");

        // The three names, each at the same height inside its own band.
        for name in ["\"Gateway\"", "\"Vehicle\"", "\"Sensors/actuators\""] {
            let at = markup
                .split(&format!("text: {name};"))
                .next()
                .expect("the markup names the panes");
            let said = at.rsplit("y:").next().expect("a y for the name");
            assert!(
                said.trim_start().starts_with("Space.tight"),
                "the {name} label is no longer at Space.tight, so pane::NAMES \
                 is out of date"
            );
        }

        // One band per pane, each starting at the top of its pane, all of one
        // depth, and each painted in its own pane's tint. Three of them: a
        // band belongs to the pane whose name is in it.
        for (ground, width) in [
            ("device-ground", "root.device-divider;"),
            (
                "vehicle-ground",
                "root.vehicle-divider - root.device-divider;",
            ),
            (
                "gateway-ground",
                "root.working-width - root.vehicle-divider;",
            ),
        ] {
            let band = format!(
                "y: 0; width: {width} height: root.heading-tall; \
                 background: root.{ground};"
            );
            assert!(
                tightened.contains(&band),
                "the band painted root.{ground} is not a pane-wide row at the \
                 top of its pane, so pane::NAMES is out of date"
            );
        }

        // And its depth is asked of the labels rather than chosen, which is
        // what `NAMES` is the generous answer to.
        assert!(
            tightened.contains(
                "property <length> heading-tall: \
                 max(gateway-heading.preferred-height, \
                 max(vehicle-heading.preferred-height, \
                 device-heading.preferred-height)) + 2 * Space.tight;"
            ),
            "the bands' depth is no longer the tallest label plus Space.tight \
             above and below, so pane::NAMES is out of date"
        );
        for said in [
            "out property <length> tight: 4px;",
            "out property <length> small: Fonts.window;",
        ] {
            assert!(
                markup.contains(said),
                "the markup no longer says {said:?}, so pane::NAMES is out of \
                 date"
            );
        }

        let (top, height) = pane::NAMES;
        assert_eq!(top, 0, "a band is drawn, so it starts at the pane's top");
        // And Fonts.window is twelve points, which is sixteen pixels: see
        // tcs-ui/ui/fonts.slint.
        let fonts = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../tcs-ui/ui/fonts.slint"),
        )
        .expect("tcs-ui's fonts read");
        assert!(
            fonts.contains("out property <length> window: 12pt;"),
            "Fonts.window is no longer twelve points, so pane::NAMES is out of \
             date"
        );
        assert!(
            height >= 21 + 2 * 4,
            "a sixteen-pixel line wants twenty-one pixels of box, with four \
             above it and four below, and the band is {height}"
        );

        // On an empty canvas, scrolled to the top of the sheet, every type
        // goes below its pane's band rather than over it.
        for kind in NodeType::ALL {
            let at = pane::place_in(&[], kind.spelling(), dividers(), (0, 700));
            assert!(
                at.1 >= top + height,
                "{} was placed at {at:?}, which covers the pane names at \
                 {top}..{}",
                kind.spelling(),
                top + height
            );
        }

        // And so does every node of an arrangement, which lays the whole
        // canvas out at once.
        let where_ = tempfile::tempdir().expect("a directory");
        let mut editor =
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens");
        for (name, kind) in [
            ("a", "i2c"),
            ("b", "i2c"),
            ("c", "compute"),
            ("d", "gateway_radio"),
        ] {
            editor.edit(Edit::AddNode {
                name: name.to_string(),
                node_type: kind.to_string(),
                home: None,
            });
        }
        editor.arrange(dividers());
        for node in &editor.document().nodes {
            assert!(
                node.at.1 >= top + height,
                "{} was arranged at {:?}, which covers the pane names",
                node.name,
                node.at
            );
        }
    }

    /// A new node goes as high as it fits, in view, covering nothing.
    ///
    /// The three places it may go, in the order somebody would look: the
    /// highest in view, then the lowest above the view, then the highest below
    /// it. A sheet is longer than a window, so all three happen.
    #[test]
    fn a_new_node_goes_as_high_as_it_fits_in_view() {
        let d = dividers();
        let (width, height) = size_of("i2c");
        let (left, _) = pane::pane_for("i2c", d);

        // An empty pane: the top of the view, wherever the view is.
        let scrolled = (600, 400);
        assert_eq!(
            pane::place_in(&[], "i2c", d, scrolled),
            (left, pane::grid_ceil(600)),
            "a new node goes at the top of what is on the screen"
        );

        // A row of them across the pane, and the next goes under the row
        // rather than on top of one.
        let mut taken: Vec<(i32, i32, u32, u32)> = Vec::new();
        let mut x = left;
        while x <= pane::pane_for("i2c", d).1 {
            taken.push((x, 600, width, height));
            x += width as i32;
        }
        let under = pane::place_in(&taken, "i2c", d, scrolled);
        assert!(under.1 >= 600 + height as i32, "{under:?}");
        assert!(under.1 < 600 + 400, "and still in view: {under:?}");

        // A view packed solid: the lowest place *above* it, which is the
        // nearest and so the shortest scroll.
        let mut packed: Vec<(i32, i32, u32, u32)> = Vec::new();
        let mut y = 600 - 200;
        while y < 600 + 400 {
            let mut x = left;
            while x <= pane::pane_for("i2c", d).1 {
                packed.push((x, y, width, height));
                x = pane::grid_after(x);
            }
            y = pane::grid_after(y);
        }
        let above = pane::place_in(&packed, "i2c", d, scrolled);
        assert!(
            above.1 + height as i32 <= 600 - 200,
            "a node should go above the view when the view is full: {above:?}"
        );

        // And everything above as well: below the view, highest first.
        let mut walled = packed.clone();
        let mut y = 0;
        while y < 600 - 200 {
            let mut x = left;
            while x <= pane::pane_for("i2c", d).1 {
                walled.push((x, y, width, height));
                x = pane::grid_after(x);
            }
            y = pane::grid_after(y);
        }
        let below = pane::place_in(&walled, "i2c", d, scrolled);
        assert!(
            below.1 >= 600 + 400,
            "a node should go below the view when everything above is taken: \
             {below:?}"
        );
        assert!(below.1 + height as i32 <= pane::WORKING_HEIGHT, "{below:?}");
    }

    /// The divider comes back where it was left.
    ///
    /// What is written down is a percentage and what the canvas works in is
    /// pixels, so the two conversions have to agree or the panes would creep
    /// by a step every time the editor started. Every position the control can
    /// settle on, round tripped.
    #[test]
    fn the_dividers_survive_being_written_down() {
        for gateway in settings::LEAST..=settings::MOST {
            for vehicle in [settings::LEAST, 25, settings::DEFAULT_VEHICLE] {
                let (gateway, vehicle) = settings::shares(gateway, vehicle);
                let dividers = dividers_for(gateway, vehicle);
                assert!(
                    pane::is_on_grid(dividers.devices),
                    "{vehicle}% is off the grid"
                );
                assert!(
                    pane::is_on_grid(dividers.vehicle),
                    "{gateway}% is off the grid"
                );
                // And a percentage means what it says: that much of the
                // working pane, within the grid step it is snapped to, counted
                // from the right where the gateway pane is.
                assert!(
                    (dividers.vehicle - WORKING_WIDTH * (100 - gateway) / 100)
                        .abs()
                        <= 2,
                    "a gateway pane of {gateway}% left the divider at {} of \
                     {WORKING_WIDTH}",
                    dividers.vehicle
                );
                assert!(
                    (dividers.devices
                        - WORKING_WIDTH * (100 - gateway - vehicle) / 100)
                        .abs()
                        <= 2,
                    "a vehicle pane of {vehicle}% left the divider at {} of \
                     {WORKING_WIDTH}",
                    dividers.devices
                );
                let (gateway_again, vehicle_again) = percents_for(dividers);
                assert_eq!(
                    dividers_for(gateway_again, vehicle_again),
                    dividers,
                    "{gateway}% and {vehicle}% come back as \
                     {gateway_again}% and {vehicle_again}%"
                );
            }
        }

        // And percentages outside the rule are brought inside it rather than
        // obeyed: a hand-edited settings file is still a file the editor has
        // to open.
        assert_eq!(
            dividers_for(0, 200),
            dividers_for(settings::LEAST, settings::MOST)
        );
        assert_eq!(
            dividers_for(-5, -5),
            dividers_for(settings::LEAST, settings::LEAST)
        );
    }

    /// No working pane can be squeezed away.
    ///
    /// The rule that was asked for: each pane keeps at least a tenth of
    /// the working pane, so none can be dragged shut -- and with three of
    /// them, a divider stops a tenth short of its neighbour as well as of
    /// the edge. A pane with nothing visible in it is a pane whose nodes
    /// cannot be reached, and the drag that does it is one press away.
    #[test]
    fn no_pane_can_be_squeezed_away() {
        let document = Document::new();
        let d = dividers();
        let step = WORKING_WIDTH * settings::LEAST / 100;

        let (low, high) = divider_range(&document, d, Pane::Devices);
        assert_eq!(low, step, "the device pane keeps a tenth");
        assert_eq!(high, d.vehicle - step, "and so does the vehicle's");

        let (low, high) = divider_range(&document, d, Pane::Vehicle);
        assert_eq!(low, d.devices + step);
        assert_eq!(
            high,
            WORKING_WIDTH - step,
            "the gateway pane keeps a tenth"
        );
        assert!(low > 0 && high < WORKING_WIDTH);
    }

    /// The divider stops against a node rather than passing over it.
    ///
    /// Which is what keeps every node in the pane its type belongs to without
    /// the divider quietly rearranging the diagram: a line that stops where it
    /// would orphan something says what it is doing while it does it.
    #[test]
    fn the_divider_stops_against_a_node() {
        let mut document = Document::new();
        let width = style::WIDTH as i32;
        let d = dividers();

        // A computation in the vehicle pane and the ground link in the gateway
        // pane, both where they belong.
        document.apply(&Edit::AddNode {
            name: "to_kelvin".into(),
            node_type: "compute".into(),
            home: None,
        });
        document.apply(&Edit::MoveNode {
            node: "to_kelvin".into(),
            was: (0, 0),
            now: (400, 40),
        });
        document.apply(&Edit::AddNode {
            name: "ground".into(),
            node_type: "gateway_radio".into(),
            home: None,
        });
        document.apply(&Edit::MoveNode {
            node: "ground".into(),
            was: (0, 0),
            now: (d.vehicle + 48, 40),
        });

        let (low, high) = divider_range(&document, d, Pane::Vehicle);
        assert_eq!(low, 400 + width, "the computation's right edge stops it");
        assert_eq!(
            high,
            d.vehicle + 48,
            "the ground link's left edge stops it"
        );
        assert!(low <= d.vehicle && d.vehicle <= high, "{low}..{high}");

        // A node on the wrong side of the divider holds nothing. Otherwise one
        // such node -- read from a file that put it there -- would freeze the
        // control, and the way to free it would be to drag the node, which is
        // the thing somebody would be using the divider to make room for.
        document.apply(&Edit::AddNode {
            name: "stray".into(),
            node_type: "gateway_radio".into(),
            home: None,
        });
        document.apply(&Edit::MoveNode {
            node: "stray".into(),
            was: (0, 0),
            now: (d.devices + 8, 200),
        });
        assert_eq!(
            divider_range(&document, d, Pane::Vehicle),
            (low, high),
            "a ground link left of the divider should not pin it"
        );
    }

    /// A group made from the menu gets a name nothing else has.
    #[test]
    fn a_fresh_group_name_is_free() {
        let mut document = Document::new();
        assert_eq!(fresh_group(&document), "group");

        document.apply(&Edit::AddGroup {
            name: "group".into(),
            interval: FIRST_INTERVAL.into(),
        });
        assert_eq!(fresh_group(&document), "group-2");

        document.apply(&Edit::AddGroup {
            name: "group-2".into(),
            interval: FIRST_INTERVAL.into(),
        });
        assert_eq!(fresh_group(&document), "group-3");

        // And it comes with an interval, because a group without one reads
        // nothing.
        assert!(!FIRST_INTERVAL.is_empty());
    }

    /// A new configuration opens with the ground station in it.
    ///
    /// Every graph has one, so the editor places it rather than waiting to be
    /// asked -- and a canvas that opens with the thing everything else
    /// connects to is a canvas that says where to start.
    #[test]
    fn a_new_configuration_starts_with_the_ground_station() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let mut editor = Editor::open(&path, dividers()).expect("it opens");
        seed(&mut editor);

        // And what tcspecial is configured with: every attribute of it, and
        // not one answer. A new configuration is given the questions -- so
        // the window has a field apiece and the required ones are marked --
        // and answers none of them, because a value nobody chose looks as
        // chosen as one somebody did.
        let said = &editor.document().tcspecial;
        for (attribute, _) in tcsprotocol::graph::parameters::ATTRIBUTES {
            assert_eq!(
                said.get(*attribute).map(String::as_str),
                Some(
                    tcsprotocol::graph::parameters::default_of(attribute)
                        .unwrap_or("")
                ),
                "{attribute} should be offered with whatever it defaults to"
            );
        }
        // Which is nothing, for everything but the beacon's interval: a socket
        // has no value that is right until somebody says so, and "how often
        // does the vehicle say it is alive" has one.
        assert_eq!(
            said.get("beacon.default_interval").map(String::as_str),
            Some("1 s")
        );
        // And none of it is a fault: the editor is lazy, and a configuration
        // nobody has filled in yet is one nobody has filled in yet. What it
        // must say before it flies is the ground check's to insist on, with a
        // file and a line.
        assert!(editor.faults().is_empty(), "{:?}", editor.faults());

        // And what reaches the file is what is stated, which is the beacon's
        // interval and nothing else: an unanswered attribute is written out of
        // the file rather than written empty, and a `tcspecial:` with nothing
        // under it would read back as no section at all.
        let written = std::fs::read_to_string(&path).expect("the file");
        assert!(written.contains("default_interval: \"1 s\""), "{written}");
        for unanswered in ["tcs_cmd", "device_telemetry", "log"] {
            assert!(
                !written.contains(unanswered),
                "{unanswered} is not stated and should not be written: \
                 {written}"
            );
        }

        let gateway = editor
            .document()
            .node("gateway-1")
            .expect("a ground station");
        assert_eq!(gateway.node_type, "gateway_radio");
        assert_eq!(gateway.at, GATEWAY_PLACE);
        // The upper left of the gateway working pane, which is where the ground
        // link belongs.
        let (left, right) = pane::pane_for("gateway_radio", dividers());
        assert!(gateway.at.0 >= left && gateway.at.0 <= right);

        // Undoable, like any other edit: somebody drawing a page of a bigger
        // configuration does not want a second ground station on it.
        assert!(editor.undo_depth() >= 1);
        editor.undo();
        editor.undo();
        assert!(
            editor.document().node("gateway-1").is_none(),
            "the ground station cannot be taken back"
        );

        // And written, because every edit is: the file is a configuration
        // from the moment it is opened.
        assert!(
            tcsos::fs::path_exists(&path),
            "the new configuration was not written"
        );
    }

    /// Nothing is seeded into a configuration that is not new.
    ///
    /// Two ways a document can be empty and not new, and both would be the
    /// editor putting back something somebody had got rid of.
    #[test]
    fn a_configuration_that_is_not_new_is_left_alone() {
        let where_ = tempfile::tempdir().expect("a directory");

        // One that has something in it.
        let mut editor =
            Editor::open(&where_.path().join("a.ytcs"), dividers())
                .expect("it opens");
        editor.edit(Edit::AddNode {
            name: "to_kelvin".into(),
            node_type: "compute".into(),
            home: None,
        });
        seed(&mut editor);
        assert!(editor.document().node("gateway-1").is_none());

        // One somebody has emptied, which has a history behind it.
        let mut editor =
            Editor::open(&where_.path().join("b.ytcs"), dividers())
                .expect("it opens");
        editor.edit(Edit::AddNode {
            name: "to_kelvin".into(),
            node_type: "compute".into(),
            home: None,
        });
        editor.undo();
        assert!(editor.document().nodes.is_empty());
        seed(&mut editor);
        assert!(
            editor.document().node("gateway-1").is_none(),
            "a configuration somebody emptied was refilled"
        );
    }

    /// No line in the worked example is drawn through a node.
    ///
    /// The rules are checked in `route.rs` against boxes and numbers; this
    /// asks the same question of a real configuration, which is where a
    /// routing fault was actually found. The return link of the example used
    /// to run its long leg straight through the box of the node it was
    /// arriving at.
    ///
    /// The thermostat, because `example.*` ships with no lines at all: it is
    /// the file the editor opens by default and the one somebody draws their
    /// own graph in, and the worked example is where the shipped lines live.
    #[test]
    fn no_line_of_the_worked_example_is_drawn_through_a_node_or_along_another()
    {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");

        // The worked example, which is the shipped configuration with lines in
        // it: `example.*` is the one somebody opens the editor on and draws
        // their own, and it ships with none.
        for extension in ["ytcs", "xtcs"] {
            let editor = Editor::open(
                &root.join(format!("tests/manual/thermostat.{extension}")),
                dividers(),
            )
            .expect("it opens");
            let document = editor.document();

            // The same boxes and the same ends views_of works out, because
            // what is being checked is what gets drawn.
            let obstacles: Vec<route::Obstacle> = document
                .nodes_in(&None)
                .iter()
                .map(|node| {
                    let (width, height) = size_of(&node.node_type);
                    route::Obstacle::new(
                        node.at.0 as f32,
                        node.at.1 as f32,
                        width as f32,
                        height as f32,
                    )
                })
                .collect();
            assert!(
                !obstacles.is_empty(),
                "thermostat.{extension} has no nodes"
            );
            assert!(!document.links.is_empty(), "and no links");

            // Every route, laid in the order the configuration holds the
            // links, as the canvas lays them, so that each is checked against
            // the ones already on it.
            let mut taken: Vec<Vec<(f32, f32)>> = Vec::new();
            // How much of the drawing is one line lying along another, and
            // how much it would be if each route were laid in ignorance of
            // the rest -- which is what the router did before the lanes.
            let (mut along, mut blind) = (0u32, 0u32);
            for link in &document.links {
                // The same ends the canvas draws, which is the point of
                // asking here: see ends_of.
                let ends = ends_of(document, link, &None, dividers());
                let through = route::runs_through(ends, &obstacles);
                assert_eq!(
                    through, 0,
                    "thermostat.{extension}: the line from {} to {} runs \
                     through {through} node(s)",
                    link.from, link.to
                );

                // And no two lines run along one track. Crossing is fine --
                // a crossing is a point, and a reader follows each line
                // through it -- but a shared run is one line hiding another,
                // and the hidden one reads as a link that is not there.
                //
                // Except where the two are joined to the same node, which is
                // the one case nothing can route around: two lines arriving
                // at one terminal arrive at one point, so they approach it
                // together however they got there -- and that reads as lines
                // meeting rather than as a line gone missing.
                let points = route::lay(ends, &obstacles, &taken);
                // Joined is asked of the lines rather than of the names: two
                // routes that start or end at the same point are two lines
                // meeting at one terminal, whatever their links are called.
                let meets = |one: &[(f32, f32)], two: &[(f32, f32)]| {
                    let ends = |p: &[(f32, f32)]| {
                        [p.first().copied(), p.last().copied()]
                    };
                    ends(one).iter().flatten().any(|a| {
                        ends(two).iter().flatten().any(|b| {
                            (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0
                        })
                    })
                };
                let apart: Vec<Vec<(f32, f32)>> = taken
                    .iter()
                    .filter(|theirs| !meets(&points, theirs))
                    .cloned()
                    .collect();
                along += route::shared(&points, &apart);
                // What the same link would have cost before the lanes: the
                // route the router picks when it is told about nothing.
                blind +=
                    route::shared(&route::lay(ends, &obstacles, &[]), &apart);
                taken.push(points);
            }

            // A budget rather than nothing, and the budget is what the
            // router actually reaches on this drawing: nothing. With the
            // links in the order the configuration holds them, by the node
            // each leaves, no two routes share a run -- where in the order a
            // file once wrote them twenty-two lane-widths did, against a
            // hundred and seven laid in ignorance of each other, the rest
            // being the cases with no lane free.
            //
            // Stated as a number for two reasons: a change that brings
            // overlap back fails here, and a drawing that comes to need some
            // has to say so by raising it rather than the rule being quietly
            // loosened.
            assert!(
                along == 0,
                "thermostat.{extension}: {along} lane-widths of line lie along \
                 another line, and the budget is none"
            );
            // And laying each route against the others has to beat laying
            // each in ignorance of them, which is the whole claim.
            assert!(
                along == 0 || blind > along * 2,
                "thermostat.{extension}: laying the routes against each other \
                 should more than halve the overlap, and it was {along} \
                 against {blind}"
            );
        }
    }

    /// What needs a window, which is one test because only one may have one.
    ///
    /// One test per binary may start the testing backend, and its windows
    /// belong to the thread that made them -- so these are functions called in
    /// order rather than tests of their own, as tcs-moc's window tests are.
    #[test]
    fn what_a_window_shows_and_what_a_gesture_does() {
        i_slint_backend_testing::init_integration_test_with_system_time();

        dragging_a_node_moves_it();
        a_click_opens_a_window_per_node();
        the_group_window_offers_every_group();
        leaving_offers_to_write_what_the_files_do_not_have();
        the_menu_opens_the_tcspecial_parameters();
        a_devices_panel_carries_its_simulation_settings();
        the_menu_opens_the_simulators_groups();
        a_group_window_sets_every_device_in_its_group();
        a_device_stays_in_the_device_working_pane();
        the_divider_can_be_dragged();
        a_node_follows_the_pointer_and_reports_where_it_went();
        an_existing_configuration_is_on_the_canvas();
        a_link_is_drawn_by_clicking_a_terminal_then_a_node();
        a_link_is_taken_out_from_its_own_node();
        placing_a_described_node_answers_what_it_describes();
        an_error_is_put_where_it_cannot_be_missed();
        a_fault_is_put_where_it_cannot_be_missed();
        the_menu_arranges_the_nodes_and_shows_them();
        the_line_being_drawn_follows_the_pointer();
        deleting_a_node_asks_first();
        the_main_window_is_inert_until_what_came_up_is_read();
        two_spellings_that_differ_are_asked_about_first();
        ignoring_the_warning_gives_the_presses_back();
        the_warning_offers_a_way_out_of_the_editor();
        an_error_chosen_from_the_button_is_gone_to_and_leaves_when_put_right();
        closing_the_main_window_closes_what_says_what_is_wrong();
        the_list_of_concerns_follows_every_change();
        an_emptied_field_takes_the_attribute_off();
        a_type_carried_out_of_its_list_goes_where_it_is_let_go();
        a_physical_type_carried_out_goes_where_it_is_let_go();
        a_typed_value_is_taken_when_it_is_done();
        a_component_placed_on_a_page_is_drawn_only_there();
        every_field_of_a_node_is_in_view_and_its_name_clears();
        a_line_or_a_node_is_selected_by_a_right_click_and_deleted();
        several_nodes_are_selected_by_ctrl_a_box_and_select_all();
        what_is_selected_is_copied_cut_pasted_moved_and_deleted_together();
        open_and_close_put_another_configuration_in_the_window();
        started_with_no_file_the_window_has_nothing_open();
        the_lines_follow_a_drag_of_several_nodes();
        a_screen_reader_is_told_each_node_and_line();
    }

    /// A screen reader is told each node on the canvas as an item of the
    /// diagram, by its name, with its type in its description, and that it
    /// may be selected; its name drawn on it is not said a second time. Each
    /// line is told by its tip, which names both ends.
    fn a_screen_reader_is_told_each_node_and_line() {
        use i_slint_backend_testing as testing;
        use slint::Model;

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let path = root.join("examples/thermostat/thermostat.ytcs");
        let editor = Editor::open(&path, dividers()).expect("it opens");
        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        put(
            &ui,
            &editor,
            &None,
            (None, None),
            dividers(),
            lists(),
            (None, None),
        );
        ui.window()
            .set_size(slint::LogicalSize::new(2400.0, 1000.0));
        ui.show().expect("the window shows");

        let node = ui.get_nodes().row_data(0).expect("a node");
        let told: Vec<_> = testing::ElementHandle::find_by_accessible_label(
            &ui,
            node.name.as_str(),
        )
        .filter(|found| {
            found.accessible_role() == Some(testing::AccessibleRole::ListItem)
        })
        .collect();
        assert_eq!(told.len(), 1, "{} is told once, as an item", node.name);
        let description =
            told[0].accessible_description().expect("a description");
        assert!(
            description.starts_with(node.type_line.as_str()),
            "{description:?} says its type, {:?}",
            node.type_line
        );
        assert_eq!(told[0].accessible_item_selectable(), Some(true));
        assert!(
            testing::ElementHandle::find_by_accessible_label(
                &ui,
                node.name.as_str()
            )
            .all(|found| found.accessible_role()
                != Some(testing::AccessibleRole::Text)),
            "the name drawn on {} is not said again",
            node.name
        );

        let link = ui.get_links().row_data(0).expect("a line");
        assert!(!link.tip.is_empty(), "a line has a tip");
        assert!(
            testing::ElementHandle::find_by_accessible_label(
                &ui,
                link.tip.as_str()
            )
            .any(|found| found.accessible_role()
                == Some(testing::AccessibleRole::Text)),
            "the line is told by its tip, {:?}",
            link.tip
        );
        ui.hide().expect("the window hides");
    }

    /// While one of two selected nodes is dragged, the lines to both are
    /// drawn where the hand has them, the line between two nodes that are
    /// not moving staying where it was; once the hand lets go, they are
    /// drawn where the document then has them.
    ///
    /// Through the window, with the pointer, for the markup's part: the drag
    /// reports how far it has gone as the hand moves.
    fn the_lines_follow_a_drag_of_several_nodes() {
        use slint::platform::{PointerEventButton, WindowEvent};

        let where_ = tempfile::tempdir().expect("a directory");
        let devices = dividers().devices;
        let (editor, ui, views) = drawn(
            where_.path(),
            &[
                ("ground", "gateway_radio", (16, 120)),
                ("mean", "compute", (devices + 40, 120)),
                ("scale", "compute", (devices + 40, 400)),
                ("sensor", "i2c", (24, 120)),
            ],
            &[("sensor", "mean"), ("mean", "ground"), ("scale", "ground")],
        );
        ui.show().expect("the window shows");
        ui.invoke_node_selected("mean".into());
        ui.invoke_node_toggled("scale".into());

        let canvas =
            i_slint_backend_testing::ElementHandle::find_by_element_id(
                &ui,
                "Surface::canvas",
            )
            .next()
            .expect("the window has a canvas");
        let origin = canvas.absolute_position();
        let mean = ui
            .get_nodes()
            .iter()
            .find(|node| node.name == "mean")
            .expect("drawn");
        let start = slint::LogicalPosition::new(
            origin.x + mean.x + mean.width / 2.0,
            origin.y + mean.y + mean.height / 2.0,
        );
        let end = slint::LogicalPosition::new(start.x, start.y + 60.0);
        let routes = |ui: &MainWindow| -> Vec<String> {
            ui.get_links().iter().map(|l| l.route.to_string()).collect()
        };
        // What the lines are with these nodes this far down, as the
        // document would draw them.
        let moved_by = |down: i32, names: &[&str]| -> Vec<String> {
            let mut document = editor.borrow().document().clone();
            for node in &mut document.nodes {
                if names.contains(&node.name.as_str()) {
                    node.at.1 += down;
                }
            }
            lines_of(&document, &None, dividers(), None, None)
                .iter()
                .map(|l| l.route.to_string())
                .collect()
        };
        let before = routes(&ui);
        assert_eq!(before, moved_by(0, &[]));

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: start });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button: PointerEventButton::Left,
        });
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: end });
        let during = routes(&ui);
        assert_eq!(
            during,
            moved_by(60, &["mean", "scale"]),
            "the lines are drawn where the hand has both nodes"
        );
        assert_ne!(during, before, "and so have moved");
        assert_eq!(views.borrow().selection(&None).len(), 2);

        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button: PointerEventButton::Left,
        });
        assert_eq!(
            routes(&ui),
            moved_by(0, &[]),
            "and once it lets go, where the document has them"
        );
        assert_ne!(routes(&ui), before, "which has moved them");
        ui.hide().ok();
    }

    /// Started with no file named, as `main` starts it, the window opens with
    /// nothing in it, taking presses, asking nothing; and Open opens a
    /// configuration in it.
    fn started_with_no_file_the_window_has_nothing_open() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("later.ytcs");
        {
            let mut writer = Editor::open(&path, dividers()).expect("opens");
            writer.edit(Edit::AddNode {
                name: "ground".into(),
                node_type: "gateway_radio".into(),
                home: None,
            });
            assert!(writer.trouble().is_none(), "{:?}", writer.trouble());
        }

        let settings = settings::Settings::default();
        let editor = Rc::new(RefCell::new(Editor::closed()));
        let (ui, views) = open_main(
            &editor,
            &settings,
            Rc::new(std::cell::Cell::new(dividers())),
            Rc::new(std::cell::Cell::new(lists())),
        )
        .expect("a window");
        assert!(ui.get_closed(), "it says nothing is open");
        assert!(!ui.get_inert(), "and takes presses, for File > Open");
        assert!(!ui.get_spellings_up() && !ui.get_problems_up());
        assert!(!ui.get_alert_up(), "nothing is wrong with nothing");
        assert_eq!(ui.get_nodes().row_count(), 0);
        assert_eq!(ui.get_path(), "", "and no file is named in the title");

        open_chosen(&editor, &views, std::slice::from_ref(&path));
        assert!(editor.borrow().is_open());
        assert!(!ui.get_closed());
        assert!(editor.borrow().document().node("ground").is_some());
        ui.hide().ok();
    }

    /// A session on a new file in a temporary directory, with nodes at
    /// places and lines between them, and a main window wired to it and
    /// drawn, wide enough that the sheet is drawn whole.
    ///
    /// # Arguments
    ///
    /// * `where_` - The directory the configuration is written in.
    /// * `nodes`  - Each node's name, type and place, which is brought onto
    ///              the grid and into the node's own pane.
    /// * `lines`  - Each line, by the names of the nodes it joins, leaving
    ///              its first's `world-out`.
    ///
    /// # Returns
    ///
    /// The session, the window and its views.
    fn drawn(
        where_: &std::path::Path,
        nodes: &[(&str, &str, (i32, i32))],
        lines: &[(&str, &str)],
    ) -> (Rc<RefCell<Editor>>, MainWindow, Rc<RefCell<Views>>) {
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.join("drawn.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, node_type, at) in nodes {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
            // Where the editor would put it: on the grid and in its own
            // pane, as a node placed or dragged always is.
            editor.borrow_mut().edit(Edit::MoveNode {
                node: name.to_string(),
                was: (0, 0),
                now: confine(node_type, dividers(), *at),
            });
        }
        for (from, to) in lines {
            editor.borrow_mut().edit(Edit::AddLink {
                link: journal::Link::joining(from, Some("world-out"), to, None),
            });
        }
        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = views_for(&ui);
        let chosen = views.borrow().chosen.clone();
        let drawing = views.borrow().drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());
        ui.window()
            .set_size(slint::LogicalSize::new(2400.0, 1000.0));
        (editor, ui, views)
    }

    /// Which nodes a window draws as selected, by name, in its order.
    ///
    /// # Arguments
    ///
    /// * `ui` - The window.
    ///
    /// # Returns
    ///
    /// The names.
    fn drawn_selected(ui: &MainWindow) -> Vec<String> {
        let also = ui.get_also_chosen();
        ui.get_nodes()
            .iter()
            .enumerate()
            .filter(|(i, node)| {
                node.name == ui.get_selected()
                    || also.row_data(*i).unwrap_or(false)
            })
            .map(|(_, node)| node.name.to_string())
            .collect()
    }

    /// A press with Ctrl or Shift held adds a node to what is selected or
    /// takes it out; a click without them selects one alone; a box drawn on
    /// bare sheet selects what is wholly inside it, beside what was with
    /// Ctrl held; and Select all selects every node on the page.
    ///
    /// Through the window, as a person does it, for the markup's part: the
    /// modifiers reach the node's press, and the box is drawn by the sheet.
    fn several_nodes_are_selected_by_ctrl_a_box_and_select_all() {
        use slint::platform::{Key, PointerEventButton, WindowEvent};

        let where_ = tempfile::tempdir().expect("a directory");
        let vehicle = dividers().vehicle;
        let (editor, ui, views) = drawn(
            where_.path(),
            &[
                ("ground", "gateway_radio", (16, 120)),
                ("sensor", "i2c", (vehicle + 24, 120)),
                ("probe", "i2c", (vehicle + 24, 400)),
            ],
            &[],
        );
        ui.show().expect("the window shows");
        let canvas =
            i_slint_backend_testing::ElementHandle::find_by_element_id(
                &ui,
                "Surface::canvas",
            )
            .next()
            .expect("the window has a canvas");
        let origin = canvas.absolute_position();
        let on_sheet = |(x, y): (f32, f32)| {
            slint::LogicalPosition::new(origin.x + x, origin.y + y)
        };
        let middle = |name: &str| {
            let node = ui
                .get_nodes()
                .iter()
                .find(|node| node.name == name)
                .expect("drawn");
            on_sheet((node.x + node.width / 2.0, node.y + node.height / 2.0))
        };
        let press = |at| {
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: at });
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position: at,
                button: PointerEventButton::Left,
            });
        };
        let release = |at| {
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position: at,
                button: PointerEventButton::Left,
            });
        };
        let click = |at| {
            press(at);
            release(at);
        };
        let control = |down: bool| {
            let text: slint::SharedString = Key::Control.into();
            ui.window().dispatch_event(if down {
                WindowEvent::KeyPressed { text }
            } else {
                WindowEvent::KeyReleased { text }
            });
        };

        click(middle("sensor"));
        assert_eq!(drawn_selected(&ui), ["sensor"]);
        control(true);
        click(middle("probe"));
        click(middle("ground"));
        control(false);
        assert_eq!(
            views.borrow().selection(&None),
            ["sensor", "ground", "probe"],
            "Ctrl adds, the first press's node still the chosen one"
        );
        let mut shown = drawn_selected(&ui);
        shown.sort();
        assert_eq!(shown, ["ground", "probe", "sensor"], "and draws them");

        // Taken out again, and the chosen one taken out leaves another.
        control(true);
        click(middle("sensor"));
        control(false);
        assert_eq!(views.borrow().selection(&None), ["ground", "probe"]);
        assert_eq!(ui.get_selected(), "ground");

        // A press on one of several keeps them, for a drag; letting go
        // without dragging selects it alone.
        press(middle("probe"));
        assert_eq!(views.borrow().selection(&None).len(), 2);
        release(middle("probe"));
        assert_eq!(views.borrow().selection(&None), ["probe"]);

        // A box round the sensor alone, on bare sheet.
        let sensor = ui
            .get_nodes()
            .iter()
            .find(|node| node.name == "sensor")
            .unwrap();
        let from = on_sheet((sensor.x - 12.0, sensor.y - 12.0));
        let to = on_sheet((
            sensor.x + sensor.width + 12.0,
            sensor.y + sensor.height + 12.0,
        ));
        let band = |from, to| {
            press(from);
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: to });
            release(to);
        };
        band(from, to);
        assert_eq!(
            views.borrow().selection(&None),
            ["sensor"],
            "what is wholly inside, in place of what was"
        );
        // And with Ctrl held, beside what was.
        click(middle("probe"));
        control(true);
        band(from, to);
        control(false);
        assert_eq!(views.borrow().selection(&None), ["probe", "sensor"]);

        // Dragged by one of them, the other is carried as the hand moves, by
        // as much, and both are where the hand left them once it lets go.
        let at = |name: &str| {
            editor.borrow().document().node(name).map(|node| node.at.1)
        };
        let (probe_y, sensor_y) = (at("probe"), at("sensor"));
        let start = middle("probe");
        let end = slint::LogicalPosition::new(start.x, start.y + 60.0);
        press(start);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: end });
        assert_eq!(
            (ui.get_carried_x(), ui.get_carried_y()),
            (0.0, 60.0),
            "the other selected node is carried with the hand"
        );
        // And drawn there: the sensor's body, which is where the drag draws
        // a node, sixty pixels below where the sensor is.
        let sensor = ui
            .get_nodes()
            .iter()
            .find(|node| node.name == "sensor")
            .expect("drawn");
        let body = on_sheet((sensor.x, sensor.y));
        let drawn_at = |at: slint::LogicalPosition| {
            i_slint_backend_testing::ElementHandle::find_by_element_id(
                &ui,
                "NodeShape::moving",
            )
            .any(|body| {
                let p = body.absolute_position();
                (p.x - at.x).abs() < 0.5 && (p.y - at.y).abs() < 0.5
            })
        };
        assert!(
            drawn_at(slint::LogicalPosition::new(body.x, body.y + 60.0)),
            "the sensor is drawn carried"
        );
        release(end);
        assert_eq!(
            (ui.get_carried_x(), ui.get_carried_y()),
            (0.0, 0.0),
            "and carried no further once it lets go"
        );
        let moved =
            |was: Option<i32>, now: Option<i32>| now.unwrap() - was.unwrap();
        assert!(moved(probe_y, at("probe")) > 0, "the probe moved");
        // The same number of grid steps, which is a pixel more or less from
        // one place to another: a step is five millimetres, rounded to
        // pixels.
        assert!(
            (moved(probe_y, at("probe")) - moved(sensor_y, at("sensor"))).abs()
                <= 1,
            "and the sensor with it"
        );
        assert_eq!(views.borrow().selection(&None), ["probe", "sensor"]);

        // A node taken out of the selection by Ctrl and dragged moves alone,
        // carrying nothing.
        let start = middle("sensor");
        let end = slint::LogicalPosition::new(start.x, start.y + 60.0);
        control(true);
        press(start);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: end });
        assert_eq!(ui.get_carried_y(), 0.0, "nothing carried");
        release(end);
        control(false);

        // A click on bare sheet selects nothing, as it did.
        click(on_sheet((sensor.x - 12.0, 900.0)));
        assert!(views.borrow().selection(&None).is_empty());

        ui.invoke_select_all();
        let mut all = views.borrow().selection(&None);
        all.sort();
        assert_eq!(all, ["ground", "probe", "sensor"]);
        ui.hide().ok();
    }

    /// What is selected is copied with the lines between its nodes, pasted
    /// beside itself under new names and selected, cut in one edit, pasted
    /// back where it was, dragged as one, and deleted as one after asking.
    fn what_is_selected_is_copied_cut_pasted_moved_and_deleted_together() {
        let where_ = tempfile::tempdir().expect("a directory");
        let (vehicle, devices) = (dividers().vehicle, dividers().devices);
        let (editor, ui, views) = drawn(
            where_.path(),
            &[
                ("ground", "gateway_radio", (16, 120)),
                ("mean", "compute", (devices + 40, 120)),
                ("sensor", "i2c", (vehicle + 24, 120)),
            ],
            &[("sensor", "mean"), ("mean", "ground")],
        );
        let at = |name: &str| {
            editor.borrow().document().node(name).map(|node| node.at)
        };
        let (mean_at, sensor_at) = (at("mean"), at("sensor"));

        assert!(!ui.get_can_paste(), "nothing copied yet");
        ui.invoke_node_selected("sensor".into());
        ui.invoke_node_toggled("mean".into());
        ui.invoke_copy_clicked();
        assert!(ui.get_can_paste());
        let depth = editor.borrow().undo_depth();
        ui.invoke_paste_clicked();
        {
            let editor = editor.borrow();
            let document = editor.document();
            assert_eq!(document.nodes.len(), 5);
            assert!(document.links.iter().any(|link| {
                link.from == "sensor-1" && link.to == "mean-1"
            }));
            assert!(
                !document
                    .links
                    .iter()
                    .any(|link| link.to == "ground" && link.from == "mean-1"),
                "the line to the ground had an end outside what was copied"
            );
        }
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        let mut pasted = views.borrow().selection(&None);
        pasted.sort();
        assert_eq!(pasted, ["mean-1", "sensor-1"], "what was pasted");
        editor.borrow_mut().undo();
        views.borrow().refresh(&editor.borrow());
        assert_eq!(editor.borrow().document().nodes.len(), 3);

        // Cut, in one edit, and pasted back where it was, under its own
        // names, the line between them with it.
        ui.invoke_node_selected("sensor".into());
        ui.invoke_node_toggled("mean".into());
        let depth = editor.borrow().undo_depth();
        ui.invoke_cut_clicked();
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        assert_eq!(editor.borrow().document().nodes.len(), 1);
        assert!(editor.borrow().document().links.is_empty());
        assert!(views.borrow().selection(&None).is_empty());
        ui.invoke_paste_clicked();
        assert_eq!((at("mean"), at("sensor")), (mean_at, sensor_at));
        assert_eq!(editor.borrow().document().links.len(), 1);

        // Dragged as one: both move, in one edit.
        let depth = editor.borrow().undo_depth();
        ui.invoke_node_moved("mean".into(), 0.0, 120.0);
        assert_ne!(at("mean"), mean_at);
        // By the same number of grid steps: see above.
        let by = |now: Option<(i32, i32)>, was: Option<(i32, i32)>| {
            now.unwrap().1 - was.unwrap().1
        };
        assert!(
            (by(at("sensor"), sensor_at) - by(at("mean"), mean_at)).abs() <= 1,
            "both moved the same way"
        );
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        editor.borrow_mut().undo();
        assert_eq!((at("mean"), at("sensor")), (mean_at, sensor_at));
        views.borrow().refresh(&editor.borrow());

        // Deleted as one, by the Delete of either of them, after asking
        // about both.
        ui.invoke_node_delete("sensor".into());
        let question = views
            .borrow()
            .deleting
            .as_ref()
            .map(|window| window.as_weak())
            .expect("asked")
            .upgrade()
            .unwrap();
        assert!(
            question.get_question().contains("2 nodes"),
            "{}",
            question.get_question()
        );
        // The line between them, which the paste brought back: the one to
        // the ground went with the Cut, having an end outside it.
        assert!(
            question
                .get_carries()
                .contains("One line is attached to them"),
            "{}",
            question.get_carries()
        );
        question.invoke_confirmed();
        assert_eq!(editor.borrow().document().nodes.len(), 1);
        editor.borrow_mut().undo();
        assert_eq!((at("mean"), at("sensor")), (mean_at, sensor_at));
        assert_eq!(editor.borrow().document().links.len(), 1);
    }

    /// Open puts another configuration in the window, its pages' windows
    /// going with the old one and what was copied staying; files that
    /// cannot be opened are said and change nothing; Close leaves a window
    /// with nothing in it, offering first to save what is owed.
    fn open_and_close_put_another_configuration_in_the_window() {
        let where_ = tempfile::tempdir().expect("a directory");
        let vehicle = dividers().vehicle;
        let (editor, ui, views) = drawn(
            where_.path(),
            &[("sensor", "i2c", (vehicle + 24, 120))],
            &[],
        );
        alerting(&views);
        // Another configuration, written by a session of its own.
        let other = where_.path().join("other.ytcs");
        {
            let mut writer = Editor::open(&other, dividers()).expect("opens");
            writer.edit(Edit::AddNode {
                name: "ground".into(),
                node_type: "gateway_radio".into(),
                home: None,
            });
            assert!(writer.trouble().is_none(), "{:?}", writer.trouble());
        }
        ui.invoke_node_selected("sensor".into());
        ui.invoke_copy_clicked();

        // Two configurations at once is refused, and nothing changes.
        open_chosen(&editor, &views, &[other.clone(), other.clone()]);
        assert_eq!(editor.borrow().files().0, where_.path().join("drawn.ytcs"));
        let said = views.borrow().alert.as_ref().unwrap().get_trouble();
        assert!(said.contains("2 configurations"), "{said}");

        open_chosen(&editor, &views, std::slice::from_ref(&other));
        assert_eq!(editor.borrow().files().0, other);
        assert!(editor.borrow().document().node("ground").is_some());
        assert!(editor.borrow().document().node("sensor").is_none());
        assert!(!ui.get_closed());
        assert_eq!(ui.get_path(), other.display().to_string());
        assert!(ui.get_can_paste(), "what was copied stays");
        ui.invoke_paste_clicked();
        assert!(
            editor.borrow().document().node("sensor").is_some(),
            "pasted into the configuration opened after it was copied"
        );

        // Owed nothing, closed at once.
        ui.invoke_close_clicked();
        assert!(!editor.borrow().is_open());
        assert!(ui.get_closed());
        assert_eq!(ui.get_nodes().row_count(), 0);
        assert!(editor.borrow().faults().is_empty(), "nothing open is fine");

        // Owing something, the offer comes first and says it closes.
        open_chosen(&editor, &views, std::slice::from_ref(&other));
        assert!(editor.borrow().is_open());
        editor.borrow_mut().set_autosave(false);
        editor.borrow_mut().edit(Edit::AddNode {
            name: "unsaved".into(),
            node_type: "compute".into(),
            home: None,
        });
        ui.invoke_close_clicked();
        let offer = views
            .borrow()
            .leaving
            .as_ref()
            .map(|window| window.as_weak())
            .expect("the offer is made")
            .upgrade()
            .unwrap();
        assert_eq!(offer.get_going(), "close");
        assert!(editor.borrow().is_open(), "not until it is answered");
        offer.invoke_left();
        assert!(!editor.borrow().is_open());
        assert!(views.borrow().leaving.is_none());
        let reread = Editor::open(&other, dividers()).expect("opens");
        assert!(
            reread.document().node("unsaved").is_none(),
            "left without saving"
        );
    }

    /// A click of either button on a line or a node selects it, a right
    /// click opening its menu too; the Delete key takes what is selected, a
    /// line at once and a node after asking; a click of either button on
    /// bare sheet selects nothing; and the line's menu's Delete takes the
    /// line.
    ///
    /// Through the window, as a person does it, for the markup's part: which
    /// presses reach the page under the shapes, and where on it they land.
    fn a_line_or_a_node_is_selected_by_a_right_click_and_deleted() {
        use slint::platform::{Key, PointerEventButton, WindowEvent};
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("picked.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, node_type, at) in [
            ("ground", "gateway_radio", (16, 120)),
            ("sensor", "i2c", (dividers().vehicle + 24, 120)),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
            editor.borrow_mut().edit(Edit::MoveNode {
                node: name.to_string(),
                was: (0, 0),
                now: at,
            });
        }
        let link =
            journal::Link::joining("sensor", Some("world-out"), "ground", None);
        editor
            .borrow_mut()
            .edit(Edit::AddLink { link: link.clone() });

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = views_for(&ui);
        let chosen = views.borrow().chosen.clone();
        let drawing = views.borrow().drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());
        // Wide enough that the sheet is drawn whole, so that a place on it
        // is a place in the file's pixels.
        ui.window()
            .set_size(slint::LogicalSize::new(2400.0, 1000.0));
        ui.show().expect("the window shows");

        let canvas =
            i_slint_backend_testing::ElementHandle::find_by_element_id(
                &ui,
                "Surface::canvas",
            )
            .next()
            .expect("the window has a canvas");
        let origin = canvas.absolute_position();
        let on_sheet = |(x, y): (f32, f32)| {
            slint::LogicalPosition::new(origin.x + x, origin.y + y)
        };
        // Halfway along the line's longest run, which is on the line and
        // clear of both nodes.
        let on_line = || {
            let route = ui.get_links().row_data(0).expect("a line").route;
            let numbers: Vec<f32> = route
                .split_whitespace()
                .filter_map(|word| word.parse().ok())
                .collect();
            let points: Vec<(f32, f32)> =
                numbers.chunks(2).map(|pair| (pair[0], pair[1])).collect();
            let (from, to) = points
                .windows(2)
                .map(|run| (run[0], run[1]))
                .max_by(|a, b| {
                    let long = |(f, t): &((f32, f32), (f32, f32))| {
                        (t.0 - f.0).abs() + (t.1 - f.1).abs()
                    };
                    long(a).total_cmp(&long(b))
                })
                .expect("a run");
            on_sheet(((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0))
        };
        let sensor = ui
            .get_nodes()
            .iter()
            .find(|node| node.name == "sensor")
            .expect("the sensor is drawn");
        let on_sensor = on_sheet((
            sensor.x + sensor.width / 2.0,
            sensor.y + sensor.height / 2.0,
        ));
        let bare = on_sheet((dividers().devices as f32 / 2.0, 900.0));
        let click = |at: slint::LogicalPosition, button: PointerEventButton| {
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: at });
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position: at,
                button,
            });
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position: at,
                button,
            });
            // A right click on a node or a line opens its menu, which the
            // next click would only close, as a menu is closed everywhere:
            // closed here as a person closes it, by Escape, to go on.
            if button == PointerEventButton::Right {
                let escape: slint::SharedString = Key::Escape.into();
                ui.window().dispatch_event(WindowEvent::KeyPressed {
                    text: escape.clone(),
                });
                ui.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: escape });
            }
        };
        let delete = || {
            let text: slint::SharedString = Key::Delete.into();
            ui.window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            ui.window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        };

        // The line, selected by a right click on it.
        click(on_line(), PointerEventButton::Right);
        assert_eq!(ui.get_selected_link(), 0, "a right click selects a line");
        assert_eq!(ui.get_selected(), "");

        // And nothing selected, by a click of either button on bare sheet.
        click(bare, PointerEventButton::Left);
        assert_eq!(ui.get_selected_link(), -1, "bare sheet selects nothing");
        click(on_line(), PointerEventButton::Right);
        click(bare, PointerEventButton::Right);
        assert_eq!(ui.get_selected_link(), -1, "a right click on bare sheet");

        // A node, selected by a right click on it, and the line no longer.
        click(on_line(), PointerEventButton::Right);
        click(on_sensor, PointerEventButton::Right);
        assert_eq!(ui.get_selected(), "sensor", "a right click selects a node");
        assert_eq!(ui.get_selected_link(), -1, "one thing at a time");
        assert!(views.borrow().deleting.is_none(), "and opens nothing");

        // A left click on the line selects it as a right click does, and
        // offers no menu: that is the right button's.
        click(on_line(), PointerEventButton::Left);
        assert_eq!(ui.get_selected_link(), 0, "a left click on a line");
        assert_eq!(ui.get_selected(), "");
        // The menu itself is a popup the test cannot reach into: closed,
        // as Escape closes it, and its Delete asked for as it would ask.
        let escape: slint::SharedString = Key::Escape.into();
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: escape.clone(),
        });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: escape });
        ui.invoke_link_delete(0);
        assert!(
            editor.borrow().document().links.is_empty(),
            "the menu's Delete takes the line"
        );
        editor.borrow_mut().undo();
        views.borrow().refresh(&editor.borrow());

        // Delete takes a selected line at once.
        click(on_line(), PointerEventButton::Right);
        delete();
        assert!(
            editor.borrow().document().links.is_empty(),
            "the Delete key takes the selected line"
        );
        assert_eq!(ui.get_selected_link(), -1, "and it is selected no more");

        // And asks before it takes a selected node.
        click(on_sensor, PointerEventButton::Right);
        delete();
        assert!(views.borrow().deleting.is_some(), "a node's removal asks");
        assert!(editor.borrow().document().node("sensor").is_some());
        if let Some(window) = views.borrow_mut().deleting.take() {
            window.hide().expect("the question goes");
        }
        ui.hide().expect("the window hides");
    }

    /// An error chosen from the errors button is gone to, and leaves the
    /// button's list once it is put right: a node's value with the node
    /// chosen and its window open, checked again as the window closes; a
    /// line drawn lit, and put out when it is taken away.
    fn an_error_chosen_from_the_button_is_gone_to_and_leaves_when_put_right() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, node_type) in [
            ("temp_1", "i2c"),
            ("temp_2", "i2c"),
            ("zone_temp", "compute"),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
        }
        // Two lines into one input, which is a line's error, and an address
        // that is not one, which is a value's.
        let twice = |from: &str| {
            journal::Link::joining(
                from,
                Some("world-out"),
                "zone_temp",
                Some("in0"),
            )
        };
        for from in ["temp_1", "temp_2"] {
            editor
                .borrow_mut()
                .edit(Edit::AddLink { link: twice(from) });
        }
        let address = |was: Option<&str>, now: &str| Edit::SetAttribute {
            node: "temp_1".to_string(),
            attribute: "address".to_string(),
            was: was.map(str::to_string),
            now: Some(now.to_string()),
        };
        // With its device said, which is checked first: a node missing an
        // attribute it needs has its other values checked once it has it.
        editor.borrow_mut().edit(Edit::SetAttribute {
            node: "temp_1".to_string(),
            attribute: "path".to_string(),
            was: None,
            now: Some("/dev/i2c-1".to_string()),
        });
        editor.borrow_mut().edit(address(None, "nonsense"));

        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        ui.show().expect("the window shows");
        let chosen = views.borrow().chosen.clone();
        let drawing = views.borrow().drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());

        let errors = || views.borrow().errors.borrow().clone();
        let row = |wanted: &dyn Fn(&Trouble) -> bool| {
            errors().iter().position(wanted)
        };
        assert_eq!(
            ui.get_error_rows().row_count(),
            errors().len(),
            "the button lists every error"
        );

        // The value: the node chosen, its window open.
        let value = row(&|t| t.fix == Fix::Node && t.said.contains("nonsense"))
            .unwrap_or_else(|| {
                panic!("the address is an error: {:?}", errors())
            });
        ui.invoke_error_chosen(value as i32);
        assert_eq!(
            chosen.borrow().get("").map(String::as_str),
            Some("temp_1"),
            "the node is chosen"
        );
        let window = views
            .borrow()
            .attributes
            .get("temp_1")
            .map(|window| window.as_weak())
            .and_then(|window| window.upgrade())
            .expect("its window is open");

        // Put right, and the window closed: the error has left the list.
        editor.borrow_mut().edit(address(Some("nonsense"), "0x48"));
        window.invoke_closed();
        assert!(
            !errors().iter().any(|t| t.said.contains("nonsense")),
            "{:?}",
            errors()
        );

        // The line: lit, and only that one.
        let line = row(&|t| matches!(t.fix, Fix::Line(_)))
            .unwrap_or_else(|| panic!("the line is an error: {:?}", errors()));
        ui.invoke_error_chosen(line as i32);
        assert!(views.borrow().lit.borrow().is_some(), "a line is lit");
        let lit = || ui.get_links().iter().filter(|link| link.lit).count();
        assert_eq!(lit(), 1, "the line is drawn lit");

        // Taken away, and it is put out and leaves the list.
        editor.borrow_mut().edit(Edit::RemoveLink {
            link: twice("temp_2"),
        });
        views.borrow().refresh(&editor.borrow());
        assert!(views.borrow().lit.borrow().is_none(), "nothing is lit");
        assert_eq!(lit(), 0);
        assert!(
            !errors().iter().any(|t| matches!(t.fix, Fix::Line(_))),
            "{:?}",
            errors()
        );
        let _ = ui.hide();
    }

    /// Every field a node's window offers is in view -- found by the
    /// toolkit, which finds nothing scrolled out of sight or clipped, and
    /// which Tab would then never reach -- and the "x" beside the name
    /// clears it.
    fn every_field_of_a_node_is_in_view_and_its_name_clears() {
        use i_slint_backend_testing as testing;
        use std::rc::Rc;

        // A device with a simulator file, which is the most a node's window
        // holds: its own attributes and the simulator's settings for it.
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let sim = where_.path().join("vehicle-sim.yaml");
        std::fs::write(
            &path,
            "devices:\n  - type i2c_tmass:\n      - manufacturer unknown:\n          \
             - part unk-1:\n              - device: temp_1\n                \
             address: \"0x48\"\n                path: /dev/i2c-1\n",
        )
        .expect("a sensor");
        std::fs::write(
            &sim,
            "simulated_devices:\n  - type i2c_tmass:\n      \
             - manufacturer unknown:\n          - part unk-1:\n              \
             - device: temp_1\n                simulate: true\n",
        )
        .expect("its simulated device");
        let mut opened = Editor::open(&path, dividers()).expect("it opens");
        opened.open_simulator(&sim).expect("it opens");
        let editor = Rc::new(RefCell::new(opened));
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        show_node(&editor, &views, "temp_1");
        let window = views
            .borrow()
            .attributes
            .get("temp_1")
            .map(|window| window.as_weak())
            .expect("the node's window")
            .upgrade()
            .expect("and still there");
        window.show().expect("the window shows");

        let fields = window.get_fields();
        let named: Vec<String> = fields
            .iter()
            .filter(|f| !f.is_heading && f.kind != "boolean")
            .map(|f| f.name.to_string())
            .collect();
        assert!(named.len() > 20, "a sensor, simulated: {named:?}");
        for name in &named {
            assert!(
                testing::ElementHandle::find_by_accessible_label(&window, name)
                    .next()
                    .is_some(),
                "{name} is out of view"
            );
        }

        // And none is cut off at the side: the window, at the width it
        // wants, holds every box whole, and that width is one a screen has
        // room for beside the main window. Three columns side by side once
        // wanted more than that, and the window was opened narrower still.
        let width = window.get_wanted_width();
        assert!(width <= 860.0, "{width} pixels is too wide for a window");
        window.window().set_size(slint::LogicalSize::new(
            width,
            window.get_wanted_height(),
        ));
        for name in &named {
            for found in
                testing::ElementHandle::find_by_accessible_label(&window, name)
            {
                let right = found.absolute_position().x + found.size().width;
                assert!(
                    right <= width + 0.5,
                    "{name}'s box ends at {right}, past the window's {width}"
                );
            }
        }

        let clear = testing::ElementHandle::find_by_accessible_label(
            &window,
            "clear the name",
        )
        .next()
        .expect("an x beside the name");
        clear.invoke_accessible_default_action();
        let name =
            testing::ElementHandle::find_by_accessible_label(&window, "name")
                .next()
                .expect("the name's field");
        assert_eq!(name.accessible_value().as_deref(), Some(""));
        window.hide().expect("the window hides");
    }

    /// A physical component placed from a subdiagram's page is drawn on that
    /// page and not on the top page; and its window names it in a field, with
    /// nothing to choose another by.
    fn a_component_placed_on_a_page_is_drawn_only_there() {
        use i_slint_backend_testing as testing;
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let sim = where_.path().join("vehicle-sim.yaml");
        std::fs::write(&sim, "world:\n  ambient_temp: \"283.15 K\"\n")
            .expect("written");
        let mut opened = Editor::open(&path, dividers()).expect("it opens");
        opened.open_simulator(&sim).expect("it opens");
        let editor = Rc::new(RefCell::new(opened));
        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = views_for(&ui);
        let page: Home = Some("zone".to_string());
        wire_physical(&ui, &editor, &views, &page);

        ui.invoke_place_physical("thermal_mass".into());
        let drawn = |home: &Home| {
            physical_views_of(editor.borrow().document(), dividers(), home)
                .0
                .len()
        };
        assert_eq!(drawn(&page), 1, "drawn on the page it was placed from");
        assert_eq!(drawn(&None), 0, "and not on the top page");
        let written = std::fs::read_to_string(&sim).expect("the file");
        assert!(
            written.contains("pages:\n    zone: [thermal_mass_1]"),
            "{written}"
        );

        let window = views
            .borrow()
            .physical
            .as_ref()
            .and_then(|window| window.as_weak().upgrade())
            .expect("its window");
        window.show().expect("the window shows");
        assert!(
            testing::ElementHandle::find_by_accessible_label(&window, "name")
                .next()
                .is_some(),
            "a field for its name"
        );
        assert_eq!(
            testing::ElementHandle::find_by_element_type_name(
                &window, "ComboBox"
            )
            .count(),
            0,
            "nothing to choose another component by"
        );
        window.hide().expect("the window hides");

        editor.borrow_mut().undo();
        assert_eq!(drawn(&page), 0, "one Undo takes it away");
    }

    /// What is typed into a node's field is taken when it is done with --
    /// here by Enter -- as one edit, and not a keystroke at a time.
    ///
    /// Through the window: a press into the field and keys, as a person
    /// types. Taken a keystroke at a time it was an edit a letter, each
    /// undone alone, the file written and the node judged half typed.
    fn a_typed_value_is_taken_when_it_is_done() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "devices:\n  - type app_dev:\n      - device: bay\n        \
             executable: /bin/true\n        app-device-arg: \"1\"\n",
        )
        .expect("a device that is a program");
        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        show_node(&editor, &views, "bay");
        let window = views
            .borrow()
            .attributes
            .get("bay")
            .map(|window| window.as_weak())
            .expect("the node's window")
            .upgrade()
            .expect("and still there");
        window.show().expect("the window shows");
        let said = || {
            editor
                .borrow()
                .document()
                .node("bay")
                .and_then(|node| node.attributes.get("app-device-arg"))
                .cloned()
        };
        let depth = editor.borrow().undo_depth();

        let field = testing::ElementHandle::find_by_accessible_label(
            &window,
            "app-device-arg",
        )
        .next()
        .expect("a box for the attribute");
        let (at, size) = (field.absolute_position(), field.size());
        // At the right of the box, past the text, so what is typed goes on
        // the end of it.
        let into = slint::LogicalPosition::new(
            at.x + size.width - 30.0,
            at.y + size.height / 2.0,
        );
        window.window().dispatch_event(WindowEvent::PointerPressed {
            position: into,
            button: PointerEventButton::Left,
        });
        window
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position: into,
                button: PointerEventButton::Left,
            });
        let key = |text: &str| {
            window
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
            window
                .window()
                .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
        };
        key("2");
        key("3");
        assert_eq!(said().as_deref(), Some("1"), "nothing taken while typing");
        assert_eq!(editor.borrow().undo_depth(), depth);

        key("\n");
        assert_eq!(said().as_deref(), Some("123"), "taken on Enter");
        assert_eq!(
            editor.borrow().undo_depth(),
            depth + 1,
            "the whole value is one edit"
        );
        window.hide().expect("the window hides");
    }

    /// An entry carried out of its list and let go on the sheet is placed
    /// where it was let go, centred on the pointer; one carried and let go
    /// back over the lists places nothing.
    ///
    /// Through the window, as a person does it: what is being tested is the
    /// markup's arithmetic from the window's coordinates to the sheet's as
    /// much as the handler, and nothing short of the whole path says whether
    /// it lands under the hand.
    fn a_type_carried_out_of_its_list_goes_where_it_is_let_go() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("graph.ytcs"), dividers())
                .expect("it opens"),
        ));
        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = views_for(&ui);
        let chosen = views.borrow().chosen.clone();
        let drawing = views.borrow().drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());
        // Wide enough that the sheet is drawn whole, so that a place on it
        // is a place in the file's pixels.
        ui.window()
            .set_size(slint::LogicalSize::new(2400.0, 1000.0));
        ui.show().expect("the window shows");

        // The thermostat's entry, pressed by its name, which is on the row
        // and in view: only what is in view can be found.
        let entry =
            testing::ElementHandle::find_by_accessible_label(&ui, "thermostat")
                .next()
                .expect("the vehicle list offers a thermostat");
        let (at, size) = (entry.absolute_position(), entry.size());
        let from = slint::LogicalPosition::new(
            at.x + size.width / 2.0,
            at.y + size.height / 2.0,
        );
        let canvas =
            testing::ElementHandle::find_by_element_id(&ui, "Surface::canvas")
                .next()
                .expect("the window has a canvas");
        let origin = canvas.absolute_position();
        let carry = |to: slint::LogicalPosition| {
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: from });
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position: from,
                button: PointerEventButton::Left,
            });
            let steps = 8;
            for step in 1..=steps {
                let part = step as f32 / steps as f32;
                ui.window().dispatch_event(WindowEvent::PointerMoved {
                    position: slint::LogicalPosition::new(
                        from.x + (to.x - from.x) * part,
                        from.y + (to.y - from.y) * part,
                    ),
                });
            }
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position: to,
                button: PointerEventButton::Left,
            });
        };

        // A press that stays put is still a click, which places one where
        // it fits, as it did before anything could be carried.
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: from });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button: PointerEventButton::Left,
        });
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: from,
            button: PointerEventButton::Left,
        });
        assert!(
            editor.borrow().document().node("thermostat-1").is_some(),
            "a click on an entry places one"
        );
        editor.borrow_mut().undo();
        // Placing one scrolls the sheet to it; back to the top, where the
        // canvas was measured.
        ui.set_canvas_offset(0.0);

        // Carried a little way down its own list and let go: nothing.
        carry(slint::LogicalPosition::new(from.x, from.y + 40.0));
        assert!(
            editor.borrow().document().node("thermostat-1").is_none(),
            "an entry let go over the lists places nothing"
        );

        // Carried to the middle of the vehicle pane, well down the sheet.
        let into = (dividers().devices + 200, 400);
        carry(slint::LogicalPosition::new(
            origin.x + into.0 as f32,
            origin.y + into.1 as f32,
        ));
        let placed = editor
            .borrow()
            .document()
            .node("thermostat-1")
            .cloned()
            .expect("the thermostat is placed where it was let go");
        assert_eq!(
            placed.attributes.get("function").map(String::as_str),
            Some("thermostat"),
            "what the entry sets is set on the node carried out of it"
        );
        let (width, height) = size_of("compute");
        let centre = (
            placed.at.0 + width as i32 / 2,
            placed.at.1 + height as i32 / 2,
        );
        let step = pane::on_node_grid(pane::PX_PER_MM.round() as i32 * 6);
        assert!(
            (centre.0 - into.0).abs() <= step
                && (centre.1 - into.1).abs() <= step,
            "the node is centred at {centre:?}, and was let go at {into:?}"
        );
        // One Undo takes it away, as one does a node placed by a click.
        editor.borrow_mut().undo();
        assert!(editor.borrow().document().node("thermostat-1").is_none());
        ui.hide().expect("the window hides");
    }

    /// A physical type carried out of its list goes where it was let go, on
    /// the grid and inside the Physical pane, and is one edit.
    fn a_physical_type_carried_out_goes_where_it_is_let_go() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        let sim = where_.path().join("vehicle-sim.yaml");
        std::fs::write(&sim, "world:\n  ambient_temp: \"283.15 K\"\n")
            .expect("written");
        let mut opened = Editor::open(&path, dividers()).expect("it opens");
        opened.open_simulator(&sim).expect("it opens");
        let editor = Rc::new(RefCell::new(opened));
        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = views_for(&ui);
        wire_physical(&ui, &editor, &views, &None);

        let into = (40, 300);
        ui.invoke_drop_physical(
            "thermal_mass".into(),
            into.0 as f32,
            into.1 as f32,
        );
        let world = editor
            .borrow()
            .document()
            .simulator
            .as_ref()
            .expect("a simulator file")
            .world
            .clone();
        let name = world
            .placed
            .keys()
            .next()
            .cloned()
            .expect("the component has a place");
        assert_eq!(
            world.placed.get(&name).copied(),
            // Kept from where the working panes begin, which the Physical
            // pane is left of: the sheet's point less its width.
            Some(tcs_diagram::physical::confine(
                snap((into.0 - dividers().physical, into.1)),
                dividers()
            )),
            "{name} is where it was let go"
        );
        editor.borrow_mut().undo();
        assert!(
            !editor
                .borrow()
                .document()
                .simulator
                .as_ref()
                .is_some_and(|sim| sim.world.components.contains_key(&name)),
            "one Undo takes the component away"
        );
    }

    /// A field somebody clears takes the attribute off, and the file loses
    /// the line.
    ///
    /// Absent and empty are not the same thing to a configuration: an
    /// `app-device-arg: ""` is a required argument stated as nothing, which
    /// the program is then run with -- and `lorem_dev.py`, run with an empty
    /// one, refuses it. An absent one is the file a person would have written.
    /// So an empty box removes rather than empties, and the writer leaves out
    /// what it is given empty.
    ///
    /// Written because a shipped example turned up with one stated as nothing
    /// and this window was the suspect. It is not: the path a cleared box
    /// takes is the one below.
    fn an_emptied_field_takes_the_attribute_off() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "devices:\n  - type app_dev:\n      - device: bay\n        \
             executable: /bin/true\n        app-device-arg: \"1\"\n",
        )
        .expect("a device that is a program");
        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);

        show_node(&editor, &views, "bay");
        let window = views
            .borrow()
            .attributes
            .get("bay")
            .map(|window| window.as_weak())
            .expect("the node's window")
            .upgrade()
            .expect("and still there");

        // What it says now, so that clearing it is a change and not a no-op.
        assert_eq!(
            editor
                .borrow()
                .document()
                .node("bay")
                .expect("the node")
                .attributes
                .get("app-device-arg")
                .map(String::as_str),
            Some("1")
        );

        window.invoke_attribute_set("app-device-arg".into(), "".into());

        assert_eq!(
            editor
                .borrow()
                .document()
                .node("bay")
                .expect("the node")
                .attributes
                .get("app-device-arg"),
            None,
            "a cleared field left the attribute behind as nothing"
        );
        let written = std::fs::read_to_string(&path).expect("the file");
        assert!(
            !written.contains("app-device-arg"),
            "the file kept a line for an attribute nobody answered: {written}"
        );

        // And one written empty by hand goes the same way, rather than being
        // kept as a value: this is the other road to the same file.
        std::fs::write(
            &path,
            "devices:\n  - type app_dev:\n      - device: bay\n        \
             executable: /bin/true\n        app-device-arg: \"\"\n",
        )
        .expect("a device whose argument is stated as nothing");
        let mut reopened = Editor::open(&path, dividers()).expect("it opens");
        reopened.edit(Edit::MoveNode {
            node: "bay".to_string(),
            was: (0, 0),
            now: (40, 40),
        });
        let written = std::fs::read_to_string(&path).expect("the file");
        assert!(
            !written.contains("app-device-arg"),
            "an attribute stated as nothing survived a save: {written}"
        );
    }

    /// Builds what the editor holds about its windows, for a test that drives
    /// one.
    ///
    /// The same structure `main` builds, with nothing open: the two tests
    /// about what comes up at startup both want it, and a second copy of
    /// twenty fields is a second place to add the twenty-first.
    ///
    /// # Arguments
    ///
    /// * `ui` - The main window, the only one the views know of.
    ///
    /// # Returns
    ///
    /// The views, with the default dividers and lists.
    fn views_for(ui: &MainWindow) -> Rc<RefCell<Views>> {
        Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }))
    }

    /// The main window is there from the start and takes no presses until the
    /// warning about the errors the file arrived with has been read.
    ///
    /// Shown beside the warning rather than held back, because the drawing is
    /// what the warning is about -- and inert while it is up, so nothing is
    /// edited behind it. Ignoring it gives the presses back.
    fn the_main_window_is_inert_until_what_came_up_is_read() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "device_groups:\n  - name: idle\n    polling_interval: 3 s\n",
        )
        .expect("a configuration with a group nothing is in");
        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));

        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        // The order main() goes in: the window first, then what came up over
        // it.
        ui.show().expect("the window shows");
        alerting(&views);
        settled(&editor, &views);
        views.borrow().refresh(&editor.borrow());
        warn_of_errors(&editor, &views);
        ui.set_inert(startup_waiting(&views, None));

        assert!(
            startup_waiting(&views, None),
            "the warning about the empty group should be up"
        );
        assert!(ui.window().is_visible(), "the main window is up beside it");
        assert!(ui.get_inert(), "and takes no presses while it is");

        let question = views
            .borrow()
            .names
            .clone()
            .and_then(|window| window.upgrade())
            .expect("the warning");
        assert!(
            question.get_problems_up(),
            "the warning is given in front of the drawing"
        );
        assert!(
            question.get_problems_said().contains("errors button"),
            "and says where to find the errors: {}",
            question.get_problems_said()
        );
        question.invoke_problems_ignored();

        assert!(views.borrow().names.is_none(), "the warning has gone");
        assert!(!ui.get_problems_up(), "and is no longer in front of it");
        assert!(ui.window().is_visible(), "the main window is still up");
        assert!(!ui.get_inert(), "and takes presses again");
        let _ = ui.hide();
    }

    /// A configuration kept in both spellings that say different things is
    /// asked about before anything else, in front of the drawing: each
    /// difference listed, and Rewrite making the other spelling say what the
    /// one opened says. Answered, the warning about errors comes up next,
    /// without the main window taking presses between the two; Keep both
    /// leaves the files as they are.
    fn two_spellings_that_differ_are_asked_about_first() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/minimal/minimal");
        let xml = where_.path().join("minimal.xtcs");
        let yaml = where_.path().join("minimal.ytcs");
        std::fs::copy(from.with_extension("xtcs"), &xml).expect("copied");
        let by_hand = std::fs::read_to_string(from.with_extension("ytcs"))
            .expect("readable")
            .replacen("segment_size: \"65536\"", "segment_size: \"32768\"", 1);
        std::fs::write(&yaml, &by_hand).expect("written");

        // Asked, and kept: nothing is written.
        let editor = Rc::new(RefCell::new(
            Editor::open(&xml, dividers()).expect("it opens"),
        ));
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        ui.show().expect("the window shows");
        warn_of_spellings(&editor, &views);
        ui.set_inert(startup_waiting(&views, None));
        assert!(ui.get_spellings_up(), "the question is in front of it");
        assert!(ui.get_inert(), "and the drawing takes no presses");
        assert!(
            ui.get_spellings_said().contains("segment_size"),
            "{}",
            ui.get_spellings_said()
        );
        assert!(ui.get_spellings_other().contains("minimal.ytcs"));
        ui.invoke_spellings_kept();
        assert!(!ui.get_spellings_up(), "the question has gone");
        assert!(!ui.get_inert(), "and the drawing takes presses");
        assert_eq!(std::fs::read_to_string(&yaml).unwrap(), by_hand);
        let _ = ui.hide();

        // Asked, and rewritten: both say the same, and the question about
        // errors, of which this file has none, leaves the presses given back.
        let editor = Rc::new(RefCell::new(
            Editor::open(&xml, dividers()).expect("it opens"),
        ));
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        ui.show().expect("the window shows");
        warn_of_spellings(&editor, &views);
        ui.set_inert(startup_waiting(&views, None));
        ui.invoke_spellings_rewrite();
        assert!(!ui.get_spellings_up(), "the question has gone");
        assert!(editor.borrow().spellings_differ().is_empty());
        assert!(!ui.get_inert(), "and the drawing takes presses");
        let _ = ui.hide();
    }

    /// Ignore takes the warning away for good and gives the presses back.
    ///
    /// The warning is given inside the main window, so it has no close box of
    /// its own: Ignore is the way past it, and it leaves the faults counted as
    /// said, the warning gone and the drawing taking presses again. The
    /// errors stay listed by the errors button.
    fn ignoring_the_warning_gives_the_presses_back() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "device_groups:\n  - name: idle\n    polling_interval: 3 s\n",
        )
        .expect("a configuration with a group nothing is in");
        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));

        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        ui.show().expect("the window shows");
        alerting(&views);
        settled(&editor, &views);
        views.borrow().refresh(&editor.borrow());
        warn_of_errors(&editor, &views);
        ui.set_inert(startup_waiting(&views, None));

        ui.invoke_problems_ignored();

        assert!(
            !views.borrow().faulted.borrow().is_empty(),
            "the faults are being ignored"
        );
        assert!(views.borrow().names.is_none(), "the warning has gone");
        assert!(!ui.get_problems_up(), "from in front of the drawing");
        assert!(!ui.get_inert(), "and the main window takes presses again");
        assert!(
            ui.get_error_rows().iter().any(|row| row.contains("idle")),
            "the empty group is still listed by the errors button: {:?}",
            ui.get_error_rows().iter().collect::<Vec<_>>()
        );
        let _ = ui.hide();
    }

    /// The warning offers a way out of the editor.
    ///
    /// A file that arrived in a state somebody would rather put right
    /// elsewhere is a reason to leave, and a warning about it should not be
    /// a reason to go looking for how. The same path the menu's Exit takes:
    /// with nothing unwritten it goes straight out, which is what this says
    /// by there being no offer to save.
    fn the_warning_offers_a_way_out_of_the_editor() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "device_groups:\n  - name: idle\n    polling_interval: 3 s\n",
        )
        .expect("a configuration with a group nothing is in");
        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));

        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        ui.show().expect("the window shows");
        alerting(&views);
        settled(&editor, &views);
        views.borrow().refresh(&editor.borrow());
        warn_of_errors(&editor, &views);

        let question = views
            .borrow()
            .names
            .clone()
            .and_then(|window| window.upgrade())
            .expect("the warning");
        assert!(
            !editor.borrow().unsaved(),
            "every edit is written as it is made, so a file just opened has \
             nothing unwritten"
        );

        question.invoke_problems_quit();

        assert!(
            views.borrow().leaving.is_none(),
            "with nothing to write it leaves rather than offering to save"
        );
        let _ = ui.hide();
    }

    /// Closing the main window closes the windows that say what is wrong.
    ///
    /// All three of them: the warning about the state the file arrived in,
    /// the alert about something that failed, and the list of concerns. Each
    /// is about the drawing, so none of them has anything to say once the
    /// drawing has gone -- and the toolkit stops when its last window closes,
    /// so one left up is an editor still running with nothing to edit in.
    fn closing_the_main_window_closes_what_says_what_is_wrong() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("vehicle.ytcs");
        std::fs::write(
            &path,
            "device_groups:\n  - name: idle\n    polling_interval: 3 s\n",
        )
        .expect("a configuration with a group nothing is in");
        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));

        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        closing(&ui, &views);
        ui.show().expect("the window shows");
        alerting(&views);
        settled(&editor, &views);
        views.borrow().refresh(&editor.borrow());
        warn_of_errors(&editor, &views);

        // All three up: the warning came up with the file, the alert is told
        // to say something of its own, and the list is opened as the bar's
        // count opens it.
        views.borrow().say(
            "Something did not work.",
            "a device that is full",
            "",
        );
        show_concerns(&editor, &views, false);
        assert!(views.borrow().names.is_some(), "the warning is up");
        assert!(views.borrow().alert.is_some(), "the alert is up");
        assert!(views.borrow().concerns.is_some(), "the list is up");

        ui.window()
            .dispatch_event(slint::platform::WindowEvent::CloseRequested);

        assert!(views.borrow().names.is_none(), "the warning has gone");
        assert!(!ui.get_problems_up(), "from in front of the drawing");
        assert!(views.borrow().alert.is_none(), "the alert has gone");
        assert!(views.borrow().concerns.is_none(), "the list has gone");
        let _ = ui.hide();
    }

    /// The list of concerns, open, follows every change as the errors' menu
    /// does: a node placed joins it, and Undo takes it out again, without
    /// the list being opened again.
    fn the_list_of_concerns_follows_every_change() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/battery");
        for file in ["battery.ytcs", "battery.xtce"] {
            std::fs::copy(example.join(file), where_.path().join(file))
                .expect("the battery example is copied");
        }
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("battery.ytcs"), dividers())
                .expect("it opens"),
        ));
        let ui = MainWindow::new().expect("a window");
        let views = views_for(&ui);
        views.borrow().refresh(&editor.borrow());
        show_concerns(&editor, &views, false);
        let listed = || {
            views
                .borrow()
                .concerns
                .as_ref()
                .expect("the list is open")
                .get_rows()
                .iter()
                .map(|row| row.node.to_string())
                .collect::<Vec<_>>()
        };
        assert!(!listed().contains(&"log-1".to_string()), "{:?}", listed());

        editor.borrow_mut().edit(Edit::AddNode {
            name: "log-1".to_string(),
            node_type: "log".to_string(),
            home: None,
        });
        views.borrow().refresh(&editor.borrow());
        assert!(
            listed().contains(&"log-1".to_string()),
            "the node placed should join the open list: {:?}",
            listed()
        );

        editor.borrow_mut().undo();
        views.borrow().refresh(&editor.borrow());
        assert!(
            !listed().contains(&"log-1".to_string()),
            "and Undo should take it out: {:?}",
            listed()
        );
        if let Some(window) = views.borrow_mut().concerns.take() {
            let _ = window.hide();
        }
        let _ = ui.hide();
    }

    /// Delete asks, and only takes the node away if it is answered.
    ///
    /// The menu's second item, and the one a press meant for Edit is next to.
    /// A node is not one word -- it is its attributes and every line that
    /// touches it -- so the question names it and says what goes with it, and
    /// Cancel leaves the document exactly as it was, history included.
    fn deleting_a_node_asks_first() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, node_type) in
            [("ground", "gateway_radio"), ("sensor", "i2c")]
        {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
        }
        editor.borrow_mut().edit(Edit::AddLink {
            link: journal::Link::joining(
                "sensor",
                Some("world-out"),
                "ground",
                None,
            ),
        });
        // Somewhere other than where a node put back is put, and with words
        // of its own, so that the undo below shows it puts both back.
        let placed = confine("i2c", dividers(), (dividers().vehicle + 40, 300));
        editor.borrow_mut().edit(Edit::MoveNode {
            node: "sensor".into(),
            was: (0, 0),
            now: placed,
        });
        editor.borrow_mut().edit(Edit::SetNodeComment {
            node: "sensor".into(),
            was: None,
            now: Some("The zone's air.".into()),
        });

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());

        assert!(views.borrow().deleting.is_none(), "nothing asked yet");
        let depth = editor.borrow().undo_depth();

        // Asked about, and the question says which node and what goes with
        // it: one line is attached to this one.
        ui.invoke_node_delete("sensor".into());
        let question = views
            .borrow()
            .deleting
            .as_ref()
            .map(|window| window.as_weak())
            .expect("the question should be asked")
            .upgrade()
            .expect("and left open");
        assert_eq!(question.get_node(), "sensor");
        assert!(
            question.get_carries().contains("One line"),
            "{}",
            question.get_carries()
        );

        // Cancelled: the node is still there, the line with it, and nothing
        // is in the history.
        question.invoke_cancelled();
        assert!(
            views.borrow().deleting.is_none(),
            "the question should have gone"
        );
        assert!(editor.borrow().document().node("sensor").is_some());
        assert_eq!(editor.borrow().document().links.len(), 1);
        assert_eq!(
            editor.borrow().undo_depth(),
            depth,
            "cancelling is not an edit"
        );

        // Asked again and confirmed: the node goes, and the line that touched
        // it goes with it -- a line to a node that is not there would dangle.
        ui.invoke_node_delete("sensor".into());
        let question = views
            .borrow()
            .deleting
            .as_ref()
            .map(|window| window.as_weak())
            .expect("asked again")
            .upgrade()
            .unwrap();
        question.invoke_confirmed();
        assert!(views.borrow().deleting.is_none());
        assert!(
            editor.borrow().document().node("sensor").is_none(),
            "the node stayed"
        );
        assert!(
            editor.borrow().document().links.is_empty(),
            "a link was left dangling"
        );

        // One edit, so one undo puts the node and its line back -- where it
        // was, and with what was written about it.
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        editor.borrow_mut().undo();
        let back = editor.borrow().document().node("sensor").cloned();
        let back = back.expect("the node put back");
        assert_eq!(back.at, placed, "put back where it was");
        assert_eq!(back.comment.as_deref(), Some("The zone's air."));
        assert_eq!(editor.borrow().document().links.len(), 1);

        // And a node that is not there is not asked about: a menu left open
        // over a node somebody has already deleted.
        ui.invoke_node_delete("nothing-here".into());
        assert!(views.borrow().deleting.is_none());
    }

    /// While a line is in hand it follows the pointer, and it goes when the
    /// line is put down.
    ///
    /// Through the window, because every part of this is the window's: the
    /// sheet reports where the pointer is while a line is in hand, with no
    /// button held, the canvas draws a dashed line there, and the line is
    /// erased and drawn again on every movement. Without it a person aims at
    /// nothing.
    fn the_line_being_drawn_follows_the_pointer() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("drawn.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, node_type, at) in [
            ("sensor", "i2c", (dividers().vehicle + 24, 120)),
            ("ground", "gateway_radio", (16, 120)),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
            editor.borrow_mut().edit(Edit::MoveNode {
                node: name.to_string(),
                was: (0, 0),
                now: at,
            });
        }

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        views.borrow_mut().chosen = chosen.clone();
        views.borrow_mut().drawing = drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());
        ui.show().expect("the window shows");

        let canvas =
            testing::ElementHandle::find_by_element_id(&ui, "Surface::canvas")
                .next()
                .expect("the window has a canvas");
        let origin = canvas.absolute_position();
        let at = |x: f32, y: f32| {
            slint::LogicalPosition::new(origin.x + x, origin.y + y)
        };

        // Pressed on the device's world-out, which is where its readings
        // leave.
        let node = editor.borrow().document().node("sensor").expect("it").at;
        let (x, y, width, height) =
            style::terminal_box("i2c", node, "world-out").expect("a terminal");
        let from = at(x + width / 2.0, y + height / 2.0);

        // Nothing drawn before the gesture.
        assert_eq!(ui.get_drawing_route(), "");

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: from });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button: PointerEventButton::Left,
        });
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: from,
            button: PointerEventButton::Left,
        });

        // Moved partway, the button up: a line from the terminal to the
        // pointer, in pieces because it is dashed.
        let halfway = at(400.0, 200.0);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: halfway });
        let said = ui.get_drawing_route().to_string();
        assert!(said.contains('M'), "no line is being drawn: {said:?}");
        assert!(
            said.matches('M').count() > 1,
            "the line should be dashed: {said}"
        );
        assert!(said.ends_with("L 400.0 200.0"), "{said}");

        // Moved again: erased and drawn again, which is the point of it.
        let further = at(300.0, 320.0);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: further });
        let moved = ui.get_drawing_route().to_string();
        assert_ne!(moved, said, "the line did not follow the pointer");
        assert!(moved.ends_with("L 300.0 320.0"), "{moved}");

        // Clicked on the ground, which asks what to make of it; and while
        // that is asked the line stays where it was clicked, so the hand can
        // go to the menu without the line following it there.
        let over = at(16.0 + 40.0, 120.0 + 40.0);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: over });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: over,
            button: PointerEventButton::Left,
        });
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: over,
            button: PointerEventButton::Left,
        });
        let asked = ui.get_drawing_route().to_string();
        assert!(asked.ends_with("L 56.0 160.0"), "{asked}");
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: at(500.0, 500.0),
        });
        assert_eq!(ui.get_drawing_route(), asked, "the line moved while asked");

        // And the offer chosen, which makes the link and takes the line in
        // hand away: what is on the canvas now is a link.
        ui.invoke_link_chosen(0);
        assert_eq!(
            ui.get_drawing_route(),
            "",
            "the line in hand should have gone"
        );
        assert_eq!(editor.borrow().document().links.len(), 1);
    }

    /// The Arrange item lays the diagram out and brings the view to it.
    ///
    /// Through the window, because the half worth testing is the half the unit
    /// tests cannot reach: the menu item has to reach the editor, and the view
    /// has to come back to the top of the sheet. A configuration spread down
    /// 1800 pixels of a sheet is what this is for -- the shipped example reads
    /// that way after a session of dragging, and a window shows a few hundred
    /// pixels of it at a time.
    fn the_menu_arranges_the_nodes_and_shows_them() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, node_type, at) in [
            ("ground", "gateway_radio", (16, 1600)),
            ("sensor", "i2c", (dividers().vehicle + 24, 1200)),
            ("other", "i2c", (dividers().vehicle + 24, 1800)),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
            editor.borrow_mut().edit(Edit::MoveNode {
                node: name.to_string(),
                was: (0, 0),
                now: at,
            });
        }

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());

        // Scrolled away from where the nodes are, which is the state this
        // command is reached in.
        ui.set_canvas_offset(-1400.0);
        let depth = editor.borrow().undo_depth();

        ui.invoke_arrange();

        // Everything in the first screenful of its own pane.
        for node in &editor.borrow().document().nodes {
            let (left, right) = pane::pane_for(&node.node_type, dividers());
            assert!(
                node.at.0 >= left && node.at.0 <= right.max(left),
                "{} is at {:?}",
                node.name,
                node.at
            );
            assert!(node.at.1 < 400, "{} is at {:?}", node.name, node.at);
        }

        // One edit, so one undo puts the layout back.
        assert_eq!(editor.borrow().undo_depth(), depth + 1);

        // And the view is where the nodes are.
        assert_eq!(ui.get_canvas_offset(), 0.0);

        // Asked again with nothing to do, it does nothing -- including to the
        // history, because an undo that changes nothing is an undo that looks
        // broken.
        ui.invoke_arrange();
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
    }

    /// A failed write puts a window in front of the person, once.
    ///
    /// The orange line in the bar is easy to work past without reading, and the
    /// thing it says -- the file does not have your last edit -- is the one
    /// thing in this editor that silence makes worse. So it is also said in a
    /// window. Once per thing, though: with a directory that cannot be written
    /// every edit fails, and a window that came back on each of them would be
    /// a window nobody could type past.
    fn an_error_is_put_where_it_cannot_be_missed() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let locked = where_.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        let path = locked.join("vehicle.ytcs");

        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));
        let ui = MainWindow::new().expect("a window");
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        alerting(&views);

        let shown = || {
            let views = views.borrow();
            let window = views.alert.as_ref().expect("a window to say it with");
            (
                window.window().is_visible(),
                window.get_trouble().to_string(),
            )
        };

        // A write that worked says nothing.
        editor.borrow_mut().edit(Edit::AddNode {
            name: "to_kelvin".into(),
            node_type: "compute".into(),
            home: None,
        });
        views.borrow().refresh(&editor.borrow());
        assert!(!editor.borrow().unsaved());
        assert!(
            !shown().0,
            "a session with nothing wrong should be left alone"
        );

        // One that failed is put in front of them, and says why.
        let shut = |mode: u32| {
            tcsos::fs::set_mode(&locked, mode).unwrap();
        };
        shut(0o500);
        editor.borrow_mut().edit(Edit::AddNode {
            name: "zone_temp".into(),
            node_type: "compute".into(),
            home: None,
        });
        views.borrow().refresh(&editor.borrow());
        assert!(editor.borrow().unsaved(), "the write should have failed");
        let (visible, said) = shown();
        assert!(visible, "a failed write should be said in a window");
        assert!(!said.is_empty(), "and should say what failed");

        // Acknowledged, it goes; and the same trouble on the next edit does
        // not bring it back.
        views.borrow().alert.as_ref().unwrap().invoke_acknowledged();
        assert!(!shown().0);
        editor.borrow_mut().edit(Edit::AddNode {
            name: "to_fahrenheit".into(),
            node_type: "compute".into(),
            home: None,
        });
        views.borrow().refresh(&editor.borrow());
        assert!(
            !shown().0,
            "the same trouble, already read, should not come back"
        );
        // The bar still says it, which is the state and not the moment.
        assert!(editor.borrow().trouble().is_some());

        // Put right and then wrong again: that is a new thing to say.
        shut(0o700);
        editor.borrow_mut().edit(Edit::AddNode {
            name: "to_rankine".into(),
            node_type: "compute".into(),
            home: None,
        });
        views.borrow().refresh(&editor.borrow());
        assert!(
            !editor.borrow().unsaved(),
            "{:?}",
            editor.borrow().trouble()
        );
        shut(0o500);
        editor.borrow_mut().edit(Edit::AddNode {
            name: "to_celsius".into(),
            node_type: "compute".into(),
            home: None,
        });
        views.borrow().refresh(&editor.borrow());
        assert!(shown().0, "a fresh failure should be said again");

        // Left writable, or the directory cannot be removed.
        shut(0o700);
    }

    /// Something wrong with the configuration is put in front of them too.
    ///
    /// A fault is an error: two lines into one input, two nodes of one name, a
    /// value a rule refuses. The configuration will not fly with one in it, and
    /// until this the editor said so in orange inside a node forty-eight pixels
    /// tall and nowhere else. Said once, and said again if it is put right and
    /// made again.
    fn a_fault_is_put_where_it_cannot_be_missed() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, node_type) in [
            ("temp_1", "i2c"),
            ("temp_2", "i2c"),
            ("zone_temp", "compute"),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
        }

        let ui = MainWindow::new().expect("a window");
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        alerting(&views);

        let shown = || {
            let views = views.borrow();
            let window = views.alert.as_ref().expect("a window to say it with");
            (
                window.window().is_visible(),
                window.get_heading().to_string(),
                window.get_trouble().to_string(),
            )
        };

        // Nothing wrong yet: three nodes and no lines is a diagram somebody
        // has started, which is a concern at most.
        views.borrow().refresh(&editor.borrow());
        assert!(!shown().0, "{:?}", editor.borrow().faults());

        // Two lines into one input, which is the fault: a mean over one
        // reading and itself.
        let twice = |to: &str| {
            journal::Link::joining(
                to,
                Some("world-out"),
                "zone_temp",
                Some("in0"),
            )
        };
        editor.borrow_mut().edit(Edit::AddLink {
            link: twice("temp_1"),
        });
        views.borrow().refresh(&editor.borrow());
        assert!(!shown().0, "one line into an input is no fault");

        editor.borrow_mut().edit(Edit::AddLink {
            link: twice("temp_2"),
        });
        views.borrow().refresh(&editor.borrow());
        let (visible, heading, said) = shown();
        assert!(visible, "the fault was not shown");
        assert!(heading.contains("configuration"), "{heading}");
        assert!(said.contains("two links arrive"), "{said}");
        assert!(said.contains("zone_temp.in0"), "{said}");

        // Acknowledged, and the next edit does not bring it back: the orange on
        // the node and the sentence in its window are still saying it.
        views.borrow().alert.as_ref().unwrap().invoke_acknowledged();
        editor.borrow_mut().edit(Edit::AddNode {
            name: "temp_3".to_string(),
            node_type: "i2c".to_string(),
            home: None,
        });
        views.borrow().refresh(&editor.borrow());
        assert!(!shown().0, "the same fault should not come back");

        // Put right and made again, and it is said again: a fault that is no
        // longer there is forgotten, which is what lets it be said twice.
        editor.borrow_mut().edit(Edit::RemoveLink {
            link: twice("temp_2"),
        });
        views.borrow().refresh(&editor.borrow());
        assert!(
            editor.borrow().faults().is_empty(),
            "{:?}",
            editor.borrow().faults()
        );
        editor.borrow_mut().edit(Edit::AddLink {
            link: twice("temp_2"),
        });
        views.borrow().refresh(&editor.borrow());
        assert!(shown().0, "a fault made again should be said again");
    }

    /// A line picked up and clicked back onto its own node can be taken out.
    ///
    /// Through the window, because that is the half the unit tests cannot
    /// reach: the line has to come off the drawing while it is in hand, and
    /// the menu its own node offers has to reach the handler. The other way to
    /// take a line out, the Delete key, is checked with the drawing of one:
    /// see `a_link_is_drawn_by_clicking_a_terminal_then_a_node`.
    fn a_link_is_taken_out_from_its_own_node() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("pulled.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, node_type, at) in [
            ("ground", "gateway_radio", (16, 120)),
            ("sensor", "i2c", (dividers().vehicle + 24, 120)),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
            editor.borrow_mut().edit(Edit::MoveNode {
                node: name.to_string(),
                was: (0, 0),
                now: at,
            });
        }
        editor.borrow_mut().edit(Edit::AddLink {
            link: journal::Link::joining(
                "sensor",
                Some("world-out"),
                "ground",
                None,
            ),
        });

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        views.borrow_mut().chosen = chosen.clone();
        views.borrow_mut().drawing = drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());
        ui.show().expect("the window shows");

        let canvas =
            testing::ElementHandle::find_by_element_id(&ui, "Surface::canvas")
                .next()
                .expect("the window has a canvas");
        let origin = canvas.absolute_position();
        let middle =
            |node: &str, node_type: &str, at: (i32, i32), terminal: &str| {
                let (x, y, width, height) =
                    style::terminal_box(node_type, at, terminal)
                        .expect("a terminal");
                let _ = node;
                slint::LogicalPosition::new(
                    origin.x + x + width / 2.0,
                    origin.y + y + height / 2.0,
                )
            };

        let click = |at: slint::LogicalPosition| {
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: at });
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position: at,
                button: PointerEventButton::Left,
            });
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position: at,
                button: PointerEventButton::Left,
            });
        };

        // Picked up at the device's own source, which has the one line.
        let at = (dividers().vehicle + 24, 120);
        click(middle("sensor", "i2c", at, "world-out"));

        // While it is in hand, the line is off the drawing: a line that
        // stayed put would say nothing had been picked up.
        assert_eq!(ui.get_links().row_count(), 0, "the held line is not drawn");

        // Clicked back onto its own node, which offers to take it out.
        let (width, height) = size_of("i2c");
        click(slint::LogicalPosition::new(
            origin.x + at.0 as f32 + width as f32 / 2.0,
            origin.y + at.1 as f32 + height as f32 / 2.0,
        ));
        testing::ElementHandle::find_by_accessible_label(
            &ui,
            "Remove this line",
        )
        .next()
        .expect("the offer to take the line out")
        .invoke_accessible_default_action();

        assert!(
            drawing.borrow().is_none(),
            "the choice should have reached the handler"
        );
        assert!(
            editor.borrow().document().links.is_empty(),
            "the line should be taken out: {:?}",
            editor.borrow().document().links
        );
        // Undoable, like every other edit.
        editor.borrow_mut().undo();
        assert_eq!(editor.borrow().document().links.len(), 1);
    }

    /// Placing a described node puts down a node that already is one.
    ///
    /// The whole point of the description tree at the palette: pressing `mean`
    /// should give a compute node whose function is mean, named `mean`, with a
    /// panel asking for a mean's attributes. Before the tree it gave a node
    /// called `compute` with nothing answered, and a person had to know that
    /// `function` was a word and that `mean` was one of its values.
    fn placing_a_described_node_answers_what_it_describes() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("placed.ytcs"), dividers())
                .expect("it opens"),
        ));

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        views.borrow_mut().chosen = chosen.clone();
        views.borrow_mut().drawing = drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());

        // The entry the palette offers, pressed.
        let voter = rows_of(Pane::Vehicle)
            .into_iter()
            .find(|row| row.node.name == "vote")
            .expect("the palette offers a vote");
        ui.invoke_place_node(
            voter.node.name.clone(),
            voter.node.node_type.clone(),
            voter.sets,
        );

        // Named after the type, numbered from one: see `fresh_name`. The
        // palette entry is called "vote" and the node it places is "vote-1",
        // which is the editor saying "this is the first of them" rather than
        // "this is the vote".
        let placed = editor
            .borrow()
            .document()
            .node("vote-1")
            .cloned()
            .expect("a node called vote-1");
        assert_eq!(placed.node_type, "compute");
        assert_eq!(
            placed.attributes.get("function").map(String::as_str),
            Some("vote"),
            "a vote placed from the palette is a vote"
        );

        // And the panel asks it for a vote's attributes rather than for every
        // attribute any computation has.
        chosen
            .borrow_mut()
            .insert(String::new(), "vote-1".to_string());
        let (_, _, _, fields, _) =
            panel_of(&editor.borrow(), &None, Some("vote-1"));
        let asked: Vec<String> = fields
            .iter()
            .filter(|field| !field.is_heading)
            .map(|field| field.name.to_string())
            .collect();
        assert_eq!(
            asked,
            vec![
                "function".to_string(),
                "inputs".to_string(),
                "algorithm".to_string(),
                "age".to_string(),
                "carries".to_string()
            ]
        );

        // Placed in one step, so undone in one: the node, the function its
        // entry answered and the place it was put all go with one Undo, and
        // all come back with one Redo.
        let at = placed.at;
        editor.borrow_mut().undo();
        assert!(
            editor.borrow().document().node("vote-1").is_none(),
            "one undo takes the placed node away"
        );
        editor.borrow_mut().redo();
        let back = editor
            .borrow()
            .document()
            .node("vote-1")
            .cloned()
            .expect("one redo puts it back");
        assert_eq!(back.at, at, "where it was placed, not the corner");
        assert_eq!(
            back.attributes.get("function").map(String::as_str),
            Some("vote"),
            "and still a vote"
        );

        // And so for every entry the palette offers, in every pane: whatever
        // a type's entry answers, it is one Undo away from not being there
        // and one Redo from being back where it was put.
        for pane in [Pane::Devices, Pane::Vehicle, Pane::Gateway] {
            for row in rows_of(pane) {
                let before: Vec<String> = editor
                    .borrow()
                    .document()
                    .nodes
                    .iter()
                    .map(|node| node.name.clone())
                    .collect();
                ui.invoke_place_node(
                    row.node.name.clone(),
                    row.node.node_type.clone(),
                    row.sets.clone(),
                );
                let placed = editor
                    .borrow()
                    .document()
                    .nodes
                    .iter()
                    .find(|node| !before.contains(&node.name))
                    .cloned()
                    .unwrap_or_else(|| {
                        panic!("{} placed nothing", row.node.name)
                    });

                editor.borrow_mut().undo();
                assert!(
                    editor.borrow().document().node(&placed.name).is_none(),
                    "one undo should take {} away",
                    placed.name
                );
                editor.borrow_mut().redo();
                let back = editor
                    .borrow()
                    .document()
                    .node(&placed.name)
                    .cloned()
                    .unwrap_or_else(|| {
                        panic!("one redo should put {} back", placed.name)
                    });
                assert_eq!(
                    back, placed,
                    "{} came back other than it was",
                    placed.name
                );
            }
        }
    }

    /// Clicking a terminal, then a node, then an offer, makes the link.
    ///
    /// The gesture through the window, which is the only way to find out
    /// whether the terminals can be reached at all -- they are drawn inside the
    /// node, over the area a drag is taken from, and a press that went to the
    /// grip instead would move the node and draw nothing -- and whether a
    /// click with a line in hand reaches the line rather than the node under
    /// it. What `offered` decides is tested on its own above; this is the
    /// wiring around it.
    fn a_link_is_drawn_by_clicking_a_terminal_then_a_node() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("drawn.ytcs"), dividers())
                .expect("it opens"),
        ));
        // A device in the device working pane and the ground link in its
        // own, which is where the two of them belong -- and the arrangement
        // the terminals are drawn for: the readings leave the device's lower
        // left corner and arrive at the ground link's lower right.
        for (name, node_type, at) in [
            ("sensor", "i2c", (dividers().vehicle + 24, 120)),
            ("other", "i2c", (dividers().vehicle + 24, 320)),
            ("ground", "gateway_radio", (16, 120)),
        ] {
            editor.borrow_mut().edit(Edit::AddNode {
                name: name.to_string(),
                node_type: node_type.to_string(),
                home: None,
            });
            editor.borrow_mut().edit(Edit::MoveNode {
                node: name.to_string(),
                was: (0, 0),
                now: at,
            });
        }

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        views.borrow_mut().chosen = chosen.clone();
        views.borrow_mut().drawing = drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());
        ui.show().expect("the window shows");

        let canvas =
            testing::ElementHandle::find_by_element_id(&ui, "Surface::canvas")
                .next()
                .expect("the window has a canvas");
        let origin = canvas.absolute_position();

        // The middle of a terminal's box, where the pointer goes.
        let middle = |node: &str, terminal: &str| {
            let at =
                editor.borrow().document().node(node).expect("the node").at;
            let node_type = editor
                .borrow()
                .document()
                .node(node)
                .expect("the node")
                .node_type
                .clone();
            let (x, y, width, height) =
                style::terminal_box(&node_type, at, terminal)
                    .expect("a terminal");
            slint::LogicalPosition::new(
                origin.x + x + width / 2.0,
                origin.y + y + height / 2.0,
            )
        };

        // And the middle of a node, which is the other place a line may be
        // let go of: anywhere on the node it is being joined to will do.
        let centre = |node: &str| {
            let found = editor
                .borrow()
                .document()
                .node(node)
                .expect("the node")
                .clone();
            let (width, height) = size_of(&found.node_type);
            slint::LogicalPosition::new(
                origin.x + found.at.0 as f32 + width as f32 / 2.0,
                origin.y + found.at.1 as f32 + height as f32 / 2.0,
            )
        };

        let click = |at: slint::LogicalPosition| {
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: at });
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position: at,
                button: PointerEventButton::Left,
            });
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position: at,
                button: PointerEventButton::Left,
            });
        };
        // The offer of this name in the menu, chosen as a click on its
        // button would.
        let choose = |said: &str| {
            testing::ElementHandle::find_by_accessible_label(&ui, said)
                .next()
                .unwrap_or_else(|| panic!("no offer of {said:?}"))
                .invoke_accessible_default_action();
        };

        // The terminal, which takes a line in hand and makes nothing yet.
        click(middle("sensor", "world-out"));
        assert_eq!(ui.get_joining(), "node", "the line should be in hand");
        assert!(editor.borrow().document().links.is_empty());
        // The node, anywhere on it, which asks rather than makes.
        click(centre("ground"));
        assert_eq!(ui.get_join_heading(), "ground");
        assert!(editor.borrow().document().links.is_empty());
        // And the offer, which makes the link and puts the line down.
        choose("New line to world-in");
        assert_eq!(ui.get_joining(), "", "the line should be put down");

        let links = editor.borrow().document().links.clone();
        assert_eq!(
            links.len(),
            1,
            "a terminal, a node and an offer should make one link: {links:?}"
        );
        assert_eq!(
            (links[0].from.as_str(), links[0].to.as_str()),
            ("sensor", "ground")
        );
        // The end it leaves by is named, that being the attribute the link is
        // written under; the end it arrives at is not, the ground link having
        // one data sink.
        assert_eq!(links[0].origin.as_deref(), Some("world-out"));
        assert_eq!(links[0].input, None);

        // And the node did not move: a press on a terminal takes a line, and
        // the drag the same press would otherwise have started is what the
        // terminals sit on top of.
        assert_eq!(
            editor.borrow().document().node("sensor").expect("it").at,
            (dividers().vehicle + 24, 120)
        );

        // A click on bare sheet puts the line down and makes nothing.
        click(middle("other", "world-out"));
        assert_eq!(ui.get_joining(), "node");
        let bare =
            slint::LogicalPosition::new(origin.x + 100.0, origin.y + 500.0);
        click(bare);
        assert_eq!(ui.get_joining(), "", "bare sheet should put it down");
        assert_eq!(editor.borrow().document().links.len(), 1);

        // So does Escape.
        click(middle("other", "world-out"));
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: "\u{1b}".into(),
        });
        assert_eq!(ui.get_joining(), "", "Escape should put it down");

        // A node with nothing for the line keeps it in hand, and says so: a
        // device receives what asks it for a reading, so what arrives at its
        // moc-in leaves a moc-out -- and a device has none to offer.
        click(middle("other", "moc-in"));
        click(centre("sensor"));
        assert_eq!(ui.get_joining(), "node", "a near miss keeps the line");
        assert!(
            ui.get_join_hint().starts_with("sensor has nothing"),
            "{}",
            ui.get_join_hint()
        );
        assert_eq!(ui.get_join_offers().row_count(), 0);

        // And a line picked up off a terminal can be taken out with Delete.
        ui.invoke_link_stopped();
        click(middle("sensor", "world-out"));
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: "\u{7f}".into(),
        });
        assert!(
            editor.borrow().document().links.is_empty(),
            "Delete should take the line in hand out"
        );
        assert_eq!(ui.get_joining(), "");
    }

    /// Opening a configuration puts it on the canvas.
    ///
    /// Which it did not: tcs-cfge had no reader, so a file that already existed
    /// opened as an empty canvas -- and the first edit wrote that emptiness
    /// over the file. Both spellings of the shipped example, because the
    /// reader has a path for each.
    fn an_existing_configuration_is_on_the_canvas() {
        use slint::Model;
        use std::rc::Rc;

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");

        for extension in ["ytcs", "xtcs"] {
            let path = root.join(format!("example.{extension}"));
            let editor = Rc::new(RefCell::new(
                Editor::open(&path, dividers()).expect("it opens"),
            ));
            assert_eq!(
                editor.borrow().trouble(),
                None,
                "example.{extension} should open without complaint"
            );

            let ui = MainWindow::new().expect("a window");
            furnish!(&ui, descriptions());
            put(
                &ui,
                &editor.borrow(),
                &None,
                (None, None),
                dividers(),
                lists(),
                (None, None),
            );

            let names: Vec<String> = (0..ui.get_nodes().row_count())
                .filter_map(|row| ui.get_nodes().row_data(row))
                .map(|node| node.name.to_string())
                .collect();
            // Every node the file holds, in the order its sections are read:
            // the ground link, then the vehicle's own graph, then what it
            // carries -- which is the three working panes right to left.
            //
            // What the file holds rather than a list written out here: this is
            // the file the editor opens by default, so what is in it is
            // whatever was last drawn.
            let held: Vec<String> = editor
                .borrow()
                .document()
                .nodes
                .iter()
                .map(|node| node.name.clone())
                .collect();
            // Whatever it holds, including nothing: an emptied configuration
            // is somebody's work in progress and a canvas with nothing on it
            // is the right drawing of it.
            assert_eq!(
                names, held,
                "example.{extension} should put its nodes on the canvas"
            );
            assert_eq!(
                ui.get_links().row_count(),
                editor.borrow().document().links.len(),
                "example.{extension}: the canvas and the file disagree about \
                 its lines"
            );
        }

        // The lines are the worked example's, and each is drawn with a head
        // and a marker: two of its lines run between one pair of nodes, one
        // each way, so the direction is the only thing that tells them apart.
        for extension in ["ytcs", "xtcs"] {
            let editor = Editor::open(
                &root.join(format!("tests/manual/thermostat.{extension}")),
                dividers(),
            )
            .expect("it opens");
            let ui = MainWindow::new().expect("a window");
            furnish!(&ui, descriptions());
            put(
                &ui,
                &editor,
                &None,
                (None, None),
                dividers(),
                lists(),
                (None, None),
            );

            assert_eq!(
                ui.get_links().row_count(),
                18,
                "thermostat.{extension} should draw every line"
            );
            for row in 0..ui.get_links().row_count() {
                let link = ui.get_links().row_data(row).expect("a link");
                assert!(
                    link.head.ends_with('Z'),
                    "thermostat.{extension}: line {row} has no arrowhead: {:?}",
                    link.head
                );
                assert!(
                    link.marker.ends_with('Z'),
                    "thermostat.{extension}: line {row} has no flow marker: \
                     {:?}",
                    link.marker
                );
            }
        }
    }

    /// Dragging a node moves it, all the way into the document.
    ///
    /// Pressed, moved and released through the window, and then the document
    /// is read: a drag is markup wired to a handler, so nothing short of the
    /// whole path says whether dragging works. It is the one gesture that
    /// cannot be tried any other way, and it was broken twice over -- once in
    /// the arithmetic that places a node while the pointer is down, and once
    /// by the canvas being rebuilt under the pointer when the same press
    /// chose the node.
    fn dragging_a_node_moves_it() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::rc::Rc;

        // An editor on a file of this test's own: tcs-cfge saves as it edits,
        // and a test that wrote into the repository would be a test that
        // rewrote whatever it was pointed at.
        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("graph.ytcs"), dividers())
                .expect("it opens"),
        ));
        // A compute rather than a device: a device is held in the device
        // working pane, so a drag of one measures the pane's edge as much as
        // the gesture. That is worth a test of its own, and has one below.
        editor.borrow_mut().edit(Edit::AddNode {
            name: "to_kelvin".to_string(),
            node_type: "compute".to_string(),
            home: None,
        });
        // Somewhere inside its own pane rather than in a corner: a node at
        // the origin is a node whose own position cannot be told from the
        // canvas's, and one left of its pane would be brought into it by the
        // drag rather than moved by it.
        editor.borrow_mut().edit(Edit::MoveNode {
            node: "to_kelvin".to_string(),
            was: (0, 0),
            now: (dividers().devices + 120, 88),
        });
        let was = editor
            .borrow()
            .document()
            .node("to_kelvin")
            .expect("the node")
            .at;

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        views.borrow_mut().chosen = chosen.clone();
        views.borrow_mut().drawing = drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());

        ui.show().expect("the window shows");

        let canvas =
            testing::ElementHandle::find_by_element_id(&ui, "Surface::canvas")
                .next()
                .expect("the window has a canvas");
        let at = canvas.absolute_position();
        let (width, height) = size_of("compute");

        // The middle of the node, which is where a person presses.
        let from = slint::LogicalPosition::new(
            at.x + was.0 as f32 + width as f32 / 2.0,
            at.y + was.1 as f32 + height as f32 / 2.0,
        );
        let by = (64.0, 40.0);

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: from });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button: PointerEventButton::Left,
        });

        // A pointer sends a stream of small movements, not one jump, and a
        // drag has to add up to the same thing either way: an offset measured
        // in a frame the offset itself moves loses a little on every step, so
        // a single jump and a hundred steps are two different tests.
        let steps = 8;
        for step in 1..=steps {
            let part = step as f32 / steps as f32;
            ui.window().dispatch_event(WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(
                    from.x + by.0 * part,
                    from.y + by.1 * part,
                ),
            });
        }

        // It follows the pointer while the gesture is running, which is the
        // half a person sees: a drag that only moved the node on release
        // would look like a drag that was doing nothing.
        // The one on the canvas, the others being the palette's.
        let drawn = testing::ElementHandle::find_by_element_id(
            &ui,
            "NodeShape::moving",
        )
        .find(|handle| handle.absolute_position().x >= at.x)
        .expect("a node draws its parts in a container that the drag moves");
        let followed = drawn.absolute_position();
        assert!(
            (followed.x - (at.x + was.0 as f32 + by.0)).abs() < 1.0
                && (followed.y - (at.y + was.1 as f32 + by.1)).abs() < 1.0,
            "mid-drag the node is drawn at ({}, {}), not ({}, {})",
            followed.x,
            followed.y,
            at.x + was.0 as f32 + by.0,
            at.y + was.1 as f32 + by.1
        );

        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(from.x + by.0, from.y + by.1),
            button: PointerEventButton::Left,
        });

        // And the document says so, which is what is saved and what undo
        // takes back.
        let now = editor
            .borrow()
            .document()
            .node("to_kelvin")
            .expect("the node")
            .at;
        assert_eq!(
            now,
            snap((was.0 + by.0 as i32, was.1 + by.1 as i32)),
            "a node dragged by {by:?} from {was:?} is at {now:?}"
        );
    }

    /// A device dragged towards the vehicle stops at the divider.
    ///
    /// The confinement, through the window rather than through [`confine`]:
    /// the arithmetic is tested below, and this says the arithmetic is on the
    /// path a drag actually takes. What it would catch is the clamp being
    /// applied to the wrong number -- the offset rather than the position, or
    /// the position before the snap -- which arithmetic on its own cannot.
    fn a_device_stays_in_the_device_working_pane() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("graph.ytcs"), dividers())
                .expect("it opens"),
        ));
        editor.borrow_mut().edit(Edit::AddNode {
            name: "temp_1".to_string(),
            node_type: "i2c".to_string(),
            home: None,
        });
        // In its own pane, a little in from the divider.
        let was = (24, 88);
        editor.borrow_mut().edit(Edit::MoveNode {
            node: "temp_1".to_string(),
            was: (0, 0),
            now: was,
        });

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        views.borrow_mut().chosen = chosen.clone();
        views.borrow_mut().drawing = drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());
        ui.show().expect("the window shows");

        let canvas =
            testing::ElementHandle::find_by_element_id(&ui, "Surface::canvas")
                .next()
                .expect("the window has a canvas");
        let at = canvas.absolute_position();
        let (width, height) = size_of("i2c");
        let from = slint::LogicalPosition::new(
            at.x + was.0 as f32 + width as f32 / 2.0,
            at.y + was.1 as f32 + height as f32 / 2.0,
        );
        // Far enough right to be in the vehicle pane if nothing stopped it.
        let by = (240.0, 24.0);
        let to = slint::LogicalPosition::new(from.x + by.0, from.y + by.1);

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: from });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button: PointerEventButton::Left,
        });
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: to });
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: to,
            button: PointerEventButton::Left,
        });

        let now = editor
            .borrow()
            .document()
            .node("temp_1")
            .expect("the node")
            .at;
        assert_eq!(
            now,
            (
                pane::node_floor(dividers().devices - style::WIDTH as i32),
                pane::on_node_grid(was.1 + by.1 as i32)
            ),
            "a device dragged {by:?} from {was:?} left its pane and is at \
             {now:?}"
        );
    }

    /// The menu item opens the parameters, and typing in them reaches the
    /// configuration.
    ///
    /// The whole path bar the pointer: the menu item's callback, the window it
    /// makes, the fields it shows, and the edit one of them records. What it
    /// would catch is the window being built from what the document happens to
    /// hold rather than from the list of what a section may say -- which would
    /// show nothing at all for a configuration that has never had one, and
    /// leave no way to give it one.
    fn the_menu_opens_the_tcspecial_parameters() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));

        let ui = MainWindow::new().expect("a window");
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        wire(&ui, &editor, &views, &drawing, &chosen, &None);

        // Nothing is open until the menu item is chosen.
        assert!(views.borrow().parameters.is_none());
        ui.invoke_edit_parameters();

        let window = views
            .borrow()
            .parameters
            .as_ref()
            .map(|window| window.as_weak())
            .expect("the menu should have opened the parameters")
            .upgrade()
            .expect("and left them open");

        // A field for every attribute the section may have, the required ones
        // first and marked, and this configuration has none of them.
        use slint::Model;
        let fields: Vec<FieldView> = (0..window.get_fields().row_count())
            .filter_map(|row| window.get_fields().row_data(row))
            .collect();
        let offered: Vec<String> =
            fields.iter().map(|f| f.name.to_string()).collect();
        let expected: Vec<String> = tcsprotocol::graph::parameters::ATTRIBUTES
            .iter()
            .map(|(name, _)| (*name).to_string())
            .collect();
        assert_eq!(offered, expected, "the fields are not the attributes");
        // The seven that must be stated say so. Said and not insisted on:
        // an empty one is a question not yet answered, which is why none of
        // this is a fault.
        assert_eq!(
            fields.iter().filter(|f| f.required).count(),
            tcsprotocol::graph::parameters::ATTRIBUTES
                .iter()
                .filter(|(_, needed)| needed.required(None))
                .count()
        );
        assert_eq!(window.get_complaint(), "", "nothing is wrong yet");

        // Typing in one records an edit, and one Undo takes it back.
        let depth = editor.borrow().undo_depth();
        window
            .invoke_parameter_set("tcs_cmd.recv".into(), "0.0.0.0:4000".into());
        assert_eq!(
            editor
                .borrow()
                .document()
                .tcspecial
                .get("tcs_cmd.recv")
                .map(String::as_str),
            Some("0.0.0.0:4000")
        );
        assert_eq!(editor.borrow().undo_depth(), depth + 1);

        // And the window says so the next time it is drawn: the field is
        // filled and no longer marked.
        let interface = (0..window.get_fields().row_count())
            .filter_map(|row| window.get_fields().row_data(row))
            .find(|f| f.name == "tcs_cmd.recv")
            .expect("the command interface field");
        assert_eq!(interface.value, "0.0.0.0:4000");

        assert!(editor.borrow_mut().undo());
        assert!(!editor
            .borrow()
            .document()
            .tcspecial
            .contains_key("tcs_cmd.recv"));

        // And the fields are the same fields afterwards, which is what lets
        // somebody type into one.
        //
        // Every character typed is an edit, every edit a refresh, and a
        // refresh used to replace this model -- which destroys the elements a
        // repeater built from it, the text box among them, and takes the
        // cursor with it. The symptom was a value that had to be typed one
        // character and one click at a time. So the rows are updated in place
        // and the model is the model it was: see `refilled`.
        let before = window.get_fields();
        let before = before
            .as_any()
            .downcast_ref::<VecModel<FieldView>>()
            .expect("a list of fields")
            as *const VecModel<FieldView>;
        window.invoke_parameter_set(
            "tcs_cmd.send".into(),
            "127.0.0.1:4100".into(),
        );
        views.borrow().refresh(&editor.borrow());
        let after = window.get_fields();
        let after = after
            .as_any()
            .downcast_ref::<VecModel<FieldView>>()
            .expect("a list of fields")
            as *const VecModel<FieldView>;
        assert!(
            std::ptr::eq(before, after),
            "the fields were replaced, which takes the cursor with them"
        );
        // And the row says what was typed, so updating in place is not the
        // same as not updating.
        let sent = (0..window.get_fields().row_count())
            .filter_map(|row| window.get_fields().row_data(row))
            .find(|f| f.name == "tcs_cmd.send")
            .expect("the field");
        assert_eq!(sent.value, "127.0.0.1:4100");
    }

    /// The group window offers every group there is.
    ///
    /// Which group is being edited is the window's own business. It was a
    /// menu in the bar, with the menu's own name as its first row so the
    /// control did not read as a setting that said "every_second"; a window
    /// that holds the form can hold the chooser, and the File menu now says
    /// only "Edit device groups".
    fn the_group_window_offers_every_group() {
        use slint::Model;
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        for (name, interval) in [("zone_temps", "3 s"), ("bay", "5 s")] {
            editor.borrow_mut().edit(Edit::AddGroup {
                name: name.into(),
                interval: interval.into(),
            });
        }

        let ui = MainWindow::new().expect("a window");
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));

        show_group(&editor, &views);
        let window = views
            .borrow()
            .group
            .as_ref()
            .map(|window| window.as_weak())
            .expect("the menu should have opened the groups")
            .upgrade()
            .expect("and left them open");

        let offered: Vec<String> = (0..window.get_choices().row_count())
            .filter_map(|row| window.get_choices().row_data(row))
            .map(|name| name.to_string())
            .collect();
        assert_eq!(offered, vec!["bay".to_string(), "zone_temps".to_string()]);
        // Opened on one of them rather than on an invitation to choose: most
        // configurations have one group, and two presses to reach it would be
        // one too many.
        assert_eq!(window.get_group(), "bay");

        // Choosing another shows that one.
        window.invoke_choose("zone_temps".into());
        assert_eq!(window.get_group(), "zone_temps");
        assert_eq!(window.get_interval(), "3 s");

        // And a new one is made with an interval, because a group without one
        // reads nothing.
        window.invoke_add();
        assert_eq!(window.get_group(), "group");
        assert_eq!(window.get_interval(), FIRST_INTERVAL);
    }

    /// Leaving offers to write what the files do not have, and only then.
    ///
    /// Normally there is nothing to offer -- every edit is written as it is
    /// made -- so Exit exits. What this covers is the session where a write
    /// failed: leaving a session's work in a process that is ending is the one
    /// way this editor could lose anything.
    fn leaving_offers_to_write_what_the_files_do_not_have() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let locked = where_.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        let path = locked.join("vehicle.ytcs");

        let editor = Rc::new(RefCell::new(
            Editor::open(&path, dividers()).expect("it opens"),
        ));
        let ui = MainWindow::new().expect("a window");
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));

        // Nothing owed: leaving asks nothing. (The loop is not running in a
        // test, so quitting it is a no-op and the absence of the window is
        // what there is to check.)
        editor.borrow_mut().edit(Edit::AddNode {
            name: "to_kelvin".into(),
            node_type: "compute".into(),
            home: None,
        });
        assert!(!editor.borrow().unsaved());
        leave(&editor, &views, Next::Exit);
        assert!(
            views.borrow().leaving.is_none(),
            "a session that owes nothing should not be asked"
        );

        // A write that failed, so there is something to offer.
        let shut = |mode: u32| {
            tcsos::fs::set_mode(&locked, mode).unwrap();
        };
        shut(0o500);
        editor.borrow_mut().edit(Edit::AddNode {
            name: "zone_temp".into(),
            node_type: "compute".into(),
            home: None,
        });
        assert!(editor.borrow().unsaved(), "the write should have failed");

        leave(&editor, &views, Next::Exit);
        let window = views
            .borrow()
            .leaving
            .as_ref()
            .map(|window| window.as_weak())
            .expect("the offer should be made")
            .upgrade()
            .expect("and still be there");
        // It says why, which is the thing a person needs in order to answer.
        assert!(!window.get_trouble().is_empty());

        // Staying takes the offer away and leaves the work where it is.
        window.invoke_stayed();
        assert!(views.borrow().leaving.is_none());
        assert!(editor.borrow().unsaved());
        assert_eq!(editor.borrow().document().nodes.len(), 2);

        // Put right, and saving on the way out writes it.
        shut(0o700);
        leave(&editor, &views, Next::Exit);
        let window = views
            .borrow()
            .leaving
            .as_ref()
            .map(|window| window.as_weak())
            .expect("asked again")
            .upgrade()
            .unwrap();
        window.invoke_saved();
        assert!(
            !editor.borrow().unsaved(),
            "{:?}",
            editor.borrow().trouble()
        );
        let written = std::fs::read_to_string(&path).expect("the file");
        assert!(written.contains("zone_temp"), "{written}");
    }

    /// A click on a node opens a window for it, and another node opens
    /// another.
    ///
    /// What replaced the panel down the right-hand side. The panel showed
    /// whichever node was pressed last, so comparing two sensors on one bus
    /// was press, read, press, remember; now each node's attributes are a
    /// window and they stay until they are closed. Closing takes a press of
    /// its own, or the windows would be the panel again.
    ///
    /// Reached by a click and not by a press, because a press is how a drag
    /// starts: a gesture that moved the node is a move, and one that moved
    /// nothing asks what there is to do with it. Told apart by the distance,
    /// not by the time.
    ///
    /// The click opens the node's menu, whose Edit opens this window. The menu
    /// itself is the toolkit's and is not on this canvas to be found by a
    /// test, so what is checked here is the two halves either side of it: that
    /// a click records no edit, and that Edit opens the window for the node
    /// that was asked about.
    fn a_click_opens_a_window_per_node() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        {
            let mut editor = editor.borrow_mut();
            // Inside the vehicle working pane, which is where a computation
            // belongs: a click lands on a node where it is drawn.
            let left = dividers().devices;
            for (name, node_type, at) in [
                ("to_kelvin", "compute", (left + 120, 88)),
                ("zone_temp", "compute", (left + 120, 240)),
                // And a device, in its own pane. Of a different type on
                // purpose: a click has to open the window for whatever was
                // clicked, and a device is the one a person reaches for
                // first.
                ("sensor", "i2c", (24, 88)),
            ] {
                editor.edit(Edit::AddNode {
                    name: name.to_string(),
                    node_type: node_type.to_string(),
                    home: None,
                });
                editor.edit(Edit::MoveNode {
                    node: name.to_string(),
                    was: (0, 0),
                    now: at,
                });
            }
        }

        let ui = MainWindow::new().expect("a window");
        furnish!(&ui, descriptions());
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        views.borrow_mut().chosen = chosen.clone();
        views.borrow_mut().drawing = drawing.clone();
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());
        ui.show().expect("the window shows");

        let canvas =
            testing::ElementHandle::find_by_element_id(&ui, "Surface::canvas")
                .next()
                .expect("the window has a canvas");
        let at = canvas.absolute_position();
        // Pressed and released at one place, which is a click.
        let click = |node: (i32, i32), node_type: &str| {
            let (width, height) = size_of(node_type);
            let on = slint::LogicalPosition::new(
                at.x + node.0 as f32 + width as f32 / 2.0,
                at.y + node.1 as f32 + height as f32 / 2.0,
            );
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: on });
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position: on,
                button: PointerEventButton::Left,
            });
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position: on,
                button: PointerEventButton::Left,
            });
        };

        assert!(views.borrow().attributes.is_empty(), "nothing open yet");

        click((dividers().devices + 120, 88), "compute");
        assert!(
            views.borrow().attributes.is_empty(),
            "a click opens the menu and nothing else: {:?}",
            views.borrow().attributes.keys().collect::<Vec<_>>()
        );
        ui.invoke_node_edit("to_kelvin".into());
        assert!(
            views.borrow().attributes.contains_key("to_kelvin"),
            "Edit should open what the node says: {:?}",
            views.borrow().attributes.keys().collect::<Vec<_>>()
        );
        // And it moved nothing, so nothing is in the history.
        // Three nodes placed and moved, which is six edits: a click adds
        // none.
        assert_eq!(editor.borrow().undo_depth(), 6, "a click is not an edit");

        // The window shows that node and no other, and offers what the type
        // declares.
        let window = views
            .borrow()
            .attributes
            .get("to_kelvin")
            .map(|window| window.as_weak())
            .unwrap()
            .upgrade()
            .expect("still open");
        assert_eq!(window.get_node(), "to_kelvin");
        assert_eq!(window.get_node_type(), "compute");

        // A second node opens a second window, and the first stays: which is
        // the whole point of this not being a panel.
        click((dividers().devices + 120, 240), "compute");
        ui.invoke_node_edit("zone_temp".into());
        assert_eq!(
            views.borrow().attributes.len(),
            2,
            "a second node should open a second window: {:?}",
            views.borrow().attributes.keys().collect::<Vec<_>>()
        );
        assert!(views.borrow().attributes.contains_key("to_kelvin"));

        // Clicking the same node again raises its window rather than making a
        // second one saying the same thing.
        click((dividers().devices + 120, 88), "compute");
        ui.invoke_node_edit("to_kelvin".into());
        assert_eq!(views.borrow().attributes.len(), 2);

        // A node whose position is not on the grid opens on the first click
        // too, which it did not: a click used to be told from a drag by
        // whether the position it *resolves to* was where the node already
        // was, and a node off the grid -- a file somebody hand-edited, a
        // configuration from a build that drew the panes differently --
        // resolves to somewhere else. So the click moved it and the second
        // click opened it. A click is a gesture that moved nothing.
        {
            let mut editor = editor.borrow_mut();
            editor.edit(Edit::AddNode {
                name: "askew".to_string(),
                node_type: "i2c".to_string(),
                home: None,
            });
            // Three pixels off the eight-pixel grid, and in its own pane.
            editor.edit(Edit::MoveNode {
                node: "askew".to_string(),
                was: (0, 0),
                now: (dividers().vehicle + 27, 203),
            });
        }
        views.borrow().refresh(&editor.borrow());
        let before = editor.borrow().undo_depth();

        click((dividers().vehicle + 27, 203), "i2c");
        ui.invoke_node_edit("askew".into());
        assert!(
            views.borrow().attributes.contains_key("askew"),
            "a node off the grid should answer the first click: {:?}",
            views.borrow().attributes.keys().collect::<Vec<_>>()
        );
        assert_eq!(
            editor.borrow().undo_depth(),
            before,
            "and the click should not have moved it"
        );
        assert_eq!(
            editor.borrow().document().node("askew").expect("it").at,
            (dividers().vehicle + 27, 203),
            "nor snapped it"
        );

        // And a device opens its own, which is the one a person reaches for
        // first: a sensor is where an address and a bus are typed.
        click((dividers().vehicle + 24, 88), "i2c");
        ui.invoke_node_edit("sensor".into());
        assert!(
            views.borrow().attributes.contains_key("sensor"),
            "clicking a device should open what it says: {:?}",
            views.borrow().attributes.keys().collect::<Vec<_>>()
        );
        let device = views
            .borrow()
            .attributes
            .get("sensor")
            .map(|window| window.as_weak())
            .unwrap()
            .upgrade()
            .expect("still open");
        // Joined to nothing yet, so neither a sensor nor an actuator.
        assert_eq!(device.get_node_type(), "Sensor/actuator (i2c)");
        // With the fields an i2c node is asked for, so somebody can type a
        // bus and an address into it.
        let asked: Vec<String> = (0..device.get_fields().row_count())
            .filter_map(|row| device.get_fields().row_data(row))
            .map(|field| field.name.to_string())
            .collect();
        assert!(asked.contains(&"path".to_string()), "{asked:?}");
        assert!(asked.contains(&"address".to_string()), "{asked:?}");

        // A value with a space around it does not, and is said why.
        window.invoke_attribute_set("function".into(), "to_kelvin ".into());
        assert!(window.get_typed_trouble().contains("take it out"));
        assert_eq!(
            editor
                .borrow()
                .document()
                .node("to_kelvin")
                .unwrap()
                .attributes
                .get("function")
                .map(String::as_str),
            None
        );

        // Typing in it reaches the document, and the other window is
        // untouched.
        window.invoke_attribute_set("function".into(), "to_kelvin".into());
        assert_eq!(
            editor
                .borrow()
                .document()
                .node("to_kelvin")
                .unwrap()
                .attributes
                .get("function")
                .map(String::as_str),
            Some("to_kelvin")
        );

        // And closing takes a press of its own, and takes only that one: the
        // other two windows are still open.
        window.invoke_closed();
        assert_eq!(
            views.borrow().attributes.keys().collect::<Vec<_>>(),
            vec!["askew", "sensor", "zone_temp"],
            "Close should shut one window and leave the others"
        );
    }

    /// A device's panel carries the simulator's settings for it, and typing
    /// in them reaches the simulator's file.
    ///
    /// The settings were in a window of their own and are in the panel now: a
    /// device's simulation settings are about a device that is already on
    /// the canvas, and a second window was a second place to look for what one
    /// node says about itself. Two files, one panel, and a rule between them.
    fn a_devices_panel_carries_its_simulation_settings() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        {
            let mut editor = editor.borrow_mut();
            for (name, node_type) in [("temp_1", "i2c"), ("k", "compute")] {
                editor.edit(Edit::AddNode {
                    name: name.to_string(),
                    node_type: node_type.to_string(),
                    home: None,
                });
            }
        }

        // With no simulator file, a device's panel is its own attributes and
        // nothing else: there is no second file for anything to go in.
        let (_, _, _, fields, _) =
            panel_of(&editor.borrow(), &None, Some("temp_1"));
        assert!(
            fields.iter().all(|f| !f.is_heading && !f.simulated),
            "the panel should carry nothing of a file that was not given"
        );

        editor
            .borrow_mut()
            .open_simulator(&where_.path().join("vehiclesim.yaml"))
            .expect("it opens");

        // Now the device's panel is its attributes, a rule, and the
        // simulator's settings for it.
        let (_, _, _, fields, _) =
            panel_of(&editor.borrow(), &None, Some("temp_1"));
        let rule = fields
            .iter()
            .position(|f| f.is_heading)
            .expect("a rule between the two files");
        assert!(
            fields[..rule].iter().all(|f| !f.simulated),
            "the node's own attributes come first"
        );
        assert!(
            fields[rule + 1..].iter().all(|f| f.simulated),
            "and the simulator's settings after"
        );
        let after: Vec<String> = fields[rule + 1..]
            .iter()
            .map(|f| f.name.to_string())
            .collect();
        assert_eq!(after, crate::sim::Simulator::fields(true));

        // A computation is not simulated -- tcs-sim never plays one -- so
        // its panel carries none of this.
        let (_, _, _, fields, _) = panel_of(&editor.borrow(), &None, Some("k"));
        assert!(
            fields.iter().all(|f| !f.is_heading && !f.simulated),
            "a computation has no simulated device"
        );

        // And typing in one reaches the simulator's file, as its own edit --
        // through the node's own window, which is where the fields are.
        let ui = MainWindow::new().expect("a window");
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));

        show_node(&editor, &views, "temp_1");
        let window = views
            .borrow()
            .attributes
            .get("temp_1")
            .map(|window| window.as_weak())
            .expect("the node's window")
            .upgrade()
            .expect("still open");

        let depth = editor.borrow().undo_depth();
        window.invoke_sim_attribute_set("drop_percent".into(), "10".into());
        assert_eq!(
            editor
                .borrow()
                .document()
                .simulator
                .as_ref()
                .unwrap()
                .devices["temp_1"]["drop_percent"],
            "10"
        );
        // One edit, and the node's own attributes are untouched: two files,
        // and the panel knows which row goes where.
        assert_eq!(editor.borrow().undo_depth(), depth + 1);
        assert!(!editor
            .borrow()
            .document()
            .node("temp_1")
            .unwrap()
            .attributes
            .contains_key("drop_percent"));
        assert!(editor.borrow_mut().undo());
        assert!(!editor
            .borrow()
            .document()
            .simulator
            .as_ref()
            .unwrap()
            .devices["temp_1"]
            .contains_key("drop_percent"));
    }

    /// The menu opens the simulator's groups, and typing in them reaches its
    /// file.
    fn the_menu_opens_the_simulators_groups() {
        use slint::Model;
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        editor
            .borrow_mut()
            .open_simulator(&where_.path().join("vehiclesim.yaml"))
            .expect("it opens");

        let ui = MainWindow::new().expect("a window");
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));
        let chosen: Rc<RefCell<BTreeMap<String, String>>> =
            Rc::new(RefCell::new(BTreeMap::new()));
        let drawing: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(None));
        wire(&ui, &editor, &views, &drawing, &chosen, &None);
        views.borrow().refresh(&editor.borrow());

        // The entry is live, this session having been given a simulator file.
        assert!(ui.get_has_simulator());

        ui.invoke_edit_simulator_groups();
        let groups = views
            .borrow()
            .sim_groups
            .as_ref()
            .map(|window| window.as_weak())
            .expect("the menu should have opened the groups")
            .upgrade()
            .expect("and left them open");
        assert!(groups.get_can_add(), "a group is this file's to make");
        assert_eq!(groups.get_choices().row_count(), 0, "none yet");

        groups.invoke_add();
        assert_eq!(groups.get_chosen(), "group");
        assert_eq!(groups.get_choices().row_count(), 1);
        groups.invoke_setting_set("packet_interval".into(), "500 ms".into());
        assert_eq!(
            editor
                .borrow()
                .document()
                .simulator
                .as_ref()
                .unwrap()
                .groups["group"]["packet_interval"],
            "500 ms"
        );
        // And it has no field for a group of its own, a group having none.
        let offered: Vec<String> = (0..groups.get_fields().row_count())
            .filter_map(|row| groups.get_fields().row_data(row))
            .map(|f| f.name.to_string())
            .collect();
        assert!(!offered.contains(&"group".to_string()), "{offered:?}");

        // Removing one takes what it held with it, so that undo puts back the
        // group that was there.
        groups.invoke_remove();
        assert!(editor
            .borrow()
            .document()
            .simulator
            .as_ref()
            .unwrap()
            .groups
            .is_empty());
        assert!(editor.borrow_mut().undo());
        assert_eq!(
            editor
                .borrow()
                .document()
                .simulator
                .as_ref()
                .unwrap()
                .groups["group"]["packet_interval"],
            "500 ms",
            "the group came back empty"
        );
    }

    /// Typing in a group's window reaches every device in the group.
    ///
    /// Through the window's own callbacks and the handlers wired to them,
    /// which is the whole path bar the pointer: what a person types in the
    /// field arrives as one edit, every device of the group has the value,
    /// and one Undo takes the lot back. The last part is what was asked for
    /// and is the part a dozen separate edits would quietly fail.
    fn a_group_window_sets_every_device_in_its_group() {
        use std::rc::Rc;

        let where_ = tempfile::tempdir().expect("a directory");
        let editor = Rc::new(RefCell::new(
            Editor::open(&where_.path().join("vehicle.ytcs"), dividers())
                .expect("it opens"),
        ));
        {
            let mut editor = editor.borrow_mut();
            editor.edit(Edit::AddGroup {
                name: "zone_temps".to_string(),
                interval: "3 s".to_string(),
            });
            for name in ["temp_1", "temp_2"] {
                editor.edit(Edit::AddNode {
                    name: name.to_string(),
                    node_type: "i2c".to_string(),
                    home: None,
                });
                editor.edit(Edit::SetAttribute {
                    node: name.to_string(),
                    attribute: "group".to_string(),
                    was: None,
                    now: Some("zone_temps".to_string()),
                });
            }
        }

        let ui = MainWindow::new().expect("a window");
        let views = Rc::new(RefCell::new(Views {
            top: ui.as_weak(),
            open: BTreeMap::new(),
            chosen: Rc::new(RefCell::new(BTreeMap::new())),
            picked: Rc::new(RefCell::new(BTreeMap::new())),
            drawing: Rc::new(RefCell::new(None)),
            divider: Rc::new(std::cell::Cell::new(dividers())),
            lists: Rc::new(std::cell::Cell::new((
                settings::DEFAULT_LIST_GATEWAY,
                settings::DEFAULT_LIST_VEHICLE,
            ))),
            group: None,
            parameters: None,
            attributes: BTreeMap::new(),
            leaving: None,
            replacing: None,
            concerns: None,
            deleting: None,
            names: None,
            alert: None,
            alerted: Rc::new(RefCell::new(String::new())),
            faulted: Rc::new(RefCell::new(Default::default())),
            sim_groups: None,
            showing_sim_group: Rc::new(RefCell::new(String::new())),
            physical: None,
            showing_physical: Rc::new(RefCell::new(String::new())),
            physical_list: Rc::new(std::cell::Cell::new(
                settings::DEFAULT_LIST_PHYSICAL,
            )),
            autosave: Rc::new(std::cell::Cell::new(settings::DEFAULT_AUTOSAVE)),
            showing: Rc::new(RefCell::new(String::new())),
            errors: Rc::new(RefCell::new(Vec::new())),
            lit: Rc::new(RefCell::new(None)),
            unfinished: Rc::new(RefCell::new(Vec::new())),
            held: Held::default(),
        }));

        // The only group there is, so the window opens on it.
        show_group(&editor, &views);

        // The window shows what the group is: its interval, and the devices
        // in it.
        let window = views
            .borrow()
            .group
            .as_ref()
            .map(|window| window.as_weak())
            .expect("a group window should have been made")
            .upgrade()
            .expect("and still be there");
        assert_eq!(window.get_group(), "zone_temps");
        assert_eq!(window.get_interval(), "3 s");
        assert_eq!(window.get_members_text(), "temp_1, temp_2");

        // A value typed with a space around it is refused and said in the
        // window, and nothing is stored: the editor never writes a file it
        // cannot read back.
        let depth = editor.borrow().undo_depth();
        window.invoke_attribute_set("path".into(), " /dev/i2c-1".into());
        assert!(
            window.get_typed_trouble().contains("take it out"),
            "{}",
            window.get_typed_trouble()
        );
        window.invoke_interval_set("5 s ".into());
        assert!(window.get_typed_trouble().contains("interval"));
        assert_eq!(
            editor.borrow().undo_depth(),
            depth,
            "a value with a space around it should not be an edit"
        );

        // One of the fields they both have, set once; and what was said
        // about the refused one goes.
        let depth = editor.borrow().undo_depth();
        window.invoke_attribute_set("path".into(), "/dev/i2c-1".into());
        assert_eq!(window.get_typed_trouble(), "");

        for name in ["temp_1", "temp_2"] {
            assert_eq!(
                editor
                    .borrow()
                    .document()
                    .node(name)
                    .unwrap()
                    .attributes
                    .get("path")
                    .map(String::as_str),
                Some("/dev/i2c-1"),
                "{name} did not get the group's value"
            );
        }

        // One edit for one gesture, and one Undo takes it back.
        assert_eq!(
            editor.borrow().undo_depth(),
            depth + 1,
            "setting one value on a group should be one edit"
        );
        assert!(editor.borrow_mut().undo());
        for name in ["temp_1", "temp_2"] {
            assert_eq!(
                editor
                    .borrow()
                    .document()
                    .node(name)
                    .unwrap()
                    .attributes
                    .get("path"),
                None,
                "{name} kept the value after one undo"
            );
        }

        // Renaming the group from its own window renames it on its members,
        // and the window goes on working afterwards -- its handlers read the
        // group as they run rather than remembering the name they were made
        // with.
        window.invoke_renamed("zone".into());
        assert_eq!(window.get_group(), "zone");
        assert_eq!(
            editor
                .borrow()
                .document()
                .node("temp_1")
                .unwrap()
                .attributes
                .get("group")
                .map(String::as_str),
            Some("zone")
        );
        window.invoke_interval_set("500 ms".into());
        assert_eq!(
            editor
                .borrow()
                .document()
                .groups
                .get("zone")
                .map(String::as_str),
            Some("500 ms")
        );
    }

    /// The divider's handle can be found, pressed and dragged.
    ///
    /// The markup alone, with no editor behind it: what the window reports is
    /// what the handler would act on, and the handler's arithmetic is tested
    /// above. Deliberately not the whole path, because moving the divider
    /// writes the settings file -- which lives in the home directory of
    /// whoever is running the tests, and a test that wrote there would be a
    /// test that changed how somebody's editor opens.
    fn the_divider_can_be_dragged() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::cell::Cell;
        use std::rc::Rc;

        let window = MainWindow::new().expect("a window");
        furnish!(&window, descriptions());
        window.set_device_divider(dividers().devices as f32);
        window.set_vehicle_divider(dividers().vehicle as f32);

        // Both of them, because there are two and each should report its own
        // gesture: a window that wired one callback to both lines would pass
        // this test for the wrong reason.
        let moved: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
        let device_moved: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
        {
            let moved = moved.clone();
            window.on_vehicle_divider_moved(move |dx| moved.set(Some(dx)));
        }
        {
            let device_moved = device_moved.clone();
            window
                .on_device_divider_moved(move |dx| device_moved.set(Some(dx)));
        }
        window.show().expect("the window shows");

        let canvas = testing::ElementHandle::find_by_element_id(
            &window,
            "Surface::canvas",
        )
        .next()
        .expect("the window has a canvas");
        let at = canvas.absolute_position();

        // On the line, halfway down it, which is where the handle is.
        let from = slint::LogicalPosition::new(
            at.x + dividers().vehicle as f32,
            at.y + 200.0,
        );
        let by = -120.0;
        let to = slint::LogicalPosition::new(from.x + by, from.y);

        window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position: from });
        window.window().dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button: PointerEventButton::Left,
        });
        window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position: to });
        window
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position: to,
                button: PointerEventButton::Left,
            });

        let said = moved
            .get()
            .expect("dragging the divider should report how far it went");
        assert!(
            (said - by).abs() < 1.0,
            "the divider dragged by {by} reported {said}"
        );
        assert_eq!(
            device_moved.get(),
            None,
            "dragging the vehicle divider moved the device divider too"
        );

        // And the other line, which is its own control.
        let from = slint::LogicalPosition::new(
            at.x + dividers().devices as f32,
            at.y + 200.0,
        );
        let by = 40.0;
        let to = slint::LogicalPosition::new(from.x + by, from.y);
        window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position: from });
        window.window().dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button: PointerEventButton::Left,
        });
        window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position: to });
        window
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position: to,
                button: PointerEventButton::Left,
            });
        let said = device_moved.get().expect(
            "dragging the gateway divider should report how far it went",
        );
        assert!(
            (said - by).abs() < 1.0,
            "the gateway divider dragged by {by} reported {said}"
        );
    }

    /// The markup alone reports the move it was given.
    ///
    /// Apart from the one above because it fails differently: this says the
    /// drag arithmetic is wrong, where that says the gesture does not reach
    /// the document. The offset used to be measured against the node's own
    /// `TouchArea`, which moves with the node, so the delta cancelled itself
    /// -- and this reported (0, 0) for every drag.
    fn a_node_follows_the_pointer_and_reports_where_it_went() {
        use i_slint_backend_testing as testing;
        use slint::platform::{PointerEventButton, WindowEvent};
        use std::cell::Cell;
        use std::rc::Rc;

        let window = MainWindow::new().expect("a window");
        let at = (120, 90);
        let node = view_of("temp_1", "i2c", None, at, None, false, None);
        let (width, height) = (node.width, node.height);
        window.set_nodes(ModelRc::from(Rc::new(VecModel::from(vec![node]))));

        // What the window says it moved, which is what the editor would
        // record.
        let moved: Rc<Cell<Option<(f32, f32)>>> = Rc::new(Cell::new(None));
        {
            let moved = moved.clone();
            window
                .on_node_moved(move |_name, dx, dy| moved.set(Some((dx, dy))));
        }

        // The canvas is laid out before anything can be pressed on it.
        window.show().expect("the window shows");
        let canvas = testing::ElementHandle::find_by_element_id(
            &window,
            "Surface::canvas",
        )
        .next();
        let (origin_x, origin_y) = match canvas {
            Some(canvas) => {
                let at = canvas.absolute_position();
                (at.x, at.y)
            }
            // The canvas has no id to find: the node's own position is still
            // relative to it, so the press would land somewhere else
            // entirely. Said rather than guessed at.
            None => panic!("the canvas should be findable by its element id"),
        };

        // The middle of the node, which is where a person presses.
        let from = slint::LogicalPosition::new(
            origin_x + at.0 as f32 + width / 2.0,
            origin_y + at.1 as f32 + height / 2.0,
        );
        let by = (60.0, 40.0);
        let to = slint::LogicalPosition::new(from.x + by.0, from.y + by.1);

        window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position: from });
        window.window().dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button: PointerEventButton::Left,
        });
        window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position: to });

        // It follows the pointer while the gesture is running, which is the
        // half a person sees: a drag that only moved the node on release
        // would look like a drag that was doing nothing.
        let drawn = testing::ElementHandle::find_by_element_id(
            &window,
            "NodeShape::moving",
        )
        .next()
        .expect("a node draws its parts in a container that the drag moves");
        let followed = drawn.absolute_position();
        assert!(
            (followed.x - (origin_x + at.0 as f32 + by.0)).abs() < 1.0
                && (followed.y - (origin_y + at.1 as f32 + by.1)).abs() < 1.0,
            "mid-drag the node is drawn at {followed:?}, not {:?}",
            (origin_x + at.0 as f32 + by.0, origin_y + at.1 as f32 + by.1)
        );

        window
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position: to,
                button: PointerEventButton::Left,
            });

        let said = moved
            .get()
            .expect("a drag should report where the node went");
        assert!(
            (said.0 - by.0).abs() < 1.0 && (said.1 - by.1).abs() < 1.0,
            "a node dragged by {by:?} reported {said:?}"
        );
    }
}
