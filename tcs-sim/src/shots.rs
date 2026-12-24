//! The screenshots of the tcs-sim window that its manual, `docs/tcs-sim.rst`,
//! shows, made on demand and never by an ordinary `cargo test`:
//!
//! ```text
//! cargo test -p tcs-sim --lib -- --ignored --exact shots::screenshots
//! ```
//!
//! which `make screenshots-tcs-sim` runs. Each picture is the program's own
//! window, built by the code `main` builds it with and drawn by Slint's
//! software renderer into memory: no window opens on the desktop, and no
//! device's endpoint is made, so nothing is bound and nothing is sent. Where
//! a device's thread would send a packet, or a heater's would take what the
//! vehicle drove it to, the test does that turn itself, through the same
//! functions the thread calls -- see `SimulatedDevice::take_a_turn` -- and
//! what the panels then show is what the program would show.
//!
//! The content is the thermostat example, `examples/thermostat`, as it is
//! shipped but for a seed for its sensors' noise, so that the readings are
//! the same each time, and for the fault pictures, whose simulator file has
//! the fault added too.
//!
//! Ignored, and run alone: Slint takes one platform per process, and the
//! layout tests in `main` take Slint's testing backend for theirs.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tcsos::sync::{Arc, Mutex};

use i_slint_backend_testing::ElementHandle;
use rand::rngs::StdRng;
use rand::SeedableRng;
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalSize, Model, VecModel};
use tcs_verify::startup::Startup;
use tcsprotocol::node::physical::lander::Resolved;
use tcsprotocol::simulate::Mode;
use tcsprotocol::Timestamp;

use crate::device::{DeviceConfig, SimulatedDevice};
use crate::lander_flight;
use crate::lander_view::{self, Frame};
use crate::{
    device_info_from, grid, handle_transfer_button, load, show_progress,
    update_row, DeviceInfo, LanderScene, MainWindow, RUNNING_STATUS,
};

/// Where the pictures go, from the crate's directory.
const SHOTS: &str = "../docs/shots";

/// The time of day the pictures' simulated run starts at, in seconds since
/// midnight: ten in the morning, so that the times the panels show read as
/// times rather than as a count from nought.
const START_OF_DAY: u64 = 10 * 3600;

/// The scale the whole window is drawn at, which brings the thermostat
/// example's five panels to about 800 pixels across, the width a picture in
/// the manual is held to.
const OVERVIEW_SCALE: f32 = 0.66;

/// Every window the platform has made, in the order made.
type Windows = Rc<RefCell<Vec<Rc<MinimalSoftwareWindow>>>>;

/// A Slint platform whose windows are drawn into memory by the software
/// renderer and never shown, keeping each one it makes so that the test
/// can draw it.
struct Headless {
    /// Every window made, shared with the test, which draws them.
    windows: Windows,
}

impl Platform for Headless {
    /// Makes a window drawn into memory, and keeps it.
    ///
    /// # Returns
    ///
    /// The window.
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        self.windows.borrow_mut().push(window.clone());
        Ok(window)
    }
}

/// A rectangle of the window, in logical pixels.
#[derive(Clone, Copy, Debug)]
struct Area {
    /// Its left edge.
    x: f32,
    /// Its top edge.
    y: f32,
    /// Its width.
    width: f32,
    /// Its height.
    height: f32,
}

