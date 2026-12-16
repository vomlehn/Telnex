//! The colours a configuration is drawn in.
//!
//! Written down rather than computed: the palette was searched for offline and
//! the arithmetic that holds it to its rules is tcs-cfge's, in its test-only
//! `sight.rs`, whose tests read these. Here so that the editor and tcspecial's
//! visual window paint a node and a line alike.
//!
//! Every colour is a hex string, `#rrggbb`. Each program turns one into its
//! own toolkit's colour with [`rgb`].
//!
//! These are the drawing's own colours, which say what a node or a line
//! is, not the window's: the light palette, for a white window. A dark
//! window (tcs-ui's dark theme) shows each as its counterpart in [`DARK`],
//! which [`shown`] gives; high contrast draws on white, and shows the light
//! palette. In both the lines stand at least three to one from the window,
//! and the panes' tints are bands that the words on them follow. What is
//! the window's -- the sheet, its grid, a selection's ring -- is taken from
//! tcs-ui's `Colors` in `diagram.slint`, and so follows the theme without
//! this crate knowing of it.

use crate::pane::{pane_of, Pane};
use crate::style::{self, NodeType};

/// What a line is drawn in, by the stream it carries.
///
/// A line used to be grey, whichever way its data went, so a reader tracing a
/// control loop had to tell the two streams apart by which corner each line
/// left -- which is reading a diagram by its arithmetic. Now the colour says
/// it: a line carrying the device's own data is of the device family, and
/// one carrying what the ground sends is of the ground's.
///
/// The middle of the three tiers the palette is built as, and a shade of the
/// pane its data comes from: the device stream leaves the device pane and
/// is drawn in a darker teal, the ground's stream leaves the gateway pane and
/// is drawn in a darker blue. A drawing then reads as one picture -- a pale
/// sheet, lines on the sheet, solid blocks on the lines -- a line can never be
/// mistaken for a node's own edge, and the colour of a line says which end of
/// the canvas its data started at.
///
/// Written down rather than computed, because the palette is written down --
/// the maths lives in `sight.rs`, which is test-only. What holds these to the
/// tiers is `the_palette_runs_from_the_pane_through_the_line_to_the_bodies`,
/// and what holds them apart from everything else is
/// `no_two_colours_of_the_scheme_look_alike`.
///
/// Grey for a line whose stream cannot be told, which is a line this build
/// does not understand: it is drawn, because a connection missing from a
/// drawing is worse than one drawn in the wrong colour.
///
/// # Arguments
///
/// * `leaves_by` - The terminal the line leaves its source by:
///                 `world-out`, `moc-out`, or anything else or nothing
///                 for a stream that cannot be told.
///
/// # Returns
///
/// The line's colour, `#rrggbb`.
pub fn line_ink(leaves_by: Option<&str>) -> String {
    match leaves_by {
        Some("world-out") => DEVICE_LINE,
        Some("moc-out") => GATEWAY_LINE,
        _ => LINE_GREY,
    }
    .to_string()
}

/// What is written on a node: its outline, its name, its terminals.
///
/// White. A body is painted in its own tint now, and the tints are the darkest
/// of the three tiers the palette is built as -- a working pane is the
/// lightest shade of its family, a link line is darker, and the bodies are
/// darker still -- so what is written on a body has to be legible on the
/// lightest body and the darkest alike. White clears four and a half to one
/// against every one of them, which is the threshold for text, and a test says
/// so.
///
/// Not the pane's own ground, which was the first thing tried: the device
/// pane is the darkest of the three at 84 of lightness, and its own shade on
/// its own lightest body is 3.4 to one -- under the floor for a name somebody
/// has to read.
pub const MARK: &str = "#ffffff";

/// What a line is drawn in when the stream it carries cannot be told: see
/// [`line_ink`].
pub const LINE_GREY: &str = "#6b7280";

