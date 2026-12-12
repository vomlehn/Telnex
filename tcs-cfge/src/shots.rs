//! The screenshots in the manual, taken of the editor's own windows.
//!
//! Each picture in `docs/tcs-cfge.rst` is a window of this program, opened
//! by [`open_main`] as a person's is, driven into the state shown through
//! the presses and callbacks a person's gestures reach, and drawn into
//! memory by Slint's software renderer. Nothing is opened on a screen: the
//! platform here makes every window a buffer.
//!
//! An ignored test, so that `cargo test` never runs it: the fonts differ
//! from one machine to the next, and so would the pictures. `make
//! screenshots-tcs-cfge` runs it and writes `docs/shots/tcs-cfge-*.png`.
//!
//! The configurations are copies of the shipped examples, made in a
//! directory of their own under the system's temporary directory and
//! removed afterwards, so that the names the windows show are short and
//! the same from run to run, and nothing under `examples` is touched. The
//! state directory and the home directory are pointed there too, so no
//! undo history or preference of the person running it is read or
//! written.

use super::*;
use crate::headless::{drawn, Headless};

use slint::platform::{Key, PointerEventButton};
use slint::platform::{PointerEventButton::Left, PointerEventButton::Right};
use slint::platform::{WindowEvent, WindowEvent::PointerMoved};
use slint::LogicalPosition;
use std::path::{Path, PathBuf};

/// The markers drawn over a picture: a number in a circle, saying which
/// step of a sequence a gesture there is.
mod marker {
    slint::slint! {
        export component Marker inherits Window {
            in property <string> number;
            width: 26px;
            height: 26px;
            background: transparent;
            Rectangle {
                border-radius: 13px;
                background: #56B4E9;
                border-width: 2px;
                border-color: #000000;
                Text {
                    text: root.number;
                    color: #000000;
                    font-size: 15px;
                    font-weight: 800;
                    horizontal-alignment: center;
                    vertical-alignment: center;
                }
            }
        }
    }
}

/// How wide a marker is, in pixels.
const MARKER: u32 = 26;

/// Draws numbered markers over a picture.
///
/// # Arguments
///
/// * `pixels`  - The picture, red, green, blue and alpha row by row,
///               opaque.
/// * `width`   - How many pixels a row of it has.
/// * `markers` - Each marker's middle, in the picture's pixels, and its
///               number.
fn mark(pixels: &mut [u8], width: u32, markers: &[(LogicalPosition, &str)]) {
    let height = pixels.len() as u32 / 4 / width;
    for (at, number) in markers {
        let marker = marker::Marker::new().expect("a marker");
        marker.set_number((*number).into());
        marker.show().expect("the marker is made");
        let drop = drawn(marker.window(), (MARKER, MARKER));
        marker.hide().expect("the marker goes");
        let left = at.x as i64 - MARKER as i64 / 2;
        let top = at.y as i64 - MARKER as i64 / 2;
        for row in 0..MARKER as i64 {
            for column in 0..MARKER as i64 {
                let (x, y) = (left + column, top + row);
                if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 {
                    continue;
                }
                let from = ((row * MARKER as i64 + column) * 4) as usize;
                let to = ((y * width as i64 + x) * 4) as usize;
                // Premultiplied: what is under shows through by what the
                // marker leaves clear.
                let clear = 255 - drop[from + 3] as u32;
                for channel in 0..3 {
                    let under = pixels[to + channel] as u32;
                    pixels[to + channel] =
                        (drop[from + channel] as u32 + under * clear / 255)
                            .min(255) as u8;
                }
            }
        }
    }
}

/// A part of a picture.
///
/// # Arguments
///
/// * `pixels` - The picture, red, green, blue and alpha row by row.
/// * `width`  - How many pixels a row of it has.
/// * `part`   - The part: left, top, width and height.
///
/// # Returns
///
/// The part's pixels.
fn cropped(pixels: &[u8], width: u32, part: (u32, u32, u32, u32)) -> Vec<u8> {
    let (left, top, across, down) = part;
    let mut out = Vec::with_capacity((across * down * 4) as usize);
    for row in top..top + down {
        let start = ((row * width + left) * 4) as usize;
        out.extend_from_slice(&pixels[start..start + (across * 4) as usize]);
    }
    out
}

/// Writes pixels as a PNG.
///
/// # Arguments
///
/// * `path`   - Where.
/// * `pixels` - Red, green, blue and alpha, row by row.
/// * `width`  - How many pixels a row has.
fn write_png(path: &Path, pixels: &[u8], width: u32) {
    let height = pixels.len() as u32 / 4 / width;
    let file = std::fs::File::create(path).expect("the picture can be made");
    let mut encoder =
        png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("a PNG header");
    writer.write_image_data(pixels).expect("the PNG is written");
}