impl Area {
    /// The smallest area holding both.
    ///
    /// # Arguments
    ///
    /// * `other` - The other area.
    ///
    /// # Returns
    ///
    /// The area.
    fn and(self, other: Area) -> Area {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Area {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }

    /// The area grown by a margin on every side.
    ///
    /// # Arguments
    ///
    /// * `margin` - How far, in logical pixels.
    ///
    /// # Returns
    ///
    /// The area.
    fn grown(self, margin: f32) -> Area {
        Area {
            x: self.x - margin,
            y: self.y - margin,
            width: self.width + 2.0 * margin,
            height: self.height + 2.0 * margin,
        }
    }
}

/// The tcs-sim window on a device set, as `main` builds it, with the
/// devices made but none of the endpoints they would be reached at.
struct Scene {
    /// The window.
    ui: MainWindow,
    /// What the window is drawn into.
    window: Rc<MinimalSoftwareWindow>,
    /// The size the window opens at, which `main` gives it, in logical
    /// pixels.
    size: LogicalSize,
    /// The panels' rows.
    model: Rc<VecModel<DeviceInfo>>,
    /// The simulated devices, in the panels' order.
    devices: Arc<Mutex<Vec<SimulatedDevice>>>,
    /// The simulated time, in seconds from the start of the run.
    seconds: u64,
    /// Where the faults' chances come from: seeded, so that the pictures
    /// are the same each time they are made.
    rng: StdRng,
}

impl Scene {
    /// Builds the window on a device set, as `main` does, from the
    /// reading of the two files to the panels' callbacks.
    ///
    /// # Arguments
    ///
    /// * `windows`     - The windows the platform has made.
    /// * `device_path` - The tcspecial configuration.
    /// * `sim_path`    - The simulator file.
    ///
    /// # Returns
    ///
    /// The window, every device stopped unless its file says otherwise.
    ///
    /// # Panics
    ///
    /// If the files are refused, which a shipped set is not.
    fn new(windows: &Windows, device_path: &Path, sim_path: &Path) -> Self {
        let mut startup = Startup::default();
        let (dh_configs, _, sims, configs, _) = load(
            &[device_path.to_str().expect("a path")],
            sim_path.to_str().expect("a path"),
            Mode::All,
            &mut startup,
        )
        .unwrap_or_else(|| panic!("refused: {:?}", startup.lines()));

        let made = windows.borrow().len();
        let ui = MainWindow::new().unwrap();
        let window = windows.borrow()[made].clone();
        let model: Rc<VecModel<DeviceInfo>> = Rc::new(VecModel::from(
            dh_configs
                .iter()
                .zip(&sims)
                .enumerate()
                .map(|(row, (dh, sim))| device_info_from(row, dh, sim))
                .collect::<Vec<_>>(),
        ));
        crate::set_panels(&ui, &model, &[String::new()]);
        // After the devices, as main() measures: see grid::Sizes::of.
        let sizes = grid::settle(&ui);
        let shape = grid::grid_shape(&sizes, configs.len());
        let size = grid::window_size(&sizes, &shape, configs.len());
        ui.window().set_size(size);

        // Made and never started: no thread, so no device and no socket.
        let made: Vec<SimulatedDevice> = configs
            .into_iter()
            .map(|config: DeviceConfig| SimulatedDevice::new(config))
            .collect();
        for (row, device) in made.iter().enumerate() {
            if sims.get(row).is_some_and(|sim| sim.enabled) {
                device.send(true);
                update_row(&model, row, |info| {
                    info.status = RUNNING_STATUS.into();
                });
            }
            let driving = device.driving_said().into();
            update_row(&model, row, |info| info.driving = driving);
        }
        let devices = Arc::new(Mutex::new(made));
        handle_transfer_button(&ui, devices.clone(), model.clone());
        ui.show().unwrap();

        Scene {
            ui,
            window,
            size,
            model,
            devices,
            seconds: 0,
            rng: StdRng::seed_from_u64(1),
        }
    }

    /// Which panel shows a device.
    ///
    /// # Arguments
    ///
    /// * `name` - The device.
    ///
    /// # Returns
    ///
    /// Its row.
    fn row(&self, name: &str) -> usize {
        self.model
            .iter()
            .position(|info| info.name == name)
            .unwrap_or_else(|| panic!("no panel for {name}"))
    }

    /// Where a device's panel is.
    ///
    /// # Arguments
    ///
    /// * `name` - The device.
    ///
    /// # Returns
    ///
    /// Its panel's area.
    fn panel(&self, name: &str) -> Area {
        use tcsprotocol::graph::role::Role;
        // Headed with what the device is, which may be any of the three.
        let heading = format!("{name} (id {})", self.row(name));
        let label = [Role::Sensor, Role::Actuator, Role::SensorActuator]
            .iter()
            .find_map(|role| {
                let said = format!("{} {heading}", role.heading());
                let found =
                    ElementHandle::find_by_accessible_label(&self.ui, &said)
                        .next();
                found
            })
            .unwrap_or_else(|| panic!("no heading for {heading}"));
        // The heading sits inside the panel's padding, which is 4 pixels.
        let at = label.absolute_position();
        Area {
            x: at.x - 4.0,
            y: at.y - 4.0,
            width: self.ui.get_panel_width(),
            height: self.ui.get_panel_height(),
        }
    }