/// The device stream's line: a darker shade of the device pane, at 58.2 of
/// lightness.
///
/// A line is drawn in the colour of the pane its data comes *from*, darker.
/// The device's own readings start in the device pane and generally end at
/// the ground, so the line is a teal taken from the teal pane they leave --
/// which means a reader can see where a line's data came from without
/// following it back. What it is darker *than* is also what it crosses, so the
/// shade is where it is for the reason below.
///
/// Twenty-four points darker, not "a bit". That is what the two other rules
/// leave: a line has to stay eight points above the lightest node body, which
/// puts the floor at 57.4, and it has to be seen on a pane at 90 of lightness,
/// which puts the lightest usable shade at 58.2 -- the two meet, and there is
/// nothing in between. Anything lighter reaches 1.3 to 1 against its own pane
/// and disappears; nothing in the gamut reaches 2.5 to one at all while
/// staying clear of the bodies. See
/// `tests::the_palette_runs_from_the_pane_through_the_line_to_the_bodies`.
pub const DEVICE_LINE: &str = "#289aa2";

/// And what the ground sends: a darker shade of the gateway pane, at 58.2.
///
/// Thirty-two points darker, for the same reasons, and still a blue -- the
/// ground's own hue, which is the one thing about the lines that did not have
/// to change.
pub const GATEWAY_LINE: &str = "#0292e4";

/// What a physical component's body is painted: Okabe and Ito's reddish
/// purple, darkened until the white drawn on a body reads on it, as the
/// other panes' rungs are.
pub const PHYSICAL_TINT: &str = "#8e4a76";

/// And what a physical link is drawn in: the same hue, lighter, as a line is
/// lighter than the bodies it joins. A physical link is dashed as well, so
/// that its colour is not the only thing saying it is not a link of the
/// configuration's.
pub const PHYSICAL_LINE: &str = "#b5679a";

/// What a node of this type is painted.
///
/// A rung of its own panel's ramp. Each panel starts twelve CIE units below
/// the line that carries its data -- the gateway panel below the gateway line,
/// the device panel below the device line, and the vehicle panel below both,
/// having no line of its own -- and steps three and a half units darker for
/// each node, taking the panel's nodes in alphabetical order. A reader can
/// then find a node in a panel by how dark it is, and the panel reads as one
/// family rather than as a set of unrelated colours.
///
/// Twelve for the first step and not the eight the tiers ask, because the
/// gateway family's line and its bodies are the same hue: at the same hue a
/// step in lightness *is* the difference, and twelve is the floor two colours
/// of this scheme are held apart by.
///
/// The ramp stops at thirteen of lightness, which is where the three families
/// stop being told apart: below it a dark blue, a dark green and a dark teal
/// converge under deuteranopia. A panel
/// with more nodes than its ramp has rungs starts again at the top, so two
/// nodes of one panel may share a colour -- which is allowed here because
/// colour is the redundant channel: every pair of types differs in two of
/// outline, edge, border width, size and label, and
/// `style::NodeType::appearance` is held to that by its own test -- but for
/// the three kinds of discrete lines, drawn alike and told apart by colour
/// and by the type written along each one's top.
///
/// What this gave up is the twelve units between *neighbours* in one panel. A
/// ramp of ten in one hue family cannot keep it -- see `tcs-cfge-design.rst` --
/// so within a panel the steps are three to five units, which is "a shade
/// darker", and across panels the closest pair is 30.9. The ramp is the
/// information: a node's place in its panel is its colour's place in the ramp.
///
/// Searched offline and written down, as the palette before it was: the
/// maths lives in `sight.rs`, which is test-only, and
/// `tests::every_panel_is_a_ramp_from_its_own_line` holds these to the rule.
///
/// # Arguments
///
/// * `node_type` - The node type's spelling, as in a configuration's
///                 `type:`.
///
/// # Returns
///
/// The body's colour, `#rrggbb`; the first rung of the vehicle's ramp for
/// a type this build does not know.
pub fn tint_of(node_type: &str) -> String {
    let pane = pane_of(node_type);
    let rungs = match pane {
        Pane::Gateway => GATEWAY_RUNGS,
        Pane::Vehicle => VEHICLE_RUNGS,
        Pane::Devices => DEVICE_RUNGS,
        // No type of a configuration's is in it; a physical component is
        // drawn by `crate::node::physical`, in its own tint.
        Pane::Physical => &[PHYSICAL_TINT],
    };
    let order = ramp_order(pane);
    // Where this type comes in its own panel, alphabetically. A type this
    // build does not know is not in any panel and is drawn as a fault, so the
    // first rung is as good an answer as any.
    let at = order
        .iter()
        .position(|name| *name == node_type)
        .unwrap_or(0);
    rungs[at % rungs.len()].to_string()
}