/// One picture: what window, how large, which part of it, and the markers
/// over it.
struct Shot<'a> {
    /// The file's name, between `tcs-cfge-` and `.png`.
    name: &'a str,
    /// The window drawn.
    window: &'a slint::Window,
    /// How large it is drawn, in pixels.
    size: (u32, u32),
    /// The part kept: left, top, width and height; `None` for all of it.
    part: Option<(u32, u32, u32, u32)>,
    /// Numbered markers, each at a place in the window.
    markers: Vec<(LogicalPosition, &'a str)>,
}

impl Shot<'_> {
    /// Draws the picture and writes it to `docs/shots`.
    ///
    /// # Arguments
    ///
    /// * `out` - The directory the pictures go in.
    fn take(&self, out: &Path) {
        let mut pixels = drawn(self.window, self.size);
        mark(&mut pixels, self.size.0, &self.markers);
        let path = out.join(format!("tcs-cfge-{}.png", self.name));
        match self.part {
            None => write_png(&path, &pixels, self.size.0),
            Some(part) => {
                write_png(&path, &cropped(&pixels, self.size.0, part), part.2)
            }
        }
    }
}

/// Copies a shipped example's directory into the scratch directory, so
/// that what the editor writes as it is driven lands there.
///
/// # Arguments
///
/// * `work` - The scratch directory.
/// * `name` - The example's directory under `examples`.
///
/// # Returns
///
/// The copy's directory.
fn copy_example(work: &Path, name: &str) -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../examples")
        .join(name);
    let to = work.join(name);
    std::fs::create_dir_all(&to).expect("the copy's directory");
    for entry in std::fs::read_dir(from).expect("the example") {
        let entry = entry.expect("an entry");
        if tcsos::fs::is_file(entry.path()) {
            std::fs::copy(entry.path(), to.join(entry.file_name()))
                .expect("the example's file is copied");
        }
    }
    to
}

/// How large the main window is drawn: wide enough that the top page's
/// sheet is drawn at its own size, so that a place in the file is a place
/// in the window.
const WIDE: (u32, u32) = (1400, 800);

/// One session of the editor, opened as `main` opens one.
struct Session {
    /// The session's editor.
    editor: Rc<RefCell<Editor>>,
    /// Its main window.
    ui: MainWindow,
    /// Its windows.
    views: Rc<RefCell<Views>>,
}

impl Session {
    /// Opens a configuration and its simulator file, as `main` does, and
    /// lays the main window out at [`WIDE`].
    ///
    /// # Arguments
    ///
    /// * `top`       - The configuration.
    /// * `simulator` - The simulator file, or `None` for a configuration
    ///                 opened without one.
    /// * `autosave`  - Whether every edit is written as it is made.
    ///
    /// # Returns
    ///
    /// The session, its main window shown.
    fn open(top: &Path, simulator: Option<&Path>, autosave: bool) -> Session {
        let settings = settings::Settings {
            autosave,
            ..Default::default()
        };
        let divider = Rc::new(std::cell::Cell::new(Dividers {
            physical: pane::physical_width(settings.physical_percent),
            ..dividers_for(settings.gateway_percent, settings.vehicle_percent)
        }));
        let lists = Rc::new(std::cell::Cell::new((
            settings.list_gateway_percent,
            settings.list_vehicle_percent,
        )));
        let editor = Editor::open(top, divider.get()).expect("it opens");
        let editor = Rc::new(RefCell::new(editor));
        editor.borrow_mut().set_autosave(autosave);
        if let Some(simulator) = simulator {
            editor
                .borrow_mut()
                .open_simulator(simulator)
                .expect("the simulator file opens");
        }
        editor.borrow_mut().recover();
        seed(&mut editor.borrow_mut());
        let (ui, views) =
            open_main(&editor, &settings, divider, lists).expect("a window");
        drawn(ui.window(), WIDE);
        Session { editor, ui, views }
    }