    /// Finds an element by its accessible label inside a device's panel.
    ///
    /// # Arguments
    ///
    /// * `name`  - The device.
    /// * `label` - The element's label: a button's text.
    ///
    /// # Returns
    ///
    /// The element.
    fn in_panel(&self, name: &str, label: &str) -> ElementHandle {
        let panel = self.panel(name);
        ElementHandle::find_by_accessible_label(&self.ui, label)
            .find(|e| {
                let at = e.absolute_position();
                at.x >= panel.x
                    && at.x < panel.x + panel.width
                    && at.y >= panel.y
                    && at.y < panel.y + panel.height
            })
            .unwrap_or_else(|| panic!("no {label} in {name}'s panel"))
    }

    /// Presses a button in a device's panel, as a click on it does.
    ///
    /// # Arguments
    ///
    /// * `name`  - The device.
    /// * `label` - The button's text.
    fn press(&self, name: &str, label: &str) {
        self.in_panel(name, label)
            .invoke_accessible_default_action();
    }

    /// Turns the mouse wheel over an element of a popup a device's panel
    /// has open, as a scroll does.
    ///
    /// # Arguments
    ///
    /// * `name`   - The device whose panel has the popup open.
    /// * `id`     - The element, by its id as the testing backend names
    ///              it: `DevicePanel::parameters-scroll`.
    /// * `pixels` - How far, in logical pixels; less than nought scrolls
    ///              towards the foot.
    fn wheel(&self, name: &str, id: &str, pixels: f32) {
        let over = ElementHandle::find_by_element_id(&self.ui, id)
            .next()
            .unwrap_or_else(|| panic!("no {id}"));
        // The backend places an element of a popup from the popup's corner
        // rather than the window's, and the popups hang 4 pixels in from
        // the panel's.
        let panel = self.panel(name);
        let at = over.absolute_position();
        let size = over.size();
        self.window.dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(
                panel.x + 4.0 + at.x + size.width / 2.0,
                panel.y + 4.0 + at.y + size.height / 2.0,
            ),
            delta_x: 0.0,
            delta_y: pixels,
        });
    }

    /// Lets simulated seconds pass: each second, every device that sends
    /// takes its turn, as its thread would once a packet interval -- every
    /// device of these examples has an interval of a second -- and the
    /// window looks, as its timer does.
    ///
    /// # Arguments
    ///
    /// * `seconds` - How many.
    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.seconds += 1;
            let at = Timestamp {
                micros: (START_OF_DAY + self.seconds) * 1_000_000,
            };
            for device in self.devices.lock().unwrap().iter() {
                device.take_a_turn(at, &mut self.rng);
            }
        }
        show_progress(&self.devices, &self.model);
    }

    /// Has the vehicle drive a device's lines, as its datagram does.
    ///
    /// # Arguments
    ///
    /// * `name`  - The device.
    /// * `lines` - What the lines are driven to: 1 for a heater's on.
    fn drive(&self, name: &str, lines: u64) {
        let row = self.row(name);
        self.devices.lock().unwrap()[row].take_a_drive(lines);
        show_progress(&self.devices, &self.model);
    }

    /// Draws the window and writes part of it as a PNG.
    ///
    /// # Arguments
    ///
    /// * `file`  - The picture's name, in `SHOTS`.
    /// * `area`  - The part of the window, in logical pixels; `None` for
    ///             all of it.
    /// * `scale` - How many pixels of the picture to a logical pixel.
    fn shoot(&self, file: &str, area: Option<Area>, scale: f32) {
        shoot(&self.window, self.size, file, area, scale);
    }
}

/// Draws a window into memory, as it stands.
///
/// # Arguments
///
/// * `window` - The window, at the size and scale it is to be drawn at.
///
/// # Returns
///
/// Its pixels, row by row, and how many there are across and down.
fn rendered(
    window: &MinimalSoftwareWindow,
) -> (Vec<PremultipliedRgbaColor>, usize, usize) {
    slint::platform::update_timers_and_animations();
    window.request_redraw();

    let size = window.size();
    let (width, height) = (size.width as usize, size.height as usize);
    let mut pixels = vec![PremultipliedRgbaColor::default(); width * height];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    });
    (pixels, width, height)
}

