//! The lander's pane: what tcs-sim shows of a world that has a lander, at
//! the left of its window.
//!
//! The landscape and the lander flying over it, drawn to scale, positive X
//! to the right and positive Y up; what it is doing, in words, with a
//! smiling face drawn over it on a landing; the fuel left; its X and Y
//! position and velocity; and the joystick it is flown with.
//!
//! The pictures are path commands in the world's own metres, Y counted down
//! from the top as a picture's is, which the window scales to its size: see
//! `ui/lander.slint`. They are drawn here, from the lander's figures, and the
//! window is brought up to the world every `REFRESH`.
//!
//! The window watches the world without starting it. The world's clock
//! starts at the first question a simulated device asks, so that a lander
//! does not fall before its vehicle is there to fly it; a window that asked
//! would start it as soon as it opened. So it reads the world as it stands
//! until then, and the joystick drives it the same way: see
//! `World::glance_component` and `World::drive_by_hand`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tcsos::sync::Arc;
use tcsos::time::{Duration, Instant};

use slint::ComponentHandle;
use tcsprotocol::node::physical::lander::{Appearance, Point, Resolved};
use tcsprotocol::node::physical::{Place, Resolution};
use tcsprotocol::sim_config::SimConfigFile;

use crate::device::DeviceConfig;
use crate::landing_rating as rating;
use crate::node::physical::lander::throttles;
use crate::node::physical::sky::{ground_at, stars};
use crate::node::physical::world::World;
use crate::sleigh_view::{self, Stream};
use crate::sound;
use crate::{LanderProbe, LanderScene, MainWindow};

/// The lander's terminals' places, in
/// `tcsprotocol::node::physical::lander::TERMINALS`'s order: its throttles,
/// inputs, and its outputs.
pub const THROTTLE_X: usize = 0;
pub const THROTTLE_Y: usize = 1;
pub const X: usize = 2;
pub const Y: usize = 3;
pub const VELOCITY_X: usize = 4;
pub const VELOCITY_Y: usize = 5;
pub const FUEL: usize = 6;
pub const LANDED: usize = 7;
pub const CRASHED: usize = 8;
pub const ACCELERATION_X: usize = 9;
pub const ACCELERATION_Y: usize = 10;
/// The rating the lander is given, whether Autoland helped, and the count
/// that takes them into its ratings: see
/// `tcsprotocol::node::physical::lander`'s "Ratings".
const RATING: usize = 14;
const RATING_AUTOLAND: usize = 15;
const RATED: usize = 16;
/// Whether its white strobes are lit: the vehicle's, which it flashes. See
/// `tcsprotocol::node::physical::lander`'s "Lights".
pub const LIGHTS: usize = 18;

/// The joystick's inputs' places, in
/// `tcsprotocol::node::physical::joystick_3_4::TERMINALS`'s order.
const SET_X: usize = 0;
const SET_Y: usize = 1;

/// The joystick's square's side, which is as thick as each of its
/// rectangles, and how far each rectangle reaches beyond the square, in
/// logical pixels: `ui/lander.slint`'s `Joystick34`.
const SQUARE: f32 = 9.45;
const ARM: f32 = 105.0;

/// What the pane says of a crashed lander.
pub const CRASHED_SAID: &str = "On the Moon, no one can hear you CRASH!";

/// What the pane says of a lander standing on the pad.
const LANDED_SAID: &str = "Landed";

/// What the pane says of a sleigh standing on the pad, the top of a
/// chimney, and of a crashed one: Santa's words, and Christmas Eve's.
pub const SLEIGH_LANDED_SAID: &str = "Ho ho ho! Landed";
pub const SLEIGH_CRASHED_SAID: &str =
    "On Christmas Eve, everyone can hear you CRASH!";

/// What the pane says the lander is doing while it flies.
const FLYING: &str = "Flying";

/// What the pane says while the autopilot flies it.
const FLYING_AUTOLAND: &str = "Flying - autoland engaged";

/// What the pane says at its top: what the lander is doing, and, while it
/// flies with the autopilot flying it, that autoland is engaged.
///
/// # Arguments
///
/// * `state`    - What it is doing, as the tests' `painted` says it.
/// * `autoland` - Whether the autopilot is flying it.
///
/// # Returns
///
/// The words.
fn said(state: &'static str, autoland: bool) -> &'static str {
    if autoland && state == FLYING {
        FLYING_AUTOLAND
    } else {
        state
    }
}

/// How often the window is brought up to the world.
const REFRESH: Duration = Duration::from_millis(16);

/// How wide the landscape is drawn, in logical pixels: `ui/lander.slint`'s
/// scene, which a star's size in pixels is turned into metres by.
const SCENE_WIDTH: f64 = tcsprotocol::node::physical::lander::SKY_WIDTH;

/// The world's lander, and the joystick it is flown with if there is one.
pub struct Scene {
    /// The world.
    world: Arc<World>,
    /// The lander's place among the world's components.
    lander: usize,
    /// What the model says of it.
    figures: Resolved,
    /// The joystick's place among the world's components.
    joystick_3_4: Option<usize>,
    /// What the window last saw of the lander, and its explosion while it
    /// has crashed: see [`Watch`].
    watch: RefCell<Watch>,
}

/// Finds the world's lander, if it has one.
///
/// # Arguments
///
/// * `sim_file` - The simulator file, whose model the world was made from.
/// * `configs`  - The simulated devices, one of which at least is joined to
///                the world, which is how the world is reached.
///
/// # Returns
///
/// The scene, or `None` where there is no model, it has no lander, or no
/// device is joined to it.
pub fn scene(
    sim_file: &SimConfigFile,
    configs: &[DeviceConfig],
) -> Option<Scene> {
    let model = sim_file.physical().ok().flatten()?;
    let world = configs
        .iter()
        .find_map(|config| config.attachment.as_ref())?
        .world()
        .clone();
    // The world's components are the model's, in the model's order.
    let (lander, figures) =
        model.components.iter().enumerate().find_map(|(n, c)| {
            match &c.what {
                Resolution::Lander(figures) => Some((n, figures.clone())),
                _ => None,
            }
        })?;
    let joystick_3_4 = model
        .components
        .iter()
        .position(|c| matches!(c.what, Resolution::Joystick34));
    Some(Scene {
        world,
        lander,
        figures,
        joystick_3_4,
        watch: RefCell::default(),
    })
}

/// A point of the world as a point of the picture: X as it is, Y counted
/// down from the top.
///
/// # Arguments
///
/// * `f`     - The lander's figures, which give the display's height.
/// * `point` - The point, in metres.
///
/// # Returns
///
/// It, as the picture's commands write it.
pub(crate) fn at(f: &Resolved, (x, y): Point) -> String {
    format!("{x:.2} {:.2}", f.height - y)
}

/// The ground's fill, grey with a little brown, and its line, dark brown,
/// as the colours of a picture's pixel.
const GROUND_FILL: [u8; 3] = [0xaa, 0xa1, 0x97];
const GROUND_LINE: [u8; 3] = [0x3b, 0x31, 0x27];

/// The width of the ground's line, in the scene's pixels.
const GROUND_LINE_WIDTH: f64 = 1.5;

/// The ground, painted once into a picture, as the sky is: everything below
/// its line filled, softly at the edge, and the line along it, over nothing
/// above it. One image costs the window the same each frame where the
/// paths of the fill and the line were drawn again whenever the lander
/// moved.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// The picture, as large as [`sky`]'s.
pub fn ground_picture(
    f: &Resolved,
) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let wide = (SCENE_WIDTH * SKY_DETAIL).round() as u32;
    let high = (SCENE_WIDTH * SKY_DETAIL * f.height / f.width).round() as u32;
    let mut picture =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(wide, high);
    let pixels = picture.make_mut_slice();
    let (sx, sy) = (f64::from(wide) / f.width, f64::from(high) / f.height);
    // The line's points in the picture's pixels, Y down.
    let line: Vec<Point> = f
        .ground
        .iter()
        .map(|&(x, y)| (x * sx, (f.height - y) * sy))
        .collect();
    let half = GROUND_LINE_WIDTH * SKY_DETAIL / 2.0;
    for px in 0..wide {
        let cx = f64::from(px) + 0.5;
        let edge = (f.height - ground_at(f, cx / sx)) * sy;
        let from = (edge - half - 2.0).max(0.0) as u32;
        for py in 0..high {
            let cy = f64::from(py) + 0.5;
            // How much of the pixel is below the line, softly at the edge.
            let fill = (cy - edge + 0.5).clamp(0.0, 1.0);
            // And how much of it the line covers, by its distance from the
            // nearest stretch of it.
            let stroke = if py >= from && cy <= edge + half + 2.0 {
                let near = line
                    .windows(2)
                    .map(|pair| distance(pair[0], pair[1], (cx, cy)))
                    .fold(f64::MAX, f64::min);
                (half + 0.5 - near).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if fill == 0.0 && stroke == 0.0 {
                continue;
            }
            let mix = |a: u8, b: u8| {
                (f64::from(a) * (1.0 - stroke) + f64::from(b) * stroke) as u8
            };
            let alpha = fill.max(stroke);
            pixels[(py * wide + px) as usize] = slint::Rgba8Pixel::new(
                mix(GROUND_FILL[0], GROUND_LINE[0]),
                mix(GROUND_FILL[1], GROUND_LINE[1]),
                mix(GROUND_FILL[2], GROUND_LINE[2]),
                (alpha * 255.0) as u8,
            );
        }
    }
    picture
}

/// How far a point is from a stretch of line.
///
/// # Arguments
///
/// * `a`     - The stretch's one end.
/// * `b`     - Its other.
/// * `point` - The point.
///
/// # Returns
///
/// The distance, in the units the three are in.
fn distance(a: Point, b: Point, point: Point) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (((point.0 - a.0) * dx + (point.1 - a.1) * dy)
        / (dx * dx + dy * dy))
        .clamp(0.0, 1.0);
    (a.0 + along * dx - point.0).hypot(a.1 + along * dy - point.1)
}

/// The pad: its level line, and an upright line at each end, so that it is
/// told from the ground by its shape. A pad that is a chimney's top is
/// none of these: the chimney tells it from the ground (see
/// [`chimney_picture`]).
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// The picture's commands, empty for a chimney's top.
pub fn pad(f: &Resolved) -> String {
    if f.chimney.is_some() {
        return String::new();
    }
    let ((x0, y), (x1, _)) = f.pad_ends();
    let mark = PAD_MARK * f.height;
    format!(
        "M {} L {} M {} L {} M {} L {}",
        at(f, (x0, y)),
        at(f, (x1, y)),
        at(f, (x0, y)),
        at(f, (x0, y + mark)),
        at(f, (x1, y)),
        at(f, (x1, y + mark)),
    )
}

/// The chimney's bricks, a soot-darkened brown, the mortar between them,
/// and the stone of the cap on its top.
const BRICK: [u8; 3] = [0x9C, 0x55, 0x2E];
const MORTAR: [u8; 3] = [0xD9, 0xCF, 0xC1];
const CAP: [u8; 3] = [0xB0, 0xA8, 0x9C];

/// The sky's colour, which the chimney's picture paints beside its shaft,
/// under its crown, where its ground is not seen.
const SKY: [u8; 3] = [0x00, 0x00, 0x00];

/// How long and how high a brick is with its share of the mortar, and how
/// thick the mortar is, in metres: large, as the chimney is as wide as a
/// pad.
const BRICK_LONG: f64 = 12.0;
const BRICK_HIGH: f64 = 6.0;
const MORTAR_THICK: f64 = 1.0;

/// How deep the chimney's crown is, the wider part at its top, its cap
/// stone included, and how thick the cap is, in metres.
const CROWN: f64 = 9.0;
const CAP_THICK: f64 = 2.0;

/// How much narrower the chimney's shaft, below its crown, is than its
/// crown on each side, in metres: a little, as a chimney's crown stands
/// out from its stack. Less than any lander is wide, so that none flies
/// under the crown, where the ground is the crown's width all the way
/// down.
const SHAFT_INSET: f64 = 5.0;

/// Where a chimney's parts are, in metres, for what is hung on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ChimneyFrame {
    /// The crown's left and right, which are the pad's ends.
    pub crown: Point,
    /// The shaft's left and right, below the crown.
    pub shaft: Point,
    /// The underside of the cap, the top of the crown's bricks.
    pub cap: f64,
    /// The crown's underside, the top of the shaft.
    pub crown_bottom: f64,
    /// The chimney's foot, where the stated pad was.
    pub foot: f64,
}

/// The chimney the pad is the top of, drawn over the ground, which fills
/// it to the crown's width from its foot to its top: the sky beside its
/// shaft under its crown, then the shaft's mortar and bricks, from its
/// foot, where the stated pad was, up to its crown, then the crown's, a
/// row of bricks under a stone cap, whose top is the pad. Nothing where
/// the pad is on the ground. A sleigh's chimney is dressed for
/// Christmas, a garland along its crown and stockings hung below it:
/// see `chimney_decorations` in `sleigh_view`.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// Each part, back to front: its picture commands and its fill, red,
/// green and blue.
pub fn chimney_picture(f: &Resolved) -> Vec<(String, [u8; 3])> {
    let Some(chimney) = f.chimney else {
        return Vec::new();
    };
    let ((x0, top), (x1, _)) = f.pad_ends();
    let foot = top - chimney.height;
    let crown = top - CROWN;
    let cap = top - CAP_THICK;
    let rectangle = |a: f64, b: f64, low: f64, high: f64| {
        format!(
            "M {} L {} L {} L {} Z",
            at(f, (a, low)),
            at(f, (b, low)),
            at(f, (b, high)),
            at(f, (a, high))
        )
    };
    let (s0, s1) = (x0 + SHAFT_INSET, x1 - SHAFT_INSET);
    let mut parts = vec![
        (
            format!(
                "{} {}",
                rectangle(x0, s0, foot, crown),
                rectangle(s1, x1, foot, crown)
            ),
            SKY,
        ),
        (
            format!(
                "{} {}",
                rectangle(s0, s1, foot, crown),
                rectangle(x0, x1, crown, cap)
            ),
            MORTAR,
        ),
        (
            format!(
                "{} {}",
                bricks(f, (s0, s1), (foot, crown)),
                bricks(f, (x0, x1), (crown, cap))
            ),
            BRICK,
        ),
        (rectangle(x0, x1, cap, top), CAP),
    ];
    if f.appearance == Appearance::Sleigh {
        parts.extend(sleigh_view::chimney_decorations(
            f,
            &ChimneyFrame {
                crown: (x0, x1),
                shaft: (s0, s1),
                cap,
                crown_bottom: crown,
                foot,
            },
        ));
    }
    parts
}

/// Bricks laid in courses over a rectangle, from its top down, each
/// course half a brick along from the one above it, as bricks are laid,
/// the ends and the lowest course cut to the rectangle.
///
/// # Arguments
///
/// * `f`           - The lander's figures.
/// * `(x0, x1)`    - The rectangle's left and right, in metres.
/// * `(low, high)` - Its bottom and its top, in metres.
///
/// # Returns
///
/// The bricks' picture commands, each a rectangle.
fn bricks(f: &Resolved, (x0, x1): Point, (low, high): Point) -> String {
    let half = MORTAR_THICK / 2.0;
    let mut said = Vec::new();
    let mut course = 0;
    while high - course as f64 * BRICK_HIGH > low {
        let top = high - course as f64 * BRICK_HIGH - half;
        let bottom = (high - (course + 1) as f64 * BRICK_HIGH + half).max(low);
        let mut left = x0
            - if course % 2 == 1 {
                BRICK_LONG / 2.0
            } else {
                0.0
            };
        while left < x1 {
            let a = (left + half).max(x0 + half);
            let b = (left + BRICK_LONG - half).min(x1 - half);
            if b > a && top > bottom {
                said.push(format!(
                    "M {} L {} L {} L {} Z",
                    at(f, (a, bottom)),
                    at(f, (b, bottom)),
                    at(f, (b, top)),
                    at(f, (a, top))
                ));
            }
            left += BRICK_LONG;
        }
        course += 1;
    }
    said.join(" ")
}

/// How tall each end mark of the pad is, as a fraction of the display's
/// height.
const PAD_MARK: f64 = 1.0 / 50.0;

/// The radius of the light on top of each end mark of the pad, in metres.
const PAD_LIGHT: f64 = 6.0;

/// How long the pad's lights take to flash on and off again, in seconds.
const PAD_FLASH: f64 = 1.0;

/// The lights on top of the pad's two end marks: a round light on each;
/// or, for a pad that is a chimney's top, which has no end marks, on the
/// chimney's two top corners.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// The picture's commands.
pub fn pad_lights(f: &Resolved) -> String {
    let ((x0, y), (x1, _)) = f.pad_ends();
    let mark = if f.chimney.is_some() {
        0.0
    } else {
        PAD_MARK * f.height
    };
    let top = y + mark + PAD_LIGHT;
    format!(
        "{} {}",
        circle(f, (x0, top), PAD_LIGHT),
        circle(f, (x1, top), PAD_LIGHT)
    )
}

/// Whether the pad's lights are lit at a moment: half of each flash.
///
/// # Arguments
///
/// * `seconds` - The window's time, in seconds; tcs-sim's stops while
///               paused.
///
/// # Returns
///
/// True while they are lit.
pub fn pad_lit(seconds: f64) -> bool {
    seconds.rem_euclid(PAD_FLASH) < PAD_FLASH / 2.0
}

/// The radius of each of the lander's lights, in pixels.
const LANDER_LIGHT: f64 = 1.5;

/// The lander's upper stage, the cabin: the shape of its outline that
/// reaches highest.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// Its left, right, bottom and top, in metres from the place between the
/// lander's feet; `None` where the outline has no shape.
fn cabin(f: &Resolved) -> Option<(f64, f64, f64, f64)> {
    let top = |line: &Vec<Point>| {
        line.iter().map(|&(_, y)| y).fold(f64::MIN, f64::max)
    };
    let line = f
        .outline
        .iter()
        .filter(|line| line.len() > 2)
        .max_by(|a, b| top(a).total_cmp(&top(b)))?;
    let fold = |pick: fn(&Point) -> f64, best: fn(f64, f64) -> f64, from| {
        line.iter().map(pick).fold(from, best)
    };
    Some((
        fold(|p| p.0, f64::min, f64::MAX),
        fold(|p| p.0, f64::max, f64::MIN),
        fold(|p| p.1, f64::min, f64::MAX),
        fold(|p| p.1, f64::max, f64::MIN),
    ))
}

/// The lander's lights, where it is. The display shows the lander's right
/// side, its front to the display's right: so the steady green light on the
/// right of its cabin, as an aircraft's right is green, faces the viewer, in
/// the middle of the cabin, and the flashing white lights are on the
/// cabin's top and its rear, the display's left, and on the front of the
/// nozzle, halfway up it.
///
/// # Arguments
///
/// * `f`     - The lander's figures.
/// * `place` - Where the place between its feet is, in metres.
///
/// # Returns
///
/// The green light's picture commands and the white lights', each empty
/// where the outline has no cabin. A sleigh has no green light, and one
/// white light, its lantern, which flashes as the strobes do.
pub fn lander_lights(f: &Resolved, place: Point) -> (String, String) {
    let r = LANDER_LIGHT * f.width / SCENE_WIDTH;
    if f.appearance == Appearance::Sleigh {
        return (String::new(), sleigh_view::lantern(f, place, r));
    }
    let Some((left, right, bottom, top)) = cabin(f) else {
        return (String::new(), String::new());
    };
    let (x, y) = place;
    let (middle, half) = ((left + right) / 2.0, (bottom + top) / 2.0);
    // The nozzle: the shape straight below the cabin's middle that reaches
    // lowest, not the legs' feet to either side. Its front is its right,
    // the lander facing right.
    let bounds = |line: &Vec<Point>| {
        line.iter().fold(
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
            |(l, r, b, t), &(x, y)| (l.min(x), r.max(x), b.min(y), t.max(y)),
        )
    };
    let nozzle = f
        .outline
        .iter()
        .filter(|line| line.len() > 2)
        .map(bounds)
        .filter(|&(l, r, _, _)| (l..=r).contains(&middle))
        .min_by(|a, b| a.2.total_cmp(&b.2));
    let front =
        nozzle.map_or((middle, bottom), |(_, r, b, t)| (r, (b + t) / 2.0));
    let green = circle(f, (x + middle, y + half), r);
    let white = [
        (x + middle, y + top),
        (x + front.0, y + front.1),
        (x + left, y + half),
    ]
    .iter()
    .map(|&at| circle(f, at, r))
    .collect::<Vec<_>>()
    .join(" ");
    (green, white)
}