    /// The middle of a row of a selection list, found by the name it
    /// places, the list scrolled until the row is in view.
    ///
    /// # Arguments
    ///
    /// * `list` - The selection list.
    /// * `name` - What the row places: a type, or a compute function.
    ///
    /// # Returns
    ///
    /// The row's middle, in the window.
    ///
    /// # Panics
    ///
    /// If the list has no such row, or it cannot be scrolled into view.
    fn row_in_list(
        &self,
        list: &i_slint_backend_testing::ElementHandle,
        name: &str,
    ) -> LogicalPosition {
        let (top, size) = (list.absolute_position(), list.size());
        // The rows of this list in view, by what each says it places.
        let middle = || {
            list.query_descendants()
                .match_accessible_role(
                    i_slint_backend_testing::AccessibleRole::Button,
                )
                .find_all()
                .iter()
                .find(|row| row.accessible_label().as_deref() == Some(name))
                .map(|row| {
                    let (at, s) = (row.absolute_position(), row.size());
                    LogicalPosition::new(
                        at.x + s.width / 2.0,
                        at.y + s.height / 2.0,
                    )
                })
        };
        // Down the list a little at a time until the row is in view, and
        // well clear of its bottom, so that a marker drawn beside it, and
        // a picture cut off a little above the window's foot, show it.
        for _ in 0..200 {
            match middle() {
                Some(at) if at.y > top.y + size.height - 160.0 => {
                    list.scroll(0.0, -40.0);
                }
                Some(at) if at.y < top.y + 30.0 => list.scroll(0.0, 40.0),
                Some(at) => return at,
                None => list.scroll(0.0, -40.0),
            }
            drawn(self.ui.window(), WIDE);
        }
        panic!("the row for {name} cannot be scrolled into view")
    }

    /// Where a point on the sheet is in the main window.
    ///
    /// # Arguments
    ///
    /// * `at` - The point, in the sheet's pixels.
    ///
    /// # Returns
    ///
    /// The point in the window.
    fn on_sheet(&self, at: (f32, f32)) -> LogicalPosition {
        let (x, y) = at;
        let canvas =
            i_slint_backend_testing::ElementHandle::find_by_element_id(
                &self.ui,
                "Surface::canvas",
            )
            .next()
            .expect("the window has a canvas");
        let origin = canvas.absolute_position();
        LogicalPosition::new(origin.x + x, origin.y + y)
    }

    /// The middle of a node, in the window.
    ///
    /// # Arguments
    ///
    /// * `name` - The node.
    ///
    /// # Returns
    ///
    /// Where a press on it goes.
    fn centre(&self, name: &str) -> LogicalPosition {
        let node = self
            .ui
            .get_nodes()
            .iter()
            .find(|node| node.name == name)
            .unwrap_or_else(|| panic!("{name} is drawn"));
        self.on_sheet((node.x + node.width / 2.0, node.y + node.height / 2.0))
    }

    /// The middle of one of a node's terminals, in the window.
    ///
    /// # Arguments
    ///
    /// * `name`     - The node.
    /// * `terminal` - The terminal, such as `world-in`.
    ///
    /// # Returns
    ///
    /// Where a press on it goes.
    fn terminal(&self, name: &str, terminal: &str) -> LogicalPosition {
        let node = self
            .editor
            .borrow()
            .document()
            .node(name)
            .expect("the node")
            .clone();
        let (x, y, width, height) =
            style::terminal_box(&node.node_type, node.at, terminal)
                .expect("a terminal");
        self.on_sheet((x + width / 2.0, y + height / 2.0))
    }