/// The ground link's panel: one node, so one rung.
pub const GATEWAY_RUNGS: &[&str] = &["#0073b5"];

/// The vehicle's own graph, in the order the panel lists it: compute, log,
/// null-gateway (which took the null node's), ping, subdiagram.
pub const VEHICLE_RUNGS: &[&str] =
    &["#547800", "#4b7000", "#446600", "#3d5d00"];

/// And what it carries, which is the longest ramp: ten rungs from 46.2 of
/// lightness down to 15.0, three and a half units apart, which is as far as
/// the floor allows.
pub const DEVICE_RUNGS: &[&str] = &[
    "#007a7d", "#007173", "#00676a", "#005e61", "#005557", "#004c4e",
    "#004446", "#003b3d", "#003335", "#002b2c",
];

/// Each panel's own node types in the order the ramp is walked: the types the
/// rungs were chosen for first, alphabetically, and then the apps,
/// alphabetically.
///
/// The apps came later than the rungs, and a type that comes later takes the
/// colours from the top of the ramp again rather than its place in the
/// alphabet: sorted in with the rest, app_all_dev and app_dev took the first two
/// device rungs and moved every device a rung or two down, so that a can
/// node was no longer the colour a can node had been. Wrapping is allowed --
/// see `tint_of` -- and moving a colour that is already in use is not.
///
/// # Arguments
///
/// * `pane` - The panel whose types are wanted.
///
/// # Returns
///
/// The spellings of the panel's node types, in ramp order.
pub fn ramp_order(pane: Pane) -> Vec<&'static str> {
    let mut types: Vec<NodeType> = NodeType::ALL
        .iter()
        .copied()
        .filter(|t| pane_of(t.spelling()) == pane)
        .collect();
    types.sort_by_key(|t| (came_later(*t), t.spelling()));
    types.iter().map(|t| t.spelling()).collect()
}

/// When a type came, for `ramp_order`: the types the rungs were chosen for,
/// then the five apps, then the types that came after them. `null-gateway` took
/// the place and the colour of the `null` node it replaced, and the other
/// three that replaced it come last, so that no colour already in use moved.
///
/// # Arguments
///
/// * `node_type` - The node type.
///
/// # Returns
///
/// 0 for a type the rungs were chosen for, 1 for an app, and from 2 up for
/// the types that came after the apps, in the order they came.
pub fn came_later(node_type: NodeType) -> u8 {
    match node_type {
        NodeType::AppDeviceVeh
        | NodeType::AppGatewayVeh
        | NodeType::AppAllVeh
        | NodeType::AppDev
        | NodeType::AppAllDev => 1,
        // And the temperature sensors on a thermal mass, which came after
        // all of those.
        NodeType::NullDevice
        | NodeType::TeeGateway
        | NodeType::TeeDevice
        | NodeType::I2cTmass
        | NodeType::SpiTmass => 2,
        // And the two kinds of discrete lines that came when the one gpio
        // was split, gpio_in keeping its place and its colour: each takes a
        // colour already in use, as every type that came later does.
        NodeType::GpioOut | NodeType::GpioInout => 3,
        // And the framing nodes, which came after those.
        NodeType::Cobs | NodeType::LengthFramed => 4,
        // And the event device, which came after those.
        NodeType::Evdev => 5,
        // And the PTP clock, which came after that.
        NodeType::Phc => 6,
        // And the camera, which came after that.
        NodeType::V4l2 => 7,
        // And the USB device, which came after that.
        NodeType::Usb => 8,
        // And the Bluetooth sensor, which came after that.
        NodeType::Bluetooth => 9,
        _ => 0,
    }
}