/// Draws a window and writes part of it as a PNG.
///
/// # Arguments
///
/// * `window`  - What the window is drawn into.
/// * `logical` - The window's size, in logical pixels.
/// * `file`    - The picture's name, in `SHOTS`.
/// * `area`    - The part of the window, in logical pixels; `None` for all
///               of it.
/// * `scale`   - How many pixels of the picture to a logical pixel.
fn shoot(
    window: &MinimalSoftwareWindow,
    logical: LogicalSize,
    file: &str,
    area: Option<Area>,
    scale: f32,
) {
    window.dispatch_event(WindowEvent::ScaleFactorChanged {
        scale_factor: scale,
    });
    window.set_size(slint::WindowSize::Logical(LogicalSize::new(
        logical.width,
        logical.height,
    )));
    let (pixels, width, height) = rendered(window);

    let area = area.unwrap_or(Area {
        x: 0.0,
        y: 0.0,
        width: logical.width,
        height: logical.height,
    });
    let x0 = ((area.x * scale).round().max(0.0) as usize).min(width);
    let y0 = ((area.y * scale).round().max(0.0) as usize).min(height);
    let x1 = (((area.x + area.width) * scale).round() as usize).min(width);
    let y1 = (((area.y + area.height) * scale).round() as usize).min(height);
    let mut rgb = Vec::with_capacity((x1 - x0) * (y1 - y0) * 3);
    for row in pixels[y0 * width..y1 * width].chunks(width) {
        for p in &row[x0..x1] {
            // Over white, which is what the window's background is.
            let over = 255 - p.alpha;
            rgb.extend([p.red + over, p.green + over, p.blue + over]);
        }
    }

    let path = shots_dir().join(file);
    let out = tcsos::fs::File::create(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(out),
        (x1 - x0) as u32,
        (y1 - y0) as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&rgb).unwrap();
    eprintln!("wrote {}", path.display());
}

/// The directory the pictures go in, made if it is not there.
///
/// # Returns
///
/// Its path.
fn shots_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(SHOTS);
    tcsos::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Makes every picture of the tcs-sim window the manual shows.