/// How far above the highest ground on its way the autopilot keeps the
/// lander's feet, in metres.
const CLEARANCE: f64 = 40.0;

/// The fastest the autopilot takes the lander across, in metres a second.
const CRUISE: f64 = 12.0;

/// How near the pad's middle, across, the lander is to be before the
/// autopilot brings it down, in metres; and how far it may drift once it is
/// coming down before it is taken up and across again.
const OVER_THE_PAD: f64 = 5.0;
const OFF_THE_PAD: f64 = 12.0;

/// How fast across the lander may still be moving when the autopilot starts
/// to bring it down, in metres a second.
const STILL_ENOUGH: f64 = 1.0;

/// The fastest the autopilot brings the lander down, and the speed it
/// touches down at, in metres a second: well within the landing limits.
const DESCENT: f64 = 8.0;
const TOUCHDOWN: f64 = 1.0;

/// How quickly the autopilot closes on the velocity it wants, each second:
/// gentle, since what it asks reaches the thrusters through the vehicles.
const RESPONSE: f64 = 1.0;

/// The autopilot that tries to land the lander, flying it through the
/// joystick as a pilot would: across to above the pad at a safe height, and
/// down onto it. Nothing makes a landing certain: the fuel can run out.
#[derive(Debug, Default)]
pub struct Autopilot {
    /// Whether it has begun to bring the lander down onto the pad.
    descending: bool,
}

impl Autopilot {
    /// What the joystick is to be held at now.
    ///
    /// # Arguments
    ///
    /// * `f`   - The lander's figures.
    /// * `out` - Its terminals' values now, in its type's order.
    ///
    /// # Returns
    ///
    /// The X and Y axes, each from minus one to one.
    pub fn steer(&mut self, f: &Resolved, out: &[f64]) -> (f64, f64) {
        let (x, y) = (out[X], out[Y]);
        let (vx, vy) = (out[VELOCITY_X], out[VELOCITY_Y]);
        let mass = f.dry_mass + out[FUEL].clamp(0.0, 1.0) * f.fuel;
        let across = f.thrust_x / mass;
        let up = f.thrust_y / mass;
        let ((x0, pad), (x1, _)) = f.pad_ends();
        let middle = (x0 + x1) / 2.0;
        let (left, right, _, top) = f.extent();

        // Across: towards the pad's middle, no faster than half the thrust
        // across could stop it in the distance left.
        let to_go = middle - x;
        let speed = (across * to_go.abs())
            .sqrt()
            .min(0.4 * to_go.abs())
            .min(CRUISE);
        let want_vx = speed.copysign(to_go);
        let throttle_x = RESPONSE * (want_vx - vx) / across;

        // Up and down: over the pad and nearly still across, down onto it;
        // anywhere else, up to a height clear of the ground between here
        // and the pad.
        if self.descending {
            self.descending = to_go.abs() < OFF_THE_PAD;
        } else {
            self.descending =
                to_go.abs() < OVER_THE_PAD && vx.abs() < STILL_ENOUGH;
        }
        let want_vy = if self.descending {
            let height = (y - pad).max(0.0);
            let can_stop =
                (2.0 * 0.5 * (up - f.gravity).max(0.0) * height).sqrt();
            -(0.25 * height)
                .clamp(TOUCHDOWN, DESCENT)
                .min(can_stop.max(TOUCHDOWN))
        } else {
            let lowest = x.min(middle) + left - OFF_THE_PAD;
            let highest = x.max(middle) + right + OFF_THE_PAD;
            let safe = (highest_ground(f, lowest, highest) + CLEARANCE)
                .min(f.height - top);
            (0.4 * (safe - y)).clamp(-DESCENT, DESCENT)
        };
        // Up only: there is no thruster on the top to push it down, which
        // gravity does.
        let throttle_y = (RESPONSE * (want_vy - vy) + f.gravity) / up;
        (throttle_x.clamp(-1.0, 1.0), throttle_y.clamp(0.0, 1.0))
    }
}

/// The highest the ground is between two places across the display.
///
/// # Arguments
///
/// * `f`    - The lander's figures.
/// * `from` - The leftmost place, in metres.
/// * `to`   - The rightmost.
///
/// # Returns
///
/// The height, in metres.
pub(crate) fn highest_ground(f: &Resolved, from: f64, to: f64) -> f64 {
    f.ground
        .iter()
        .filter(|(x, _)| (from..=to).contains(x))
        .map(|&(_, y)| y)
        .fold(ground_at(f, from).max(ground_at(f, to)), f64::max)
}

/// Where the joystick's dot is drawn for an axis, from the square's middle,
/// in logical pixels: the inverse of [`axes`] along one axis.
///
/// # Arguments
///
/// * `axis` - The axis's value, minus one to one.
///
/// # Returns
///
/// The offset: nought for nought, and the arm's end for one.
pub fn dot_of(axis: f64) -> f32 {
    if axis == 0.0 {
        return 0.0;
    }
    let along = SQUARE / 2.0 + (axis.abs().min(1.0) as f32) * ARM;
    along.copysign(axis as f32)
}

/// A line of points, moved by an offset.
///
/// # Arguments
///
/// * `f`      - The lander's figures.
/// * `points` - The points.
/// * `by`     - The offset, in metres.
///
/// # Returns
///
/// The picture's commands.
fn polyline(f: &Resolved, points: &[Point], by: Point) -> String {
    let mut commands = String::new();
    for (n, &(x, y)) in points.iter().enumerate() {
        let verb = if n == 0 { "M" } else { "L" };
        if !commands.is_empty() {
            commands.push(' ');
        }
        commands.push_str(&format!("{verb} {}", at(f, (x + by.0, y + by.1))));
    }
    commands
}

/// How many pixels the sky's picture has for each of the scene's: enough
/// that it stays sharp as the window is made larger.
const SKY_DETAIL: f64 = 2.0;

/// The sky, painted once into pictures: drawn as one image, it costs the
/// window the same each frame however many stars there are, where a path
/// for each was drawn again whenever the lander moved.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// The sky's views: see [`sky_views`].
pub fn sky(f: &Resolved) -> Vec<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    sky_views(f, stars(f))
}

/// The sky with some stars in it, drawn as [`sky`] draws the lander's own:
/// for a ground station too, which draws the stars the vehicle sends down.
/// A lander's sky is one picture, its stars white and still. A sleigh's
/// is `TWINKLE_VIEWS` pictures, each star at a different point in its
/// twinkle in each, and some of the stars red and some green, which the
/// pane steps through as [`Frame::sky_view`] says: see `sleigh_view`'s
/// `twinkling_stars`.
///
/// # Arguments
///
/// * `f`     - The lander's figures.
/// * `stars` - Each star: its place, in metres; its radius, in the scene's
///             logical pixels; and its brightness, from nought to one.
///
/// # Returns
///
/// The views, each as wide as the scene in logical pixels times
/// `SKY_DETAIL`.
pub fn sky_views(
    f: &Resolved,
    stars: impl IntoIterator<Item = (Point, f64, f32)>,
) -> Vec<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    if f.appearance != Appearance::Sleigh {
        let white = sleigh_view::STAR_WHITE;
        return vec![painted_sky(
            f,
            stars.into_iter().map(|(at, r, b)| (at, r, b, white)),
        )];
    }
    let twinkling = sleigh_view::twinkling_stars(stars);
    (0..sleigh_view::TWINKLE_VIEWS)
        .map(|view| {
            painted_sky(
                f,
                twinkling.iter().map(|star| {
                    let bright = sleigh_view::twinkled(star, view);
                    (star.place, star.radius, bright, star.colour)
                }),
            )
        })
        .collect()
}

/// The sky's views as a window's model of them, for its `skies`.
///
/// # Arguments
///
/// * `views` - The views: see [`sky_views`].
///
/// # Returns
///
/// The model.
pub fn sky_model(
    views: Vec<slint::SharedPixelBuffer<slint::Rgba8Pixel>>,
) -> slint::ModelRc<slint::Image> {
    let images: Vec<slint::Image> =
        views.into_iter().map(slint::Image::from_rgba8).collect();
    slint::ModelRc::new(slint::VecModel::from(images))
}

/// Paints stars into a picture of the sky.
///
/// # Arguments
///
/// * `f`     - The lander's figures.
/// * `stars` - Each star: its place, in metres; its radius, in the scene's
///             logical pixels; its brightness, from nought to one; and its
///             colour, red, green and blue.
///
/// # Returns
///
/// The picture, the stars on nothing, as wide as the scene in logical
/// pixels times `SKY_DETAIL`, and as tall as the display's proportions
/// make that.
fn painted_sky(
    f: &Resolved,
    stars: impl IntoIterator<Item = (Point, f64, f32, [u8; 3])>,
) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let wide = (SCENE_WIDTH * SKY_DETAIL).round() as u32;
    let high = (SCENE_WIDTH * SKY_DETAIL * f.height / f.width).round() as u32;
    let mut picture =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(wide, high);
    let pixels = picture.make_mut_slice();
    for ((x, y), radius, brightness, [red, green, blue]) in stars {
        let cx = x / f.width * f64::from(wide);
        let cy = (1.0 - y / f.height) * f64::from(high);
        let r = radius * SKY_DETAIL;
        let reach = r.ceil() as i64 + 1;
        for py in (cy as i64 - reach)..=(cy as i64 + reach) {
            for px in (cx as i64 - reach)..=(cx as i64 + reach) {
                if px < 0 || py < 0 || px >= wide as i64 || py >= high as i64 {
                    continue;
                }
                // How much of the pixel the disk covers, softly at its edge.
                let d = (px as f64 + 0.5 - cx).hypot(py as f64 + 0.5 - cy);
                let cover = (r + 0.5 - d).clamp(0.0, 1.0);
                let alpha = (cover * f64::from(brightness) * 255.0) as u8;
                let pixel =
                    &mut pixels[(py as u32 * wide + px as u32) as usize];
                if alpha > pixel.a {
                    *pixel = slint::Rgba8Pixel::new(red, green, blue, alpha);
                }
            }
        }
    }
    picture
}

/// The radius the fireball grows to for each kilogram of fuel left at the
/// crash, in metres: about sixty for a full tank of 500 kg.
const FIRE_PER_KG: f64 = 0.12;

/// How quickly the fireball grows, in seconds: most of the way in this.
const FIRE_GROWS: f64 = 0.4;

/// How fast the debris flies for each (metre a second) squared of the speed
/// the lander hit at, in seconds a metre: 10 m/s from a 20 m/s impact, 22.5
/// from 30, so that most of it lands within the display.
const DEBRIS_PER_SPEED_SQUARED: f64 = 0.025;

/// How many fragments the lander breaks into.
const FRAGMENTS: usize = 24;

/// Half a fragment's width, in pixels: large enough that one stopped half
/// buried in the ground is still plain to see.
const FRAGMENT_SIZE: f64 = 3.0;

/// Half a present's width, in pixels: larger than a fragment, so that its
/// ribbons and bow can be told.
const PRESENT_SIZE: f64 = 4.5;

/// The slowest and fastest a fragment tumbles, in turns a second, either
/// way round.
const SLOWEST_SPIN: f64 = 0.2;
const FASTEST_SPIN: f64 = 3.0;

/// The step a fragment's flight is followed in, in seconds.
const FRAGMENT_STEP: f64 = 0.01;

/// How often, at most, the readouts' words change, in seconds: often
/// enough to read, and seldom enough that their text is not laid out again
/// every frame, which on a slow machine costs more than all the rest.
const READOUTS_EVERY: f64 = 0.1;

/// What the window last saw of the lander, and its explosion while it has
/// crashed.
#[derive(Debug, Default)]
pub struct Watch {
    /// Where it was, how fast it was going and how much fuel it had, the
    /// last time it was seen flying: what it crashed with.
    flying: Option<Flying>,
    /// Whether it had crashed then.
    crashed: bool,
    /// Its explosion, from the crash until it starts again.
    explosion: Option<Explosion>,
    /// The readouts as last changed, and when: kept until
    /// [`READOUTS_EVERY`] has passed, or the lander's state changes.
    readouts: Option<Readouts>,
    /// The lander drawn once, at the middle of the display, for its
    /// figures, which a window's do not change.
    drawn: Option<Drawn>,
    /// When it last landed or crashed, in the time `frame` is given as
    /// `simulated`, and whether it crashed, while it stands on the pad or
    /// lies crashed: what the countdown to its start again counts from.
    stopped_since: Option<(f64, bool)>,
}

/// The lander's picture, drawn once at the middle of the display: the pane
/// moves it to where the lander is.
#[derive(Debug, Clone)]
struct Drawn {
    /// Its single lines.
    lines: String,
    /// Its shapes.
    shapes: String,
    /// Its green light.
    green: String,
    /// Its white strobes.
    strobes: String,
}

/// The middle of the display, where the lander's picture is drawn.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// The place, in metres.
fn middle(f: &Resolved) -> Point {
    (f.width / 2.0, f.height / 2.0)
}

/// Draws the lander once, at the middle of the display: its outline's
/// lines and shapes, which a sleigh does not draw, having a picture of its
/// own (see [`sleigh_picture`]), and its lights.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// Its picture.
fn drawn(f: &Resolved) -> Drawn {
    let at = middle(f);
    let (green, strobes) = lander_lights(f, at);
    let outlined = f.appearance == Appearance::Lander;
    let outline = |shapes| {
        if outlined {
            lander(f, at, shapes)
        } else {
            String::new()
        }
    };
    Drawn {
        lines: outline(false),
        shapes: outline(true),
        green,
        strobes,
    }
}

/// The lander's picture in colour, drawn once at the middle of the
/// display, as the pane moves the outline's: a sleigh with Santa in it,
/// part by part, back to front; nothing for a lander, which is drawn from
/// its outline.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// Each part's picture commands and its colour.
pub fn sleigh_picture(f: &Resolved) -> Vec<(String, slint::Color)> {
    if f.appearance != Appearance::Sleigh {
        return Vec::new();
    }
    coloured(sleigh_view::sleigh(f, middle(f)))
}

/// A picture's parts with their fills as Slint's colours.
///
/// # Arguments
///
/// * `parts` - Each part's commands and its fill, red, green and blue.
///
/// # Returns
///
/// Each part's commands and its colour.
fn coloured(parts: Vec<(String, [u8; 3])>) -> Vec<(String, slint::Color)> {
    parts
        .into_iter()
        .map(|(commands, [r, g, b])| {
            (commands, slint::Color::from_rgb_u8(r, g, b))
        })
        .collect()
}

/// The readouts a frame shows, as they were last changed.
#[derive(Debug, Clone)]
struct Readouts {
    /// When, in the window's seconds.
    at: f64,
    /// What the lander was doing then, in words.
    state: &'static str,
    /// The fraction of a full tank left.
    fuel: f32,
    /// The X and Y position, velocity, acceleration and thrust, as
    /// written.
    values: [String; 8],
    /// How the speeds stood against the touchdown limits, X and Y.
    touchdown: (Touchdown, Touchdown),
}

/// The lander as last seen flying.
#[derive(Debug, Clone, Copy)]
struct Flying {
    /// Where the place between its feet was, in metres.
    place: Point,
    /// Its velocity, in metres a second.
    velocity: Point,
    /// The fuel it had, in kilograms.
    fuel: f64,
    /// Its thrust along each axis, in newtons: see [`thrust`]. What the
    /// pane shows from a crash until it starts again, with the rest of the
    /// values as the lander reports them then, those it crashed with.
    thrust: Point,
}

/// A crashed lander's explosion: a fireball of its fuel and a spray of its
/// debris.
#[derive(Debug)]
pub struct Explosion {
    /// When it began, in simulated seconds.
    began: f64,
    /// The fireball's middle, on the lower part of the lander, in metres.
    centre: Point,
    /// The radius the fireball grows to, in metres.
    fire: f64,
    /// Each fragment of debris.
    fragments: Vec<Fragment>,
}

/// One fragment of a crashed lander.
#[derive(Debug, Clone, Copy)]
struct Fragment {
    /// Where it is, in metres.
    place: Point,
    /// Its velocity, in metres a second.
    velocity: Point,
    /// Which way it is turned, in radians.
    angle: f64,
    /// How fast it tumbles, in radians a second, either way round.
    spin: f64,
    /// The simulated time it is followed to, in seconds from the crash.
    at: f64,
    /// Whether it has hit the ground and stopped there.
    stopped: bool,
}

impl Explosion {
    /// The explosion of a lander that crashed as it was last seen flying.
    ///
    /// The fireball is centred on the lower part of the lander and grows to
    /// a radius proportional to the fuel left. The debris flies from where
    /// the lander met the ground, at a speed proportional to the square of
    /// its speed then, spread over ninety degrees either side of the
    /// perpendicular to the ground there.
    ///
    /// # Arguments
    ///
    /// * `f`      - The lander's figures.
    /// * `flying` - The lander as last seen flying.
    /// * `began`  - When it crashed, in simulated seconds.
    ///
    /// # Returns
    ///
    /// The explosion; `None` where the lander was off the display, which
    /// has no ground to explode on.
    fn of(f: &Resolved, flying: Flying, began: f64) -> Option<Explosion> {
        let (x, y) = flying.place;
        if !(0.0..=f.width).contains(&x) || y > f.height {
            return None;
        }
        let (_, _, bottom, top) = f.extent();
        let centre = (x, y + bottom + 0.25 * (top - bottom));
        // The ground the lander met: the stretch under it, and the
        // perpendicular to it, pointing up out of it.
        let pair = f
            .ground
            .windows(2)
            .find(|pair| x <= pair[1].0)
            .unwrap_or(&f.ground[f.ground.len() - 2..]);
        let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
        let length = dx.hypot(dy);
        let normal = (-dy / length, dx / length);
        let contact = (x, ground_at(f, x).max(y.min(ground_at(f, x) + 1.0)));
        // xorshift64, from the moment and the place.
        let mut state = (began.to_bits() ^ x.to_bits().rotate_left(17)) | 1;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let speed = flying.velocity.0.hypot(flying.velocity.1);
        let fastest = DEBRIS_PER_SPEED_SQUARED * speed * speed;
        let up = normal.1.atan2(normal.0);
        let fragments = (0..FRAGMENTS)
            .map(|_| {
                let angle = up + (next() - 0.5) * std::f64::consts::PI;
                let pace = fastest * (0.3 + 0.7 * next());
                let turns =
                    SLOWEST_SPIN + next() * (FASTEST_SPIN - SLOWEST_SPIN);
                let way = if next() < 0.5 { -1.0 } else { 1.0 };
                Fragment {
                    angle: next() * std::f64::consts::TAU,
                    spin: way * turns * std::f64::consts::TAU,
                    place: (
                        contact.0 + 0.5 * normal.0,
                        contact.1 + 0.5 * normal.1,
                    ),
                    velocity: (pace * angle.cos(), pace * angle.sin()),
                    at: 0.0,
                    stopped: false,
                }
            })
            .collect();
        Some(Explosion {
            began,
            centre,
            fire: FIRE_PER_KG * flying.fuel.max(0.0),
            fragments,
        })
    }