    /// The middle of a named element of the main window.
    ///
    /// # Arguments
    ///
    /// * `id` - The element's id, such as `Surface::errors-button`.
    ///
    /// # Returns
    ///
    /// Where a press on it goes.
    fn element(&self, id: &str) -> LogicalPosition {
        let found = i_slint_backend_testing::ElementHandle::find_by_element_id(
            &self.ui, id,
        )
        .next()
        .unwrap_or_else(|| panic!("the window has {id}"));
        let (at, size) = (found.absolute_position(), found.size());
        LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    /// A click in the main window.
    ///
    /// # Arguments
    ///
    /// * `at`     - Where.
    /// * `button` - With which button.
    fn click(&self, at: LogicalPosition, button: PointerEventButton) {
        let window = self.ui.window();
        window.dispatch_event(PointerMoved { position: at });
        window.dispatch_event(WindowEvent::PointerPressed {
            position: at,
            button,
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: at,
            button,
        });
        slint::platform::update_timers_and_animations();
    }

    /// A key pressed and let go in the main window.
    ///
    /// # Arguments
    ///
    /// * `key` - The key.
    fn key(&self, key: Key) {
        let text: slint::SharedString = key.into();
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }

    /// A node's own window, opened as its menu's Edit opens it.
    ///
    /// # Arguments
    ///
    /// * `name` - The node.
    ///
    /// # Returns
    ///
    /// The window.
    fn node_window(&self, name: &str) -> NodeWindow {
        self.ui.invoke_node_edit(name.into());
        self.views
            .borrow()
            .attributes
            .get(name)
            .expect("the node's window is open")
            .clone_strong()
    }

    /// Opens the list of concerns, as its button on the bar does.
    ///
    /// # Returns
    ///
    /// The list's window.
    fn concerns_window(&self) -> ConcernsWindow {
        self.ui.invoke_show_concerns();
        self.views
            .borrow()
            .concerns
            .as_ref()
            .expect("the list is open")
            .clone_strong()
    }

    /// Closes every window of the session.
    fn close(&self) {
        for window in self.views.borrow().attributes.values() {
            window.hide().expect("the node's window closes");
        }
        if let Some(alert) = self.views.borrow().alert.as_ref() {
            alert.hide().expect("the alert closes");
        }
        if let Some(concerns) = self.views.borrow().concerns.as_ref() {
            concerns.hide().expect("the list closes");
        }
        self.ui.hide().expect("the window closes");
    }
}

/// How large a node's window is drawn.
const NODE_WINDOW: (u32, u32) = (520, 560);

/// The window, as a configuration opens in it, with its parts numbered.
///
/// # Arguments
///
/// * `out`  - Where the pictures go.
/// * `work` - The scratch directory.
fn the_window(out: &Path, work: &Path) {
    let dir = copy_example(work, "battery");
    let session = Session::open(
        &dir.join("battery.ytcs"),
        Some(&dir.join("battery-sim.yaml")),
        true,
    );
    let at = LogicalPosition::new;
    Shot {
        name: "window",
        window: session.ui.window(),
        size: WIDE,
        part: None,
        markers: vec![
            (at(186.0, 18.0), "1"),
            (at(630.0, 65.0), "2"),
            (at(170.0, 140.0), "3"),
            (at(293.0, 600.0), "4"),
            (at(508.0, 600.0), "5"),
            (at(892.0, 600.0), "6"),
            (at(1253.0, 600.0), "7"),
            (at(390.0, 400.0), "8"),
        ],
    }
    .take(out);
    session.close();
}

/// Placing a node from a list, drawing a line to it, and filling it in in
/// its window.
///
/// # Arguments
///
/// * `out`  - Where the pictures go.
/// * `work` - The scratch directory.
fn placing_and_joining(out: &Path, work: &Path) {
    let dir = copy_example(work, "battery");
    let session = Session::open(
        &dir.join("battery.ytcs"),
        Some(&dir.join("battery-sim.yaml")),
        true,
    );
    let ui = &session.ui;

    // The vehicle list scrolled down to its logs, and log clicked.
    let lists: Vec<_> =
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(
            ui,
            "SelectionPane",
        )
        .collect();
    let log = session.row_in_list(&lists[2], "log");
    session.click(log, Left);
    assert!(
        session.editor.borrow().document().node("log-1").is_some(),
        "a click on log in the vehicle list places log-1; if the list's \
         rows have moved, the place clicked has to move with them"
    );
    let placed = session.centre("log-1");
    // Placed and nothing more is unfinished and not wrong: counted with the
    // concerns, and not on an errors button, which the bar does not have.
    assert_eq!(
        ui.get_error_rows().row_count(),
        0,
        "a node placed is no error"
    );
    assert!(ui.get_concern_count() > 0, "it is a concern");
    Shot {
        name: "place-1",
        window: ui.window(),
        size: WIDE,
        part: Some((0, 40, 980, 560)),
        markers: vec![(LogicalPosition::new(log.x + 60.0, log.y), "1")],
    }
    .take(out);

    // Its input clicked, and the pointer moved off towards bus_volts.
    let input = session.terminal("log-1", "world-in");
    session.click(input, Left);
    let volts = session.centre("bus_volts");
    ui.window().dispatch_event(PointerMoved {
        position: LogicalPosition::new(volts.x + 60.0, volts.y - 10.0),
    });
    // Shorter, so that the box along the bottom of the sheet saying what
    // to click next is near what it is about.
    let short = (1400, 560);
    let story = Some((200, 85, 780, 465));
    Shot {
        name: "place-2",
        window: ui.window(),
        size: short,
        part: story,
        markers: vec![(LogicalPosition::new(input.x, input.y + 26.0), "2")],
    }
    .take(out);

    // bus_volts clicked, which offers what the line can be there.
    session.click(volts, Left);
    assert_eq!(ui.get_join_heading(), "bus_volts");
    Shot {
        name: "place-3",
        window: ui.window(),
        size: short,
        part: story,
        markers: vec![(LogicalPosition::new(volts.x - 92.0, volts.y), "3")],
    }
    .take(out);

    // And the offer chosen.
    let lines = session.editor.borrow().document().links.len();
    let offer = ui.get_join_offers().row_data(0).expect("an offer").said;
    assert_eq!(offer, "New line from world-out");
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(
        ui, &offer,
    )
    .next()
    .expect("the offer is in the menu")
    .invoke_accessible_default_action();
    assert_eq!(session.editor.borrow().document().links.len(), lines + 1);
    assert_eq!(ui.get_error_rows().row_count(), 0, "still no error");
    Shot {
        name: "place-4",
        window: ui.window(),
        size: WIDE,
        part: Some((0, 40, 980, 330)),
        markers: vec![(LogicalPosition::new(placed.x, placed.y + 45.0), "4")],
    }
    .take(out);

    // Its menu, by a right click.
    session.click(placed, Right);
    Shot {
        name: "edit-1",
        window: ui.window(),
        size: WIDE,
        part: Some((560, 85, 640, 200)),
        markers: vec![(LogicalPosition::new(placed.x - 100.0, placed.y), "1")],
    }
    .take(out);
    session.key(Key::Escape);

    // Edit, which opens its window, and a directory typed into it.
    let node = session.node_window("log-1");
    node.invoke_attribute_set("directory".into(), "/tmp/telemetry".into());
    put_node(&node, &session.editor.borrow(), "log-1");
    Shot {
        name: "edit-2",
        window: node.window(),
        size: NODE_WINDOW,
        part: None,
        markers: Vec::new(),
    }
    .take(out);
    session.close();
}

/// A value the vehicle would refuse, typed into a node's window: how it is
/// said, how it is reached from the bar, and Undo taking it back.
///
/// # Arguments
///
/// * `out`  - Where the pictures go.
/// * `work` - The scratch directory.
fn an_error_and_undo(out: &Path, work: &Path) {
    let dir = copy_example(work, "battery");
    let session = Session::open(
        &dir.join("battery.ytcs"),
        Some(&dir.join("battery-sim.yaml")),
        true,
    );
    let ui = &session.ui;

    // A port that cannot be one, typed into the shunt's window.
    let node = session.node_window("shunt");
    node.invoke_attribute_set("address".into(), "127.0.0.1:99999".into());
    node.invoke_closed();
    let alert = session
        .views
        .borrow()
        .alert
        .as_ref()
        .expect("the alert window")
        .clone_strong();
    assert!(alert.window().is_visible(), "the error is said in a window");
    Shot {
        name: "error-1",
        window: alert.window(),
        size: (520, 220),
        part: None,
        markers: Vec::new(),
    }
    .take(out);
    alert.invoke_acknowledged();

    let bar = Some((0, 40, 1000, 260));
    let shunt = session.centre("shunt");
    let errors = session.element("Surface::errors-button");
    Shot {
        name: "error-2",
        window: ui.window(),
        size: WIDE,
        part: bar,
        markers: vec![(LogicalPosition::new(shunt.x + 85.0, shunt.y), "2")],
    }
    .take(out);

    // The errors button's menu.
    session.click(errors, Left);
    Shot {
        name: "error-3",
        window: ui.window(),
        size: WIDE,
        part: Some((0, 40, 1100, 160)),
        markers: vec![(
            LogicalPosition::new(errors.x - 62.0, errors.y + 30.0),
            "3",
        )],
    }
    .take(out);
    session.key(Key::Escape);

    // The shunt's error chosen from it.
    let which = ui
        .get_error_rows()
        .iter()
        .position(|row| row.contains("shunt"))
        .expect("the shunt's error is listed");
    ui.invoke_error_chosen(which as i32);
    let node = session
        .views
        .borrow()
        .attributes
        .get("shunt")
        .map(|node| node.clone_strong());
    let node = node.expect("choosing the error opens the node's window");
    // At the size it opens at, which holds every field whole: its own, and
    // the simulator's under them.
    // The width first: how tall the wrapped sentences are depends on it.
    let width = node.get_wanted_width().ceil() as u32;
    drawn(node.window(), (width, 600));
    let size = (width, node.get_wanted_height().ceil() as u32);
    assert!(size.0 <= 860, "the window fits beside another: {size:?}");
    Shot {
        name: "error-4",
        window: node.window(),
        size,
        part: None,
        markers: Vec::new(),
    }
    .take(out);
    node.invoke_closed();

    // Undo, which takes the port back.
    let undo = Some((0, 40, 1000, 130));
    Shot {
        name: "undo-1",
        window: ui.window(),
        size: WIDE,
        part: undo,
        markers: Vec::new(),
    }
    .take(out);
    ui.invoke_undo_clicked();
    assert!(ui.get_error_rows().row_count() == 0, "Undo puts it right");
    Shot {
        name: "undo-2",
        window: ui.window(),
        size: WIDE,
        part: undo,
        markers: Vec::new(),
    }
    .take(out);
    session.close();
}

/// A configuration that has errors as it is opened.
///
/// # Arguments
///
/// * `out`  - Where the pictures go.
/// * `work` - The scratch directory.
fn opening_with_errors(out: &Path, work: &Path) {
    let dir = copy_example(work, "battery");
    let top = dir.join("battery.ytcs");
    let text = std::fs::read_to_string(&top).expect("the example");
    // The shunt's port, whichever host the example gives it; changed in
    // the other spelling too, so that the two agree and the question asked
    // is about the error, not about the spellings differing.
    let wrong = text.replacen(":5301\"", ":99999\"", 1);
    assert_ne!(text, wrong, "the shunt's port is where it was");
    std::fs::write(&top, wrong).expect("the example is changed");
    let xml = dir.join("battery.xtcs");
    let text = std::fs::read_to_string(&xml).expect("the other spelling");
    let wrong = text.replacen(":5301<", ":99999<", 1);
    assert_ne!(text, wrong, "the shunt's port is where it was, in XML");
    std::fs::write(&xml, wrong).expect("the other spelling is changed");
    let session =
        Session::open(&top, Some(&dir.join("battery-sim.yaml")), true);
    assert!(session.ui.get_problems_up(), "the question is asked");
    Shot {
        name: "open-errors",
        window: session.ui.window(),
        size: WIDE,
        part: Some((250, 200, 900, 400)),
        markers: Vec::new(),
    }
    .take(out);
    session.ui.invoke_problems_ignored();
    session.close();
}

/// The File menu, and leaving with edits the files do not have.
///
/// # Arguments
///
/// * `out`  - Where the pictures go.
/// * `work` - The scratch directory.
fn saving_and_leaving(out: &Path, work: &Path) {
    let dir = copy_example(work, "battery");
    let session = Session::open(
        &dir.join("battery.ytcs"),
        Some(&dir.join("battery-sim.yaml")),
        true,
    );
    let ui = &session.ui;
    session.click(LogicalPosition::new(22.0, 18.0), Left);
    Shot {
        name: "file-menu",
        window: ui.window(),
        size: WIDE,
        part: Some((0, 0, 420, 385)),
        markers: Vec::new(),
    }
    .take(out);
    session.key(Key::Escape);

    // Autosave off, an edit, and Exit.
    ui.invoke_autosave_toggled(false);
    let node = session.node_window("bus_volts");
    node.invoke_comment_set("The power monitor's bus voltage.".into());
    node.invoke_closed();
    assert!(session.editor.borrow().unsaved(), "the edit is not written");
    assert!(ui.get_unsaved(), "and the bar says so");
    Shot {
        name: "not-saved",
        window: ui.window(),
        size: WIDE,
        part: Some((0, 40, 1000, 50)),
        markers: Vec::new(),
    }
    .take(out);
    ui.invoke_exit_requested();
    let leave = session
        .views
        .borrow()
        .leaving
        .as_ref()
        .expect("leaving asks")
        .clone_strong();
    Shot {
        name: "leave",
        window: leave.window(),
        size: (700, 190),
        part: None,
        markers: Vec::new(),
    }
    .take(out);
    leave.hide().expect("the question goes");
    session.close();
}

/// A session that stopped with edits the files did not have, and the next
/// one on the same configuration putting them back.
///
/// # Arguments
///
/// * `out`  - Where the pictures go.
/// * `work` - The scratch directory.
fn recovering(out: &Path, work: &Path) {
    let dir = copy_example(work, "battery");
    let top = dir.join("battery.ytcs");
    let sim = dir.join("battery-sim.yaml");
    {
        // With Autosave off, two edits that reach the history and not the
        // files, and then no tidy exit: the session is dropped, as one
        // that crashed is, and its history kept.
        let session = Session::open(&top, Some(&sim), false);
        let node = session.node_window("bus_volts");
        node.invoke_attribute_set("scale".into(), "0.0011".into());
        node.invoke_attribute_set("offset".into(), "0.05".into());
        node.invoke_closed();
        assert!(session.editor.borrow().unsaved());
        session.close();
    }
    let session = Session::open(&top, Some(&sim), true);
    let said = session
        .editor
        .borrow()
        .said()
        .unwrap_or_default()
        .to_string();
    assert!(
        said.starts_with("2 edits"),
        "the edits are put back: {said}"
    );
    Shot {
        name: "recover",
        window: session.ui.window(),
        size: WIDE,
        part: Some((0, 40, 1400, 50)),
        markers: Vec::new(),
    }
    .take(out);
    session.close();
}

/// Prints the battery example as File > Print does, without a screen,
/// writing the PDF and its picture where `TCS_CFGE_PRINT` names, to be
/// looked at: run by hand, alone,
/// `TCS_CFGE_PRINT=<directory> cargo test -p tcs-cfge printing --
/// --ignored`.
#[test]
#[ignore = "prints an example to be looked at: TCS_CFGE_PRINT=<directory>"]
fn printing() {
    let Ok(out) = std::env::var("TCS_CFGE_PRINT") else {
        return;
    };
    let out = PathBuf::from(out);
    // A second platform in one run cannot be set: run this alone.
    slint::platform::set_platform(Box::new(Headless))
        .expect("no other platform in this run");
    let work = std::env::temp_dir().join("tcs-cfge-printing");
    if tcsos::fs::path_exists(&work) {
        std::fs::remove_dir_all(&work).expect("the last run's files go");
    }
    std::fs::create_dir_all(&work).expect("the scratch directory");
    std::env::set_var("XDG_STATE_HOME", work.join("state"));
    std::env::set_var("HOME", work.join("home"));
    let dir = copy_example(&work, "battery");
    let session = Session::open(
        &dir.join("battery.ytcs"),
        Some(&dir.join("battery-sim.yaml")),
        true,
    );
    let pages =
        print::pages_of(session.editor.borrow().document(), "battery.ytcs");
    let printed = print::made_now(
        &session.ui,
        &pages,
        &|window: &MainWindow, home: &Home| {
            let views = session.views.borrow();
            show_page(
                window,
                &session.editor.borrow(),
                home,
                views.divider.get(),
                views.lists.get(),
            )
        },
        &|_: &MainWindow| {
            session.views.borrow().refresh(&session.editor.borrow());
        },
        &|w: &MainWindow| {
            drawn(w.window(), WIDE);
        },
    )
    .expect("it prints");
    let picture = printed
        .first()
        .expect("there is something to print")
        .picture
        .clone();
    let pdf = print::pdf_of(&printed, "battery.ytcs", None);
    std::fs::create_dir_all(&out).expect("the directory");
    std::fs::write(out.join("battery.pdf"), pdf).expect("the PDF");
    let file = std::fs::File::create(out.join("battery.png")).expect("png");
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        picture.width as u32,
        picture.height as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&picture.rgb))
        .expect("the picture");
    session.close();
    std::fs::remove_dir_all(&work).expect("the scratch directory goes");
}