#[test]
#[ignore = "makes the manual's screenshots: make screenshots-tcs-sim"]
fn screenshots() {
    // Slint keeps the platform, so the test keeps what it draws from.
    let windows = Windows::default();
    slint::platform::set_platform(Box::new(Headless {
        windows: windows.clone(),
    }))
    .expect("run this test alone: make screenshots-tcs-sim");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let device_path = root.join("examples/thermostat/thermostat.ytcs");
    let shipped = tcsos::fs::read_to_string(
        root.join("examples/thermostat/thermostat-sim.yaml"),
    )
    .unwrap();
    // The shipped simulator file with a seed for the sensors' noise, so that
    // the readings are the same each time the pictures are made.
    let dir = tempfile::tempdir().unwrap();
    let section = "tcs-sim:\n";
    assert!(shipped.contains(section), "no tcs-sim section in {shipped}");
    let seeded = shipped.replace(section, &format!("{section}  seed: 1\n"));
    let sim_path = dir.path().join("thermostat-sim.yaml");
    tcsos::fs::write(&sim_path, &seeded).unwrap();

    // Starting: the window as it opens, a sensor enabled and sending, and a
    // heater that the vehicle switches on while it is disabled.
    let mut scene = Scene::new(&windows, &device_path, &sim_path);
    scene.shoot("tcs-sim-open.png", None, OVERVIEW_SCALE);

    let sensor = scene.panel("temp_1").grown(1.0);
    scene.press("temp_1", "Enable");
    scene.shoot("tcs-sim-enable-2.png", Some(sensor), 1.0);
    scene.pass(3);
    scene.shoot("tcs-sim-enable-3.png", Some(sensor), 1.0);

    let heater = scene.panel("gpio-out-tmass1").grown(1.0);
    scene.shoot("tcs-sim-heater-1.png", Some(heater), 1.0);
    // Switched on while disabled, the panel is unchanged, so that is not
    // drawn again.
    scene.drive("gpio-out-tmass1", 1);
    scene.press("gpio-out-tmass1", "Enable");
    scene.shoot("tcs-sim-heater-2.png", Some(heater), 1.0);
    scene.drive("gpio-out-tmass1", 0);
    scene.shoot("tcs-sim-heater-3.png", Some(heater), 1.0);

    drop(scene);

    // A fault: the same set, with temp_3 told to go quiet after three
    // packets, and what that looks like.
    let faulty = dir.path().join("faulty-sim.yaml");
    // Under its type, its maker and its part.
    let entry = "              - device: temp_3\n";
    assert!(seeded.contains(entry), "temp_3 has moved in {seeded}");
    tcsos::fs::write(
        &faulty,
        seeded.replace(
            entry,
            &format!("{entry}                silent_after: 3\n"),
        ),
    )
    .unwrap();
    let mut scene = Scene::new(&windows, &device_path, &faulty);
    // Beside temp_2, which has no fault, to show the time going on.
    let pair = scene.panel("temp_2").and(scene.panel("temp_3")).grown(1.0);
    scene.press("temp_2", "Enable");
    scene.press("temp_3", "Enable");
    scene.pass(3);
    scene.shoot("tcs-sim-fault-1.png", Some(pair), 1.0);
    scene.pass(7);
    scene.shoot("tcs-sim-fault-2.png", Some(pair), 1.0);

    // Where the fault is said: temp_3's Configuration, scrolled to its
    // foot. The popup hangs a little below the panel, so the picture is
    // taken a little deeper than the panel is.
    let panel = scene.panel("temp_3");
    let popup = Area {
        height: panel.height + 40.0,
        ..panel
    };
    scene.press("temp_3", "Configuration");
    scene.wheel("temp_3", "DevicePanel::parameters-scroll", -2000.0);
    scene.shoot("tcs-sim-fault-3.png", Some(popup.grown(1.0)), 1.0);
}

/// tcs-sim's window with nothing but the lander's pane in it, as a lander
/// example's run shows it, drawn into memory.
struct Pane {
    /// The window.
    ui: MainWindow,
    /// What the window is drawn into.
    window: Rc<MinimalSoftwareWindow>,
    /// The window's size, in logical pixels.
    size: LogicalSize,
    /// The pane's part of the window.
    area: Area,
}

impl Pane {
    /// Builds the window, with room for the pane as `main` makes it, and
    /// the landscape drawn.
    ///
    /// # Arguments
    ///
    /// * `windows` - The windows the platform has made.
    /// * `f`       - The lander's figures.
    ///
    /// # Returns
    ///
    /// The window.
    fn new(windows: &Windows, f: &Resolved) -> Pane {
        let made = windows.borrow().len();
        let ui = MainWindow::new().unwrap();
        let window = windows.borrow()[made].clone();
        lander_view::make_room(&ui);
        lander_view::draw_landscape(&ui.global::<LanderScene>(), f);
        // As tall again as the landscape is at its least, which brings it to
        // the width it prefers, 600 pixels.
        let size = LogicalSize::new(
            ui.get_lander_width() + 16.0,
            ui.get_least_height() + 180.0,
        );
        ui.window().set_size(size);
        ui.show().unwrap();
        let area = Area {
            x: 0.0,
            y: 0.0,
            width: size.width,
            height: size.height,
        };
        Pane {
            ui,
            window,
            size,
            area,
        }
    }

    /// Shows a frame, and whether Autoland flies.
    ///
    /// # Arguments
    ///
    /// * `frame`    - What the window shows.
    /// * `autoland` - Whether Autoland flies the lander.
    /// * `axes`     - Where the joystick is held, X and Y, from -1 to 1.
    fn show(&self, frame: &Frame, autoland: bool, axes: (f64, f64)) {
        let pane = self.ui.global::<LanderScene>();
        pane.set_autoland(autoland);
        pane.set_dot_x(lander_view::dot_of(axes.0));
        pane.set_dot_y(lander_view::dot_of(-axes.1));
        lander_view::set_frame(&pane, frame);
    }