    /// Follows each fragment to a moment: falling under the Moon's gravity
    /// until it first meets the ground, where it stops, half buried, however
    /// fast it was going.
    ///
    /// # Arguments
    ///
    /// * `f` - The lander's figures.
    /// * `t` - The moment, in seconds from the crash.
    fn follow(&mut self, f: &Resolved, t: f64) {
        for fragment in &mut self.fragments {
            while !fragment.stopped && fragment.at < t {
                let step = FRAGMENT_STEP.min(t - fragment.at);
                let (x, y) = fragment.place;
                let (vx, vy) = fragment.velocity;
                let next = (x + vx * step, y + vy * step);
                fragment.velocity.1 -= f.gravity * step;
                fragment.angle += fragment.spin * step;
                fragment.at += step;
                if !(0.0..=f.width).contains(&next.0) {
                    fragment.place = next;
                    fragment.stopped = true;
                } else if next.1 <= ground_at(f, next.0) {
                    fragment.place = (next.0, ground_at(f, next.0));
                    fragment.stopped = true;
                } else {
                    fragment.place = next;
                }
            }
        }
    }

    /// The explosion's pictures at a moment.
    ///
    /// # Arguments
    ///
    /// * `f` - The lander's figures.
    /// * `t` - The moment, in seconds from the crash.
    ///
    /// # Returns
    ///
    /// The fireball's outer cloud, its flame and its core, each as picture
    /// commands; how much of it is left, from one at the crash to nought
    /// at the restart; and the debris: a lander's fragments, or a sleigh's
    /// presents.
    fn pictures(&self, f: &Resolved, t: f64) -> ([String; 3], f32, Debris) {
        let lasts = f.pause.as_secs_f64().max(1.0);
        let flicker = 1.0 + 0.06 * (23.0 * t).sin();
        let radius = self.fire * (1.0 - (-t / FIRE_GROWS).exp()) * flicker;
        let ring = |share: f64| {
            if radius * share > 0.0 {
                circle(f, self.centre, radius * share)
            } else {
                String::new()
            }
        };
        let left = (1.0 - t / lasts).clamp(0.0, 1.0) as f32;
        let in_view = self
            .fragments
            .iter()
            .filter(|fragment| (0.0..=f.width).contains(&fragment.place.0));
        if f.appearance == Appearance::Sleigh {
            // Each present takes its colour by its place among them, so
            // that one keeps its colour as it tumbles.
            let size = PRESENT_SIZE * f.width / SCENE_WIDTH;
            let mut debris = Debris::default();
            for (n, fragment) in self.fragments.iter().enumerate() {
                if !(0.0..=f.width).contains(&fragment.place.0) {
                    continue;
                }
                let (wrapped, tied) = sleigh_view::present(
                    f,
                    fragment.place,
                    fragment.angle,
                    size,
                );
                for (said, add) in [
                    (
                        &mut debris.pieces[n % sleigh_view::PRESENT_COLOURS],
                        wrapped,
                    ),
                    (&mut debris.ribbons, tied),
                ] {
                    if !said.is_empty() {
                        said.push(' ');
                    }
                    said.push_str(&add);
                }
            }
            return ([ring(1.0), ring(0.75), ring(0.45)], left, debris);
        }
        let size = FRAGMENT_SIZE * f.width / SCENE_WIDTH;
        let fragments = in_view
            .map(|fragment| {
                // A square, turned as far as it has tumbled.
                let (x, y) = fragment.place;
                let (sin, cos) = fragment.angle.sin_cos();
                let corner = |u: f64, v: f64| {
                    at(
                        f,
                        (
                            x + size * (u * cos - v * sin),
                            y + size * (u * sin + v * cos),
                        ),
                    )
                };
                format!(
                    "M {} L {} L {} L {} Z",
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        let debris = Debris {
            pieces: [fragments, String::new(), String::new()],
            ribbons: String::new(),
        };
        ([ring(1.0), ring(0.75), ring(0.45)], left, debris)
    }
}

/// A crash's debris, as picture commands: a lander's fragments, all in the
/// first of its pieces; or a sleigh's presents, each colour of them in a
/// piece of its own, with their ribbons and bows over them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Debris {
    /// The fragments, or the presents by colour.
    pub pieces: [String; sleigh_view::PRESENT_COLOURS],
    /// The presents' ribbons and bows; empty for fragments.
    pub ribbons: String,
}

/// How long the bottom engine's plume is at full thrust, and a side
/// thruster's, in metres.
const PLUME_LONGEST: f64 = 40.0;
const SIDE_PLUME_LONGEST: f64 = 20.0;

/// How much wider a plume is at its tip than where it leaves its engine:
/// a plume spreads in a vacuum.
const PLUME_SPREADS: f64 = 2.0;

/// How long and how wide a plume's core is, as shares of its glow's.
const CORE_LENGTH: f64 = 0.6;
const CORE_WIDTH: f64 = 0.6;

/// How wide a side thruster is where its plume leaves it, in metres.
const SIDE_NOZZLE: f64 = 2.0;

/// The left, right, bottom and top of each of the lander's shapes, in
/// metres from the place between its feet.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// One for each shape, a line of more than two points, in the outline's
/// order.
fn shape_bounds(f: &Resolved) -> Vec<(f64, f64, f64, f64)> {
    f.outline
        .iter()
        .filter(|line| line.len() > 2)
        .map(|line| {
            line.iter().fold(
                (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
                |(l, r, b, t), &(x, y)| {
                    (l.min(x), r.max(x), b.min(y), t.max(y))
                },
            )
        })
        .collect()
}

/// A plume as a picture: a quadrilateral leaving its engine's mouth and
/// spreading to its tip.
///
/// # Arguments
///
/// * `f`      - The lander's figures.
/// * `stream` - Where the plume streams, and how far.
///
/// # Returns
///
/// The picture's commands; empty for a plume of no length.
fn plume(f: &Resolved, stream: Stream) -> String {
    let Stream {
        mouth,
        toward,
        width,
        length,
        spreads,
    } = stream;
    if length <= 0.0 {
        return String::new();
    }
    let across = (-toward.1, toward.0);
    let tip = (mouth.0 + toward.0 * length, mouth.1 + toward.1 * length);
    let (near, far) = (width / 2.0, width * spreads / 2.0);
    let corner = |at: Point, half: f64, side: f64| {
        let (x, y) = at;
        self::at(f, (x + across.0 * half * side, y + across.1 * half * side))
    };
    format!(
        "M {} L {} L {} L {} Z",
        corner(mouth, near, -1.0),
        corner(mouth, near, 1.0),
        corner(tip, far, 1.0),
        corner(tip, far, -1.0),
    )
}

/// How many steps a plume's length is taken to, from nought to full.
const PLUME_STEPS: f64 = 64.0;

/// A throttle taken to the nearest of a plume's steps.
///
/// # Arguments
///
/// * `throttle` - The throttle, from minus one to one.
///
/// # Returns
///
/// The nearest step.
fn plume_step(throttle: f64) -> f64 {
    (throttle * PLUME_STEPS).round() / PLUME_STEPS
}

/// A thrust as the readouts show it: in kilonewtons, to the tenth, so
/// that a full lander's 24000 N reads `24.0`. Nought is never shown with
/// a sign, which a thrust rounded from a small push the other way would
/// otherwise carry.
///
/// # Arguments
///
/// * `newtons` - The thrust, in newtons.
///
/// # Returns
///
/// The text, without its unit, which the row's heading gives.
pub fn kilonewtons(newtons: f64) -> String {
    let tenths = (newtons / 100.0).round();
    // Adding nought turns a negative zero into a positive one.
    format!("{:.1}", tenths / 10.0 + 0.0)
}

/// The thrust of the lander's engines along each axis, as the pane shows
/// it: the throttles it burns at, from those it is given -- see
/// `throttles` -- times each axis's full thrust; nothing with the tank
/// dry or once it has crashed, as its plumes show.
///
/// # Arguments
///
/// * `f`   - The lander's figures.
/// * `out` - Its terminals' values, in its type's order.
///
/// # Returns
///
/// The X and Y thrust, in newtons.
pub fn thrust(f: &Resolved, out: &[f64]) -> Point {
    if out[CRASHED] > 0.5 || out[FUEL] <= 0.0 {
        return (0.0, 0.0);
    }
    let (across, up) = throttles(out[THROTTLE_X], out[THROTTLE_Y]);
    (across * f.thrust_x, up * f.thrust_y)
}

/// Where the plumes of the lander's engines stream, as its throttles say
/// they are firing: the bottom engine's out of the nozzle's foot, pointing
/// down, and a side thruster's out of the body's side, the left one firing
/// to push it right and the right one to push it left. Each is as long as
/// its thrust is a share of its full thrust: its throttle, the joystick's
/// value as the vehicle passes it on, as the engines burn it. None once
/// the fuel is gone or the lander has crashed; standing on the pad, a
/// plume streams while its engine burns.
///
/// # Arguments
///
/// * `f`   - The lander's figures.
/// * `out` - Its terminals' values, in its type's order, its throttles
///           what they are held at.
///
/// # Returns
///
/// The bottom engine's stream and the side thruster's, and how hard each
/// is firing, from nought to one; `None` where nothing streams.
fn streams(f: &Resolved, out: &[f64]) -> Option<(Stream, Stream, f64, f64)> {
    if out[CRASHED] > 0.5 || out[FUEL] <= 0.0 {
        return None;
    }
    let (across, down) = throttles(out[THROTTLE_X], out[THROTTLE_Y]);
    let place = (out[X], out[Y]);
    let shapes = shape_bounds(f);
    let &(left, right, bottom, top) =
        shapes.iter().max_by(|a, b| a.3.total_cmp(&b.3))?;
    let middle = (left + right) / 2.0;
    // The nozzle: the shape below the cabin's middle that reaches lowest;
    // the body: the widest shape. A sleigh's are its runners.
    let nozzle = shapes
        .iter()
        .filter(|&&(l, r, _, _)| (l..=r).contains(&middle))
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .copied()
        .unwrap_or((left, right, bottom, top));
    let body = shapes
        .iter()
        .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
        .copied()
        .unwrap_or(nozzle);
    let main = Stream {
        mouth: (place.0 + (nozzle.0 + nozzle.1) / 2.0, place.1 + nozzle.2),
        toward: (0.0, -1.0),
        width: nozzle.1 - nozzle.0,
        length: PLUME_LONGEST * down,
        spreads: PLUME_SPREADS,
    };
    let side_x = if across > 0.0 { body.0 } else { body.1 };
    let side = Stream {
        mouth: (place.0 + side_x, place.1 + (body.2 + body.3) / 2.0),
        toward: (-across.signum(), 0.0),
        width: SIDE_NOZZLE,
        length: SIDE_PLUME_LONGEST * across.abs(),
        spreads: PLUME_SPREADS,
    };
    Some((main, side, down, across.abs()))
}

/// A stream cut down to its core: shorter and narrower.
///
/// # Arguments
///
/// * `stream` - The stream.
///
/// # Returns
///
/// Its core.
fn core_of(stream: Stream) -> Stream {
    Stream {
        width: stream.width * CORE_WIDTH,
        length: stream.length * CORE_LENGTH,
        ..stream
    }
}

/// The plumes of the lander's engines, as its throttles say they are
/// firing, from the nozzle's foot and the body's side, a flame filling
/// each; see `streams`, which says where each streams from.
///
/// # Arguments
///
/// * `f`   - The lander's figures.
/// * `out` - Its terminals' values, in its type's order, its throttles
///           what they are held at.
///
/// # Returns
///
/// The bottom engine's glow and core, and the side thruster's, each as
/// picture commands, and how hard each is firing, from nought to one.
pub fn plumes(f: &Resolved, out: &[f64]) -> ([String; 4], f32, f32) {
    let Some((main, side, down, across)) = streams(f, out) else {
        return (Default::default(), 0.0, 0.0);
    };
    (
        [
            plume(f, main),
            plume(f, core_of(main)),
            plume(f, side),
            plume(f, core_of(side)),
        ],
        down as f32,
        across as f32,
    )
}

/// How much narrower than its runners a sleigh's stream of sparkles
/// leaves them: a stream as wide as the runners reads as a curtain.
const SPARKLES_NARROWER: f64 = 0.6;

/// The sparkles a sleigh streams where a lander's engines show flame, as
/// its throttles say they are firing: where [`plumes`] would be. They
/// twinkle, a new scatter at each twinkle.
///
/// # Arguments
///
/// * `f`       - The lander's figures.
/// * `out`     - Its terminals' values, in its type's order, its throttles
///               what they are held at.
/// * `twinkle` - Which twinkle it is: see [`TWINKLES`].
///
/// # Returns
///
/// As [`plumes`] does: a glow of yellow sparkles and a core of white ones
/// for the bottom stream and for the side, and how hard each fires.
pub fn sparkle_plumes(
    f: &Resolved,
    out: &[f64],
    twinkle: u64,
) -> ([String; 4], f32, f32) {
    let Some((main, side, down, across)) = streams(f, out) else {
        return (Default::default(), 0.0, 0.0);
    };
    let main = Stream {
        width: main.width * SPARKLES_NARROWER,
        ..main
    };
    // Each of the four scatters seeded apart, so that they differ.
    let seed = twinkle.wrapping_mul(4);
    let scatter = |stream, strength, share, n| {
        sleigh_view::sparkles(
            f,
            stream,
            sleigh_view::sparkle_count(strength, share),
            seed + n,
        )
    };
    (
        [
            scatter(main, down, 1.0, 0),
            scatter(core_of(main), down, 0.5, 1),
            scatter(side, across, 1.0, 2),
            scatter(core_of(side), across, 0.5, 3),
        ],
        down as f32,
        across as f32,
    )
}

/// How many times a second a sleigh's sparkles twinkle: scatter anew.
pub const TWINKLES: f64 = 8.0;

/// The lander's shapes or its single lines, where the place between its
/// feet is.
///
/// A line of more than two points is a shape -- the body, the cabin, the
/// nozzle, a foot -- which is filled; one of two is a strut, a leg or the
/// antenna, which is not. The window draws the two differently: see
/// `ui/lander.slint`.
///
/// # Arguments
///
/// * `f`      - The lander's figures.
/// * `place`  - Where the place between its feet is, in metres.
/// * `shapes` - True for its shapes, false for its single lines.
///
/// # Returns
///
/// The picture's commands.
pub fn lander(f: &Resolved, place: Point, shapes: bool) -> String {
    f.outline
        .iter()
        .filter(|line| (line.len() > 2) == shapes)
        .map(|line| polyline(f, line, place))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A circle, as two arcs.
///
/// # Arguments
///
/// * `f`      - The lander's figures.
/// * `(x, y)` - Its centre, in metres.
/// * `radius` - Its radius, in metres.
///
/// # Returns
///
/// The picture's commands.
pub(crate) fn circle(f: &Resolved, (x, y): Point, radius: f64) -> String {
    format!(
        "M {} A {r:.2} {r:.2} 0 1 0 {} A {r:.2} {r:.2} 0 1 0 {} Z",
        at(f, (x - radius, y)),
        at(f, (x + radius, y)),
        at(f, (x - radius, y)),
        r = radius
    )
}

/// The smiling face drawn over the lander on a landing: a round face, two
/// eyes and a smile, as wide as most of the lander.
///
/// # Arguments
///
/// * `f`     - The lander's figures.
/// * `place` - Where the place between its feet is, in metres.
///
/// # Returns
///
/// The picture's commands.
pub fn face(f: &Resolved, place: Point) -> String {
    let (x0, x1, y0, y1) = f.extent();
    let centre = (place.0 + (x0 + x1) / 2.0, place.1 + (y0 + y1) / 2.0);
    // Three fifths of the lander, which it grows with.
    let r = 0.6 * (x1 - x0).min(y1 - y0) / 2.0;
    let eye = r * 0.14;
    let (cx, cy) = centre;
    let smile = (cx - r * 0.5, cy - r * 0.25);
    format!(
        "{} {} {} M {} A {:.2} {:.2} 0 0 0 {}",
        circle(f, centre, r),
        circle(f, (cx - r * 0.35, cy + r * 0.3), eye),
        circle(f, (cx + r * 0.35, cy + r * 0.3), eye),
        at(f, smile),
        r * 0.55,
        r * 0.55,
        at(f, (cx + r * 0.5, cy - r * 0.25)),
    )
}

/// The joystick's axes, and where its dot goes, from where the pointer is
/// held.
///
/// Each axis reads on its own: nought while the pointer is within the
/// square's span along it, and beyond, the distance past the square's edge
/// over a rectangle's reach, held at one. X is positive to the right and Y
/// positive upward. The dot follows the pointer within the rectangle that
/// encloses the plus.
///
/// # Arguments
///
/// * `dx` - How far right of the square's middle the pointer is, in
///          logical pixels.
/// * `dy` - How far below it, in logical pixels.
///
/// # Returns
///
/// The X axis, within minus one and one, and the Y axis, within nought and
/// one -- there is no arm below the square, the lander having no thruster to
/// push it down -- and where the two tracking lines go, from the square's
/// middle, right and down, in logical pixels: the vertical one from the left
/// end of the left arm to the right end of the right one, and the
/// horizontal one from halfway up the square to the top arm's far end.
pub fn axes(dx: f32, dy: f32) -> (f64, f64, f32, f32) {
    let half = SQUARE / 2.0;
    let reach = half + ARM;
    let along = |d: f32| -> f64 {
        let past = d.abs() - half;
        if past <= 0.0 {
            0.0
        } else {
            f64::from((past / ARM).min(1.0)).copysign(f64::from(d))
        }
    };
    (
        along(dx),
        (-along(dy)).max(0.0),
        dx.clamp(-reach, reach),
        dy.clamp(-reach, 0.0),
    )
}

/// Holds the joystick at two axes, as a pilot holding it would, and puts its
/// dot where they say.
///
/// # Arguments
///
/// * `ui`    - tcs-sim's window.
/// * `scene` - The world's lander, whose joystick it is.
/// * `stick` - The joystick's place among the world's components.
/// * `axes`  - The X and Y axes, each from minus one to one.
fn hold_stick(ui: &MainWindow, scene: &Scene, stick: usize, axes: (f64, f64)) {
    let now = Instant::now();
    for (terminal, value) in [(SET_X, axes.0), (SET_Y, axes.1)] {
        scene.world.drive_by_hand(
            Place {
                component: stick,
                terminal,
            },
            value,
            now,
        );
    }
    let pane = ui.global::<LanderScene>();
    pane.set_dot_x(dot_of(axes.0));
    // The horizontal line halfway up the square for no thrust, and out
    // along the top arm for more.
    pane.set_dot_y(-dot_of(axes.1.max(0.0)));
}

/// Makes room in tcs-sim's window for the lander's pane, at the left of its
/// device panels: the pane measured, as a panel is, and the window told.
/// Before the window is measured itself, so that its chrome counts the pane.
///
/// # Arguments
///
/// * `ui` - tcs-sim's window.
pub fn make_room(ui: &MainWindow) {
    if let Ok(probe) = LanderProbe::new() {
        ui.set_lander_width(probe.get_pane_width());
        ui.set_lander_height(probe.get_pane_height());
    }
}

/// Shows the lander in tcs-sim's window, kept up to the world, its joystick
/// driving the world's.
///
/// # Arguments
///
/// * `ui`    - tcs-sim's window, given room for the pane by [`make_room`].
/// * `scene` - The world's lander.
///
/// # Returns
///
/// The timer that keeps the pane up to the world, to be kept while tcs-sim
/// runs.
pub fn attach(ui: &MainWindow, scene: Scene) -> slint::Timer {
    let pane = ui.global::<LanderScene>();
    draw_landscape(&pane, &scene.figures);

    let scene = Rc::new(scene);
    // The autopilot, while it flies the lander: see `Autopilot`.
    let pilot: Rc<RefCell<Option<Autopilot>>> = Rc::default();
    // Whether the joystick beckons: at first, and again each time the
    // lander starts again, unless a hand is on the joystick then, even while
    // the autopilot flies it -- until the joystick is taken hold of or a
    // button pressed. See `Joystick34`.
    let beckoning = Rc::new(Cell::new(scene.joystick_3_4.is_some()));
    // Whether the joystick is held now, by the pointer: a lander that starts
    // again meanwhile is being flown, and the joystick does not beckon.
    let holding = Rc::new(Cell::new(false));
    // Whether a hand has flown the lander since it last started again: taken
    // hold of the joystick, or switched Autoland off. See `flown`.
    let handled = Rc::new(Cell::new(false));
    pane.set_has_joystick_3_4(scene.joystick_3_4.is_some());
    {
        let held = Rc::clone(&scene);
        let weak = ui.as_weak();
        let beckon = Rc::clone(&beckoning);
        pane.on_pause_clicked(move || {
            beckon.set(false);
            let now = Instant::now();
            if held.world.paused() {
                held.world.resume(now);
            } else {
                held.world.pause(now);
            }
            if let Some(ui) = weak.upgrade() {
                ui.global::<LanderScene>().set_paused(held.world.paused());
            }
        });
    }
    if let Some(stick) = scene.joystick_3_4 {
        let held = Rc::clone(&scene);
        let flying = Rc::clone(&pilot);
        let weak = ui.as_weak();
        let beckon = Rc::clone(&beckoning);
        let hand = Rc::clone(&handled);
        pane.on_autoland_clicked(move || {
            beckon.set(false);
            let Some(ui) = weak.upgrade() else { return };
            let mut flying = flying.borrow_mut();
            if flying.take().is_some() {
                // Let go of, as a pilot letting go would.
                hand.set(true);
                hold_stick(&ui, &held, stick, (0.0, 0.0));
            } else {
                *flying = Some(Autopilot::default());
            }
            ui.global::<LanderScene>().set_autoland(flying.is_some());
        });
    }
    if let Some(stick) = scene.joystick_3_4 {
        let held = Rc::clone(&scene);
        let flying = Rc::clone(&pilot);
        let weak = ui.as_weak();
        let beckon = Rc::clone(&beckoning);
        let hold = Rc::clone(&holding);
        let hand = Rc::clone(&handled);
        pane.on_stick_moved(move |dx, dy| {
            // Paused, the joystick takes nothing: the window does not take
            // hold of it either.
            if held.world.paused() {
                return;
            }
            beckon.set(false);
            hold.set(true);
            hand.set(true);
            // The pilot takes over from the autopilot.
            if flying.borrow_mut().take().is_some() {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<LanderScene>().set_autoland(false);
                }
            }
            let (x, y, dot_x, dot_y) = axes(dx, dy);
            let now = Instant::now();
            let drive = |terminal, value| {
                held.world.drive_by_hand(
                    Place {
                        component: stick,
                        terminal,
                    },
                    value,
                    now,
                )
            };
            drive(SET_X, x);
            drive(SET_Y, y);
            if let Some(ui) = weak.upgrade() {
                let pane = ui.global::<LanderScene>();
                pane.set_dot_x(dot_x);
                pane.set_dot_y(dot_y);
            }
        });
        let held = Rc::clone(&scene);
        let weak = ui.as_weak();
        let hold = Rc::clone(&holding);
        pane.on_stick_released(move || {
            hold.set(false);
            let now = Instant::now();
            for terminal in [SET_X, SET_Y] {
                held.world.drive_by_hand(
                    Place {
                        component: stick,
                        terminal,
                    },
                    0.0,
                    now,
                );
            }
            if let Some(ui) = weak.upgrade() {
                let pane = ui.global::<LanderScene>();
                pane.set_dot_x(0.0);
                pane.set_dot_y(0.0);
            }
        });
    }

    // A sleigh's sounds: on as the pane opens, unless there is no sound
    // output, which is said once, the pane going on silent. See `sound`.
    let player = (scene.figures.appearance == Appearance::Sleigh)
        .then(|| match sound::Player::start() {
            Ok(player) => Some(Rc::new(player)),
            Err(e) => {
                eprintln!("tcs-sim: Xmas Lander plays no sound: {e}");
                None
            }
        })
        .flatten();
    pane.set_sound_shown(player.is_some());
    pane.set_sound_on(true);
    if let Some(player) = &player {
        let player = Rc::clone(player);
        let weak = ui.as_weak();
        pane.on_sound_clicked(move || {
            let Some(ui) = weak.upgrade() else { return };
            let pane = ui.global::<LanderScene>();
            let on = !pane.get_sound_on();
            player.set_on(on);
            pane.set_sound_on(on);
        });
    }

    // The window's own clock, which its flashing lights -- the pad's and
    // the beckoning joystick's -- are timed by (the lander's strobes are
    // the vehicle's, flashed by its lights input): it
    // stands still while the world is paused, so that none of them changes
    // then, and goes on from where it stood.
    let blinking = Cell::new(0.0_f64);
    let looked = Cell::new(Instant::now());
    show(&pane, &scene, 0.0);
    let timer = slint::Timer::default();
    {
        let weak = ui.as_weak();
        let scene = Rc::clone(&scene);
        // How the lander was when last looked at, crashed, landed or
        // flying, and the fuel it had, which only a restart raises.
        let was = Cell::new(Stopped::Flying);
        let had_fuel = Cell::new(f64::INFINITY);
        // The flight being followed, for its landing's rating: see
        // `followed` and landing_rating.rs.
        let flight = Cell::new(Followed::Waiting);
        // When, on the window's clock, the last rating began to fade: from
        // the moment the lander starts again or lifts off after it. None
        // while it is shown whole, or not shown.
        let fading_since: Cell<Option<f64>> = Cell::new(None);
        // Whether the page shows none of the panels -- neither those beside
        // the pane nor another window -- as it last said; and whether it
        // is saying yet. Never, on Linux. See tcs_ui::windows::watch_view.
        let panels_hidden = Rc::new(Cell::new(false));
        let watching = Cell::new(false);
        // What the sleigh's sounds are cued by: see `sound::Cues`.
        let mut cues = sound::Cues::default();
        timer.start(slint::TimerMode::Repeated, REFRESH, move || {
            let Some(ui) = weak.upgrade() else { return };
            let now = Instant::now();
            if !scene.world.paused() {
                let gone = now.saturating_duration_since(looked.get());
                blinking.set(blinking.get() + gone.as_secs_f64());
            }
            looked.set(now);
            let seconds = blinking.get();
            show(&ui.global::<LanderScene>(), &scene, seconds);
            fly(&ui, &scene, &pilot);
            let out =
                scene.world.glance_component(scene.lander, Instant::now());
            let now = if out[CRASHED] > 0.5 {
                Stopped::Crashed
            } else if out[LANDED] > 0.5 {
                Stopped::Pad
            } else {
                Stopped::Flying
            };
            let before = was.replace(now);
            if let Some(player) = &player {
                let landed = before == Stopped::Flying && now == Stopped::Pad;
                let crashed =
                    before != Stopped::Crashed && now == Stopped::Crashed;
                let cued = cues.bells(&scene.figures, seconds);
                for cue in
                    cued.into_iter().chain(sound::on_touchdown(landed, crashed))
                {
                    player.play(cue);
                }
            }
            let refuelled = out[FUEL] > had_fuel.replace(out[FUEL]) + 1e-9;
            let after_crash = before == Stopped::Crashed && now != before;
            let restarted = after_crash || refuelled;
            if restarted {
                // Started again. After a crash or from the pad, which is how
                // the lander starts again by itself, the autopilot flies the
                // next flight, so that a booth nobody is at flies itself;
                // taking hold of the joystick hands it back. A visitor who
                // flew any of the last flight by hand keeps the next, even
                // having let go at touchdown.
                let idle = pilot.borrow().is_none()
                    && !holding.get()
                    && scene.joystick_3_4.is_some();
                if flown(before, idle, handled.get()) {
                    *pilot.borrow_mut() = Some(Autopilot::default());
                    ui.global::<LanderScene>().set_autoland(true);
                }
                // The new flight is a hand's from its start only if the
                // joystick is held as it starts.
                handled.set(holding.get());
                // Nobody has done anything since it started again, so the
                // joystick beckons, whoever flies it, until someone takes
                // hold of the joystick or presses a button.
                if !holding.get() && scene.joystick_3_4.is_some() {
                    beckoning.set(true);
                }
            }
            // Rated after the restart has chosen who flies, so that a flight
            // Autoland starts is followed as Autoland's from its first look,
            // and the hand that takes it later is where it is rated from.
            rate(
                &ui,
                &scene,
                &out,
                (before, now),
                pilot.borrow().is_some(),
                restarted,
                (&flight, &fading_since),
                seconds,
            );
            let pane = ui.global::<LanderScene>();
            pane.set_beckon(beckoning.get());
            pane.set_beckon_lit(beckoning.get() && beckon_lit(seconds));
            regions(&ui);
            // What the page shows, said by the page as it changes: asked
            // for once the window's canvas is there to be watched.
            if !watching.get() {
                let hidden = Rc::clone(&panels_hidden);
                let weak = ui.as_weak();
                watching.set(tcs_ui::windows::watch_view(&ui, move |view| {
                    let right = weak.upgrade().map_or(0.0, |ui| {
                        ui.global::<LanderScene>().get_pane_right()
                    });
                    hidden.set(panels_out_of_view(view, right));
                }));
            }
            let flown_by_hand = pilot.borrow().is_none()
                && now == Stopped::Flying
                && scene.joystick_3_4.is_some();
            pane.set_hint(
                panels_hidden.get()
                    && !flown_by_hand
                    && scene.joystick_3_4.is_some(),
            );
        });
    }
    timer
}

/// How long the last landing's rating takes to fade, once the lander has
/// started again, in seconds of the window's clock.
const RATING_FADES: f64 = 3.0;

/// How long Autoland may fly a flight from its start before its landing
/// is rated as made with it, in seconds of the window's clock: a flight
/// that starts by itself is Autoland's until someone takes the joystick,
/// and taking it at once is flying it by hand.
const AUTOLAND_GRACE: f64 = 2.0;

/// A flight being followed, for its landing's rating.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Flight {
    /// What the landing is rated from: the lander as the joystick was
    /// first taken, or as the flight began where nobody has taken it.
    from: rating::State,
    /// When the flight began, on the window's clock: at the lander's start.
    began: f64,
    /// Whether a hand has flown it since it began.
    handed: bool,
    /// Whether Autoland has flown it after its first [`AUTOLAND_GRACE`].
    assisted: bool,
    /// Whether Autoland flew it at the last look: it flew it from then
    /// until this one.
    autoland: bool,
}

/// What is followed of the lander, for its landing's rating.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Followed {
    /// Nothing yet: the next flight to begin is followed, as the lander
    /// starts, or lifts off other than after a landing.
    Waiting,
    /// A flight, to rate as it lands.
    Rated(Flight),
    /// Nothing until the lander starts again: it has lifted off after a
    /// landing, whose rating it has begun to fade, and what it does
    /// until then is not rated.
    Unrated,
}

/// A landing to rate: what from, and whether Autoland flew it after its
/// first [`AUTOLAND_GRACE`].
#[derive(Debug, Clone, Copy, PartialEq)]
struct Landing {
    /// What it is rated from: see [`Flight::from`].
    from: rating::State,
    /// Whether Autoland helped: see [`Flight::assisted`].
    assisted: bool,
}

/// Follows a flight from one look at the lander to the next: begins one as
/// the lander starts, notes the first hand on the joystick and Autoland
/// flying past its grace, and ends it as the lander lands, crashes or starts
/// again. A lift-off after a landing begins nothing: no flight is rated
/// until the lander starts again.
///
/// # Arguments
///
/// * `flight`        - What was followed so far.
/// * `(before, now)` - How the lander was at the last look, and how it is.
/// * `autoland`      - Whether Autoland flies it now.
/// * `restarted`     - Whether it has just started again.
/// * `state`         - The lander now.
/// * `seconds`       - The window's clock, which stops while paused.
///
/// # Returns
///
/// What is followed now, and the landing to rate, where it has just
/// landed.
fn followed(
    flight: Followed,
    (before, now): (Stopped, Stopped),
    autoland: bool,
    restarted: bool,
    state: rating::State,
    seconds: f64,
) -> (Followed, Option<Landing>) {
    let flight = if restarted { Followed::Waiting } else { flight };
    let landing = match flight {
        Followed::Rated(f)
            if before == Stopped::Flying && now == Stopped::Pad =>
        {
            Some(Landing {
                from: f.from,
                assisted: f.assisted,
            })
        }
        _ => None,
    };
    if now != Stopped::Flying {
        let kept = match flight {
            Followed::Unrated => Followed::Unrated,
            _ => Followed::Waiting,
        };
        return (kept, landing);
    }
    let mut f = match flight {
        Followed::Rated(f) => f,
        Followed::Unrated => return (Followed::Unrated, None),
        Followed::Waiting if before == Stopped::Pad && !restarted => {
            return (Followed::Unrated, None);
        }
        Followed::Waiting => Flight {
            from: state,
            began: seconds,
            handed: !autoland,
            assisted: false,
            autoland,
        },
    };
    if !autoland && !f.handed {
        f.from = state;
        f.handed = true;
    }
    // Flying it now, or since the last look up to this one: a hand taking
    // it at three seconds took it from Autoland that had flown it past two.
    if (autoland || f.autoland) && seconds - f.began > AUTOLAND_GRACE {
        f.assisted = true;
    }
    f.autoland = autoland;
    (Followed::Rated(f), landing)
}

/// Rates each landing, and fades the rating once the lander starts again or
/// lifts off: see landing_rating.rs.
///
/// A landing is rated from the moment a hand first took the lander --
/// from Autoland, as the joystick was taken hold of, or as it started with
/// Autoland off -- or from the start of the flight where no hand did. Where
/// Autoland flew it after its first [`AUTOLAND_GRACE`] the rating says so:
/// *w/ Autoland*. A crash is not rated, and nor is a landing after a
/// lift-off from the pad: rating begins again with the next start.
///
/// # Arguments
///
/// * `ui`             - The window.
/// * `scene`          - The lander's world and figures.
/// * `out`            - The lander's outputs, as just looked at.
/// * `states`         - How it was at the last look, and how it is now.
/// * `autoland`       - Whether Autoland flies it now.
/// * `restarted`      - Whether it has just started again.
/// * `(flight, fade)` - The flight followed, and when the last rating began
///                      to fade.
/// * `seconds`        - The window's clock, which stops while paused.
#[allow(clippy::too_many_arguments)]
fn rate(
    ui: &MainWindow,
    scene: &Scene,
    out: &[f64],
    states: (Stopped, Stopped),
    autoland: bool,
    restarted: bool,
    (flight, fade): (&Cell<Followed>, &Cell<Option<f64>>),
    seconds: f64,
) {
    let pane = ui.global::<LanderScene>();
    let state = rating::State {
        at: (out[X], out[Y]),
        velocity: (out[VELOCITY_X], out[VELOCITY_Y]),
        mass: rating::mass_with(&scene.figures, out[FUEL]),
    };
    let (next, landing) =
        followed(flight.get(), states, autoland, restarted, state, seconds);
    flight.set(next);
    if let Some(landing) = landing {
        let share = rating::rating(&scene.figures, &landing.from, state.mass);
        let with = if landing.assisted { " w/ Autoland" } else { "" };
        pane.set_rating(
            format!("Efficiency {:.0}%{with}", share * 100.0).into(),
        );
        pane.set_rating_shown(1.0);
        fade.set(None);
        give_rating(scene, share, landing.assisted, out[RATED]);
    }
    let lifted = states == (Stopped::Pad, Stopped::Flying);
    if (restarted || lifted)
        && pane.get_rating_shown() > 0.0
        && fade.get().is_none()
    {
        fade.set(Some(seconds));
    }
    if let Some(since) = fade.get() {
        let left = still_shown(since, seconds);
        pane.set_rating_shown(left);
        if left <= 0.0 {
            fade.set(None);
        }
    }
}

/// Gives the lander a landing's rating, as the window shows it, for its
/// `ratings` to send down: drives `rating` and `rating_autoland`, then
/// `rated` to the count after the one it holds, which takes them.
///
/// # Arguments
///
/// * `scene`    - The lander's world.
/// * `share`    - The rating, a share of one.
/// * `autoland` - Whether Autoland helped fly the landing.
/// * `count`    - The count `rated` holds now.
fn give_rating(scene: &Scene, share: f64, autoland: bool, count: f64) {
    let now = Instant::now();
    let drive = |terminal, value| {
        scene.world.drive_by_hand(
            Place {
                component: scene.lander,
                terminal,
            },
            value,
            now,
        );
    };
    drive(RATING, share);
    drive(RATING_AUTOLAND, f64::from(u8::from(autoland)));
    drive(RATED, count.rem_euclid(255.0) + 1.0);
}

/// How much of a fading rating is still drawn.
///
/// # Arguments
///
/// * `since`   - When it began to fade, on the window's clock.
/// * `seconds` - The window's clock now.
///
/// # Returns
///
/// From one, as it begins, to nought, [`RATING_FADES`] seconds later.
fn still_shown(since: f64, seconds: f64) -> f32 {
    (1.0 - (seconds - since) / RATING_FADES).clamp(0.0, 1.0) as f32
}

/// Says whether a page shows none of tcs-sim's panels: nothing of its
/// window right of the lander's pane on the screen, and no other window
/// either -- the ground's, below.
///
/// # Arguments
///
/// * `view`  - What of the window the page shows.
/// * `right` - Where the lander's pane ends, in the window's logical
///             pixels.
///
/// # Returns
///
/// Whether none is shown.
fn panels_out_of_view(view: tcs_ui::windows::InView, right: f32) -> bool {
    let seen = view.seen;
    let beside = seen.width > 0.0 && seen.x + seen.width > right + 1.0;
    !beside && !view.others
}

/// How the lander was before it started again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stopped {
    /// Crashed.
    Crashed,
    /// Landed, on the pad.
    Pad,
    /// Flying: started again by a restart in flight.
    Flying,
}