/// A device's window, opened without a simulator file and then with one:
/// its part's Datasheet button, and the simulator's settings below its own.
/// The thermostat's first zone sensor is a TI TMP117, whose datasheet TCS
/// knows.
///
/// # Arguments
///
/// * `out`  - Where the pictures go.
/// * `work` - The scratch directory.
fn a_devices_window(out: &Path, work: &Path) {
    let dir = copy_example(work, "thermostat");
    copy_example(work, "thermostat-common");
    let top = dir.join("thermostat.ytcs");
    let node = "thermostat-common/temp_1";

    // Without a simulator file, the node's own fields and its datasheet;
    // with one, the simulator's settings for it too, in two columns.
    let sim = dir.join("thermostat-sim.yaml");
    // Each drawn as large as it opens at, the simulator's two columns
    // making the second wider and taller: a picture larger than that
    // would spread what is in it apart.
    let shots = [
        ("device", None, (520, 960)),
        ("device-sim", Some(&*sim), (780, 1420)),
    ];
    for (name, simulator, size) in shots {
        let session = Session::open(&top, simulator, true);
        let window = session.node_window(node);
        Shot {
            name,
            window: window.window(),
            size,
            part: None,
            markers: Vec::new(),
        }
        .take(out);
        session.close();
    }

    // And the pointer resting on a field's name, which shows what the
    // description says of it beside the name.
    let session = Session::open(&top, None, true);
    let window = session.node_window(node);
    drawn(window.window(), (520, 960));
    window.window().dispatch_event(PointerMoved {
        position: LogicalPosition::new(60.0, 386.0),
    });
    Shot {
        name: "field-tip",
        window: window.window(),
        size: (520, 960),
        part: Some((0, 300, 520, 260)),
        markers: Vec::new(),
    }
    .take(out);
    session.close();
}