    /// Takes hold of the joystick, as a hand pressing on its square does,
    /// so that its lines show where it is held.
    fn hold_stick(&self) {
        let pane = self.ui.global::<LanderScene>();
        // The square's middle, half the joystick's width in from its left
        // and as far down from its top.
        let reach = pane.get_stick_width() / 2.0;
        let at = slint::LogicalPosition::new(
            pane.get_stick_left() + reach,
            pane.get_stick_top() + reach,
        );
        self.window.dispatch_event(WindowEvent::PointerPressed {
            position: at,
            button: slint::platform::PointerEventButton::Left,
        });
    }

    /// Lets go of the joystick, as a hand does.
    fn let_go(&self) {
        self.window.dispatch_event(WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(0.0, 0.0),
            button: slint::platform::PointerEventButton::Left,
        });
    }

    /// Shows a landing's rating, whole, as the window does on a landing.
    ///
    /// # Arguments
    ///
    /// * `rating` - What it says.
    fn rating(&self, rating: &str) {
        let pane = self.ui.global::<LanderScene>();
        pane.set_rating(rating.into());
        pane.set_rating_shown(1.0);
    }

    /// Draws the pane and writes it as a PNG.
    ///
    /// # Arguments
    ///
    /// * `file` - The picture's name, in `SHOTS`.
    fn shoot(&self, file: &str) {
        shoot(&self.window, self.size, file, Some(self.area), 1.0);
    }
}

/// Makes every picture of the lander's pane the lander design shows, from
/// the lander example as it is shipped, flown against its own physical model.
#[test]
#[ignore = "makes the lander's screenshots: make screenshots-lander"]
fn lander_screenshots() {
    let windows = Windows::default();
    slint::platform::set_platform(Box::new(Headless {
        windows: windows.clone(),
    }))
    .expect("run this test alone: make screenshots-lander");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let f = lander_flight::figures(
        &root.join("examples/lander-common/lander-sim.yaml"),
    );
    let pane = Pane::new(&windows, &f);

    let (frame, axes) = lander_flight::flying(&f);
    pane.hold_stick();
    pane.show(&frame, false, axes);
    pane.shoot("lander-flying.png");
    pane.let_go();

    pane.show(&lander_flight::crashed(&f), false, (0.0, 0.0));
    pane.shoot("lander-crashed.png");

    let (frame, rating) = lander_flight::landed(&f);
    pane.show(&frame, false, (0.0, 0.0));
    pane.rating(&rating);
    pane.shoot("lander-landed.png");
}

/// Makes the pictures of Xmas Lander's sleigh the lander design shows,
/// flying with its sparkles, crashed among its presents, flying under a
/// red-nosed reindeer, and landed on the chimney its pad is the top of,
/// its sack emptier for the fuel it burned, from its
/// simulator file as it is shipped, flown as the lander's pictures are.
#[test]
#[ignore = "makes Xmas Lander's screenshots: make screenshots-lander"]
fn xmas_lander_screenshots() {
    let windows = Windows::default();
    slint::platform::set_platform(Box::new(Headless {
        windows: windows.clone(),
    }))
    .expect("run this test alone: make screenshots-lander");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let f = lander_flight::figures(
        &root.join("examples/xmas-lander/xmas-lander-sim.yaml"),
    );
    let pane = Pane::new(&windows, &f);

    let (frame, axes) =
        lander_flight::flying_eased(&f, lander_flight::XMAS_EASED);
    pane.hold_stick();
    pane.show(&frame, false, axes);
    pane.shoot("xmas-lander-flying.png");
    pane.let_go();

    // Four seconds on, the fireball faded to a fifth, so that the
    // presents show through it.
    pane.show(&lander_flight::crashed_for(&f, 4.0), false, (0.0, 0.0));
    pane.shoot("xmas-lander-crashed.png");

    // The first red-nosed reindeer, when it is a third of the way across,
    // over the sleigh flying as above.
    let (mut frame, axes) =
        lander_flight::flying_eased(&f, lander_flight::XMAS_EASED);
    let third = |now: f64| {
        crate::sleigh_view::reindeer_at(&f, now).is_some_and(|r| {
            let across = if r.leftward {
                f.width - r.place.0
            } else {
                r.place.0
            };
            r.red_nose && across >= f.width / 3.0
        })
    };
    let now = (0..)
        .map(|tenth| tenth as f64 / 10.0)
        .find(|&now| third(now))
        .expect("a red-nosed reindeer in every seven periods");
    lander_view::set_reindeer(&mut frame, &f, now);
    pane.hold_stick();
    pane.show(&frame, false, axes);
    pane.shoot("xmas-lander-reindeer.png");
    pane.let_go();

    let (frame, rating) = lander_flight::landed(&f);
    pane.show(&frame, false, (0.0, 0.0));
    pane.rating(&rating);
    pane.shoot("xmas-lander-landed.png");
}