/// Says whether the autopilot flies the lander as it starts again: after a
/// crash or from the pad, which is how the lander starts again by itself,
/// and only while nobody flies it, nor flew any of the flight just ended:
/// a visitor who let go at touchdown keeps the next flight, and a booth
/// left alone flies itself again once a flight nobody flew has ended.
///
/// # Arguments
///
/// * `before`  - How it was before it started again.
/// * `idle`    - Whether nobody flies it now, neither the autopilot nor a
///               hand on the joystick, and there is a joystick.
/// * `handled` - Whether a hand flew any of the flight just ended: took
///               hold of the joystick, or switched Autoland off.
///
/// # Returns
///
/// Whether the autopilot takes it.
fn flown(before: Stopped, idle: bool, handled: bool) -> bool {
    matches!(before, Stopped::Crashed | Stopped::Pad) && idle && !handled
}

/// How far round the joystick a touch is the joystick's, in logical
/// pixels: as far as a press takes hold of it, `Joystick34`'s `grab`.
const FINGERTIP: f32 = 22.0;

/// How often the beckoning joystick's square flashes, in seconds, and for
/// how much of each it is lit.
const BECKON_EVERY: f64 = 1.0;
const BECKON_FOR: f64 = 0.5;

/// Whether the beckoning joystick's square is lit at a moment.
///
/// # Arguments
///
/// * `seconds` - The window's time, in seconds; tcs-sim's stops while
///               paused.
///
/// # Returns
///
/// Whether it is lit.
pub fn beckon_lit(seconds: f64) -> bool {
    seconds.rem_euclid(BECKON_EVERY) < BECKON_FOR
}

/// Tells a web page which part of tcs-sim's window must fit on a small
/// screen -- from the window's top left to the far corner of the lander's
/// pane, its picture and its controls -- and that the joystick keeps the
/// touches that start on it: the panels beside the pane are scrolled to.
/// Nothing on Linux. See `tcs_ui::windows::regions`.
///
/// # Arguments
///
/// * `ui` - tcs-sim's window.
fn regions(ui: &MainWindow) {
    use tcs_ui::windows::Area;

    let pane = ui.global::<LanderScene>();
    tcs_ui::windows::regions(
        ui,
        Area {
            x: 0.0,
            y: 0.0,
            width: pane.get_pane_right(),
            height: pane.get_pane_bottom(),
        },
        // With a fingertip's reach round it, where a press takes hold
        // of the stick as well: see `Joystick34`'s `grab`.
        Area {
            x: pane.get_stick_left() - FINGERTIP,
            y: pane.get_stick_top() - FINGERTIP,
            width: pane.get_stick_width() + 2.0 * FINGERTIP,
            height: pane.get_stick_height() + 2.0 * FINGERTIP,
        },
    );
}