/// A rectangular wave's window: its settings, the duty factor it states
/// and the pulse duration that follows from it, and its picture.
///
/// # Arguments
///
/// * `out`  - Where the picture goes.
/// * `work` - The scratch directory.
fn a_waves_window(out: &Path, work: &Path) {
    let dir = copy_example(work, "wave");
    let session = Session::open(&dir.join("wave.ytcs"), None, true);
    let window = session.node_window("pattern");
    Shot {
        name: "wave",
        window: window.window(),
        size: (520, 900),
        part: None,
        markers: Vec::new(),
    }
    .take(out);
    session.close();
}

/// A device's window with its part finder open, having searched for the
/// parts the battery example's power monitor could be that measure
/// current: what the manual's part finder section shows.
///
/// # Arguments
///
/// * `out`  - Where the picture goes.
/// * `work` - The scratch directory.
fn finding_a_part(out: &Path, work: &Path) {
    let dir = copy_example(work, "battery");
    let session = Session::open(&dir.join("battery.ytcs"), None, true);
    let window = session.node_window("monitor");
    window.set_finding(true);
    window.set_find_kind("current".into());
    window.invoke_find(
        window.get_find_role(),
        window.get_find_kind(),
        window.get_find_maker(),
        window.get_find_part(),
    );
    Shot {
        name: "part-finder",
        window: window.window(),
        size: (620, 1000),
        part: None,
        markers: Vec::new(),
    }
    .take(out);
    session.close();
}