/// What a working pane is painted, at the head of its column.
///
/// # Arguments
///
/// * `ground` - The working pane.
///
/// # Returns
///
/// The pane's colour, `#rrggbb`.
pub fn ground_of(ground: style::Ground) -> String {
    match ground {
        style::Ground::Gateway => GATEWAY_GROUND,
        style::Ground::Vehicle => VEHICLE_GROUND,
        style::Ground::Devices => DEVICE_GROUND,
        style::Ground::Physical => PHYSICAL_GROUND,
    }
    .to_string()
}

/// The gateway pane's ground: a pale blue.
pub const GATEWAY_GROUND: &str = "#dee2fc";
/// The vehicle pane's ground: a pale olive.
pub const VEHICLE_GROUND: &str = "#e8e4ca";
/// The device pane's ground: a pale teal.
pub const DEVICE_GROUND: &str = "#bad2d0";
/// The Physical pane's ground: the palest of the reddish purple Okabe and
/// Ito give, a hue no other pane is in; the Physical pane's heading says
/// "Physical" besides.
pub const PHYSICAL_GROUND: &str = "#f2dcea";

/// Which of the drawing's two palettes a window shows.
///
/// The colours above are the light palette, drawn on a white window. A dark
/// window has a palette of its own, [`DARK`], made by the same rules turned
/// over: the tiers still run pane, line, body, but each tier stands further
/// from the window than the one before, so on a dark window the panes are
/// dark, the lines lighter and the bodies lightest, written on in black. A
/// body as dark as the light palette's would all but vanish on a dark
/// window. High contrast draws on white, and so shows the light palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// The colours above, for a white window.
    Light,
    /// [`DARK`], for a dark window.
    Dark,
}

impl Scheme {
    /// Both palettes, for the tests that hold each to the rules.
    pub const ALL: [Scheme; 2] = [Scheme::Light, Scheme::Dark];
}

/// Every colour of one palette, by what it paints.
///
/// One structure for both, so that [`shown`] can turn a light colour into
/// its dark counterpart by its place, and a colour added to one is added to
/// the other.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// What is written on a body: see [`MARK`].
    pub mark: &'static str,
    /// The device stream's line: see [`DEVICE_LINE`].
    pub device_line: &'static str,
    /// The ground's stream's line: see [`GATEWAY_LINE`].
    pub gateway_line: &'static str,
    /// A physical component's body: see [`PHYSICAL_TINT`].
    pub physical_tint: &'static str,
    /// A physical link: see [`PHYSICAL_LINE`].
    pub physical_line: &'static str,
    /// The panes' grounds: gateway, vehicle, devices, physical.
    pub grounds: [&'static str; 4],
    /// The gateway panel's ramp: see [`GATEWAY_RUNGS`].
    pub gateway_rungs: &'static [&'static str],
    /// The vehicle panel's ramp: see [`VEHICLE_RUNGS`].
    pub vehicle_rungs: &'static [&'static str],
    /// The device panel's ramp: see [`DEVICE_RUNGS`].
    pub device_rungs: &'static [&'static str],
}

impl Palette {
    /// Every colour of the palette, in one fixed order, the same for both
    /// palettes.
    ///
    /// # Returns
    ///
    /// The colours, `#rrggbb`.
    pub fn colours(&self) -> impl Iterator<Item = &'static str> {
        [
            self.mark,
            self.device_line,
            self.gateway_line,
            self.physical_tint,
            self.physical_line,
        ]
        .into_iter()
        .chain(self.grounds)
        .chain(self.gateway_rungs.iter().copied())
        .chain(self.vehicle_rungs.iter().copied())
        .chain(self.device_rungs.iter().copied())
    }
}