/// Makes the pictures of the Controls and displays pane the manual shows,
/// one for each kind: one example of each, but for the bar graph, which
/// shows one in range each way it may lie, and one past its max.
#[test]
#[ignore = "makes the controls' screenshot: make screenshots-tcs-sim"]
fn controls_screenshots() {
    use tcsprotocol::link_type::Basic;

    let windows = Windows::default();
    slint::platform::set_platform(Box::new(Headless {
        windows: windows.clone(),
    }))
    .expect("run this test alone: make screenshots-tcs-sim");

    // The pane alone, as tall as what it shows: see ControlsProbe in
    // ui/main.slint.
    let made = windows.borrow().len();
    let probe = crate::ControlsProbe::new().unwrap();
    let window = windows.borrow()[made].clone();
    let row =
        |kind: &str, name: &str, position: i32, out: &str| crate::ControlView {
            kind: kind.into(),
            name: name.into(),
            position,
            out: out.into(),
            ..Default::default()
        };
    let positions = |names: &[&str]| {
        let names: Vec<slint::SharedString> =
            names.iter().map(|n| (*n).into()).collect();
        slint::ModelRc::new(VecModel::from(names))
    };
    // A slider or a bar graph, its scale labelled as the pane labels it,
    // as long as the pane makes it.
    let pane = probe.global::<crate::ControlsScene>();
    let scaled = |base: crate::ControlView,
                  basic: Basic,
                  (low, high): (f64, f64),
                  vertical: bool,
                  value: f64| {
        let span = crate::scale::Span {
            basic,
            low,
            high,
            length: if vertical {
                pane.get_track_height()
            } else {
                pane.get_track_length()
            },
            margin: pane.get_track_margin(),
            breadth: pane.get_label_breadth(),
            vertical,
            type_size: pane.get_type_size(),
        };
        let marks: Vec<crate::ScaleMark> = crate::scale::marks(&span)
            .into_iter()
            .map(|m| crate::ScaleMark {
                text: m.text.into(),
                at: m.at,
            })
            .collect();
        crate::ControlView {
            value_type: basic.name().into(),
            fraction: ((value - low) / (high - low)) as f32,
            marks: slint::ModelRc::new(VecModel::from(marks)),
            vertical,
            ..base
        }
    };
    // An indicator light, its colours and labels lit and unlit.
    let light = |base: crate::ControlView, [on, lit, unlit]: [&str; 3]| {
        crate::ControlView {
            light: crate::LightLook {
                on_colour: on.into(),
                on_label: lit.into(),
                off_label: unlit.into(),
                show_labels: true,
            },
            ..base
        }
    };
    // One example of each, but for the bar graph, which shows one in range
    // each way it may lie, and one past its max.
    let rows = [
        row("toggle_switch", "heater_enable", 1, "true"),
        crate::ControlView {
            positions: positions(&[
                "idle", "low", "medium", "high", "max", "boost",
            ]),
            ..row("selector_switch", "fan_speed", 4, "")
        },
        crate::ControlView {
            value_type: "u16".into(),
            ..row("constant", "gain", 0, "1250")
        },
        scaled(
            row("slider", "level", 0, "42"),
            Basic::U8,
            (0.0, 83.0),
            false,
            42.0,
        ),
        light(
            row("indicator_light", "pump", 0, "true"),
            ["green", "RUNNING", "STOPPED"],
        ),
        scaled(
            row("bar_graph", "tank_level", 0, "31"),
            Basic::F32,
            (0.0, 50.0),
            false,
            31.0,
        ),
        scaled(
            row("bar_graph", "fan_load", 0, "130"),
            Basic::U8,
            (0.0, 100.0),
            false,
            130.0,
        ),
        scaled(
            row("bar_graph", "pressure", 0, "70.5"),
            Basic::F32,
            (0.0, 83.0),
            true,
            70.5,
        ),
    ];

    // Each kind in a picture of its own, the pane as tall as its examples
    // and drawn at twice the scale, so that its small print reads.
    for kind in [
        "toggle_switch",
        "selector_switch",
        "constant",
        "slider",
        "indicator_light",
        "bar_graph",
    ] {
        let file = format!("tcs-sim-controls-{}.png", kind.replace('_', "-"));
        let some: Vec<crate::ControlView> =
            rows.iter().filter(|v| v.kind == kind).cloned().collect();
        probe.global::<crate::ControlsScene>().set_controls(
            std::rc::Rc::new(VecModel::from(some.clone())).into(),
        );
        // Drawn once, in a window tall enough for any of them, so that the
        // pane has made a view of each before it is measured.
        shoot(&window, LogicalSize::new(160.0, 1200.0), &file, None, 1.0);
        let width = crate::controls_view::widest(|_| some.clone());
        probe.set_pane_width(width);
        let size = LogicalSize::new(width, probe.get_pane_height());
        probe.window().set_size(size);
        probe.show().unwrap();
        shoot(&window, size, &file, None, 2.0);
    }
}