/// Has the autopilot, while it flies the lander, hold the joystick where it
/// wants it; and lets go, and stops it, once the lander has landed, so that
/// whoever is there can fly it off the pad and land again while the lander
/// waits there; the lander starts again once its pad wait has run, and the
/// autopilot flies that flight: see [`flown`]. While the lander lies
/// crashed it lets go and waits, and flies again from the start once the
/// lander starts again -- by Restart, or by itself after its pause -- so
/// that Autoland pressed during a crash is not lost.
/// Nothing while the world is paused.
///
/// # Arguments
///
/// * `ui`    - tcs-sim's window.
/// * `scene` - The world's lander.
/// * `pilot` - The autopilot, while it flies.
fn fly(ui: &MainWindow, scene: &Scene, pilot: &RefCell<Option<Autopilot>>) {
    let Some(stick) = scene.joystick_3_4 else {
        return;
    };
    let mut flying = pilot.borrow_mut();
    let Some(autopilot) = flying.as_mut() else {
        return;
    };
    if scene.world.paused() {
        return;
    }
    let out = scene.world.glance_component(scene.lander, Instant::now());
    if out[LANDED] > 0.5 {
        hold_stick(ui, scene, stick, (0.0, 0.0));
        *flying = None;
        ui.global::<LanderScene>().set_autoland(false);
        return;
    }
    if out[CRASHED] > 0.5 {
        // Afresh for the next flight, whatever it had worked out of this.
        *autopilot = Autopilot::default();
        hold_stick(ui, scene, stick, (0.0, 0.0));
        return;
    }
    let axes = autopilot.steer(&scene.figures, &out);
    hold_stick(ui, scene, stick, axes);
}

/// Draws what does not move: the display's size, the ground, the pad, a
/// chimney the pad may be the top of, and the stars.
///
/// # Arguments
///
/// * `pane`   - The lander's pane, in tcs-sim's window.
/// * `f`      - The lander's figures.
pub(crate) fn draw_landscape(pane: &LanderScene<'_>, f: &Resolved) {
    pane.set_world_width(f.width as f32);
    pane.set_world_height(f.height as f32);
    pane.set_ground(slint::Image::from_rgba8(ground_picture(f)));
    pane.set_pad(pad(f).into());
    pane.set_pad_lights(pad_lights(f).into());
    pane.set_skies(sky_model(sky(f)));
    pane.set_sleigh(f.appearance == Appearance::Sleigh);
    let part = |(commands, fill): (String, slint::Color)| crate::PicturePart {
        commands: commands.into(),
        fill,
    };
    pane.set_picture(picture_model(f, part));
    pane.set_chimney(chimney_model(f, part));
    pane.set_sacks(sack_pictures(f, part, |parts| crate::SackPicture {
        parts,
    }));
    let [rightward, leftward] =
        reindeer_pictures(f, part, |parts, nose, glow| {
            crate::ReindeerPicture { parts, nose, glow }
        });
    pane.set_reindeer_rightward(rightward);
    pane.set_reindeer_leftward(leftward);
}

/// A sleigh's reindeer, drawn once facing right and once facing left, as
/// a window's pictures of it: each at the middle of the display, which
/// the pane moves to where the reindeer flies. Each window has its own
/// types for a part and a picture, which Slint makes for it, and so says
/// how each is made.
///
/// # Arguments
///
/// * `f`       - The lander's figures.
/// * `part`    - Makes a window's part from its commands and its colour.
/// * `picture` - Makes a window's picture from its parts, its nose and
///               the glow about its nose.
///
/// # Returns
///
/// The reindeer facing right, and facing left.
pub fn reindeer_pictures<P: Clone + 'static, R>(
    f: &Resolved,
    part: impl Fn((String, slint::Color)) -> P,
    picture: impl Fn(
        slint::ModelRc<P>,
        slint::SharedString,
        slint::SharedString,
    ) -> R,
) -> [R; 2] {
    [false, true].map(|leftward| {
        let drawn = sleigh_view::reindeer_picture(f, leftward);
        picture(
            model_of(coloured(drawn.parts), &part),
            drawn.nose.into(),
            drawn.glow.into(),
        )
    })
}

/// The lander's picture in colour as a window's model of it: see
/// [`sleigh_picture`]. Each window has its own type for a part, which
/// Slint makes for it, and so says how a part becomes one.
///
/// # Arguments
///
/// * `f`    - The lander's figures.
/// * `part` - Makes a window's part from its commands and its colour.
///
/// # Returns
///
/// The model.
pub fn picture_model<T: Clone + 'static>(
    f: &Resolved,
    part: impl Fn((String, slint::Color)) -> T,
) -> slint::ModelRc<T> {
    model_of(sleigh_picture(f), part)
}

/// A sleigh's sack of presents at each of its sizes, from the emptiest to
/// a full one, drawn once at the middle of the display as the sleigh's
/// picture is, as a window's models of them, one picture a size; none for
/// a lander. The frame says which shows, by the fuel left. Each window has
/// its own types for a part and a picture, which Slint makes for it, and
/// so says how each is made.
///
/// # Arguments
///
/// * `f`       - The lander's figures.
/// * `part`    - Makes a window's part from its commands and its colour.
/// * `picture` - Makes a window's picture from its parts.
///
/// # Returns
///
/// The pictures, a model of them.
pub fn sack_pictures<P: Clone + 'static, S: Clone + 'static>(
    f: &Resolved,
    part: impl Fn((String, slint::Color)) -> P,
    picture: impl Fn(slint::ModelRc<P>) -> S,
) -> slint::ModelRc<S> {
    let sizes: Vec<S> = if f.appearance == Appearance::Sleigh {
        (0..sleigh_view::SACK_SIZES)
            .map(|size| {
                let drawn = sleigh_view::sack(f, middle(f), size);
                picture(model_of(coloured(drawn), &part))
            })
            .collect()
    } else {
        Vec::new()
    };
    slint::ModelRc::new(slint::VecModel::from(sizes))
}

/// The chimney the pad is the top of, as a window's model of it: see
/// [`chimney_picture`]. Each window has its own type for a part, which
/// Slint makes for it, and so says how a part becomes one.
///
/// # Arguments
///
/// * `f`    - The lander's figures.
/// * `part` - Makes a window's part from its commands and its colour.
///
/// # Returns
///
/// The model.
pub fn chimney_model<T: Clone + 'static>(
    f: &Resolved,
    part: impl Fn((String, slint::Color)) -> T,
) -> slint::ModelRc<T> {
    model_of(coloured(chimney_picture(f)), part)
}

/// Parts of a picture as a window's model of them.
///
/// # Arguments
///
/// * `parts` - Each part's commands and colour, back to front.
/// * `part`  - Makes a window's part from its commands and its colour.
///
/// # Returns
///
/// The model.
fn model_of<T: Clone + 'static>(
    parts: Vec<(String, slint::Color)>,
    part: impl Fn((String, slint::Color)) -> T,
) -> slint::ModelRc<T> {
    let parts: Vec<T> = parts.into_iter().map(part).collect();
    slint::ModelRc::new(slint::VecModel::from(parts))
}

/// Brings the window up to the world, and the lights to whether they are lit
/// now.
///
/// # Arguments
///
/// * `pane`    - The lander's pane, in tcs-sim's window.
/// * `scene`   - The world's lander.
/// * `seconds` - The window's time, in seconds; tcs-sim's stops while
///               paused.
fn show(pane: &LanderScene<'_>, scene: &Scene, seconds: f64) {
    let now = Instant::now();
    let out = scene.world.glance_component(scene.lander, now);
    let frame = scene.watch.borrow_mut().frame(
        &scene.figures,
        &out,
        scene.world.seconds(now),
        seconds,
    );
    set_frame(pane, &frame);
}

/// How a speed toward a touchdown limit stands against it, for the pane to
/// warn by: in words, which lander.slint sets in a colour that goes with them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Touchdown {
    /// Within [`CLOSE`] of the limit, or going away from the ground.
    #[default]
    Ok,
    /// Past [`CLOSE`] of it, and within it.
    Close,
    /// Faster than the limit: a touchdown now would be a crash.
    TooFast,
}

/// The share of a touchdown limit past which a speed is close to it.
pub const CLOSE: f64 = 0.75;

impl Touchdown {
    /// How a speed stands against a limit.
    ///
    /// # Arguments
    ///
    /// * `speed` - The speed toward the ground or across, in metres a
    ///             second: nought or less is away from the ground.
    /// * `limit` - The limit, in metres a second.
    ///
    /// # Returns
    ///
    /// Where it stands.
    pub fn of(speed: f64, limit: f64) -> Touchdown {
        if speed > limit {
            Touchdown::TooFast
        } else if speed > CLOSE * limit {
            Touchdown::Close
        } else {
            Touchdown::Ok
        }
    }

    /// What the pane says of it.
    ///
    /// # Returns
    ///
    /// The words.
    pub fn said(self) -> &'static str {
        match self {
            Touchdown::Ok => "ok",
            Touchdown::Close => "close",
            Touchdown::TooFast => "too fast",
        }
    }
}

/// What the lander's pane shows at a moment that moves: every picture and
/// every word, worked out from the lander's outputs, for a window to be set
/// from. tcs-sim's window sets its pane from the world's lander; a ground
/// station sets its own from what the vehicles send down.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    /// How the lander's speed along X stands against the touchdown limit
    /// across, `landing_drift`: see [`Touchdown`].
    pub touchdown_x: Touchdown,
    /// How its speed down stands against the limit down, `landing_speed`.
    pub touchdown_y: Touchdown,
    /// While it stands on the pad or lies crashed, the whole seconds left
    /// before it starts again by itself, its pad wait or its pause run;
    /// `None` while it flies.
    pub countdown: Option<u32>,
    /// The lander's single lines, as picture commands; empty while it has
    /// crashed.
    pub lander_lines: String,
    /// Its shapes, filled.
    pub lander_shapes: String,
    /// Its green light.
    pub lander_green: String,
    /// Its white strobes.
    pub lander_strobes: String,
    /// The bottom engine's plume: its glow, its core, and how hard it
    /// fires, from nought to one.
    pub plume_glow: String,
    /// The bottom engine's plume's core.
    pub plume_core: String,
    /// How hard the bottom engine fires.
    pub plume_strength: f32,
    /// The side thruster's plume's glow.
    pub side_plume_glow: String,
    /// The side thruster's plume's core.
    pub side_plume_core: String,
    /// How hard the side thruster fires.
    pub side_plume_strength: f32,
    /// The fireball's outer cloud, after a crash.
    pub fire_outer: String,
    /// The fireball's flame.
    pub fire_flame: String,
    /// The fireball's core.
    pub fire_core: String,
    /// How much of the fireball is left, from one at the crash to nought.
    pub fire_left: f32,
    /// The debris: fragments, or presents and their ribbons.
    pub debris: Debris,
    /// Whether the lander's picture in colour shows: a sleigh's, until it
    /// crashes.
    pub picture_shown: bool,
    /// Which of a sleigh's sack's sizes shows, by the fuel left: see
    /// [`sack_pictures`].
    pub sack_size: i32,
    /// Whether a sleigh's reindeer flies across the sky now.
    pub reindeer_shown: bool,
    /// Whether it flies leftward, and so faces left.
    pub reindeer_flies_left: bool,
    /// Whether its nose is red: one reindeer in seven's.
    pub reindeer_red_nose: bool,
    /// How far it is from the middle of the display, across and up, in
    /// metres: the pane moves its picture, drawn once there, by this much.
    pub reindeer_dx: f32,
    /// Up.
    pub reindeer_dy: f32,
    /// Which of the sky's views shows: nought for a lander, whose sky has
    /// one; for a sleigh, the one its stars' twinkle is at now. See
    /// [`sky_views`].
    pub sky_view: i32,
    /// The smiling face, on a landing.
    pub face: String,
    /// What the lander is doing, in words.
    pub state: &'static str,
    /// The fuel left, from nought to one.
    pub fuel: f32,
    /// Its position, velocity and acceleration, each axis as the pane says
    /// it.
    pub position_x: String,
    /// Y position.
    pub position_y: String,
    /// X velocity.
    pub velocity_x: String,
    /// Y velocity.
    pub velocity_y: String,
    /// X acceleration.
    pub acceleration_x: String,
    /// Y acceleration.
    pub acceleration_y: String,
    /// X thrust, in kilonewtons as [`kilonewtons`] shows it: see
    /// [`thrust`].
    pub thrust_x: String,
    /// Y thrust, likewise.
    pub thrust_y: String,
    /// Whether the pad's lights are lit.
    pub pad_lit: bool,
    /// Whether the lander's strobes are lit.
    pub strobe_lit: bool,
    /// How far the lander is from the middle of the display, across and
    /// up, in metres: the pane moves its picture of the lander, drawn once
    /// there, by this much, rather than draw it again each frame.
    pub lander_dx: f32,
    /// Up.
    pub lander_dy: f32,
}

impl Watch {
    /// Works out what the pane shows of the lander, from its outputs: a
    /// crash explodes, from the crash until the lander starts again, the
    /// lander gone meanwhile.
    ///
    /// # Arguments
    ///
    /// * `f`         - The lander's figures.
    /// * `out`       - Its terminals' values, in its type's order:
    ///                 [`THROTTLE_X`] to [`LIGHTS`].
    /// * `simulated` - The lander's time now, in seconds, which an
    ///                 explosion is followed by.
    /// * `seconds`   - The window's time, in seconds, which the pad's
    ///                 lights flash by; tcs-sim's stops while paused.
    ///
    /// # Returns
    ///
    /// The frame.
    pub fn frame(
        &mut self,
        f: &Resolved,
        out: &[f64],
        simulated: f64,
        seconds: f64,
    ) -> Frame {
        let picture = self.drawn.get_or_insert_with(|| drawn(f));
        let twinkle = (seconds.max(0.0) * TWINKLES) as u64;
        let mut frame = painted_from(f, out, picture, twinkle);
        frame.pad_lit = pad_lit(seconds);
        frame.strobe_lit = out[LIGHTS] > 0.5;
        if f.appearance == Appearance::Sleigh {
            set_reindeer(&mut frame, f, seconds);
            frame.sky_view = sleigh_view::sky_view_at(seconds) as i32;
        }
        let crashed = out[CRASHED] > 0.5;
        if !crashed {
            self.flying = Some(Flying {
                place: (out[X], out[Y]),
                velocity: (out[VELOCITY_X], out[VELOCITY_Y]),
                fuel: out[FUEL].clamp(0.0, 1.0) * f.fuel,
                thrust: thrust(f, out),
            });
            self.explosion = None;
        } else if !self.crashed {
            self.explosion = self
                .flying
                .and_then(|flying| Explosion::of(f, flying, simulated));
        }
        self.crashed = crashed;
        // Crashed, the readouts stand still at what it crashed with, as the
        // last values sent down do: the lander reports its velocity and
        // acceleration as it hit, and its thrust is as last seen flying.
        if let (true, Some(flying)) = (crashed, self.flying) {
            frame.thrust_x = kilonewtons(flying.thrust.0);
            frame.thrust_y = kilonewtons(flying.thrust.1);
        }
        if let Some(explosion) = self.explosion.as_mut() {
            let t = simulated - explosion.began;
            explosion.follow(f, t);
            let ([outer, flame, core], left, debris) = explosion.pictures(f, t);
            frame.fire_outer = outer;
            frame.fire_flame = flame;
            frame.fire_core = core;
            frame.fire_left = left;
            frame.debris = debris;
            frame.picture_shown = false;
            frame.lander_lines.clear();
            frame.lander_shapes.clear();
            frame.lander_green.clear();
            frame.lander_strobes.clear();
        }
        // Its pad wait on the pad, its pause after a crash.
        let wait = if out[LANDED] > 0.5 {
            Some((f.pad_wait, false))
        } else if crashed {
            Some((f.pause, true))
        } else {
            None
        };
        match wait {
            Some((wait, crash)) => {
                let since = match self.stopped_since {
                    Some((since, was)) if was == crash => since,
                    _ => simulated,
                };
                self.stopped_since = Some((since, crash));
                let left = wait.as_secs_f64() - (simulated - since);
                frame.countdown = Some(left.ceil().max(0.0) as u32);
            }
            None => self.stopped_since = None,
        }
        self.hold_readouts(&mut frame, seconds);
        frame
    }

    /// Keeps a frame's readouts as they were last changed, until
    /// [`READOUTS_EVERY`] has passed or what the lander is doing changes;
    /// then takes them from the frame afresh.
    ///
    /// # Arguments
    ///
    /// * `frame`   - The frame, its readouts new.
    /// * `seconds` - The window's time now.
    fn hold_readouts(&mut self, frame: &mut Frame, seconds: f64) {
        if let Some(kept) = &self.readouts {
            if seconds - kept.at < READOUTS_EVERY && kept.state == frame.state {
                frame.fuel = kept.fuel;
                let [px, py, vx, vy, ax, ay, tx, ty] = kept.values.clone();
                frame.position_x = px;
                frame.position_y = py;
                frame.velocity_x = vx;
                frame.velocity_y = vy;
                frame.acceleration_x = ax;
                frame.acceleration_y = ay;
                frame.thrust_x = tx;
                frame.thrust_y = ty;
                (frame.touchdown_x, frame.touchdown_y) = kept.touchdown;
                return;
            }
        }
        self.readouts = Some(Readouts {
            at: seconds,
            state: frame.state,
            fuel: frame.fuel,
            values: [
                frame.position_x.clone(),
                frame.position_y.clone(),
                frame.velocity_x.clone(),
                frame.velocity_y.clone(),
                frame.acceleration_x.clone(),
                frame.acceleration_y.clone(),
                frame.thrust_x.clone(),
                frame.thrust_y.clone(),
            ],
            touchdown: (frame.touchdown_x, frame.touchdown_y),
        });
    }
}

/// Puts in a frame the reindeer that flies across a sleigh's sky at a
/// moment, if one does: see [`sleigh_view::reindeer_at`].
///
/// # Arguments
///
/// * `frame`   - The frame.
/// * `f`       - The lander's figures.
/// * `seconds` - The window's time, in seconds.
pub(crate) fn set_reindeer(frame: &mut Frame, f: &Resolved, seconds: f64) {
    let Some(reindeer) = sleigh_view::reindeer_at(f, seconds) else {
        frame.reindeer_shown = false;
        return;
    };
    let (mx, my) = sleigh_view::display_middle(f);
    frame.reindeer_shown = true;
    frame.reindeer_flies_left = reindeer.leftward;
    frame.reindeer_red_nose = reindeer.red_nose;
    frame.reindeer_dx = (reindeer.place.0 - mx) as f32;
    frame.reindeer_dy = (reindeer.place.1 - my) as f32;
}