/// The light palette: the colours above.
pub const LIGHT: Palette = Palette {
    mark: MARK,
    device_line: DEVICE_LINE,
    gateway_line: GATEWAY_LINE,
    physical_tint: PHYSICAL_TINT,
    physical_line: PHYSICAL_LINE,
    grounds: [
        GATEWAY_GROUND,
        VEHICLE_GROUND,
        DEVICE_GROUND,
        PHYSICAL_GROUND,
    ],
    gateway_rungs: GATEWAY_RUNGS,
    vehicle_rungs: VEHICLE_RUNGS,
    device_rungs: DEVICE_RUNGS,
};

/// The dark palette, for a dark window (tcs-ui's dark theme).
///
/// The light palette's hues, each family where it was, at lightnesses
/// turned over: panes between 16 and 30 of lightness, a little lighter
/// than the window and of low chroma, as the light panes are a little
/// darker than white; lines about the middle; bodies from 8 above the
/// lines up, ramps that grow lighter down each panel, written on in black,
/// which stands at least 4.5 to 1 from every one. Searched offline, as the
/// light palette was, against the same rules with their direction turned:
/// tcs-cfge's palette tests hold both. The closest two colours of different
/// panels are 17.0 apart under any of the four ways of seeing, where the
/// light palette's are 12.5.
pub const DARK: Palette = Palette {
    mark: "#000000",
    device_line: "#127f92",
    gateway_line: "#236ea9",
    // Okabe and Ito's reddish purple again, at the dark palette's tiers,
    // its body light enough to be written on in black (9.2 to 1).
    physical_tint: "#dc96c2",
    physical_line: "#a96791",
    grounds: ["#3f4459", "#3f3d29", "#182b2c", "#422f3b"],
    gateway_rungs: &["#84bbf8"],
    vehicle_rungs: &["#b5c295", "#bdcb9d", "#c5d3a4", "#cedbac"],
    device_rungs: &[
        "#6b9c9d", "#73a3a4", "#7babac", "#83b2b3", "#8cb9ba", "#94c1c2",
        "#9dc9c9", "#a5d0d1", "#aed8d9", "#b6e0e0",
    ],
};

/// The palette a scheme shows.
///
/// # Arguments
///
/// * `scheme` - The scheme.
///
/// # Returns
///
/// Its palette.
pub fn palette(scheme: Scheme) -> &'static Palette {
    match scheme {
        Scheme::Light => &LIGHT,
        Scheme::Dark => &DARK,
    }
}

/// What a colour of the light palette is shown as in a scheme.
///
/// Every colour this crate gives -- [`tint_of`], [`ground_of`],
/// [`line_ink`], [`MARK`] -- is the light palette's, which says what a
/// thing is; a window turns it into the colour it is shown in here, as it
/// turns it into its toolkit's colour. A colour that is in no palette, such
/// as `style::ERROR_TINT` or [`LINE_GREY`], is shown as it is in every
/// scheme.
///
/// # Arguments
///
/// * `scheme` - The window's scheme.
/// * `hex`    - A colour this crate gave, `#rrggbb`.
///
/// # Returns
///
/// The colour to show, `#rrggbb`.
pub fn shown(scheme: Scheme, hex: &str) -> String {
    LIGHT
        .colours()
        .zip(palette(scheme).colours())
        .find(|(light, _)| light.eq_ignore_ascii_case(hex))
        .map_or(hex, |(_, shown)| shown)
        .to_string()
}