/// The words on a toggle switch's plate and a constant's are black in high
/// contrast, which holds every word to 7 to 1, and the grey of an engraving
/// in the other themes: the plates are the same in every theme, so nothing
/// else darkens what is written on them.
#[test]
fn a_plates_words_are_black_in_high_contrast() {
    use crate::Theme;

    let windows = Windows::default();
    slint::platform::set_platform(Box::new(Headless {
        windows: windows.clone(),
    }))
    .expect("no other platform on this thread");

    for theme in [Theme::HighContrast, Theme::Light, Theme::Dark] {
        for kind in ["toggle_switch", "constant"] {
            let made = windows.borrow().len();
            let probe = crate::ControlsProbe::new().unwrap();
            let window = windows.borrow()[made].clone();
            probe.global::<crate::Colors>().set_theme(theme);
            probe.global::<crate::ControlsScene>().set_controls(
                Rc::new(VecModel::from(vec![crate::ControlView {
                    kind: kind.into(),
                    name: "gain".into(),
                    value_type: "u16".into(),
                    out: "1250".into(),
                    ..Default::default()
                }]))
                .into(),
            );
            // Large, so that a letter's strokes are whole pixels.
            window.dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: 4.0,
            });
            window.set_size(slint::WindowSize::Logical(LogicalSize::new(
                160.0, 160.0,
            )));
            probe.show().unwrap();
            // Once for the pane to make its rows, and once as they stand.
            rendered(&window);
            let (pixels, width, _) = rendered(&window);

            // The plate, by its colour, and the black on it.
            let places = |red, green, blue| {
                pixels
                    .iter()
                    .enumerate()
                    .filter(move |(_, p)| {
                        (p.red, p.green, p.blue) == (red, green, blue)
                    })
                    .map(move |(at, _)| (at % width, at / width))
            };
            let plate = || places(0xe5, 0xe7, 0xeb);
            let left = plate().map(|p| p.0).min().expect("a plate");
            let right = plate().map(|p| p.0).max().expect("a plate");
            let top = plate().map(|p| p.1).min().expect("a plate");
            let bottom = plate().map(|p| p.1).max().expect("a plate");
            let black: Vec<(usize, usize)> = places(0, 0, 0)
                .filter(|p| (left..=right).contains(&p.0))
                .filter(|p| (top..=bottom).contains(&p.1))
                .collect();

            let wanted = theme == Theme::HighContrast;
            assert_eq!(!black.is_empty(), wanted, "{theme:?}: a {kind}");
            if wanted && kind == "toggle_switch" {
                let middle = (top + bottom) / 2;
                assert!(black.iter().any(|p| p.1 < middle), "ON is not black");
                assert!(black.iter().any(|p| p.1 > middle), "OFF is not black");
            }
        }
    }
}