/// Sets a window's lander scene from a frame: every property a frame
/// gives but the pad's lights, which only tcs-sim's window flashes. Each
/// window has its own `LanderScene`, which Slint makes for it from
/// lander.slint, with the same setters but its own type, and so this is
/// a macro rather than a function: one statement of what a frame sets,
/// for tcs-sim's pane and the lander example's ground station alike.
///
/// # Arguments
///
/// * `$scene` - The window's `LanderScene` global.
/// * `$frame` - The [`Frame`] it is to show.
/// * `$state` - The words for what the lander is doing, which the
///              countdown, if any, is put after.
#[macro_export]
macro_rules! set_lander_frame {
    ($scene:expr, $frame:expr, $state:expr) => {{
        let scene = $scene;
        let frame = $frame;
        let state = $state;
        scene.set_lander_lines(frame.lander_lines.as_str().into());
        scene.set_lander_shapes(frame.lander_shapes.as_str().into());
        scene.set_lander_green(frame.lander_green.as_str().into());
        scene.set_lander_strobes(frame.lander_strobes.as_str().into());
        scene.set_lander_dx(frame.lander_dx);
        scene.set_lander_dy(frame.lander_dy);
        scene.set_plume_glow(frame.plume_glow.as_str().into());
        scene.set_plume_core(frame.plume_core.as_str().into());
        scene.set_plume_strength(frame.plume_strength);
        scene.set_side_plume_glow(frame.side_plume_glow.as_str().into());
        scene.set_side_plume_core(frame.side_plume_core.as_str().into());
        scene.set_side_plume_strength(frame.side_plume_strength);
        scene.set_fire_outer(frame.fire_outer.as_str().into());
        scene.set_fire_flame(frame.fire_flame.as_str().into());
        scene.set_fire_core(frame.fire_core.as_str().into());
        scene.set_fire_left(frame.fire_left);
        let [debris, debris_b, debris_c] = &frame.debris.pieces;
        scene.set_debris(debris.as_str().into());
        scene.set_debris_b(debris_b.as_str().into());
        scene.set_debris_c(debris_c.as_str().into());
        scene.set_ribbons(frame.debris.ribbons.as_str().into());
        scene.set_picture_shown(frame.picture_shown);
        scene.set_sack_size(frame.sack_size);
        scene.set_reindeer_shown(frame.reindeer_shown);
        scene.set_reindeer_flies_left(frame.reindeer_flies_left);
        scene.set_reindeer_red_nose(frame.reindeer_red_nose);
        scene.set_reindeer_dx(frame.reindeer_dx);
        scene.set_reindeer_dy(frame.reindeer_dy);
        scene.set_sky_view(frame.sky_view);
        scene.set_face(frame.face.as_str().into());
        scene.set_state(match frame.countdown {
            Some(left) => format!("{state}\nStarting again in {left} s").into(),
            None => state.into(),
        });
        scene.set_touchdown_x(frame.touchdown_x.said().into());
        scene.set_touchdown_y(frame.touchdown_y.said().into());
        scene.set_fuel(frame.fuel);
        scene.set_position_x(frame.position_x.as_str().into());
        scene.set_position_y(frame.position_y.as_str().into());
        scene.set_velocity_x(frame.velocity_x.as_str().into());
        scene.set_velocity_y(frame.velocity_y.as_str().into());
        scene.set_acceleration_x(frame.acceleration_x.as_str().into());
        scene.set_acceleration_y(frame.acceleration_y.as_str().into());
        scene.set_thrust_x(frame.thrust_x.as_str().into());
        scene.set_thrust_y(frame.thrust_y.as_str().into());
        scene.set_strobe_lit(frame.strobe_lit);
    }};
}

/// Sets tcs-sim's pane from a frame: what [`set_lander_frame`] sets,
/// with the words saying when Autoland flies it, and the pad's lights.
///
/// # Arguments
///
/// * `pane`  - The lander's pane, in tcs-sim's window.
/// * `frame` - What it is to show.
pub(crate) fn set_frame(pane: &LanderScene<'_>, frame: &Frame) {
    crate::set_lander_frame!(
        pane,
        frame,
        said(frame.state, pane.get_autoland())
    );
    pane.set_pad_lit(frame.pad_lit);
}

/// The lander as its outputs say it is, before any explosion and with its
/// lights unlit.
///
/// # Arguments
///
/// * `f`   - The lander's figures.
/// * `out` - Its terminals' values, in its type's order.
///
/// # Returns
///
/// The frame.
#[cfg(test)]
fn painted(f: &Resolved, out: &[f64]) -> Frame {
    painted_from(f, out, &drawn(f), 0)
}