/// The three parts of a hex colour, `#rrggbb`.
///
/// A dark grey for a string that is not one, which is what the editor drew
/// before this was shared: a colour that could not be read is drawn, as a
/// line of the wrong colour is, rather than left out.
///
/// # Arguments
///
/// * `hex` - The colour, `#rrggbb`; the `#` may be left out.
///
/// # Returns
///
/// Its red, green and blue parts, or those of `#333333` if `hex` is not a
/// hex number.
pub fn rgb(hex: &str) -> (u8, u8, u8) {
    let value = u32::from_str_radix(hex.trim_start_matches('#'), 16)
        .unwrap_or(0x33_33_33);
    (
        ((value >> 16) & 0xff) as u8,
        ((value >> 8) & 0xff) as u8,
        (value & 0xff) as u8,
    )
}

/// How far towards white a lit line is from its own line's colour.
///
/// Tcspecial's visual window draws a link that has just carried data as a
/// wide line under the ordinary one, a shade lighter than it: lighter so the
/// ordinary line stays the one a reader follows, and the same hue so the two
/// still say which stream it is. Half way to white, which is lighter enough
/// to be seen as a halo on the white sheet and dark enough to be seen at all.
pub const LIGHTER_BY: f64 = 0.5;

/// A shade lighter than `hex`: [`LIGHTER_BY`] of the way from it to white.
///
/// # Arguments
///
/// * `hex` - The colour to lighten, `#rrggbb`.
///
/// # Returns
///
/// The lighter shade, `#rrggbb`.
pub fn lighter(hex: &str) -> String {
    let (r, g, b) = rgb(hex);
    let towards = |part: u8| -> u8 {
        let part = f64::from(part);
        (part + (255.0 - part) * LIGHTER_BY).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", towards(r), towards(g), towards(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_read_from_hex_and_anything_else_is_dark_grey() {
        assert_eq!(rgb("#289aa2"), (0x28, 0x9a, 0xa2));
        assert_eq!(rgb("not a colour"), (0x33, 0x33, 0x33));
    }

    /// Each light colour has a dark counterpart in the same place, and a
    /// colour in no palette is shown as it is.
    #[test]
    fn a_colour_is_shown_in_its_schemes_palette() {
        assert_eq!(LIGHT.colours().count(), DARK.colours().count());
        // No colour twice in the light palette, or two things would have to
        // share one dark counterpart.
        let mut light: Vec<&str> = LIGHT.colours().collect();
        light.sort_unstable();
        light.dedup();
        assert_eq!(light.len(), LIGHT.colours().count());

        assert_eq!(shown(Scheme::Light, DEVICE_LINE), DEVICE_LINE);
        assert_eq!(shown(Scheme::Dark, DEVICE_LINE), DARK.device_line);
        assert_eq!(shown(Scheme::Dark, MARK), "#000000");
        assert_eq!(shown(Scheme::Dark, DEVICE_RUNGS[9]), DARK.device_rungs[9]);
        assert_eq!(
            shown(Scheme::Dark, &ground_of(style::Ground::Physical)),
            DARK.grounds[3]
        );
        // Upper case is the same colour.
        assert_eq!(shown(Scheme::Dark, "#127F92"), "#127F92");
        assert_eq!(shown(Scheme::Dark, "#289AA2"), DARK.device_line);
        assert_eq!(shown(Scheme::Dark, style::ERROR_TINT), style::ERROR_TINT);
        assert_eq!(shown(Scheme::Dark, LINE_GREY), LINE_GREY);
    }

    /// Lighter, and of the same family: each part moves half way to white,
    /// so the order of the three parts -- which is the hue -- is kept.
    #[test]
    fn a_lighter_shade_is_half_way_to_white() {
        assert_eq!(lighter("#000000"), "#808080");
        assert_eq!(lighter("#ffffff"), "#ffffff");
        let (r, g, b) = rgb(&lighter(DEVICE_LINE));
        let (r0, g0, b0) = rgb(DEVICE_LINE);
        assert!(r > r0 && g > g0 && b > b0);
        assert!(
            r < g && r < b,
            "still a teal: little red beside its green and blue"
        );
    }
}