/// The list of concerns, with terminals nothing is linked to in a
/// subdiagram, and those marked optional below them: the thermostat example
/// with two of its marks taken off.
///
/// # Arguments
///
/// * `out`  - Where the picture goes.
/// * `work` - The scratch directory.
fn the_concerns(out: &Path, work: &Path) {
    let dir = copy_example(work, "thermostat");
    let common = copy_example(work, "thermostat-common");
    let top = dir.join("thermostat.ytcs");
    // Two marks off, so there are terminals to settle as well as those
    // settled.
    for (file, node) in [
        (common.join("thermostat.ytcs"), "temp_2"),
        (common.join("thermostat.ytcs"), "gpio-out-tmass1"),
    ] {
        let text = std::fs::read_to_string(&file).expect("the copy");
        let mut lines: Vec<&str> = text.lines().collect();
        let at = lines
            .iter()
            .position(|line| line.trim_end().ends_with(&format!(": {node}")))
            .expect("the node");
        let mark = lines[at..]
            .iter()
            .position(|line| line.contains("-optional: \"true\""))
            .expect("a mark")
            + at;
        lines.remove(mark);
        std::fs::write(&file, lines.join("\n") + "\n").expect("written");
    }
    let session = Session::open(&top, None, true);

    // The subdiagram's page, its two unmarked terminals drawn yellow.
    session
        .ui
        .invoke_open_subdiagram("thermostat-common".into());
    let page = session
        .views
        .borrow()
        .open
        .get("thermostat-common")
        .expect("the page is open")
        .clone_strong();
    Shot {
        name: "unlinked",
        window: page.window(),
        size: WIDE,
        part: Some((390, 60, 640, 420)),
        markers: Vec::new(),
    }
    .take(out);
    page.hide().expect("the page closes");

    let window = session.concerns_window();
    Shot {
        name: "concerns",
        window: window.window(),
        size: (640, 560),
        part: None,
        markers: Vec::new(),
    }
    .take(out);
    session.close();
}