/// The lander as its outputs say it is, its picture already drawn.
///
/// # Arguments
///
/// * `f`       - The lander's figures.
/// * `out`     - Its terminals' values, in its type's order.
/// * `picture` - The lander, drawn once at the middle of the display.
/// * `twinkle` - Which twinkle a sleigh's sparkles are at: see
///               [`TWINKLES`].
///
/// # Returns
///
/// The frame.
fn painted_from(
    f: &Resolved,
    out: &[f64],
    picture: &Drawn,
    twinkle: u64,
) -> Frame {
    let place = (out[X], out[Y]);
    let (mx, my) = middle(f);
    // The plumes, drawn with the lander at the middle of the display and
    // moved with it, each throttle taken to the nearest of its steps: so
    // there are only so many plumes, and one held steady is the same
    // picture frame after frame, which the renderer keeps.
    let mut held = out.to_vec();
    held[X] = mx;
    held[Y] = my;
    held[THROTTLE_X] = plume_step(out[THROTTLE_X]);
    held[THROTTLE_Y] = plume_step(out[THROTTLE_Y]);
    let ([glow, core, side_glow, side_core], main, side) = match f.appearance {
        Appearance::Lander => plumes(f, &held),
        Appearance::Sleigh => sparkle_plumes(f, &held, twinkle),
    };
    let landed = out[LANDED] > 0.5;
    Frame {
        lander_lines: picture.lines.clone(),
        lander_shapes: picture.shapes.clone(),
        lander_green: picture.green.clone(),
        lander_strobes: picture.strobes.clone(),
        lander_dx: (place.0 - mx) as f32,
        lander_dy: (place.1 - my) as f32,
        plume_glow: glow,
        plume_core: core,
        plume_strength: main,
        side_plume_glow: side_glow,
        side_plume_core: side_core,
        side_plume_strength: side,
        picture_shown: f.appearance == Appearance::Sleigh,
        sack_size: sleigh_view::sack_size(out[FUEL]) as i32,
        face: if landed {
            face(f, place)
        } else {
            String::new()
        },
        state: match (landed, out[CRASHED] > 0.5, f.appearance) {
            (true, _, Appearance::Lander) => LANDED_SAID,
            (true, _, Appearance::Sleigh) => SLEIGH_LANDED_SAID,
            (false, true, Appearance::Lander) => CRASHED_SAID,
            (false, true, Appearance::Sleigh) => SLEIGH_CRASHED_SAID,
            (false, false, _) => FLYING,
        },
        fuel: out[FUEL] as f32,
        position_x: format!("{:.1}", out[X]),
        position_y: format!("{:.1}", out[Y]),
        velocity_x: format!("{:.2}", out[VELOCITY_X]),
        velocity_y: format!("{:.2}", out[VELOCITY_Y]),
        acceleration_x: format!("{:.3}", out[ACCELERATION_X]),
        acceleration_y: format!("{:.3}", out[ACCELERATION_Y]),
        thrust_x: kilonewtons(thrust(f, out).0),
        thrust_y: kilonewtons(thrust(f, out).1),
        touchdown_x: Touchdown::of(out[VELOCITY_X].abs(), f.landing_drift),
        touchdown_y: Touchdown::of(-out[VELOCITY_Y], f.landing_speed),
        ..Frame::default()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tcsprotocol::node::physical::lander::with_chimney;

    /// Thrust is shown in kilonewtons, to the tenth, and nought unsigned.
    #[test]
    fn thrust_is_shown_in_kilonewtons() {
        assert_eq!(kilonewtons(24000.0), "24.0");
        assert_eq!(kilonewtons(-6000.0), "-6.0");
        assert_eq!(kilonewtons(4800.0), "4.8");
        assert_eq!(kilonewtons(-20.0), "0.0");
        assert_eq!(kilonewtons(0.0), "0.0");
    }

    /// The lander example's figure: a body with its corners cut, a cabin on
    /// it with an antenna, a nozzle under it, and two splayed legs, each
    /// with a strut and a foot. Thirty metres wide and as tall, its feet at
    /// nought.
    pub(crate) const OUTLINE: &str = "-9,9 9,9 11,11 11,16 9,18 -9,18 \
        -11,16 -11,11 -9,9 | -6,18 -7,22 -4,26 4,26 7,22 6,18 | 0,26 0,30 \
        | -2,30 2,30 | -2.5,9 -3.5,5.5 3.5,5.5 2.5,9 | -11,13 -13.5,2 | \
        -9,9 -13.5,2 | -15,0 -12,0 -13.5,2 -15,0 | 11,13 13.5,2 | 9,9 \
        13.5,2 | 15,0 12,0 13.5,2 15,0 m";

    /// The window watches the world without starting it: before a device
    /// asks, what it reads is the world as it stands, and what the joystick
    /// drives is held there, both without the clock starting.
    #[test]
    fn the_window_watches_without_starting_the_world() {
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("lander-sim.yaml");
        let ground = "0,200 200,300 470,90 530,90 800,250 1000,150 m";
        tcsos::fs::write(
            &path,
            format!(
                "simulated_devices: []\nworld:\n  physical:\n    \
                 components:\n      - type lander:\n          - \
                 component: lander\n            dry_mass: 6000 kg\n            \
                 fuel: 2000 kg\n            isp: 311 s\n            \
                 thrust_x: 12000 N\n            thrust_y: 24000 N\n            \
                 gravity: 1.62 m/s2\n            x: 60 m\n            \
                 y: 540 m\n            width: 1000 m\n            \
                 height: 600 m\n            ground: \"{ground}\"\n            \
                 pad: \"470,90 530,90 m\"\n            \
                 outline: \"{OUTLINE}\"\n            \
                 landing_speed: 3.05 m/s\n            \
                 landing_drift: 1.22 m/s\n            pause: 3 s\n      \
                 - type joystick_3_4:\n          - component: stick\n    \
                 connections:\n      - from: stick.x\n        \
                 to: lander.throttle_x\n"
            ),
        )
        .expect("written");
        let sim_file = SimConfigFile::load(&path).expect("it reads");
        let model = sim_file.physical().expect("it resolves").expect("a model");
        let world = World::new(
            &model,
            crate::node::physical::clock::Clock::starting_when_asked(1.0),
            1,
        );
        let lander = model
            .components
            .iter()
            .position(|c| c.name == "lander")
            .expect("the lander");
        let stick = model
            .components
            .iter()
            .position(|c| c.name == "stick")
            .expect("the joystick_3_4");
        let now = Instant::now();
        assert_eq!(world.glance_component(lander, now)[Y], 540.0);
        world.drive_by_hand(
            Place {
                component: stick,
                terminal: SET_X,
            },
            0.5,
            now,
        );
        // The joystick's x, its third terminal, gives out what it was set to.
        assert_eq!(world.glance_component(stick, now)[2], 0.5);
        let later = now + Duration::from_millis(50);
        assert_eq!(
            world.glance_component(lander, later)[Y],
            540.0,
            "the lander fell, so the clock started"
        );
    }

    /// Flying with the autopilot, the pane says autoland is engaged; flying
    /// by hand, landed or crashed, it says what it always has.
    #[test]
    fn autoland_is_said_only_while_flying() {
        assert_eq!(said(FLYING, true), "Flying - autoland engaged");
        assert_eq!(said(FLYING, false), "Flying");
        assert_eq!(said(LANDED_SAID, true), "Landed");
        assert_eq!(said(CRASHED_SAID, true), CRASHED_SAID);
    }

    /// A lander starting again after a crash or from the pad is flown by
    /// the autopilot; while someone flies it, or after a restart in flight,
    /// it is not.
    #[test]
    fn a_restart_by_itself_is_flown_by_the_autopilot() {
        use Stopped::{Crashed, Flying, Pad};
        assert!(flown(Crashed, true, false));
        assert!(flown(Pad, true, false));
        assert!(!flown(Crashed, false, false));
        assert!(!flown(Pad, false, false));
        assert!(!flown(Flying, true, false));
        // A visitor who flew any of the last flight keeps the next, though
        // they let go at touchdown.
        assert!(!flown(Pad, true, true));
        assert!(!flown(Crashed, true, true));
    }

    /// A paused world's joystick still moves when it is driven by hand, so
    /// that the pilot can set it while the world waits.
    #[test]
    fn a_paused_worlds_joystick_moves() {
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("lander-sim.yaml");
        let ground = "0,200 200,300 470,90 530,90 800,250 1000,150 m";
        tcsos::fs::write(
            &path,
            format!(
                "simulated_devices: []\nworld:\n  physical:\n    \
                 components:\n      - type lander:\n          - \
                 component: lander\n            dry_mass: 6000 kg\n            \
                 fuel: 2000 kg\n            isp: 311 s\n            \
                 thrust_x: 12000 N\n            thrust_y: 24000 N\n            \
                 gravity: 1.62 m/s2\n            x: 60 m\n            \
                 y: 540 m\n            width: 1000 m\n            \
                 height: 600 m\n            ground: \"{ground}\"\n            \
                 pad: \"470,90 530,90 m\"\n            \
                 outline: \"{OUTLINE}\"\n            \
                 landing_speed: 3.05 m/s\n            \
                 landing_drift: 1.22 m/s\n            pause: 3 s\n      \
                 - type joystick_3_4:\n          - component: stick\n    \
                 connections:\n      - from: stick.x\n        \
                 to: lander.throttle_x\n"
            ),
        )
        .expect("written");
        let sim_file = SimConfigFile::load(&path).expect("it reads");
        let model = sim_file.physical().expect("it resolves").expect("a model");
        let world = World::new(
            &model,
            crate::node::physical::clock::Clock::starting_when_asked(1.0),
            1,
        );
        let stick = model
            .components
            .iter()
            .position(|c| c.name == "stick")
            .expect("the joystick_3_4");
        let now = Instant::now();
        let _ = world.seconds(now);
        world.pause(now);
        world.drive_by_hand(
            Place {
                component: stick,
                terminal: SET_X,
            },
            0.5,
            Instant::now(),
        );
        assert_eq!(world.glance_component(stick, Instant::now())[2], 0.5);
        let x = Place {
            component: stick,
            terminal: 2,
        };
        assert_eq!(world.read(x, Instant::now()), 0.5);
    }

    /// Draws the lander's pane, landed on a pad over a varied ground,
    /// into a picture, to be looked at: run by hand, with the picture's path
    /// in `LANDER_SHOT`.
    #[test]
    #[ignore = "draws a picture to be looked at: LANDER_SHOT=<path>"]
    fn draw_the_window() {
        use slint::platform::software_renderer::{
            MinimalSoftwareWindow, RepaintBufferType,
        };

        /// A platform whose windows are drawn into memory.
        struct Headless(Rc<MinimalSoftwareWindow>);
        impl slint::platform::Platform for Headless {
            fn create_window_adapter(
                &self,
            ) -> Result<
                Rc<dyn slint::platform::WindowAdapter>,
                slint::PlatformError,
            > {
                Ok(self.0.clone())
            }
        }
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Headless(adapter.clone())))
            .expect("no other platform");
        let outline =
            tcsprotocol::node::physical::lander::lines_of("outline", OUTLINE)
                .expect("the outline reads");
        // LANDER_ZOOM draws a display a tenth the size, for the lander's
        // figure to be seen.
        let zoom = tcsos::env::var("LANDER_ZOOM").is_ok();
        let scale = if zoom { 0.1 } else { 1.0 };
        let f = Resolved {
            width: 1000.0 * scale,
            height: 600.0 * scale,
            ground: vec![
                (0.0, 210.0),
                (90.0, 300.0),
                (180.0, 170.0),
                (300.0, 240.0),
                (420.0, 80.0),
                (480.0, 80.0),
                (600.0, 190.0),
                (720.0, 120.0),
                (850.0, 330.0),
                (1000.0, 200.0),
            ]
            .into_iter()
            .map(|(x, y)| (x * scale, y * scale))
            .collect(),
            pad: 4,
            outline,
            fuel: 2000.0,
            ..Resolved::default()
        };
        // The pane measured first: this platform has one window to draw
        // into, and the probe made after the window would take it over.
        let (width, height) = {
            let probe = LanderProbe::new().expect("a probe");
            (probe.get_pane_width(), probe.get_pane_height())
        };
        let window = MainWindow::new().expect("a window");
        window.set_lander_width(width);
        window.set_lander_height(height);
        let pane = window.global::<LanderScene>();
        draw_landscape(&pane, &f);
        set_frame(
            &pane,
            &painted(
                &f,
                &[
                    0.0,
                    0.0,
                    450.0 * scale,
                    80.0 * scale,
                    0.0,
                    0.0,
                    0.62,
                    if zoom { 0.0 } else { 1.0 },
                    0.0,
                    0.0,
                    0.0,
                ],
            ),
        );
        let (_, _, dot_x, dot_y) = axes(70.0, -40.0);
        pane.set_dot_x(dot_x);
        pane.set_dot_y(dot_y);
        window.show().expect("shown");
        window.window().set_size(slint::PhysicalSize::new(
            window.get_lander_width() as u32 + 16,
            window.get_least_height() as u32,
        ));
        let size = window.window().size();
        let picture = window.window().take_snapshot().expect("drawn");
        let path = tcsos::env::var("LANDER_SHOT").expect("LANDER_SHOT");
        let file = tcsos::fs::File::create(&path).expect("the file");
        let mut png = png::Encoder::new(file, size.width, size.height);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.write_header()
            .and_then(|mut w| w.write_image_data(picture.as_bytes()))
            .expect("written");
    }

    /// A small landscape: flat ground at sixty metres, the pad in the
    /// middle, and a square lander.
    ///
    /// # Returns
    ///
    /// Its figures.
    pub(crate) fn figures() -> Resolved {
        Resolved {
            width: 1000.0,
            height: 600.0,
            ground: vec![
                (0.0, 60.0),
                (470.0, 60.0),
                (530.0, 60.0),
                (1000.0, 60.0),
            ],
            pad: 1,
            outline: vec![vec![(-15.0, 0.0), (15.0, 0.0), (15.0, 30.0)]],
            ..Resolved::default()
        }
    }

    /// A lander's sky is one picture, its stars white; a sleigh's is
    /// `TWINKLE_VIEWS` pictures, which differ, with red and green stars
    /// among the white.
    #[test]
    fn a_sleighs_sky_twinkles_in_colour() {
        let colours =
            |picture: &slint::SharedPixelBuffer<slint::Rgba8Pixel>| {
                picture
                    .as_slice()
                    .iter()
                    .filter(|p| p.a > 0)
                    .map(|p| [p.r, p.g, p.b])
                    .collect::<std::collections::BTreeSet<_>>()
            };
        let lander = figures();
        let still = sky(&lander);
        assert_eq!(still.len(), 1);
        assert_eq!(
            colours(&still[0]),
            [sleigh_view::STAR_WHITE].into_iter().collect()
        );

        let sleigh = Resolved {
            appearance: Appearance::Sleigh,
            ..figures()
        };
        let views = sky(&sleigh);
        assert_eq!(views.len(), sleigh_view::TWINKLE_VIEWS);
        for view in &views {
            let seen = colours(view);
            assert!(seen.contains(&sleigh_view::STAR_RED));
            assert!(seen.contains(&sleigh_view::STAR_GREEN));
            assert!(seen.contains(&sleigh_view::STAR_WHITE));
        }
        assert!(views
            .windows(2)
            .all(|pair| pair[0].as_slice() != pair[1].as_slice()));
    }

    /// A sleigh's frame names the sky's view its twinkle is at; a
    /// lander's is always the one.
    #[test]
    fn a_frame_names_the_sky_view() {
        let out = [0.0; LIGHTS + 1];
        let sleigh = Resolved {
            appearance: Appearance::Sleigh,
            ..figures()
        };
        let later = sleigh_view::TWINKLE_VIEW_SECONDS * 3.5;
        let mut watch = Watch::default();
        assert_eq!(watch.frame(&sleigh, &out, 0.0, later).sky_view, 3);
        let mut watch = Watch::default();
        assert_eq!(watch.frame(&figures(), &out, 0.0, later).sky_view, 0);
    }

    /// The ground is filled down to the bottom of the display, with Y
    /// counted down from the top, its line dark along its top and nothing
    /// above it; and the pad has its two upright marks.
    #[test]
    fn the_landscape_is_drawn_to_the_bottom() {
        let f = figures();
        let picture = ground_picture(&f);
        let (wide, high) = (picture.width(), picture.height());
        let at = |x: u32, y: u32| picture.as_slice()[(y * wide + x) as usize];
        // The ground is sixty metres up a display of 600: a tenth of the
        // picture's height above its bottom.
        let edge = high - high / 10;
        assert_eq!(at(wide / 2, edge - 20).a, 0, "the sky is clear");
        let below = at(wide / 2, (edge + high) / 2);
        assert_eq!(
            (below.r, below.g, below.b, below.a),
            (GROUND_FILL[0], GROUND_FILL[1], GROUND_FILL[2], 255)
        );
        let line = at(wide / 2, edge);
        assert!(line.r < 0x60 && line.a == 255, "{line:?}");
        assert_eq!(pad(&f).matches('M').count(), 3);
        assert!(pad(&f).contains("M 470.00 540.00 L 470.00 528.00"));
    }

    /// Flies a lander by the autopilot against its own physical model, each
    /// command held back a tenth of a second as the vehicles hold it back.
    ///
    /// # Arguments
    ///
    /// * `ground` - The ground's points.
    /// * `pad`    - Where the pad's left end is among them.
    /// * `start`  - Where the lander starts.
    ///
    /// # Returns
    ///
    /// Whether it landed, true, or crashed, false, when, in simulated
    /// seconds, and the share of its tank it had left then, with the
    /// figures it flew by; `None` where it did neither in five minutes.
    fn autoland(
        ground: Vec<Point>,
        pad: usize,
        start: Point,
    ) -> Option<(bool, f64, f64, Resolved)> {
        use crate::node::physical::component::Component;
        use crate::node::physical::lander::Lander;
        let outline =
            tcsprotocol::node::physical::lander::lines_of("outline", OUTLINE)
                .expect("the outline reads");
        let f = Resolved {
            dry_mass: 5500.0,
            fuel: 500.0,
            isp: Duration::from_secs(311),
            thrust_x: 12000.0,
            thrust_y: 48000.0,
            gravity: 1.62,
            start,
            width: 1000.0,
            height: 600.0,
            ground,
            pad,
            outline,
            landing_speed: 3.05,
            landing_drift: 1.22,
            pause: Duration::from_secs(3),
            pad_wait: Duration::from_secs(10),
            appearance: Default::default(),
            chimney: None,
        };
        let mut lander = Lander::new(f.clone());
        let terminals = tcsprotocol::node::physical::lander::TERMINALS.len();
        let mut pilot = Autopilot::default();
        let step = 0.05;
        // What the vehicles have yet to pass on: two steps' worth.
        let mut on_the_way =
            std::collections::VecDeque::from([(0.0, 0.0), (0.0, 0.0)]);
        let mut now = 0.0;
        while now < 300.0 {
            let out: Vec<f64> =
                (0..terminals).map(|t| lander.output(t)).collect();
            if out[LANDED] > 0.5 {
                return Some((true, now, out[FUEL], f));
            }
            if out[CRASHED] > 0.5 {
                return Some((false, now, out[FUEL], f));
            }
            on_the_way.push_back(pilot.steer(&f, &out));
            let (x, y) = on_the_way.pop_front().expect("two steps held");
            let mut inputs = vec![0.0; terminals];
            inputs[0] = x;
            inputs[1] = y;
            lander.hold(&inputs);
            let to = now + step;
            let mut at = now;
            while let Some(event) =
                lander.next_event(at).filter(|event| *event <= to)
            {
                lander.advance(at, event);
                lander.event(event);
                at = event;
            }
            lander.advance(at, to);
            now = to;
        }
        None
    }

    /// The autopilot lands the lander on the shipped landscape, from the
    /// shipped start, and on one with high ground between the start and a
    /// pad at the far side, within the time the fuel lasts.
    #[test]
    fn the_autopilot_lands() {
        let shipped = vec![
            (0.0, 210.0),
            (90.0, 300.0),
            (180.0, 170.0),
            (300.0, 240.0),
            (420.0, 80.0),
            (480.0, 80.0),
            (600.0, 190.0),
            (720.0, 120.0),
            (850.0, 330.0),
            (1000.0, 200.0),
        ];
        let said = autoland(shipped.clone(), 4, (60.0, 540.0));
        assert!(matches!(said, Some((true, ..))), "{said:?}");

        let high = vec![
            (0.0, 100.0),
            (200.0, 350.0),
            (400.0, 50.0),
            (600.0, 250.0),
            (700.0, 30.0),
            (760.0, 30.0),
            (900.0, 200.0),
            (1000.0, 150.0),
        ];
        let said = autoland(high, 4, (60.0, 540.0));
        assert!(matches!(said, Some((true, ..))), "{said:?}");
    }

    /// A landing actually flown is rated as a share, the least that could
    /// have been spent being no more than what was: the least is a lower
    /// bound, and a rating over one would say it was not. The autopilot,
    /// flying from the shipped start, lands well short of the best -- it is
    /// cautious -- and well above nothing.
    #[test]
    fn a_flown_landing_is_rated_as_a_share() {
        let shipped = vec![
            (0.0, 210.0),
            (90.0, 300.0),
            (180.0, 170.0),
            (300.0, 240.0),
            (420.0, 80.0),
            (480.0, 80.0),
            (600.0, 190.0),
            (720.0, 120.0),
            (850.0, 330.0),
            (1000.0, 200.0),
        ];
        let Some((true, _, left, f)) = autoland(shipped, 4, (60.0, 540.0))
        else {
            panic!("the autopilot lands");
        };
        let from = rating::State {
            at: f.start,
            velocity: (0.0, 0.0),
            mass: rating::mass_with(&f, 1.0),
        };
        let touchdown = rating::mass_with(&f, left);
        let exhaust = f.isp.as_secs_f64()
            * crate::node::physical::lander::STANDARD_GRAVITY;
        let used = exhaust * (from.mass / touchdown).ln();
        let least = rating::least(&f, &from, f.thrust_y / touchdown);
        assert!(least <= used, "the least, {least}, over the used, {used}");
        let share = rating::rating(&f, &from, touchdown);
        assert!((0.05..1.0).contains(&share), "{share}");
    }

    /// Follows flights through `followed`, a look at each step: each step
    /// the window's clock, whether Autoland flies, whether the lander has
    /// just started again, and how it is, its place along Y standing for
    /// the look it was taken at.
    ///
    /// # Arguments
    ///
    /// * `steps` - Each look: the clock, Autoland, a restart, and the
    ///             lander's state.
    ///
    /// # Returns
    ///
    /// Each landing, rated or not: None for one that is not.
    fn followed_by(
        steps: &[(f64, bool, bool, Stopped)],
    ) -> Vec<Option<Landing>> {
        let mut flight = Followed::Waiting;
        let mut before = Stopped::Flying;
        let mut landings = Vec::new();
        for (n, &(seconds, autoland, restarted, now)) in
            steps.iter().enumerate()
        {
            let state = rating::State {
                at: (0.0, n as f64),
                velocity: (0.0, 0.0),
                mass: 1000.0,
            };
            let (next, landing) = followed(
                flight,
                (before, now),
                autoland,
                restarted,
                state,
                seconds,
            );
            flight = next;
            if before == Stopped::Flying && now == Stopped::Pad {
                landings.push(landing);
            }
            before = now;
        }
        landings
    }

    /// Follows one flight through `followed`, with no restart in it: see
    /// [`followed_by`].
    ///
    /// # Arguments
    ///
    /// * `steps` - Each look: the clock, Autoland, and the lander's state.
    ///
    /// # Returns
    ///
    /// The first landing's rating, if the flight landed and was rated.
    fn flown_by(steps: &[(f64, bool, Stopped)]) -> Option<Landing> {
        let steps: Vec<_> = steps
            .iter()
            .map(|&(t, a, now)| (t, a, false, now))
            .collect();
        followed_by(&steps).into_iter().flatten().next()
    }

    /// A landing is rated from the first hand on the joystick, and as made
    /// with Autoland where Autoland flew it past its first two seconds:
    /// taken at once, it was flown by hand; taken later, or handed back,
    /// or never taken, Autoland helped. A crash is not rated.
    #[test]
    fn autoland_past_two_seconds_marks_the_rating() {
        use Stopped::{Crashed, Flying, Pad};
        // Taken from Autoland at 1.5 s, the second look, and landed.
        let quick = [
            (0.0, true, Flying),
            (1.5, false, Flying),
            (9.0, false, Flying),
            (10.0, false, Pad),
        ];
        let landed = flown_by(&quick).expect("rated");
        assert!(!landed.assisted, "taken at once");
        assert_eq!(landed.from.at.1, 1.0, "rated from the hand");
        // Taken at 3 s.
        let late = [
            (0.0, true, Flying),
            (3.0, false, Flying),
            (10.0, false, Pad),
        ];
        let landed = flown_by(&late).expect("rated");
        assert!(landed.assisted, "Autoland flew past its grace");
        assert_eq!(landed.from.at.1, 1.0, "still rated from the hand");
        // Flown by hand from the start, Autoland pressed at 8 s.
        let back =
            [(0.0, false, Flying), (8.0, true, Flying), (12.0, true, Pad)];
        let landed = flown_by(&back).expect("rated");
        assert!(landed.assisted);
        assert_eq!(landed.from.at.1, 0.0, "from the start, a hand's");
        // Never taken: Autoland's own landing, rated from the start.
        let alone =
            [(0.0, true, Flying), (5.0, true, Flying), (9.0, true, Pad)];
        let landed = flown_by(&alone).expect("rated");
        assert!(landed.assisted);
        assert_eq!(landed.from.at.1, 0.0);
        // A crash is not rated.
        let crash = [(0.0, false, Flying), (5.0, false, Crashed)];
        assert_eq!(flown_by(&crash), None);
    }

    /// A lift-off after a landing is not rated, nor anything until the
    /// lander starts again, from the pad or after a crash; then the next
    /// flight is, its grace and its hand counted afresh from its start.
    #[test]
    fn a_lift_off_is_not_rated_until_the_next_start() {
        use Stopped::{Crashed, Flying, Pad};
        let again = [
            (0.0, false, false, Flying),
            (5.0, false, false, Pad),
            // Lifted off by hand, and landed again: not rated.
            (9.0, false, false, Flying),
            (12.0, false, false, Pad),
            // Lifted off again, and crashed: still nothing.
            (13.0, false, false, Flying),
            (15.0, false, false, Crashed),
            // Started again after the crash: rated once more, from the
            // start, Autoland's at 20 s within its first two seconds.
            (19.0, false, true, Flying),
            (20.0, true, false, Flying),
            (20.5, false, false, Flying),
            (25.0, false, false, Pad),
            // Started again from the pad: rated too.
            (35.0, false, true, Flying),
            (40.0, false, false, Pad),
        ];
        let landings = followed_by(&again);
        assert_eq!(landings.len(), 4);
        assert!(landings[0].is_some(), "the first landing");
        assert_eq!(landings[1], None, "after a lift-off");
        let third = landings[2].expect("after the crash's restart");
        assert!(!third.assisted, "within the new flight's grace");
        assert_eq!(third.from.at.1, 6.0, "from the restart");
        let fourth = landings[3].expect("after the pad's restart");
        assert_eq!(fourth.from.at.1, 10.0, "from the restart");
    }

    /// A flight Autoland starts at a restart is rated from the hand that
    /// takes it later, not from the start: the restart chooses the pilot
    /// before the flight is followed, so its first look sees Autoland.
    #[test]
    fn a_restart_flown_by_autoland_is_rated_from_the_hand() {
        use Stopped::{Crashed, Flying, Pad};
        let taken = [
            (0.0, false, false, Flying),
            (4.0, false, false, Crashed),
            (8.0, true, true, Flying),
            (9.0, true, false, Flying),
            (12.0, false, false, Flying),
            (20.0, false, false, Pad),
        ];
        let landings = followed_by(&taken);
        let landed = landings[0].expect("rated");
        assert_eq!(landed.from.at.1, 4.0, "from the hand, at 12 s");
        assert!(landed.assisted, "Autoland flew it past two seconds");
    }

    /// A rating fades over three seconds of the window's clock, from whole
    /// to gone, and stays gone.
    #[test]
    fn a_rating_fades_over_three_seconds() {
        assert_eq!(still_shown(10.0, 10.0), 1.0);
        assert!((still_shown(10.0, 11.5) - 0.5).abs() < 1e-6);
        assert_eq!(still_shown(10.0, 13.0), 0.0);
        assert_eq!(still_shown(10.0, 60.0), 0.0);
    }

    /// The hint shows where nothing of tcs-sim's window right of the
    /// lander's pane is on the screen, and no other window is; and not
    /// where either is, nor before the page has said.
    #[test]
    fn the_hint_shows_only_with_every_panel_out_of_view() {
        use tcs_ui::windows::{Area, InView};
        let seeing = |x: f32, width: f32, others: bool| InView {
            seen: Area {
                x,
                y: 0.0,
                width,
                height: 500.0,
            },
            others,
        };
        // The pane ends at 600: the page shows 0 to 600 of the window.
        assert!(panels_out_of_view(seeing(0.0, 600.0, false), 600.0));
        // A little of the panels beside it.
        assert!(!panels_out_of_view(seeing(0.0, 650.0, false), 600.0));
        // Scrolled across to the panels.
        assert!(!panels_out_of_view(seeing(500.0, 600.0, false), 600.0));
        // The ground's window, below, on the screen too.
        assert!(!panels_out_of_view(seeing(0.0, 600.0, true), 600.0));
    }

    /// The lander's cabin is its highest shape, the green light faces the
    /// viewer from its middle, the white lights sit on its top, bottom and
    /// rear, and the white ones flash briefly once a second.
    #[test]
    fn the_landers_lights_are_on_its_cabin() {
        let outline =
            tcsprotocol::node::physical::lander::lines_of("outline", OUTLINE)
                .expect("the outline reads");
        let f = Resolved {
            width: 1000.0,
            height: 600.0,
            outline,
            ..figures()
        };
        assert_eq!(cabin(&f), Some((-7.0, 7.0, 18.0, 26.0)));
        let (green, white) = lander_lights(&f, (100.0, 50.0));
        let r = LANDER_LIGHT * f.width / SCENE_WIDTH;
        let left_of = |x: f64, y: f64| format!("M {}", at(&f, (x - r, y)));
        assert!(green.starts_with(&left_of(100.0, 72.0)), "{green}");
        for (x, y) in [(100.0, 76.0), (103.5, 57.25), (93.0, 72.0)] {
            assert!(white.contains(&left_of(x, y)), "{x},{y} in {white}");
        }
    }

    /// A crash's debris flies at a speed in proportion to the square of the
    /// impact speed, spread over ninety degrees either side of the
    /// ground's perpendicular, tumbling at a variety of rates either way,
    /// and stops dead on the ground; its fireball grows with the fuel left.
    #[test]
    fn a_crash_explodes_as_the_impact_says() {
        let f = Resolved {
            gravity: 1.62,
            pause: Duration::from_secs(5),
            pad_wait: Duration::from_secs(10),
            ..figures()
        };
        let flying = |speed: f64, fuel: f64| Flying {
            place: (200.0, 61.0),
            velocity: (0.0, -speed),
            fuel,
            thrust: (0.0, 0.0),
        };
        let slow = Explosion::of(&f, flying(10.0, 0.0), 1.0).expect("one");
        let fast = Explosion::of(&f, flying(20.0, 400.0), 1.0).expect("one");
        let fastest = |e: &Explosion| {
            e.fragments
                .iter()
                .map(|d| d.velocity.0.hypot(d.velocity.1))
                .fold(0.0, f64::max)
        };
        // Twice the impact speed, four times the debris's.
        let ratio = fastest(&fast) / fastest(&slow);
        assert!((3.0..5.0).contains(&ratio), "{ratio}");
        // The ground here is level: the perpendicular is straight up, and
        // nothing flies into the ground.
        for d in &fast.fragments {
            assert!(d.velocity.1 >= -1e-9, "{:?}", d.velocity);
        }
        let spins: Vec<f64> = fast.fragments.iter().map(|d| d.spin).collect();
        assert!(
            spins.iter().any(|s| *s > 0.0) && spins.iter().any(|s| *s < 0.0)
        );
        let (least, most) = spins
            .iter()
            .map(|s| s.abs())
            .fold((f64::MAX, 0.0_f64), |(a, b), s| (a.min(s), b.max(s)));
        assert!(most > 3.0 * least, "{least} to {most}");
        assert_eq!(slow.fire, 0.0, "no fuel, no fireball");
        assert!((fast.fire - FIRE_PER_KG * 400.0).abs() < 1e-9);

        // Long enough for every fragment to come down: each stopped on
        // the ground, and turning no more.
        let mut e = fast;
        e.follow(&f, 60.0);
        for d in &e.fragments {
            assert!(d.stopped, "{d:?}");
            if (0.0..=f.width).contains(&d.place.0) {
                assert!((d.place.1 - ground_at(&f, d.place.0)).abs() < 1e-9);
            }
        }
        let turned: Vec<f64> = e.fragments.iter().map(|d| d.angle).collect();
        e.follow(&f, 70.0);
        let still: Vec<f64> = e.fragments.iter().map(|d| d.angle).collect();
        assert_eq!(turned, still);
    }

    /// A plume is as long as its engine's thrust is a share of its full
    /// thrust, as its throttle says, the bottom engine no less than its
    /// floor once lit; there is none for no thrust, an empty tank or a
    /// crash, but there is on the pad; and a push right fires from the
    /// body's left, a push left from its right.
    #[test]
    fn the_plumes_follow_the_thrust() {
        use crate::node::physical::lander::LEAST_THROTTLE;
        let outline =
            tcsprotocol::node::physical::lander::lines_of("outline", OUTLINE)
                .expect("the outline reads");
        let f = Resolved {
            dry_mass: 5500.0,
            fuel: 500.0,
            thrust_x: 12000.0,
            thrust_y: 48000.0,
            gravity: 1.62,
            outline,
            ..figures()
        };
        let mut out = vec![0.0; 11];
        out[X] = 500.0;
        out[Y] = 300.0;
        out[FUEL] = 1.0;
        // Full thrust up, none across.
        out[THROTTLE_Y] = 1.0;
        let ([glow, core, side, _], main, across) = plumes(&f, &out);
        assert!(!glow.is_empty() && !core.is_empty());
        assert!((main - 1.0).abs() < 1e-6 && across == 0.0);
        assert!(side.is_empty(), "{side}");
        // The tip is 40 m below the nozzle's foot, 5.5 m up the lander.
        assert!(
            glow.contains(&format!("{:.2}", f.height - (300.0 + 5.5 - 40.0))),
            "{glow}"
        );

        // Falling with no thrust: no plume.
        out[THROTTLE_Y] = 0.0;
        let ([glow, ..], main, _) = plumes(&f, &out);
        assert!(glow.is_empty() && main == 0.0);

        // A touch up burns at the bottom engine's floor.
        out[THROTTLE_Y] = 0.01;
        let (_, main, _) = plumes(&f, &out);
        assert!((f64::from(main) - LEAST_THROTTLE).abs() < 1e-6, "{main}");
        out[THROTTLE_Y] = 0.0;

        // Half a push right: the left thruster, its plume blowing left.
        out[THROTTLE_X] = 0.5;
        let ([_, _, side, _], _, across) = plumes(&f, &out);
        assert!((across - 0.5).abs() < 1e-6);
        let left_edge = format!("{:.2}", 500.0 - 11.0 - 10.0);
        assert!(side.contains(&left_edge), "{side}");

        // Standing on the pad, the engines still show as they burn.
        out[LANDED] = 1.0;
        out[THROTTLE_Y] = 0.5;
        let ([glow, ..], main, _) = plumes(&f, &out);
        assert!(!glow.is_empty() && (main - 0.5).abs() < 1e-6);

        // The tank dry, or crashed: nothing, whatever the throttles say.
        out[LANDED] = 0.0;
        out[FUEL] = 0.0;
        let ([glow, _, side, _], _, _) = plumes(&f, &out);
        assert!(glow.is_empty() && side.is_empty());
        out[FUEL] = 1.0;
        out[CRASHED] = 1.0;
        let ([glow, _, side, _], _, _) = plumes(&f, &out);
        assert!(glow.is_empty() && side.is_empty());
    }

    /// A sleigh is drawn from its picture, not its outline: no lines or
    /// shapes, its picture shown, a lantern for its strobes and no green
    /// light; and a lander from its outline, its picture empty and hidden.
    #[test]
    fn a_sleigh_is_drawn_from_its_picture() {
        let lander = figures();
        let sleigh = Resolved {
            appearance: Appearance::Sleigh,
            ..figures()
        };
        let mut out = vec![0.0; 19];
        out[X] = 500.0;
        out[Y] = 300.0;
        out[FUEL] = 1.0;
        let drawn_lander = painted(&lander, &out);
        assert!(!drawn_lander.lander_shapes.is_empty());
        assert!(!drawn_lander.lander_green.is_empty());
        assert!(!drawn_lander.picture_shown);
        assert!(sleigh_picture(&lander).is_empty());
        let drawn_sleigh = painted(&sleigh, &out);
        assert!(drawn_sleigh.lander_lines.is_empty());
        assert!(drawn_sleigh.lander_shapes.is_empty());
        assert!(drawn_sleigh.lander_green.is_empty());
        assert_eq!(drawn_sleigh.lander_strobes.matches('Z').count(), 1);
        assert!(drawn_sleigh.picture_shown);
        assert!(!sleigh_picture(&sleigh).is_empty());
    }

    /// A lander says it has landed or crashed in the Moon's words, and a
    /// sleigh in Christmas's: Santa's, and Christmas Eve's.
    #[test]
    fn a_sleigh_lands_and_crashes_in_christmass_words() {
        let sleigh = Resolved {
            appearance: Appearance::Sleigh,
            ..figures()
        };
        let mut out = vec![0.0; 19];
        out[X] = 500.0;
        out[Y] = 60.0;
        out[FUEL] = 1.0;
        let words = |out: &[f64]| {
            (painted(&figures(), out).state, painted(&sleigh, out).state)
        };
        assert_eq!(words(&out), ("Flying", "Flying"));
        out[LANDED] = 1.0;
        assert_eq!(words(&out), ("Landed", "Ho ho ho! Landed"));
        out[LANDED] = 0.0;
        out[CRASHED] = 1.0;
        assert_eq!(
            words(&out),
            (
                "On the Moon, no one can hear you CRASH!",
                "On Christmas Eve, everyone can hear you CRASH!"
            )
        );
    }

    /// A pad that is a chimney's top is drawn by the chimney alone: no
    /// level line or end marks, its lights on the chimney's top corners;
    /// a pad on the ground has no chimney.
    #[test]
    fn a_chimneys_top_is_drawn_by_the_chimney() {
        use slint::Model;
        let f = with_chimney(figures(), 40.0).expect("a chimney");
        let ((x0, top), (x1, _)) = f.pad_ends();
        assert_eq!(pad(&f), "");
        let lights = pad_lights(&f);
        for x in [x0, x1] {
            let left =
                format!("M {}", at(&f, (x - PAD_LIGHT, top + PAD_LIGHT)));
            assert!(lights.contains(&left), "{left} in {lights}");
        }
        let model = chimney_model(&f, |part| part);
        assert_eq!(
            model.iter().collect::<Vec<_>>(),
            coloured(chimney_picture(&f))
        );
        assert!(!pad(&figures()).is_empty());
        assert!(chimney_picture(&figures()).is_empty());
    }

    /// A sleigh's chimney is a lander's, dressed: the same parts, then
    /// the decorations; a lander's is not dressed.
    #[test]
    fn only_a_sleighs_chimney_is_dressed() {
        let plain = with_chimney(figures(), 40.0).expect("a chimney");
        let sleigh = Resolved {
            appearance: Appearance::Sleigh,
            ..plain.clone()
        };
        let ((x0, top), (x1, _)) = plain.pad_ends();
        let dressed = chimney_picture(&sleigh);
        let bare = chimney_picture(&plain);
        assert_eq!(bare.len(), 4);
        assert_eq!(dressed[..4], bare[..]);
        assert_eq!(
            dressed[4..],
            sleigh_view::chimney_decorations(
                &sleigh,
                &ChimneyFrame {
                    crown: (x0, x1),
                    shaft: (x0 + SHAFT_INSET, x1 - SHAFT_INSET),
                    cap: top - CAP_THICK,
                    crown_bottom: top - CROWN,
                    foot: top - 40.0,
                },
            )[..]
        );
    }

    /// The chimney stands from where the stated pad was to the pad: the
    /// sky beside its shaft under its crown, its shaft narrower than its
    /// crown, its bricks within it, and its cap's top the pad.
    #[test]
    fn a_chimney_stands_from_the_ground_to_the_pad() {
        let f = with_chimney(figures(), 40.0).expect("a chimney");
        let ((x0, top), (x1, _)) = f.pad_ends();
        let drawn = chimney_picture(&f);
        let fills: Vec<[u8; 3]> = drawn.iter().map(|(_, fill)| *fill).collect();
        assert_eq!(fills, [SKY, MORTAR, BRICK, CAP]);
        let corners = |commands: &str| -> Vec<Point> {
            let numbers: Vec<f64> = commands
                .split_whitespace()
                .filter_map(|word| word.parse().ok())
                .collect();
            numbers
                .chunks(2)
                .map(|pair| (pair[0], f.height - pair[1]))
                .collect()
        };
        let within = |(x, y): Point, (a, b): Point, (low, high): Point| {
            x >= a - 0.01
                && x <= b + 0.01
                && y >= low - 0.01
                && y <= high + 0.01
        };
        let foot = top - 40.0;
        // The sky beside the shaft, from the foot to the crown.
        let sky = corners(&drawn[0].0);
        assert!(sky.contains(&(470.0, 60.0)), "{sky:?}");
        assert!(sky
            .iter()
            .all(|&p| within(p, (x0, x1), (foot, top - CROWN))));
        assert!(sky.iter().all(|&(x, _)| {
            x <= x0 + SHAFT_INSET + 0.01 || x >= x1 - SHAFT_INSET - 0.01
        }));
        // Every brick within the shaft below the crown, or within the
        // crown below its cap.
        for p in corners(&drawn[2].0) {
            let shaft = within(
                p,
                (x0 + SHAFT_INSET, x1 - SHAFT_INSET),
                (foot, top - CROWN),
            );
            let crown = within(p, (x0, x1), (top - CROWN, top - CAP_THICK));
            assert!(shaft || crown, "{p:?}");
        }
        assert!(corners(&drawn[3].0).iter().all(|&p| within(
            p,
            (x0, x1),
            (top - CAP_THICK, top)
        )));
        assert!(corners(&drawn[3].0)
            .iter()
            .any(|&(_, y)| (y - top).abs() < 0.01));
    }

    /// A sleigh's plumes are sparkles: as many as its thrust says, none
    /// without thrust, the same scatter for one twinkle and another for
    /// the next; and the frame takes them in place of flame.
    #[test]
    fn a_sleighs_plumes_are_sparkles() {
        let f = Resolved {
            thrust_x: 12000.0,
            thrust_y: 48000.0,
            appearance: Appearance::Sleigh,
            ..figures()
        };
        let mut out = vec![0.0; 19];
        out[X] = 500.0;
        out[Y] = 300.0;
        out[FUEL] = 1.0;
        out[THROTTLE_Y] = 1.0;
        let ([glow, core, side, _], main, across) = sparkle_plumes(&f, &out, 3);
        assert_eq!(glow.matches('Z').count(), 30);
        assert_eq!(core.matches('Z').count(), 15);
        assert!(side.is_empty() && across == 0.0);
        assert!((main - 1.0).abs() < 1e-6);
        assert_eq!(sparkle_plumes(&f, &out, 3).0[0], glow);
        assert_ne!(sparkle_plumes(&f, &out, 4).0[0], glow);
        // Flame is a single quadrilateral; sparkles are many stars.
        let frame = painted(&f, &out);
        assert_eq!(frame.plume_glow.matches('Z').count(), 30);
        out[THROTTLE_Y] = 0.0;
        let ([glow, ..], main, _) = sparkle_plumes(&f, &out, 3);
        assert!(glow.is_empty() && main == 0.0);
    }

    /// A sleigh's frames have a reindeer in the sky now and then, moved
    /// from the middle of the display to where it flies, one in seven
    /// with a red nose; a lander's frames never have one.
    #[test]
    fn a_sleighs_sky_has_a_reindeer_now_and_then() {
        let sleigh = Resolved {
            appearance: Appearance::Sleigh,
            ..figures()
        };
        let mut out = vec![0.0; 19];
        out[X] = 500.0;
        out[Y] = 300.0;
        out[FUEL] = 1.0;
        let mut watch = Watch::default();
        let mut shown = 0;
        let mut red = 0;
        let (mx, my) = sleigh_view::display_middle(&sleigh);
        let tenths = (7.0 * sleigh_view::REINDEER_EVERY * 10.0) as usize;
        for tenth in 0..tenths {
            let now = tenth as f64 / 10.0;
            let frame = watch.frame(&sleigh, &out, now, now);
            let flying = sleigh_view::reindeer_at(&sleigh, now);
            assert_eq!(frame.reindeer_shown, flying.is_some(), "at {now} s");
            if let Some(r) = flying {
                shown += 1;
                red += usize::from(frame.reindeer_red_nose);
                assert_eq!(frame.reindeer_red_nose, r.red_nose);
                assert_eq!(frame.reindeer_flies_left, r.leftward);
                assert_eq!(frame.reindeer_dx, (r.place.0 - mx) as f32);
                assert_eq!(frame.reindeer_dy, (r.place.1 - my) as f32);
            }
        }
        // Seven periods, each with one crossing of 12 s, and one of the
        // seven red-nosed.
        assert_eq!(shown, 7 * 120);
        assert_eq!(red, 120);
        let lander = figures();
        let mut watch = Watch::default();
        assert!((0..tenths).all(|tenth| {
            let now = tenth as f64 / 10.0;
            !watch.frame(&lander, &out, now, now).reindeer_shown
        }));
    }

    /// A crashed sleigh's debris is presents, each tied with ribbon, in
    /// three colours, each present keeping its colour; a lander's is
    /// fragments, all in the first piece, with no ribbons.
    #[test]
    fn a_crashed_sleigh_scatters_presents() {
        let flying = Flying {
            place: (200.0, 61.0),
            velocity: (0.0, -20.0),
            fuel: 100.0,
            thrust: (0.0, 0.0),
        };
        let lander = Resolved {
            gravity: 1.62,
            pause: Duration::from_secs(5),
            ..figures()
        };
        let sleigh = Resolved {
            appearance: Appearance::Sleigh,
            ..lander.clone()
        };
        let e = Explosion::of(&lander, flying, 1.0).expect("one");
        let (_, _, fragments) = e.pictures(&lander, 0.5);
        assert_eq!(fragments.pieces[0].matches('Z').count(), FRAGMENTS);
        assert!(fragments.pieces[1].is_empty() && fragments.ribbons.is_empty());
        let e = Explosion::of(&sleigh, flying, 1.0).expect("one");
        let (_, _, presents) = e.pictures(&sleigh, 0.5);
        let colours = sleigh_view::PRESENT_COLOURS;
        for (n, piece) in presents.pieces.iter().enumerate() {
            let each = (FRAGMENTS + colours - 1 - n) / colours;
            assert_eq!(piece.matches('Z').count(), each, "colour {n}");
        }
        assert_eq!(presents.ribbons.matches('Z').count(), 4 * FRAGMENTS);
    }

    /// A speed is ok within three quarters of its touchdown limit, close
    /// within it, and too fast past it; a frame says each axis's, down for
    /// Y, going up being ok; and the words go with their colours.
    #[test]
    fn the_landing_speed_is_said_against_the_limits() {
        assert_eq!(Touchdown::of(4.0, 6.1), Touchdown::Ok);
        assert_eq!(Touchdown::of(5.0, 6.1), Touchdown::Close);
        assert_eq!(Touchdown::of(6.2, 6.1), Touchdown::TooFast);
        assert_eq!(Touchdown::of(-20.0, 6.1), Touchdown::Ok);
        assert_eq!(
            [Touchdown::Ok, Touchdown::Close, Touchdown::TooFast]
                .map(Touchdown::said),
            ["ok", "close", "too fast"]
        );
        let f = Resolved {
            landing_speed: 6.1,
            landing_drift: 2.44,
            ..figures()
        };
        let mut out = vec![0.0; LIGHTS + 1];
        out[FUEL] = 1.0;
        out[VELOCITY_X] = -2.0;
        out[VELOCITY_Y] = -7.0;
        let frame = Watch::default().frame(&f, &out, 0.0, 0.0);
        assert_eq!(frame.touchdown_x, Touchdown::Close);
        assert_eq!(frame.touchdown_y, Touchdown::TooFast);
    }

    /// Standing on the pad, a frame counts down the whole seconds of the
    /// pad wait left, from when it landed in the time it is given; and not
    /// at all once it lifts off.
    #[test]
    fn the_pad_counts_down_to_the_start_again() {
        let f = Resolved {
            pad_wait: Duration::from_secs(10),
            ..figures()
        };
        let mut watch = Watch::default();
        let mut out = vec![0.0; LIGHTS + 1];
        out[FUEL] = 1.0;
        assert_eq!(watch.frame(&f, &out, 50.0, 0.0).countdown, None);
        out[LANDED] = 1.0;
        assert_eq!(watch.frame(&f, &out, 100.0, 0.0).countdown, Some(10));
        assert_eq!(watch.frame(&f, &out, 103.5, 0.0).countdown, Some(7));
        assert_eq!(watch.frame(&f, &out, 120.0, 0.0).countdown, Some(0));
        out[LANDED] = 0.0;
        assert_eq!(watch.frame(&f, &out, 121.0, 0.0).countdown, None);
        out[LANDED] = 1.0;
        assert_eq!(watch.frame(&f, &out, 130.0, 0.0).countdown, Some(10));
    }

    /// After a crash, the window counts down to the lander's start again,
    /// its pause, from the crash; and stops counting once it flies again.
    #[test]
    fn a_crash_counts_down_to_the_start_again() {
        let f = Resolved {
            pause: Duration::from_secs(5),
            pad_wait: Duration::from_secs(10),
            ..figures()
        };
        let mut watch = Watch::default();
        let mut out = vec![0.0; LIGHTS + 1];
        out[FUEL] = 1.0;
        out[Y] = 300.0;
        assert_eq!(watch.frame(&f, &out, 50.0, 0.0).countdown, None);
        out[CRASHED] = 1.0;
        assert_eq!(watch.frame(&f, &out, 60.0, 0.0).countdown, Some(5));
        assert_eq!(watch.frame(&f, &out, 61.5, 0.0).countdown, Some(4));
        assert_eq!(watch.frame(&f, &out, 64.5, 0.0).countdown, Some(1));
        out[CRASHED] = 0.0;
        assert_eq!(watch.frame(&f, &out, 65.0, 0.0).countdown, None);
        out[LANDED] = 1.0;
        assert_eq!(watch.frame(&f, &out, 90.0, 0.0).countdown, Some(10));
    }

    /// A frame's plumes, drawn with the lander at the middle of the display
    /// and moved by its offset, are where they would be drawn at the
    /// lander's place, for a throttle on one of their steps; and a throttle
    /// between steps is taken to the nearest.
    #[test]
    fn the_plumes_move_with_the_lander() {
        let f = figures();
        let mut out = vec![0.0; 11];
        out[X] = 231.0;
        out[Y] = 377.0;
        out[FUEL] = 1.0;
        out[THROTTLE_X] = -0.25;
        out[THROTTLE_Y] = 0.75;
        let frame = painted(&f, &out);
        let ([glow, _, side, _], _, _) = plumes(&f, &out);
        assert!(!glow.is_empty() && !side.is_empty());
        let numbers = |commands: &str| -> Vec<f64> {
            commands
                .split_whitespace()
                .filter_map(|word| word.parse().ok())
                .collect()
        };
        for (moved, there) in
            [(&frame.plume_glow, &glow), (&frame.side_plume_glow, &side)]
        {
            let (moved, there) = (numbers(moved), numbers(there));
            assert_eq!(moved.len(), there.len());
            for (n, (m, t)) in moved.iter().zip(&there).enumerate() {
                // Across, then down the picture, each a point's.
                let by = if n % 2 == 0 {
                    f64::from(frame.lander_dx)
                } else {
                    -f64::from(frame.lander_dy)
                };
                assert!((m + by - t).abs() < 0.02, "{m} {by} {t}");
            }
        }
        assert_eq!(plume_step(0.5 + 0.3 / PLUME_STEPS), 0.5);
    }

    /// A light sits on top of each end mark of the pad, and the lights are
    /// lit for half of each flash.
    #[test]
    fn the_pads_lights_are_on_its_end_marks_and_flash() {
        let f = figures();
        let ((x0, y), (x1, _)) = f.pad_ends();
        let lights = pad_lights(&f);
        // Two circles, each begun at its left and closed.
        assert_eq!(lights.matches('M').count(), 2, "{lights}");
        assert_eq!(lights.matches('Z').count(), 2, "{lights}");
        let top = y + PAD_MARK * f.height + PAD_LIGHT;
        for x in [x0, x1] {
            let left = format!("M {}", at(&f, (x - PAD_LIGHT, top)));
            assert!(lights.contains(&left), "{left} in {lights}");
        }
        assert!(pad_lit(0.0) && pad_lit(0.4));
        assert!(!pad_lit(0.5) && !pad_lit(0.9));
        assert!(pad_lit(1.2));
    }

    /// The lander is drawn where it is, its outline moved by its place.
    #[test]
    fn the_lander_is_drawn_where_it_is() {
        assert_eq!(
            lander(&figures(), (500.0, 100.0), true),
            "M 485.00 500.00 L 515.00 500.00 L 515.00 470.00"
        );
        assert_eq!(lander(&figures(), (500.0, 100.0), false), "");
    }

    /// The face is three circles and a smile.
    #[test]
    fn the_face_smiles() {
        let face = face(&figures(), (500.0, 100.0));
        assert_eq!(face.matches(" Z").count(), 3);
        assert_eq!(face.matches(" A ").count(), 7);
    }

    /// The joystick reads nothing inside the square, rises linearly across
    /// a rectangle, holds at one beyond it, reads each axis on its own, and
    /// keeps its dot within the plus's enclosing rectangle.
    #[test]
    fn the_joystick_reads_as_it_should() {
        let half = SQUARE / 2.0;
        assert_eq!(axes(0.0, 0.0), (0.0, 0.0, 0.0, 0.0));
        assert_eq!(axes(half, -half).0, 0.0);
        let (x, y, _, _) = axes(half + ARM / 2.0, 0.0);
        assert!((x - 0.5).abs() < 1e-6 && y == 0.0, "{x} {y}");
        let (x, _, _, _) = axes(-(half + ARM / 4.0), 0.0);
        assert!((x + 0.25).abs() < 1e-6, "{x}");
        // Above the square is positive Y; below it, where there is no arm,
        // nought: there is no thrust down.
        assert_eq!(axes(0.0, -(half + ARM)).1, 1.0);
        assert_eq!(axes(0.0, half + ARM).1, 0.0);
        // On a diagonal, both at once.
        let (x, y, _, _) = axes(half + ARM, -(half + ARM));
        assert_eq!((x, y), (1.0, 1.0));
        // Beyond the rectangles, held at one, the lines at the ends: the
        // horizontal one no lower than halfway up the square.
        let (x, y, dot_x, dot_y) = axes(500.0, 400.0);
        assert_eq!((x, y), (1.0, 0.0));
        assert_eq!((dot_x, dot_y), (half + ARM, 0.0));
        let (_, y, _, dot_y) = axes(0.0, -500.0);
        assert_eq!((y, dot_y), (1.0, -(half + ARM)));
    }
}