/// Takes the manual's screenshots, writing `docs/shots/tcs-cfge-*.png`.
#[test]
#[ignore = "takes the manual's screenshots: make screenshots-tcs-cfge"]
fn screenshots() {
    slint::platform::set_platform(Box::new(Headless))
        .expect("no other platform in this run");
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/shots");
    std::fs::create_dir_all(&out).expect("the directory");

    // A name short and the same every run, since the windows show it.
    let work = std::env::temp_dir().join("tcs-cfge-shots");
    if tcsos::fs::path_exists(&work) {
        std::fs::remove_dir_all(&work).expect("the last run's files go");
    }
    std::fs::create_dir_all(&work).expect("the scratch directory");
    std::env::set_var("XDG_STATE_HOME", work.join("state"));
    std::env::set_var("HOME", work.join("home"));

    // Each in a directory of its own, so that one's edits are not the
    // next one's starting point.
    the_window(&out, &work.join("window"));
    placing_and_joining(&out, &work.join("placing"));
    an_error_and_undo(&out, &work.join("error"));
    opening_with_errors(&out, &work.join("opening"));
    saving_and_leaving(&out, &work.join("leaving"));
    a_devices_window(&out, &work.join("device"));
    finding_a_part(&out, &work.join("finding"));
    recovering(&out, &work.join("recovering"));
    the_concerns(&out, &work.join("concerns"));
    a_waves_window(&out, &work.join("wave"));

    std::fs::remove_dir_all(&work).expect("the scratch directory goes");
}
