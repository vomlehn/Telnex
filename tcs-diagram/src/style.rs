//! What each node type looks like, and the rules the looks obey.
//!
//! Two rules, and both are checked by the tests at the bottom rather than
//! trusted to whoever edits the table next.
//!
//! **Nothing is told apart by colour alone.** Every node type differs from
//! every other in at least two channels that are not colour -- its outline
//! shape, how wide its border is, how its inside is shaded, how large it is,
//! and how its label is set. A reader who sees no colour at all still sees
//! twelve distinguishable nodes, and a reader who sees colour gets the same
//! information twice. Two channels rather than one on purpose: a single
//! distinguishing channel is one print, one projector or one pair of eyes away
//! from being no channel.
//!
//! Type is one of those channels. A label in a monospaced face, a heavier
//! weight or an italic is a difference that survives a monochrome print and a
//! reader who cannot pick the shape out at a small size, and it is read
//! without being decoded -- which is more than can be said for a legend.
//!
//! **Orange means something is wrong.** No node type, no selection, no hover
//! and no link is orange. It is reserved so that orange anywhere on the canvas
//! means an error and can be looked for, which is worth more than a tenth
//! palette entry. Yellow, on a terminal, means something might be wrong: a
//! terminal nothing is linked to. Red is not used at all: every TCS program
//! keeps it for a situation that is safety-critical.

/// The outline a node is drawn with.
///
/// Three, one to a pane: a device is a parallelogram, a part of the vehicle
/// a rectangle with rounded corners, and the ground the plain rectangle. So
/// the outline alone says which of the three a node belongs to, and what
/// tells two of one family apart is the line around it, the line's weight and
/// the way the name is set. Every one is drawn as a path, from
/// [`polygon_of`], so every one can take any of the edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outline {
    /// Square corners. Something outside the system: the ground station.
    ///
    /// The external entity of a data-flow diagram, which is what the ground
    /// is: the far end of the link, not part of the vehicle.
    Square,
    /// A parallelogram. Data arriving or leaving: a device, every one.
    ///
    /// The flowchart symbol for input and output on an unspecified medium,
    /// which is exactly what a device is -- a bus, a socket, a channel, a
    /// sample buffer, a file, lines driven, a program -- and the one symbol in
    /// the notation that means *data crossing a boundary* rather than a thing
    /// or a step.
    ///
    /// It leans right, as the symbol is drawn, so its missing corners are the
    /// top left and the bottom right. A terminal in a corner the shape has
    /// given away would float outside its node, so the terminals of a slanted
    /// shape move in with the slant -- see [`room_at`] -- and so does the row
    /// its name is padded away from.
    Parallelogram,
    /// Rounded corners. A part of the vehicle, every one: a computation, a
    /// log, a null node, a tee, a page of its own, an app aboard.
    ///
    /// The process of a data-flow diagram, which is what the vehicle's own
    /// graph is made of. Drawn as a path, with each corner an arc of
    /// [`RADIUS`] in [`ARC_STEPS`] straight pieces, rather than as a corner
    /// radius on a rectangle: a radius cannot be dashed or doubled, and seven
    /// vehicle types of one outline need the edges to be told apart by.
    Rounded,
    /// A hexagon, pointed at both ends. A component of the simulator's
    /// physical, every one: a heater, a zone, anything the simulator models
    /// and the vehicle does not hold.
    ///
    /// Not a node type at all, and so a shape no node type has: a physical
    /// component drawn in an outline a node also had would be read as that
    /// node's kind of thing. The points are [`POINT`] deep whatever the
    /// height, so a tall block -- a zone with its heaters drawn inside it --
    /// leans no further in than a short one and holds what is inside it.
    Hexagon,
}

/// How far a hexagon's points stand out from its top and bottom corners, in
/// pixels: enough to read as a point at a glance, and little enough that a
/// terminal beside a corner keeps most of its row.
pub const POINT: f32 = 10.0;

/// How far in a hexagon's side is, anywhere along the rows `top` to
/// `bottom`.
///
/// The side is furthest in at whichever end of the run is further from the
/// point, which is halfway down: a box in that run has to clear the side
/// along all of its height, not at its middle.
///
/// # Arguments
///
/// * `height` - The hexagon's height, in pixels.
/// * `top`    - The first row, in pixels from its top.
/// * `bottom` - The last row.
///
/// # Returns
///
/// How far in the side is, in whole pixels.
pub fn hexagon_room(height: u32, top: i32, bottom: i32) -> i32 {
    let half = (height as f32 - 1.0) / 2.0;
    let point = POINT.min(half);
    let from_middle =
        (top as f32 - half).abs().max((bottom as f32 - half).abs());
    (point * (from_middle / half).min(1.0)).ceil() as i32
}

/// How round a rounded outline's corners are, in pixels.
///
/// Tight enough that a terminal three pixels in from the border -- see
/// [`TERMINAL_INSET`] -- is inside the curve, so a rounded node's terminals sit
/// where every other node's do and nothing has to move in for the corner:
/// at nine, the corner of a terminal's box is eight and a half pixels from the
/// arc's centre, inside even the straight pieces the arc is drawn in.
pub const RADIUS: f32 = 9.0;

/// How many straight pieces each rounded corner is drawn in: enough that the
/// pieces read as a curve at any size the canvas is drawn at.
pub const ARC_STEPS: usize = 8;

/// How a node's outline is drawn: one line, two, or a broken one.
///
/// The channel that used to be the inside of the node. A body was filled flat,
/// hatched, left empty or given a second outline, and three of those were
/// about the inside; a pattern inside a node is now not drawn at all -- a body
/// is its own colour and nothing else -- so what told two nodes apart has
/// moved to the line around the outside, where it does not compete with the
/// name or with the colour the body carries.
///
/// A line rather than a colour, so it survives a monochrome rendering, and
/// four values from two independent facts: a line may be doubled, broken, both
/// or neither.
///
/// A broken line is only available to a straight-sided outline. Dashes are
/// walked along the polygon's own sides -- see [`polygon_of`] -- and a rounded
/// outline has no polygon, so the two types drawn with a radius are held to a
/// single line by the test below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// One line.
    Single,
    /// Two lines, the inner one inset.
    Double,
    /// One broken line.
    Dashed,
    /// Two broken lines, which is the two facts at once.
    DashedDouble,
    /// One line of dots: broken, and broken finely enough that it does not
    /// read as the dashed one. A fifth edge because one height for every node
    /// took away the channel that told nine device types apart, and four
    /// edges by two weights is eight -- see `HEIGHT`.
    Dotted,
    /// Two lines of dots: the dotted line doubled, as the dashed one is. A
    /// sixth edge because every device is a parallelogram, and twelve
    /// device types need twelve lines between six edges and two weights.
    DottedDouble,
    /// One line of dashes and dots by turns: broken as the dashed line is,
    /// and told from it by the dot between each pair of dashes. A seventh
    /// edge for the fourteenth device type, the six by two weights being
    /// all taken.
    DashDotted,
    /// Two lines of dashes and dots: the dash-dotted line doubled, as the
    /// dashed and dotted ones are. An eighth edge for the fifteenth device
    /// type, an event device, the seven by two weights being all taken,
    /// and the sixteenth, a PTP clock, at the other weight: the last of the
    /// eight by two.
    DashDottedDouble,
}

impl Edge {
    /// Whether a second line is drawn inside the first.
    ///
    /// # Returns
    ///
    /// `true` for a doubled edge: double, dashed, dotted or dash-dotted.
    pub fn doubled(self) -> bool {
        matches!(
            self,
            Edge::Double
                | Edge::DashedDouble
                | Edge::DottedDouble
                | Edge::DashDottedDouble
        )
    }

    /// Whether the line is broken.
    ///
    /// # Returns
    ///
    /// `true` for a dashed or dotted edge, single or doubled.
    pub fn broken(self) -> bool {
        matches!(
            self,
            Edge::Dashed
                | Edge::DashedDouble
                | Edge::Dotted
                | Edge::DottedDouble
                | Edge::DashDotted
                | Edge::DashDottedDouble
        )
    }

    /// The pattern a broken line is drawn in: each piece of it in turn, how
    /// long it is and the gap after it.
    ///
    /// # Returns
    ///
    /// The pieces, in pixels: a dot's for a dotted edge, a dash and a dot by
    /// turns for a dash-dotted one, single or doubled, and a dash's for any
    /// other.
    fn pattern(self) -> &'static [(f32, f32)] {
        match self {
            Edge::Dotted | Edge::DottedDouble => &[(DOT, DOT_GAP)],
            Edge::DashDotted | Edge::DashDottedDouble => {
                &[(DASH, GAP), (DOT, GAP)]
            }
            _ => &[(DASH, GAP)],
        }
    }
}

/// How wide the outline is drawn, in pixels.
///
/// A third non-colour channel, and the one that reads at a glance across a
/// whole canvas: the nodes a control loop runs through are drawn heavily.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Narrow,
    Wide,
}

/// How a node's label is set.
///
/// The fifth channel, and the one that works at a size where a shape has
/// stopped being legible. `Mono` is for the types whose attributes are
/// addresses and register numbers -- a bus, a chip select -- because the file
/// shows those in a monospaced column and the canvas should agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// The system's ordinary face.
    Plain,
    /// The system's monospaced face.
    Mono,
}

/// What a node type looks like.
///
/// `tint` is never the whole of the distinction -- see the rule at the top of
/// this file -- and there is one per type. It is named rather than given as a
/// value so the window can hold the colours and this table can hold which
/// type has which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    pub outline: Outline,
    pub edge: Edge,
    pub weight: Weight,
    /// The nominal width and height, in pixels, before a label widens it.
    ///
    /// Width is [`WIDTH`] for every type, so what varies here is the height:
    /// size is still the fourth channel -- a gateway link is visibly taller
    /// than a sensor -- and it is one channel whichever of the two carries it.
    pub size: (u32, u32),
    /// How the label is set: the face, its size in pixels, its weight, and
    /// whether it is italic. The fifth channel.
    pub face: Face,
    pub label_size: u32,
    pub label_weight: u32,
    pub label_italic: bool,
}

/// The ground each working pane is painted, by the pane.
///
/// Light and neutral, as asked: the three are 14 CIE units apart under every
/// one of the four ways of seeing, and none has a chroma above 14, so a pane
/// reads as a tinted sheet of paper rather than as a coloured panel.
///
/// The nodes drawn on one are a ramp of darker colours in its own family's
/// hue, starting below the line that carries its data and darkening down the
/// panel -- `tcs_diagram::look::tint_of` is the rule and
/// `tcs_diagram::look::ground_of` the grounds themselves. A node's colour
/// then says both which pane it belongs in and where in that pane's list it
/// sits.
///
/// Here as a meaning and painted in `main.rs`: this file says which pane has
/// which ground, and the window says what that ground is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ground {
    Gateway,
    Vehicle,
    Devices,
    Physical,
}

/// Which ground a pane is painted.
///
/// For the tests, which ask it of every pane; the window paints each pane's
/// ground directly.
///
/// # Arguments
///
/// * `pane` - The working pane.
///
/// # Returns
///
/// The ground it is painted.
pub fn ground_of(pane: crate::pane::Pane) -> Ground {
    match pane {
        crate::pane::Pane::Gateway => Ground::Gateway,
        crate::pane::Pane::Vehicle => Ground::Vehicle,
        crate::pane::Pane::Devices => Ground::Devices,
        crate::pane::Pane::Physical => Ground::Physical,
    }
}

/// How wide every node is drawn, in pixels.
///
/// One width for all of them, and the reason is alignment: a column of nodes
/// of four different widths has no edge to line up on, so a diagram built from
/// them looks approximate however carefully each node was placed. Height is
/// still per type -- it is one of the channels that tells two types apart --
/// and height alone is enough, as the accessibility test below proves by
/// still passing.
///
/// Wide enough for the longest type name at the largest label size, which is
/// what sets the floor: a label that elides is a label that has stopped being
/// a channel. The type, written along the top between the terminals there, is
/// set smaller to fit: see [`TYPE_SIZE`].
pub const WIDTH: u32 = 152;

/// How large a node's type is written, in pixels.
///
/// Along the top of the node, between the terminals in its two top corners,
/// which is less room than the name has: at the window's own size the longer
/// types -- `subdiagram`, `tee-device`, `app_all_veh` -- would not fit
/// between two terminals on a node of [`WIDTH`], and a type cut short is a
/// type that has stopped saying what the node is. So it is set in the
/// diagram's own small size, as the names are, rather than the window's: the
/// one label on the canvas that is, and the reason. At this size the longest,
/// `subdiagram` and a physical `thermal_mass` in the narrow face, fit as they
/// are drawn, which is a little wider than a font's own measure says.
pub const TYPE_SIZE: u32 = 9;

/// How tall every node is drawn, in pixels.
///
/// One height for all of them, for the reason there is one width: the
/// terminals are drawn a fixed inset from the top and bottom edges, so one
/// height is what puts every node's two rows of terminals the same distance
/// apart. Two nodes level on the grid then have their terminals level too, and
/// a line between them runs straight across rather than stepping by the
/// difference between two heights.
///
/// It was a channel that told two types apart. The outline, the edge, the
/// weight and the colour still do -- see the accessibility tests below -- and
/// a diagram whose lines run straight is worth the channel.
///
/// Room for the name between the two rows of terminals, and the type in the
/// top row between its terminals. A subdiagram's box is the one exception:
/// see [`SUBDIAGRAM_HEIGHT`].
pub const HEIGHT: u32 = 64;

/// The device types that came after the eight edges at two weights were all
/// taken, each with the older type whose edge and weight it shares, and is
/// told from by its label and by its type written along its top: no new
/// line style is made for a type, the user's choice. Held to it by the
/// test that every other pair of types differs in two things that are not
/// colour.
pub const SHARES_A_LINE: [(NodeType, NodeType); 3] = [
    (NodeType::V4l2, NodeType::I2c),
    (NodeType::Usb, NodeType::Serial),
    (NodeType::Bluetooth, NodeType::Network),
];

/// How tall a subdiagram's box is drawn: taller than the others by the
/// summary under its name and the mark that opens it, which has the middle of
/// the bottom edge. A line to its lower terminals steps where one to another
/// node's would run straight, which is the price of saying what is inside it
/// without opening it.
pub const SUBDIAGRAM_HEIGHT: u32 = 80;

/// The error colour, Okabe and Ito's orange, and the only thing it is used
/// for: a node whose configuration is refused, a link with an unbound input,
/// a compute process that will not start. Nothing else.
///
/// Not red, which every TCS program keeps for a situation that is
/// safety-critical. The same as `Colors.error` in tcs-ui's colors.slint,
/// which the windows' words in it are drawn from; a test holds the two
/// together.
pub const ERROR_TINT: &str = "#E69F00";

/// A type's terminals, as the canvas needs them.
///
/// The same two lists [`tcsprotocol::graph::terminals::Terminals`] holds,
/// and for most types literally those: this is a borrowed copy without the
/// merge rule, which is a checking question rather than a drawing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Terminals {
    pub sinks: &'static [&'static str],
    pub sources: &'static [&'static str],
}

impl Terminals {
    /// Whether this type has the named terminal at either end.
    pub fn has(&self, terminal: &str) -> bool {
        self.sinks.contains(&terminal) || self.sources.contains(&terminal)
    }

    /// Every terminal of this type, sinks and then sources.
    ///
    /// For the tests, which ask questions about all of them at once. The
    /// window asks about each by name, because the markup draws each in its
    /// own corner.
    pub fn each(&self) -> impl Iterator<Item = &&'static str> {
        self.sinks.iter().chain(self.sources.iter())
    }
}

/// Where a terminal is drawn, and which way its arrow points.
///
/// Two rows and two columns, and the arrangement is the two streams: the
/// groundward one along the top, left to right, arriving from the device at
/// `world-in` and leaving for the ground at `world-out`; the vehicleward
/// one along the bottom, right to left, arriving from the ground at
/// `moc-in` and leaving for the device at `moc-out`.
///
/// Which means the arrows all point the way the data actually travels across
/// the canvas, because the canvas is laid out the same way: the devices are
/// the leftmost pane and the ground the rightmost. A reader who has noticed
/// that once does not have to read the names again.
///
/// `None` for a name that is not one of the four, which is a computation's
/// own input: those are drawn where the link arrives and not as a terminal.
///
/// # Arguments
///
/// * `terminal` - The terminal's name.
///
/// # Returns
///
/// The corner and the arrow's direction, or `None` for a name that is not
/// one of the four.
pub fn corner_of(terminal: &str) -> Option<Corner> {
    match terminal {
        // The device's own data along the top, travelling rightwards: it
        // arrives from a device on the left and leaves for the ground on the
        // right.
        "world-in" => Some(Corner {
            top: true,
            left: true,
            rightward: true,
        }),
        "world-out" => Some(Corner {
            top: true,
            left: false,
            rightward: true,
        }),
        // And what the ground sends along the bottom, travelling leftwards:
        // it arrives from the ground on the right and leaves for a device on
        // the left.
        "moc-out" => Some(Corner {
            top: false,
            left: true,
            rightward: false,
        }),
        "moc-in" => Some(Corner {
            top: false,
            left: false,
            rightward: false,
        }),
        _ => None,
    }
}

/// Which corner of a node a terminal is drawn in, and which way its arrow
/// points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Corner {
    pub top: bool,
    pub left: bool,
    /// Whether the arrow points right, which is to say towards the ground.
    ///
    /// The way the data on this terminal travels across the canvas, which is
    /// the way the canvas is laid out: the devices are the leftmost working
    /// pane and the ground the rightmost. So the device's own data --
    /// telemetry, on its way to the ground -- points right, and what the ground
    /// sends points left.
    ///
    /// All four carry one. A terminal's name says whose data it is and whether
    /// it arrives or leaves -- `world-in`, `moc-out` -- and the arrow
    /// says which way that is on the screen, which is the half a reader can
    /// take in without reading.
    pub rightward: bool,
}

/// The corners of a node's outline, where the outline is straight-sided.
///
/// One list of points, and everything the markup draws from it -- the shape it
/// fills, the line it strokes, the second line of a doubled edge, the dashes
/// of a broken one -- is worked out here from these. The alternative was four
/// strings each formatting its own arithmetic, which is four places to get a
/// corner wrong.
///
/// A rounded outline's corners are arcs, each drawn as [`ARC_STEPS`] straight
/// pieces, so it is a polygon like the others and takes a dash or a second
/// line the same way.
///
/// Wound clockwise, starting at the top left, and inset half a pixel so the
/// stroke sits inside the node: a path drawn on the boundary is drawn half
/// outside it, and a node that overhangs its own box by a pixel is a node
/// whose terminals and lines are all a pixel out.
///
/// # Arguments
///
/// * `outline`         - The node's outline.
/// * `(width, height)` - The node's size, in pixels.
///
/// # Returns
///
/// The corners, in pixels from the node's upper left corner.
pub fn polygon_of(
    outline: Outline,
    (width, height): (u32, u32),
) -> Vec<(f32, f32)> {
    let (w, h) = (width as f32 - 0.5, height as f32 - 0.5);
    let (left, top) = (0.5, 0.5);
    match outline {
        Outline::Square => vec![(left, top), (w, top), (w, h), (left, h)],
        // Each corner an arc about a centre RADIUS in from both of its sides,
        // clockwise from the top left as the others are wound.
        Outline::Rounded => {
            let r = RADIUS.min((w - left) / 2.0).min((h - top) / 2.0);
            let corners = [
                ((left + r, top + r), std::f32::consts::PI),
                ((w - r, top + r), 1.5 * std::f32::consts::PI),
                ((w - r, h - r), 0.0),
                ((left + r, h - r), 0.5 * std::f32::consts::PI),
            ];
            let mut points = Vec::with_capacity(4 * (ARC_STEPS + 1));
            for ((cx, cy), from) in corners {
                for step in 0..=ARC_STEPS {
                    let angle = from
                        + std::f32::consts::FRAC_PI_2 * step as f32
                            / ARC_STEPS as f32;
                    points.push((cx + r * angle.cos(), cy + r * angle.sin()));
                }
            }
            points
        }
        Outline::Parallelogram => {
            let slant = (h - top) / 2.0;
            vec![(left + slant, top), (w, top), (w - slant, h), (left, h)]
        }
        Outline::Hexagon => {
            let point = POINT.min((h - top) / 2.0).min((w - left) / 2.0);
            let middle = (top + h) / 2.0;
            vec![
                (left + point, top),
                (w - point, top),
                (w, middle),
                (w - point, h),
                (left + point, h),
                (left, middle),
            ]
        }
    }
}

/// The shape to fill, as path data in the node's own coordinates.
///
/// Closed, whatever the line does, and for every outline, a rounded one's
/// arcs included: see [`polygon_of`]. One pixel to one coordinate, so the
/// markup draws it one to one and a stroke keeps its width: a viewbox
/// stretched to fit would stretch the line with it.
///
/// # Arguments
///
/// * `outline` - The node's outline.
/// * `size`    - The node's width and height, in pixels.
///
/// # Returns
///
/// The closed shape as SVG path data.
pub fn shape_of(outline: Outline, size: (u32, u32)) -> String {
    let points = polygon_of(outline, size);
    if points.is_empty() {
        return String::new();
    }
    let mut out = run_of(&points);
    out.push_str(" Z");
    out
}

/// The line to stroke: the outline itself, broken into dashes where the edge
/// is a broken one.
///
pub fn edge_of(outline: Outline, edge: Edge, size: (u32, u32)) -> String {
    line_of(&polygon_of(outline, size), edge)
}

/// The second line of a doubled edge, inset four pixels from the first.
///
/// Empty unless the edge is a doubled one. The inset is taken as a smaller box
/// rather than by moving the points, so that each shape insets the way it is
/// shaped: a parallelogram's inner line leans by its own slant, and a rounded
/// one's corners are rounded about their own centres.
///
/// # Arguments
///
/// * `outline`         - The node's outline.
/// * `edge`            - The node's edge.
/// * `(width, height)` - The node's size, in pixels.
///
/// # Returns
///
/// The inner line as SVG path data, dashed where the edge is broken; an
/// empty string unless the edge is doubled and the node is more than
/// twice `DOUBLE` in each direction.
pub fn inner_of(
    outline: Outline,
    edge: Edge,
    (width, height): (u32, u32),
) -> String {
    if !edge.doubled() || width <= 2 * DOUBLE || height <= 2 * DOUBLE {
        return String::new();
    }
    let inset = DOUBLE as f32;
    let points: Vec<(f32, f32)> =
        polygon_of(outline, (width - 2 * DOUBLE, height - 2 * DOUBLE))
            .into_iter()
            .map(|(x, y)| (x + inset, y + inset))
            .collect();
    line_of(&points, edge)
}

/// How far the second line of a doubled edge is from the first, in pixels.
///
/// Four: at three the two lines read as one thick one at a glance, and at six
/// the inner line starts to crowd a name on the shortest node.
const DOUBLE: u32 = 4;

/// How long a dash is, and the gap after it.
///
/// Eight and five, which at the sizes here gives a node's shortest side three
/// or four dashes: fewer reads as a damaged line and more as a dotted one.
const DASH: f32 = 8.0;
const GAP: f32 = 5.0;

/// And a dotted line's: short enough to be a dot and not a dash, and the
/// gaps no wider than the dashed line's so it still reads as one outline.
const DOT: f32 = 2.0;
const DOT_GAP: f32 = 4.0;

/// One polygon as a line, dashed or whole.
///
/// # Arguments
///
/// * `points` - The polygon's corners, in order.
/// * `edge`   - The edge, which says whether the line is broken and in
///              what pattern.
///
/// # Returns
///
/// The closed line, or its dashes, as SVG path data; an empty string for
/// no points.
fn line_of(points: &[(f32, f32)], edge: Edge) -> String {
    if points.is_empty() {
        return String::new();
    }
    if !edge.broken() {
        let mut out = run_of(points);
        out.push_str(" Z");
        return out;
    }
    dashes_of(points, true, edge.pattern())
}

/// A polygon's points as one move and a line to each of the rest.
///
/// # Arguments
///
/// * `points` - The polygon's corners, in order; there must be at least
///              one.
///
/// # Returns
///
/// The SVG path data, not closed.
///
/// # Panics
///
/// If `points` is empty.
fn run_of(points: &[(f32, f32)]) -> String {
    let mut out = format!("M {:.1} {:.1}", points[0].0, points[0].1);
    for (x, y) in &points[1..] {
        out.push_str(&format!(" L {x:.1} {y:.1}"));
    }
    out
}

/// A polygon as a broken line: one subpath per dash.
///
/// Walked as one line rather than side by side, so the pattern carries on
/// around a corner instead of restarting at each: a dash that began again at
/// every corner would put a dash on all four of them and read as a shape with
/// marked corners.
///
/// Subpaths because that is the only dash a path has here. Slint's Path takes
/// no dash pattern, so a broken line is drawn as the pieces that are there --
/// which is what `route.rs` does for the line being dragged, and for the same
/// reason.
///
/// # Arguments
///
/// * `points`      - The polygon's corners, in order.
/// * `closes`      - Whether a side runs from the last corner back to the
///                   first.
/// * `pattern`     - Each piece in turn, the length of it and of the gap
///                   after it, in pixels; the pattern repeats.
///
/// # Returns
///
/// The dashes as SVG path data, one subpath each.
///
/// # Panics
///
/// If `closes` is `true` and `points` is empty.
fn dashes_of(
    points: &[(f32, f32)],
    closes: bool,
    pattern: &[(f32, f32)],
) -> String {
    // How long the whole pattern is, once round: each piece and its gap.
    let length: f32 = pattern.iter().map(|(piece, gap)| piece + gap).sum();
    let mut sides: Vec<((f32, f32), (f32, f32))> =
        points.windows(2).map(|pair| (pair[0], pair[1])).collect();
    if closes {
        sides.push((points[points.len() - 1], points[0]));
    }

    let mut out = String::new();
    // Where along the dash-and-gap pattern the next side starts, so the
    // pattern runs on round the shape.
    let mut into = 0.0_f32;
    for (from, to) in sides {
        let (run_x, run_y) = (to.0 - from.0, to.1 - from.1);
        let span = (run_x * run_x + run_y * run_y).sqrt();
        if span <= f32::EPSILON {
            continue;
        }
        let at = |along: f32| {
            (from.0 + run_x * along / span, from.1 + run_y * along / span)
        };

        let mut along = -into;
        'side: loop {
            for (piece, gap) in pattern {
                if along >= span {
                    break 'side;
                }
                let start = along.max(0.0);
                let end = (along + piece).min(span);
                if end > start {
                    let (sx, sy) = at(start);
                    let (ex, ey) = at(end);
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(&format!(
                        "M {sx:.1} {sy:.1} L {ex:.1} {ey:.1}"
                    ));
                }
                along += piece + gap;
            }
        }
        // Whatever of the pattern this side ended partway through.
        into = (into + span) % length;
    }
    out
}

/// How far in from a side a shape may be, anywhere on it.
///
/// What the column a name is padded away from has to allow for, over and
/// above the terminals themselves: a leaning shape moves its terminals in, so
/// a name padded by the terminal column alone would be padded into them.
/// Nothing for the shapes that reach their own sides all the way down, which
/// is every outline but the slanted one.
///
/// The second line of a doubled edge needs none of this: it is inset as a
/// smaller box and leans by its own slant. See [`inner_of`].
///
/// # Arguments
///
/// * `outline`          - The node's outline.
/// * `(_width, height)` - The node's size, in pixels; only the height
///                        matters.
///
/// # Returns
///
/// The most the shape is in from a side, in pixels: half the height,
/// rounded up, for a parallelogram, [`POINT`] for a hexagon, and 0 for every
/// other outline.
pub fn room_of(outline: Outline, (_width, height): (u32, u32)) -> i32 {
    match outline {
        Outline::Parallelogram => (height as f32 / 2.0).ceil() as i32,
        Outline::Hexagon => hexagon_room(height, 0, 0),
        _ => 0,
    }
}

/// How far in from its side the shape is, at the row this terminal sits in.
///
/// A terminal is drawn in a corner, and a slanted shape has given two of its
/// corners away, so the terminals of one move in by however much the shape is
/// missing at their own row -- and the line that arrives at a terminal moves
/// with it, or it would end in the notch beside the node.
///
/// Measured at the edge of the terminal's box nearest the top or the bottom,
/// which is where a leaning side is furthest in across the box's own height:
/// the box has to clear the shape along all of it, not at its middle.
///
/// # Arguments
///
/// * `outline`         - The node's outline.
/// * `(width, height)` - The node's size, in pixels.
/// * `corner`          - The corner the terminal is in.
///
/// # Returns
///
/// How far in the shape is at the terminal's row, in whole pixels; 0 for
/// an outline that is not slanted.
pub fn room_at(
    outline: Outline,
    (width, height): (u32, u32),
    corner: Corner,
) -> i32 {
    match outline {
        Outline::Parallelogram => {
            let (h, slant) = (height as f32 - 1.0, (height as f32 - 1.0) / 2.0);
            let inset = TERMINAL_INSET as f32;
            let tall = TERMINAL.1 as f32;
            // The left side leans in as it goes down and the right side leans
            // in as it goes up, so each is furthest in at a different edge of
            // the box: the top of it on the left, the bottom of it on the
            // right. Taking the row's own middle would leave half the box
            // hanging out of the shape.
            let room = if corner.left {
                let y = if corner.top { inset } else { h - inset - tall };
                slant * (1.0 - y / h)
            } else {
                let y = if corner.top { inset + tall } else { h - inset };
                slant * (y / h)
            };
            room.max(0.0).ceil() as i32
        }
        Outline::Hexagon => {
            let (inset, tall) = (TERMINAL_INSET as i32, TERMINAL.1 as i32);
            let top = if corner.top {
                inset
            } else {
                height as i32 - inset - tall
            };
            hexagon_room(height, top, top + tall)
        }
        _ => {
            let _ = (width, corner);
            0
        }
    }
}

/// How large a terminal is drawn, in pixels.
///
/// It was 24 by 10 -- wide enough for an arrow and no wider -- and that is a
/// strip a person has to aim at, which is the complaint this answers: a press
/// has to land on a terminal exactly, since the terminal is what says which
/// stream the line carries, where the release only has to land on a node.
/// Twice the area, and both ways about, so the hand has room in whichever
/// direction it is short.
///
/// What bounds it is the smallest node, which is every one at 40 tall, and
/// the type with all four, `app_all_veh`: two rows of terminals and their
/// insets have to fit inside that height and leave the rows apart, and the
/// two columns have to fit inside [`WIDTH`] -- see
/// `tests::the_terminals_of_every_type_fit_inside_it`, which is what says so
/// rather than this comment. The name is clear of them either way: a label is
/// padded away from whichever side carries terminals, so the boxes and the
/// name cannot collide however tall they grow.
pub const TERMINAL: (u32, u32) = (36, 14);

/// How far a terminal sits from the corner it is in.
///
/// Inside the node and inside its border, so that the box a person presses and
/// the box a link arrives at are the same box.
pub const TERMINAL_INSET: u32 = 3;

/// Where a terminal is drawn on a node of this size at `at`, relative to the
/// node.
///
/// Here rather than in the markup for the reason the link routes are here:
/// geometry is arithmetic, and arithmetic in a layout language cannot be
/// tested. The test below is what says the four of them land in four
/// different corners and clear each other.
///
/// On the grid: the box's upper left corner is on one of the lines five
/// millimetres apart -- see `pane::NODE_STEP_MM` -- so the terminals of nodes
/// line up with each other and with those lines, and a line between two level
/// terminals runs along one. Which is why the node's place is asked: a
/// millimetre is not a whole number of pixels, so the same corner of two nodes
/// is not the same number of pixels in from each. The first line in from the
/// border at the top and the left, the last at the bottom and the right, so a
/// terminal is never pushed out of its node or across its slant and keeps at
/// least its inset on every side. A node where a node may be -- a step of five
/// millimetres -- has its two rows ten millimetres apart.
///
/// # Arguments
///
/// * `outline`         - The node's outline.
/// * `corner`          - The corner the terminal is in.
/// * `(width, height)` - The node's size, in pixels.
/// * `at`              - Where the node's upper left corner is, in pixels.
///
/// # Returns
///
/// The terminal box's upper left corner, in pixels from the node's.
pub fn terminal_at(
    outline: Outline,
    corner: Corner,
    (width, height): (u32, u32),
    at: (i32, i32),
) -> (i32, i32) {
    use crate::pane::{line_ceil, line_floor};

    let inset = TERMINAL_INSET as i32;
    let far = |whole: u32, box_: u32| whole as i32 - box_ as i32 - inset;
    // In by whatever the outline is missing at this row: see `room_at`.
    let room = room_at(outline, (width, height), corner);
    let x = if corner.left {
        line_ceil(at.0 + inset + room)
    } else {
        line_floor(at.0 + far(width, TERMINAL.0) - room)
    };
    let y = if corner.top {
        line_ceil(at.1 + inset)
    } else {
        line_floor(at.1 + far(height, TERMINAL.1))
    };
    (x - at.0, y - at.1)
}

/// How far a node's type is kept from what is either side of it along the
/// top: a terminal box, or the shape's own side.
pub const TYPE_GAP: i32 = 2;

/// Where a node's type is written along its top: between the terminals in
/// the two top corners, or the shape's own sides where a corner has none.
///
/// A leaning shape's side is followed at the top row, so the type of a
/// device, whose upper left corner the slant has given away, starts where
/// the shape does rather than in the notch beside it.
///
/// # Arguments
///
/// * `outline`         - The node's outline.
/// * `size`            - The node's width and height, in pixels.
/// * `at`              - Where the node is, which the terminals are placed
///                       from: see [`terminal_at`].
/// * `(left, right)`   - Whether there is a terminal in the upper left
///                       corner, and in the upper right.
///
/// # Returns
///
/// The band's left and right ends, in pixels from the node's left side.
pub fn type_band(
    outline: Outline,
    size: (u32, u32),
    at: (i32, i32),
    (left, right): (bool, bool),
) -> (i32, i32) {
    let corner = |left| Corner {
        top: true,
        left,
        rightward: true,
    };
    let start = if left {
        terminal_at(outline, corner(true), size, at).0 + TERMINAL.0 as i32
    } else {
        room_at(outline, size, corner(true))
    };
    let end = if right {
        terminal_at(outline, corner(false), size, at).0
    } else {
        size.0 as i32 - room_at(outline, size, corner(false))
    };
    (start + TYPE_GAP, end - TYPE_GAP)
}

/// Which terminal a link end means on a node of this type, for the drawing.
///
/// `named` is what the link wrote, where it wrote one, and `sink` says which
/// end of the link this is. Three answers in order of authority: the terminal
/// the link named, where the type has it; the only terminal of that kind,
/// where there is one; and otherwise the groundward one -- `world-in`
/// where data arrives and `world-out` where it leaves -- because telemetry
/// on its way to the ground is what a node does unless the file says
/// otherwise.
///
/// `None` only for a type this build does not know, which is drawn as a node
/// with no terminals at all.
///
/// This is the drawing's question and not the checking's. A link into a
/// computation that named `in0` resolves here to the sink the line should be
/// drawn to; what `in0` *means* is the computation's business, and
/// [`tcsprotocol::graph::terminals::terminal_at`] is what the checking
/// asks.
///
/// # Arguments
///
/// * `node_type` - The node type's spelling.
/// * `function`  - Its `function`, for a computation: see
///                 [`terminals_for`].
/// * `named`     - The terminal the link names, if it names one.
/// * `sink`      - Whether this end is where data arrives.
///
/// # Returns
///
/// The terminal's name, or `None` for a type this build does not know or
/// one with no terminal that fits.
pub fn terminal_for(
    node_type: &str,
    function: Option<&str>,
    named: Option<&str>,
    sink: bool,
) -> Option<&'static str> {
    let terminals = terminals_for(node_type, function)?;
    let ours = if sink {
        terminals.sinks
    } else {
        terminals.sources
    };

    if let Some(named) = named {
        if let Some(found) = ours.iter().find(|terminal| **terminal == named) {
            return Some(found);
        }
    }
    match ours {
        [only] => Some(only),
        _ => {
            let groundward = if sink { "world-in" } else { "world-out" };
            ours.iter()
                .find(|terminal| **terminal == groundward)
                .copied()
        }
    }
}

/// Gives the terminals a node is drawn with: its type's, or for a
/// computation whose function fixes them, the function's.
///
/// The one place a drawing or an editor asks, so that a rectangular wave --
/// a computation that takes nothing and sends by `moc-out` alone -- is
/// drawn with that one terminal and offered no other, as
/// [`tcsprotocol::graph::terminals::terminals_for`] says.
///
/// # Arguments
///
/// * `node_type` - The node type's spelling.
/// * `function`  - Its `function`, for a computation, and `None` otherwise.
///
/// # Returns
///
/// Its terminals, or `None` for a type this build does not know.
pub fn terminals_for(
    node_type: &str,
    function: Option<&str>,
) -> Option<Terminals> {
    if node_type == "compute" {
        if let Some(fixed) =
            tcsprotocol::graph::terminals::terminals_for(node_type, function)
        {
            return Some(Terminals {
                sinks: fixed.sinks,
                sources: fixed.sources,
            });
        }
    }
    NodeType::ALL
        .iter()
        .find(|t| t.spelling() == node_type)
        .map(|t| t.terminals())
}

/// Where a line joins a node at this terminal, and which way it points there.
///
/// The outer edge of the terminal's own box, halfway down it: a line that
/// stopped at the node's edge beside the box would read as a line that misses
/// it. The direction is the box's own arrow -- a terminal on the left side
/// faces left -- which is what makes the line, the arrowhead and the arrow
/// drawn inside the terminal all say the same thing.
///
/// `at` is where the node is. `None` for a type this build does not know, or a
/// name that is not one of the four.
///
/// # Arguments
///
/// * `node_type` - The node type's spelling.
/// * `at`        - Where the node's upper left corner is, in pixels.
/// * `terminal`  - The terminal's name.
///
/// # Returns
///
/// The point the line joins, in pixels, and whether the line points
/// right there.
pub fn attachment(
    node_type: &str,
    at: (i32, i32),
    terminal: &str,
) -> Option<((f32, f32), bool)> {
    let found = NodeType::ALL.iter().find(|t| t.spelling() == node_type)?;
    let corner = corner_of(terminal)?;
    let drawn = found.appearance();
    let (width, height) = drawn.size;
    let (_, y) = terminal_at(drawn.outline, corner, (width, height), at);

    // In from the side by whatever the outline is missing at this row, so a
    // line meets a slanted node where the node is rather than where its box
    // is: the terminal moved in by the same amount, and a line that stopped
    // at the box would stop in the notch beside the shape.
    let room = room_at(drawn.outline, (width, height), corner) as f32;
    let edge = if corner.left {
        at.0 as f32 + room
    } else {
        (at.0 + width as i32) as f32 - room
    };
    Some((
        (edge, at.1 as f32 + y as f32 + TERMINAL.1 as f32 / 2.0),
        corner.rightward,
    ))
}

/// The box a terminal is drawn in, relative to the node.
///
/// For the tests, which let go of a line over a terminal because that is where
/// a person naturally aims. The gesture itself does not ask: a line is drawn
/// from the terminal that was pressed, and where it lands is a question about
/// the node under the pointer and not about these boxes -- see `landed` in
/// `main.rs`, which is what made aiming at them unnecessary.
///
/// `None` for a type this build does not know or a name that is not one of the
/// four.
///
/// # Arguments
///
/// * `node_type` - The node type's spelling.
/// * `at`        - Where the node's upper left corner is, in pixels.
/// * `terminal`  - The terminal's name.
///
/// # Returns
///
/// The box's left, top, width and height, in pixels.
pub fn terminal_box(
    node_type: &str,
    at: (i32, i32),
    terminal: &str,
) -> Option<(f32, f32, f32, f32)> {
    let found = NodeType::ALL.iter().find(|t| t.spelling() == node_type)?;
    let corner = corner_of(terminal)?;
    let drawn = found.appearance();
    let (x, y) = terminal_at(drawn.outline, corner, drawn.size, at);
    Some((
        (at.0 + x) as f32,
        (at.1 + y) as f32,
        TERMINAL.0 as f32,
        TERMINAL.1 as f32,
    ))
}

/// How wide the margin is either side of a subdiagram's page, which holds
/// the page's edge: the four terminals a line from another file arrives at
/// or leaves by. See `tcsprotocol::graph::exports`.
///
/// Outside the working panes rather than over them, because the panes are
/// where nodes go, and an edge drawn over the device pane's first column
/// would be drawn over the devices in it.
pub const EDGE: u32 = TERMINAL.0 + 2 * EDGE_GAP;

/// The room either side of an edge terminal in its margin.
const EDGE_GAP: u32 = 10;

/// How far down the page an edge's upper row of terminals is: below the
/// band the panes are named in.
const EDGE_TOP: u32 = 48;

/// How far apart the edge's two rows of terminals are.
const EDGE_ROW: u32 = TERMINAL.1 + 18;

/// The box one of a subdiagram's edge terminals is drawn in.
///
/// Each where the corner of the same name is on a node: `world-in` and
/// `moc-out` on the left, `world-out` and `moc-in` on the right, the
/// readings' row above what the ground sends. So the edge reads as the
/// subdiagram's box seen from inside, which is what it is.
///
/// # Arguments
///
/// * `terminal` - The terminal's name.
/// * `inside`   - Where what is inside the page begins and ends, in the
///                working panes' own coordinates: the left margin ends at
///                the first and the right one begins at the second. The
///                Physical pane is inside -- it is the page's, left of the
///                devices -- so the first is below nought by its width.
///
/// # Returns
///
/// The box's left, top, width and height, in the working panes' own
/// coordinates, the left margin's being left of `inside.0`; `None` for a
/// name that is not one of the four.
pub fn edge_box(
    terminal: &str,
    inside: (f32, f32),
) -> Option<(f32, f32, f32, f32)> {
    let corner = corner_of(terminal)?;
    let x = if corner.left {
        inside.0 - (EDGE_GAP + TERMINAL.0) as f32
    } else {
        inside.1 + EDGE_GAP as f32
    };
    let row = if corner.top { 0 } else { EDGE_ROW };
    Some((
        x,
        (EDGE_TOP + row) as f32,
        TERMINAL.0 as f32,
        TERMINAL.1 as f32,
    ))
}

/// One of a subdiagram's edge terminals, where its page draws it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeTerminal {
    /// The terminal's name.
    pub terminal: &'static str,
    /// Its box's left and top: see [`edge_box`].
    pub x: f32,
    pub y: f32,
    /// Whether its arrow points right, towards the devices.
    pub rightward: bool,
}

/// A subdiagram's four edge terminals, as its page draws them.
///
/// # Arguments
///
/// * `inside` - Where what is inside the page begins and ends: see
///              [`edge_box`].
///
/// # Returns
///
/// Each terminal, where [`edge_box`] puts it.
pub fn edge_terminals(inside: (f32, f32)) -> Vec<EdgeTerminal> {
    ["world-in", "moc-out", "world-out", "moc-in"]
        .into_iter()
        .filter_map(|terminal| {
            let (x, y, _, _) = edge_box(terminal, inside)?;
            Some(EdgeTerminal {
                terminal,
                x,
                y,
                rightward: corner_of(terminal)?.rightward,
            })
        })
        .collect()
}

/// Where a line joins one of a subdiagram's edge terminals, and which way it
/// points there.
///
/// At the working panes' own edge, halfway down the terminal's row: the
/// line runs up to the margin and the terminal sits in it, so no line is
/// drawn in the margin and none has a point below nought.
///
/// # Arguments
///
/// * `terminal` - The terminal's name.
/// * `inside`   - Where what is inside the page begins and ends: see
///                [`edge_box`].
///
/// # Returns
///
/// The point, and whether the line points right there; `None` for a name
/// that is not one of the four.
pub fn edge_attachment(
    terminal: &str,
    inside: (f32, f32),
) -> Option<((f32, f32), bool)> {
    let corner = corner_of(terminal)?;
    let (_, y, _, height) = edge_box(terminal, inside)?;
    let x = if corner.left { inside.0 } else { inside.1 };
    Some(((x, y + height / 2.0), corner.rightward))
}

/// How much of a node's width a terminal takes up, with room to spare.
///
/// What the label is padded by on whichever side carries terminals: the name
/// stays in the middle of the node and stops short of the corner boxes, rather
/// than a row being reserved at the top and the bottom -- which would leave
/// a few pixels for a name on the shortest node.
pub const TERMINAL_COLUMN: u32 = TERMINAL.0 + 2 * TERMINAL_INSET;

/// How tall a row of terminals is, with its inset above and below.
///
/// The band along the top of a node that its type is written in, between the
/// terminals in the two top corners.
pub const TERMINAL_ROW: u32 = TERMINAL.1 + 2 * TERMINAL_INSET;

/// Every node type the editor can place.
///
/// The order is the order the palette shows them in: the devices a vehicle has,
/// then what happens to their data, then where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeType {
    I2c,
    Spi,
    /// A temperature sensor on an I2C bus, fixed to a thermal mass: see
    /// `tcsprotocol::node::device::i2c_tmass`.
    I2cTmass,
    /// And one that is a SPI peripheral.
    SpiTmass,
    Serial,
    /// A synchronous serial line, which Linux drives as a network interface.
    Hdlc,
    Can,
    Iio,
    /// A hand controller's absolute axes, read through an event device: see
    /// `tcsprotocol::node::device::evdev`.
    Evdev,
    /// A PTP hardware clock, read for its time and its offset from the
    /// system's: see `tcsprotocol::node::device::phc`.
    Phc,
    /// A camera, read through V4L2 for its newest frame: see
    /// `tcsprotocol::node::device::v4l2`.
    V4l2,
    /// A vendor-specific USB device, read and written through its own USB
    /// endpoints: see `tcsprotocol::node::device::usb`.
    Usb,
    /// One value of a Bluetooth Low Energy sensor, read, notified or
    /// written: see `tcsprotocol::node::device::bluetooth`.
    Bluetooth,
    Rpmsg,
    Network,
    DeviceFile,
    /// Discrete lines watched, driven, and some of each: see
    /// `tcsprotocol::node::device::gpio::Kind`.
    GpioIn,
    GpioOut,
    GpioInout,
    Compute,
    /// A vehicle node that takes what the ground sends and drops it.
    NullGateway,
    /// A vehicle node that takes a device's data and drops it.
    NullDevice,
    /// A vehicle node that takes what the ground sends and sends it on both
    /// ways: as gateway data, and again as device data.
    TeeGateway,
    /// A vehicle node that takes a device's data and sends it on both ways:
    /// as device data, and again as gateway data.
    TeeDevice,
    /// A vehicle node that answers each ping from the ground with the
    /// vehicle's time. See `tcsprotocol::node::vehicle::ping`.
    Ping,
    /// A vehicle node that unstuffs a device's COBS frames and stuffs what
    /// is sent it. See `tcsprotocol::node::vehicle::cobs`.
    Cobs,
    /// A vehicle node that takes the data out of a device's frames that
    /// start with their length, and frames what is sent it. See
    /// `tcsprotocol::node::vehicle::length_framed`.
    LengthFramed,
    Log,
    /// A program of the vehicle's own, taking part in the graph over the file
    /// interfaces `tcsapp` describes. Three of them, which differ in which of
    /// the two data interfaces the program is run with: see
    /// `tcsprotocol::node::app`.
    AppDeviceVeh,
    AppGatewayVeh,
    AppAllVeh,
    /// And a device that is a program rather than hardware: one that is asked
    /// for a reading and answers, and one that is never asked and reports of
    /// its own accord. The same file interfaces, on the other side of the
    /// graph, so these two are placed on the device pane.
    AppDev,
    AppAllDev,
    GatewayRadio,
    /// The ground station again, a Yamcs one: every packet a CCSDS Space
    /// Packet. See `tcsprotocol::gateway`.
    GatewayYamcs,
    /// A link to an F´ flight computer's bridge component, which the vehicle
    /// answers to in place of the ground: see `tcsprotocol::gateway`.
    GatewayFprime,
    /// A link to a cFS flight computer's software bus, as a peer of its SBN:
    /// see `tcsprotocol::gateway`.
    GatewayCfs,
    /// A diagram of its own, kept in its own file and shown here as one box.
    Subdiagram,
}

impl NodeType {
    /// Every type, for the palette and for the tests.
    pub const ALL: [NodeType; 38] = [
        NodeType::I2c,
        NodeType::Spi,
        NodeType::I2cTmass,
        NodeType::SpiTmass,
        NodeType::Serial,
        NodeType::Hdlc,
        NodeType::Can,
        NodeType::Iio,
        NodeType::Evdev,
        NodeType::Phc,
        NodeType::V4l2,
        NodeType::Usb,
        NodeType::Bluetooth,
        NodeType::Rpmsg,
        NodeType::Network,
        NodeType::DeviceFile,
        NodeType::GpioIn,
        NodeType::GpioOut,
        NodeType::GpioInout,
        NodeType::Compute,
        NodeType::TeeGateway,
        NodeType::TeeDevice,
        NodeType::Ping,
        NodeType::Cobs,
        NodeType::LengthFramed,
        NodeType::Log,
        NodeType::NullGateway,
        NodeType::NullDevice,
        NodeType::AppDeviceVeh,
        NodeType::AppGatewayVeh,
        NodeType::AppAllVeh,
        NodeType::AppDev,
        NodeType::AppAllDev,
        NodeType::GatewayRadio,
        NodeType::GatewayYamcs,
        NodeType::GatewayFprime,
        NodeType::GatewayCfs,
        NodeType::Subdiagram,
    ];

    /// The word the configuration file uses, which is the word the editor
    /// shows: an operator reading the file and an operator reading the canvas
    /// should not have to translate.
    ///
    /// # Returns
    ///
    /// The type's spelling, as in a configuration's `type:`.
    pub fn spelling(self) -> &'static str {
        match self {
            NodeType::I2c => "i2c",
            NodeType::Spi => "spi",
            NodeType::I2cTmass => "i2c_tmass",
            NodeType::SpiTmass => "spi_tmass",
            NodeType::Serial => "serial",
            NodeType::Hdlc => "hdlc",
            NodeType::Can => "can",
            NodeType::Iio => "iio",
            NodeType::Evdev => "evdev",
            NodeType::Phc => "phc",
            NodeType::V4l2 => "v4l2",
            NodeType::Usb => "usb",
            NodeType::Bluetooth => "bluetooth",
            NodeType::Rpmsg => "rpmsg",
            NodeType::Network => "network",
            NodeType::DeviceFile => "device-file",
            NodeType::GpioIn => "gpio_in",
            NodeType::GpioOut => "gpio_out",
            NodeType::GpioInout => "gpio_inout",
            NodeType::Compute => "compute",
            NodeType::NullGateway => "null-gateway",
            NodeType::NullDevice => "null-device",
            NodeType::TeeGateway => "tee-gateway",
            NodeType::TeeDevice => "tee-device",
            NodeType::Ping => "ping",
            NodeType::Cobs => "cobs",
            NodeType::LengthFramed => "length-framed",
            NodeType::Log => "log",
            NodeType::AppDeviceVeh => "app_device_veh",
            NodeType::AppGatewayVeh => "app_gateway_veh",
            NodeType::AppAllVeh => "app_all_veh",
            NodeType::AppDev => "app_dev",
            NodeType::AppAllDev => "app_all_dev",
            NodeType::GatewayRadio => "gateway_radio",
            NodeType::GatewayYamcs => "gateway_yamcs",
            NodeType::GatewayFprime => "gateway_fprime",
            NodeType::GatewayCfs => "gateway_cfs",
            NodeType::Subdiagram => "subdiagram",
        }
    }

    /// What a node of this type says about itself.
    ///
    /// The attributes the configuration gives each type, in the order the
    /// manual lists them, with the ones that must be stated marked. Two things
    /// come of having them written down rather than inferred from what a node
    /// happens to hold:
    ///
    /// the editor can show a node's fields before any of them are filled in,
    /// so a person placing an I2C device is told it needs a bus and an address
    /// rather than having to know; and a required attribute left empty is a
    /// fault the editor can mark, which is the same check `tcs-verify` makes on
    /// the ground and tcspecial makes again aboard.
    ///
    /// Not exhaustive for `compute`, whose parameters depend on which function
    /// it runs: those are whatever the function wants, so the editor takes
    /// what it is given there and the validation belongs to the function.
    ///
    /// # Returns
    ///
    /// Each attribute's name and whether it must be stated.
    pub fn attributes(self) -> &'static [(&'static str, bool)] {
        match self {
            // A sensor on a thermal mass says what the device it is reached
            // as says, and its sim_address, where a simulated run reaches it.
            NodeType::I2cTmass => &[
                ("path", true),
                ("address", true),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("read_size", false),
                ("ten_bit", false),
                ("pec", false),
                ("retries", false),
                ("timeout", false),
                ("init", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::SpiTmass => &[
                ("path", true),
                ("max_speed", true),
                ("spi_mode", true),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("read_size", false),
                ("bits_per_word", false),
                ("bit_order", false),
                ("cs_active", false),
                ("init", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::I2c => &[
                ("path", true),
                ("address", true),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("read_size", false),
                ("ten_bit", false),
                ("pec", false),
                ("retries", false),
                ("timeout", false),
                ("init", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::Spi => &[
                ("path", true),
                ("max_speed", true),
                ("spi_mode", true),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("read_size", false),
                ("bits_per_word", false),
                ("bit_order", false),
                ("cs_active", false),
                ("init", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::Serial => &[
                ("path", true),
                ("datarate", true),
                ("byte_length", true),
                ("stop_bits", true),
                ("max_length", true),
                ("parity", false),
                ("read_timeout", false),
                ("terminators", false),
                ("length_prefix", false),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("init", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            // An interface, not a path: see
            // tcsprotocol::node::device::hdlc. The standard and the clock
            // are required because a line carries no negotiation; the rate is
            // required only where this end generates the clock, which the
            // palette cannot say, so it is shown as optional and the checking
            // has the rule.
            NodeType::Hdlc => &[
                ("interface", true),
                ("standard", true),
                ("clock_type", true),
                ("clock_rate", false),
                ("encoding", false),
                ("frame_check", false),
                ("loopback", false),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("init", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::Can => &[
                ("interface", true),
                ("can_id", true),
                ("can_fd", false),
                ("loopback", false),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("init", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::Iio => &[
                ("path", true),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            // Its axes, each with the range the device must state, are the
            // reading, which says its size: no read_size, trigger or init,
            // there being nothing to ask or write.
            NodeType::Evdev => &[
                ("path", true),
                ("axes", true),
                ("group", false),
                ("polling_interval", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("format", false),
            ],
            // Its reading is its time and its offset, which say its size: no
            // read_size, trigger or init, there being nothing to ask or
            // write.
            NodeType::Phc => &[
                ("path", true),
                ("group", false),
                ("polling_interval", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("format", false),
            ],
            // Its reading is a whole frame of the terms it states, which say
            // its size: no read_size, trigger or init, there being nothing
            // to ask or write.
            NodeType::V4l2 => &[
                ("path", true),
                ("width", true),
                ("height", true),
                ("pixel_format", true),
                ("buffers", false),
                ("group", false),
                ("polling_interval", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("format", false),
            ],
            // Found by its IDs, and read, written or both through the USB
            // endpoints it gives: one of the two at least, which the
            // configuration's check holds it to.
            NodeType::Usb => &[
                ("vendor", true),
                ("product", true),
                ("serial", false),
                ("in_endpoint", false),
                ("out_endpoint", false),
                ("read_size", false),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("init", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            // Found by its adapter and address, and its value by its
            // service and characteristic; read at a polling_interval, or
            // notified, which the configuration's check holds it to.
            NodeType::Bluetooth => &[
                ("adapter", true),
                ("address", true),
                ("address_type", true),
                ("service", true),
                ("characteristic", true),
                ("notify", false),
                ("duplicate_uuid", false),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("init", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::Rpmsg => &[
                ("path", true),
                ("service", true),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("init", false),
                ("sim_address", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::Network => &[
                ("protocol", true),
                ("address", true),
                // Only with protocol raw, whose address is a host alone.
                ("ip_protocol", false),
                // Only on a udp or unix_dgram device that speaks first.
                ("sends_from", false),
                // Only with protocol tcp or unix_stream, where max_length is
                // then wanted; the checking has the rule.
                ("max_length", false),
                ("read_timeout", false),
                ("terminators", false),
                ("length_prefix", false),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("init", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            NodeType::DeviceFile => &[
                ("path", true),
                ("group", false),
                ("trigger", false),
                ("polling_interval", false),
                ("read_delay", false),
                ("init", false),
                ("world-out-type", false),
                ("moc-in-type", false),
                ("format", false),
            ],
            // A set of discrete lines is neither asked nor polled: it is
            // watched, by its edges or by a report of what it is, which is
            // `state_interval`. So none of the words that drive a device
            // that is read -- a trigger, the rate it goes out at, the delay
            // before reading, the floor between reads -- is one of these.
            NodeType::GpioIn => &[
                ("path", true),
                ("lines", true),
                ("state_interval", true),
                ("bias", false),
                ("debounce", false),
                ("group", false),
                ("sim_address", false),
            ],
            // Driven lines say which, and what they start at, and nothing
            // about watching: an output has nothing to hold or debounce.
            NodeType::GpioOut => &[
                ("path", true),
                ("lines", true),
                ("init", false),
                ("sim_address", false),
            ],
            // And driven lines that report what they were told, on a beat
            // they have to say.
            NodeType::GpioInout => &[
                ("path", true),
                ("lines", true),
                ("state_interval", true),
                ("init", false),
                ("sim_address", false),
            ],
            // Every term any computation takes, which is what this list is for:
            // the function itself is required of all of them, and each of the
            // rest is required by the one function that uses it -- a rule this
            // list cannot state and `tcsprotocol::node::vehicle::compute`
            // does. Grouped by computation, in the order the tree offers them.
            //
            // Held against that module by
            // `tests::the_compute_fields_are_every_computations_terms`: three
            // of these were missing, and a thermostat placed from a palette
            // with no description behind it had nowhere to type its setpoint.
            NodeType::Compute => &[
                ("function", true),
                // what it takes and sends: see "Typed links" in the design
                ("type-in", false),
                ("type-out", false),
                // to_kelvin, to_value
                ("scale", false),
                ("offset", false),
                // vote
                ("inputs", false),
                ("algorithm", false),
                ("age", false),
                ("carries", false),
                // consolidator, whose inputs are a vote's above
                ("send", false),
                ("interval", false),
                ("defaults", false),
                // thermostat
                ("setpoint", false),
                ("half_band", false),
                // process
                ("executable", false),
                ("timeout", false),
                ("restart", false),
                // rectangular_wave
                ("high_state", false),
                ("low_state", false),
                ("period", false),
                ("pulse_duration", false),
                ("duty_factor", false),
                ("rise_time", false),
                ("fall_time", false),
                ("phase", false),
                ("polling_interval", false),
            ],
            // Nothing at all. A null node drops what arrives: a name and a
            // type are the whole of what there is to say, and the
            // configuration check refuses any attribute written on one.
            NodeType::NullGateway | NodeType::NullDevice => &[],
            // A tee sends what arrives on both ways, and says only the type
            // it carries, which is bytes where it says nothing.
            NodeType::TeeGateway | NodeType::TeeDevice => &[("carries", false)],
            // Nothing either, for the same reason: what a ping node does is
            // fixed by the format of a ping, and the check refuses an
            // attribute on one as it does on a null node.
            NodeType::Ping => &[],
            // What each says of its frames: `cobs` only the type it unframes,
            // a COBS frame having nothing else to choose.
            NodeType::Cobs => &[("carries", false)],
            NodeType::LengthFramed => &[
                ("length_bytes", true),
                ("byte_order", false),
                ("length_counts", false),
                ("length_adjust", false),
                ("checksum", false),
                ("checksum_covers", false),
                ("carries", false),
            ],
            NodeType::Log => &[("directory", true), ("format", true)],
            // Read from the rules rather than repeated, as the terminals are:
            // what an app node may say is `tcsprotocol::node::app`'s, and
            // it differs by kind -- the argument for a stream is said by the
            // kinds that handle that stream -- so each of the five asks for its
            // own and an attribute added there appears in a node's window
            // without this file being touched.
            NodeType::AppDeviceVeh
            | NodeType::AppGatewayVeh
            | NodeType::AppAllVeh
            | NodeType::AppDev
            | NodeType::AppAllDev => {
                tcsprotocol::node::app::attributes_of(self.spelling())
                    .expect("a type that is one of the app kinds")
            }
            NodeType::GatewayRadio => {
                &[("ground_base", true), ("address", false)]
            }
            NodeType::GatewayYamcs => &[
                ("ground_base", true),
                ("apid_base", true),
                ("address", false),
            ],
            NodeType::GatewayFprime => &[
                ("bridge_base", true),
                ("fprime_id_base", true),
                ("address", false),
            ],
            NodeType::GatewayCfs => &[("tlm_base", true), ("cmd_msgid", false)],
            NodeType::Subdiagram => &[("file", true)],
        }
    }

    /// Which terminals a node of this type has, as the canvas draws them.
    ///
    /// The four names and what each one is belong to
    /// [`tcsprotocol::graph::terminals`], and for every type that module
    /// has an answer for -- a device kind, the ground link, a tee -- this
    /// reads it rather than repeating it: a terminal added there appears on the
    /// canvas without this file being touched, and the two cannot disagree
    /// about what a device has.
    ///
    /// The rest are the types whose terminals that module calls their own
    /// business. The canvas has to draw something, because a terminal is the
    /// only thing a link can be dragged from or to -- a node with none drawn
    /// is a node nothing can be linked to -- and what is drawn is this:
    ///
    /// * a computation may be on either stream in either direction. The
    ///   readings arrive at it, its result goes to the ground, and the shipped
    ///   thermostat drives a line with it -- so it has all four. Its named
    ///   inputs, `in0` and the rest, are a vote's own affair and are not
    ///   terminals: a line dragged to a computation that declares inputs fills
    ///   the next free one, and no terminal is written;
    /// * a log is written to and read by nobody aboard, so it has the one
    ///   arriving terminal and no leaving one. Nothing can be dragged out of a
    ///   log, which is the rule the flight software enforces anyway;
    /// * a page of its own has all four, because what is inside it may have
    ///   any of them and nothing out here knows which.
    ///
    /// What is *drawn* and what is *written* are not the same question. A
    /// terminal is written into the file only where the type has more than one
    /// of that kind -- see [`NodeType::must_name`] -- so the file keeps saying
    /// `{ from: temp_1, to: gateway }`, which is what the schema reads it as
    /// anyway.
    ///
    /// # Returns
    ///
    /// The type's sinks and sources.
    pub fn terminals(self) -> Terminals {
        // What tcsprotocol says, where it says anything.
        if let Some(terminals) =
            tcsprotocol::graph::terminals::terminals_of(self.spelling())
        {
            return Terminals {
                sinks: terminals.sinks,
                sources: terminals.sources,
            };
        }
        match self {
            NodeType::Log => Terminals {
                sinks: &["world-in"],
                sources: &[],
            },
            // A computation and a page: both ends of both streams.
            _ => Terminals {
                sinks: &["world-in", "moc-in"],
                sources: &["world-out", "moc-out"],
            },
        }
    }

    /// Whether a link leaving or arriving here has to say which terminal.
    ///
    /// Only where the type has more than one of that kind, which is the
    /// schema's own rule for what a link end may leave unwritten -- and the
    /// rule that keeps the editor from writing a name into every link in every
    /// file it saves. `sink` says which end: `true` for where data arrives.
    ///
    /// Asked of [`NodeType::terminals`], which is the table the canvas drew
    /// from: the question is about the gesture, and what the gesture pointed at
    /// is one of the boxes on the screen. Asking the schema's table instead
    /// threw away what a person had just said -- a computation has two data
    /// sinks drawn on it and the schema calls its sinks its own business, so a
    /// line dragged to the `moc-in` in its upper left was recorded as a
    /// link naming no terminal, and then drawn arriving at the other corner.
    ///
    /// # Arguments
    ///
    /// * `sink` - `true` for the end where data arrives, `false` for where it
    ///            leaves.
    ///
    /// # Returns
    ///
    /// Whether the type has more than one terminal of that kind.
    pub fn must_name(self, sink: bool) -> bool {
        let terminals = self.terminals();
        let how_many = if sink {
            terminals.sinks.len()
        } else {
            terminals.sources.len()
        };
        how_many > 1
    }

    /// Which family this type belongs to.
    ///
    /// The families are what the types are for, within the three outlines: a
    /// parallelogram is data crossing a boundary, a device; a rounded box is
    /// a process, a part of the vehicle; and a plain rectangle is something
    /// outside the system, the ground. The palette shows the types under these
    /// headings, which is how the grammar gets taught -- a flat list of twenty
    /// shapes hides the pattern that would make them learnable.
    ///
    /// # Returns
    ///
    /// The family's heading, as the palette shows it.
    pub fn family(self) -> &'static str {
        match self {
            NodeType::I2c
            | NodeType::Spi
            | NodeType::I2cTmass
            | NodeType::SpiTmass
            | NodeType::Serial
            | NodeType::Hdlc
            | NodeType::Can
            | NodeType::Iio
            | NodeType::Evdev
            | NodeType::Phc
            | NodeType::V4l2
            | NodeType::Usb
            | NodeType::Bluetooth
            | NodeType::Rpmsg
            | NodeType::Network
            | NodeType::DeviceFile => "Sensors/actuators",
            NodeType::GpioIn | NodeType::GpioOut | NodeType::GpioInout => {
                "Discrete lines"
            }
            NodeType::Compute => "Computation",
            // Where a stream goes both ways, and where one stops.
            NodeType::TeeGateway | NodeType::TeeDevice => "Pass-through",
            NodeType::NullGateway | NodeType::NullDevice => "Ends of the graph",
            NodeType::Ping => "Link checks",
            // What stands between a device that frames what it sends and
            // everything that reads it.
            NodeType::Cobs | NodeType::LengthFramed => "Framing",
            // Two families of one, because they are two kinds of end and now
            // two shapes: the log is where the data stops on board and the
            // ground station is where it leaves the vehicle. They are also in
            // two different panes, so one heading over both was never read as
            // a group by anybody.
            NodeType::Log => "Ends of the graph",
            // A family of three, and the heading says what they have in
            // common: the node is a program, and what it does is not in this
            // software at all.
            NodeType::AppDeviceVeh
            | NodeType::AppGatewayVeh
            | NodeType::AppAllVeh => "Programs of their own",
            // The same thing on the other side of the canvas, and a heading of
            // its own because it is a different sentence: these are not parts
            // of the system written elsewhere, they are what the vehicle
            // carries -- a device whose readings come from something the
            // mission wrote rather than from a bus. Which pane a family
            // appears on is `is_device`, and the two must agree: see
            // `tests::a_device_is_a_device_or_a_driven_line`.
            NodeType::AppDev | NodeType::AppAllDev => {
                "Sensor/actuator programs"
            }
            NodeType::GatewayRadio => "The ground station",
            NodeType::GatewayYamcs => "A Yamcs ground station",
            NodeType::GatewayFprime => "An F´ flight computer",
            NodeType::GatewayCfs => "A cFS flight computer",
            NodeType::Subdiagram => "Pages",
        }
    }

    /// Whether this type is a device.
    ///
    /// A device is something the vehicle carries and reads: a chip on a
    /// bus, a line it drives, a link to something aboard. The rest of the
    /// graph is not -- a computation, a log, the ground station, a page of its
    /// own are all parts of the telemetry and control system itself rather
    /// than things bolted to the vehicle.
    ///
    /// The editor keeps the two apart on the canvas: devices live in the
    /// device working pane and everything else in the vehicle working pane,
    /// which is what makes a diagram readable as "here is the vehicle, and
    /// here is what it is carrying this flight". The flight is the thing that
    /// changes between missions, and a drawing that puts the changing part in
    /// one place is a drawing that can be compared with last mission's.
    ///
    /// Listed rather than derived from [`NodeType::family`] so that a new type
    /// has to say which side it is on. The test below checks the two agree.
    ///
    /// # Returns
    ///
    /// Whether the type belongs in the device working pane.
    pub fn is_device(self) -> bool {
        match self {
            NodeType::I2c
            | NodeType::Spi
            | NodeType::I2cTmass
            | NodeType::SpiTmass
            | NodeType::Serial
            | NodeType::Hdlc
            | NodeType::Can
            | NodeType::Iio
            | NodeType::Evdev
            | NodeType::Phc
            | NodeType::V4l2
            | NodeType::Usb
            | NodeType::Bluetooth
            | NodeType::Rpmsg
            | NodeType::Network
            | NodeType::DeviceFile
            | NodeType::GpioIn
            | NodeType::GpioOut
            | NodeType::GpioInout
            // A device need not be hardware. These two are programs, and
            // what makes them devices is that they are what the vehicle
            // carries this flight: they are written in the `devices` section
            // and read the way a sensor is read.
            | NodeType::AppDev
            | NodeType::AppAllDev => true,
            NodeType::Compute
            | NodeType::NullGateway
            | NodeType::NullDevice
            | NodeType::TeeGateway
            | NodeType::TeeDevice
            | NodeType::Ping
            | NodeType::Cobs
            | NodeType::LengthFramed
            | NodeType::Log
            | NodeType::AppDeviceVeh
            | NodeType::AppGatewayVeh
            | NodeType::AppAllVeh
            | NodeType::GatewayRadio
            | NodeType::GatewayYamcs
            | NodeType::GatewayFprime
            | NodeType::GatewayCfs
            | NodeType::Subdiagram => false,
        }
    }

    /// How this type is drawn.
    ///
    /// One outline to a pane, so the outline says which pane a node belongs in:
    /// a parallelogram is data crossing a boundary, a device; rounded corners
    /// are a process aboard, a part of the vehicle; and the plain rectangle is
    /// something outside the system altogether, the ground. Within an outline
    /// the types differ by the edge, the weight and the way the label is set
    /// -- not the size, every node being one size: see `HEIGHT`.
    ///
    /// # Returns
    ///
    /// The type's outline, edge, weight, size and label.
    pub fn appearance(self) -> Appearance {
        use Edge::*;
        use Outline::*;
        use Weight::*;
        match self {
            // Buses and the rest of the devices: the data symbol, and told
            // apart from each other by the line around them, its weight and
            // the label. Nine of them, which is more than four edges by two
            // weights: so the label differs for every one, and so does the
            // line, a dotted one among them.
            NodeType::I2c => Appearance {
                face: Face::Mono,
                label_size: 12,
                label_weight: 700,
                label_italic: false,
                outline: Parallelogram,
                edge: Single,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Spi => Appearance {
                face: Face::Mono,
                label_size: 12,
                label_weight: 400,
                label_italic: false,
                outline: Parallelogram,
                edge: Double,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            // The two sensors on a thermal mass share a line of their own,
            // dashes and dots, which no other type has, and are told from
            // each other by its weight and their labels.
            NodeType::I2cTmass => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 700,
                label_italic: true,
                outline: Parallelogram,
                edge: DashDotted,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            NodeType::SpiTmass => Appearance {
                face: Face::Plain,
                label_size: 10,
                label_weight: 700,
                label_italic: false,
                outline: Parallelogram,
                edge: DashDotted,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Serial => Appearance {
                face: Face::Mono,
                label_size: 10,
                label_weight: 400,
                label_italic: true,
                outline: Parallelogram,
                edge: Dashed,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            // Wide, double-outlined and in the sand tint, with a plain face
            // at the largest label size: a square outline because it is
            // hardware, and nothing else here is sand and double at once.
            NodeType::Hdlc => Appearance {
                face: Face::Plain,
                label_size: 14,
                label_weight: 700,
                label_italic: false,
                outline: Parallelogram,
                edge: Double,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Can => Appearance {
                face: Face::Mono,
                label_size: 14,
                label_weight: 700,
                label_italic: false,
                outline: Parallelogram,
                edge: DashedDouble,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Iio => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 400,
                label_italic: true,
                outline: Parallelogram,
                edge: DashedDouble,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Evdev => Appearance {
                face: Face::Mono,
                label_size: 14,
                label_weight: 400,
                label_italic: false,
                outline: Parallelogram,
                edge: DashDottedDouble,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Phc => Appearance {
                face: Face::Mono,
                label_size: 12,
                label_weight: 700,
                label_italic: false,
                outline: Parallelogram,
                edge: DashDottedDouble,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // The first device type to come after the eight edges at two
            // weights were all taken, so it shares an older type's, the
            // I2C device's, told from it by its label and by its type
            // written along its top, as the discrete lines are told apart:
            // see `SHARES_A_LINE`.
            NodeType::V4l2 => Appearance {
                face: Face::Mono,
                label_size: 12,
                label_weight: 400,
                label_italic: true,
                outline: Parallelogram,
                edge: Single,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            // Shares the serial line's, as a USB device is commonly what a
            // serial instrument became, told from it by its label and by its
            // type written along its top: see `SHARES_A_LINE`.
            NodeType::Usb => Appearance {
                face: Face::Mono,
                label_size: 14,
                label_weight: 400,
                label_italic: true,
                outline: Parallelogram,
                edge: Dashed,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            // Shares the network device's, as each is reached through a
            // link to something apart from the vehicle, told from it by its
            // label and by its type written along its top: see
            // `SHARES_A_LINE`.
            NodeType::Bluetooth => Appearance {
                face: Face::Plain,
                label_size: 14,
                label_weight: 400,
                label_italic: true,
                outline: Parallelogram,
                edge: Dashed,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Rpmsg => Appearance {
                face: Face::Mono,
                label_size: 10,
                label_weight: 700,
                label_italic: true,
                outline: Parallelogram,
                edge: Single,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Network => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 700,
                label_italic: false,
                outline: Parallelogram,
                edge: Dashed,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::DeviceFile => Appearance {
                face: Face::Mono,
                label_size: 10,
                label_weight: 400,
                label_italic: false,
                outline: Parallelogram,
                edge: Dotted,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // Discrete lines: a device, so a parallelogram, told from the
            // others by a dotted line and a plain name. One look for the three
            // kinds, told apart by their colours and by the type written along
            // each one's top: see `look::came_later` and the test that holds
            // every other pair of types to two channels that are not colour.
            NodeType::GpioIn | NodeType::GpioOut | NodeType::GpioInout => {
                Appearance {
                    face: Face::Plain,
                    label_size: 14,
                    label_weight: 400,
                    label_italic: false,
                    outline: Parallelogram,
                    edge: Dotted,
                    weight: Narrow,
                    size: (WIDTH, HEIGHT),
                }
            }
            // Software aboard.
            // The node that sends a device's data on both ways and does
            // nothing else to it: rounded, because it is software aboard, and
            // then open, narrow and set in the smallest type. A shape with
            // the least in it for a node with the least in it -- and the
            // narrow line and the small label are what tell it from the
            // computation without colour.
            NodeType::TeeDevice => Appearance {
                face: Face::Plain,
                label_size: 10,
                label_weight: 400,
                label_italic: false,
                outline: Rounded,
                edge: Single,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            // And the one that sends the ground's data on both ways: the line
            // doubled and broken, being two ways at once, and the label
            // italic, which is what a node the ground drives is set in.
            NodeType::TeeGateway => Appearance {
                face: Face::Plain,
                label_size: 10,
                label_weight: 700,
                label_italic: true,
                outline: Rounded,
                edge: DashedDouble,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            // The nodes where a stream stops: the dotted line doubled, the
            // one rounded edge nothing else has, a line that runs out. The
            // one that takes the ground's data italic, as above, and narrow;
            // the one that takes a device's upright and wide.
            NodeType::NullGateway => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 400,
                label_italic: true,
                outline: Rounded,
                edge: DottedDouble,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            NodeType::NullDevice => Appearance {
                face: Face::Plain,
                label_size: 10,
                label_weight: 400,
                label_italic: false,
                outline: Rounded,
                edge: DottedDouble,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // The node that answers the ground: rounded, being software aboard,
            // and narrow and dashed, a dashed line being the one that comes
            // and goes -- which is a ping, out and back. No other type is
            // drawn rounded, dashed and narrow, so it is told apart without
            // colour.
            NodeType::Ping => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 700,
                label_italic: false,
                outline: Rounded,
                edge: Dashed,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            // The framing nodes: rounded, being software aboard, with the
            // dash-dotted line no other node aboard has, which is what says
            // "framing"; narrow and light for COBS, wide, large and bold for frames
            // that start with their length, which is what tells the two
            // apart.
            NodeType::Cobs => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 400,
                label_italic: false,
                outline: Rounded,
                edge: DashDotted,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            NodeType::LengthFramed => Appearance {
                face: Face::Plain,
                label_size: 14,
                label_weight: 700,
                label_italic: false,
                outline: Rounded,
                edge: DashDotted,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::Compute => Appearance {
                face: Face::Plain,
                label_size: 14,
                label_weight: 400,
                label_italic: false,
                outline: Rounded,
                edge: Single,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // A program of its own aboard: a part of the vehicle, so rounded,
            // and told from the vehicle's other nodes and from each other by
            // the line and the label -- the one with both interfaces is
            // doubled and bold, the one the ground drives is dashed and
            // italic, and the device's is doubled and broken. Which stream
            // each carries is said by its terminals, that being what terminals
            // are for.
            NodeType::AppDeviceVeh => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 400,
                label_italic: false,
                outline: Rounded,
                edge: DashedDouble,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::AppGatewayVeh => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 400,
                label_italic: true,
                outline: Rounded,
                edge: Dashed,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            NodeType::AppAllVeh => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 700,
                label_italic: false,
                outline: Rounded,
                edge: Double,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // The two devices that are programs: parallelograms, because they
            // are devices and every device wears that shape, with the dotted
            // line doubled -- the one edge no other node has -- saying "a
            // program" among them.
            //
            // Told apart from each other by the weight and the label: the one
            // nothing arrives at is narrow and set small, the one that is
            // asked is wide.
            NodeType::AppDev => Appearance {
                face: Face::Plain,
                label_size: 10,
                label_weight: 400,
                label_italic: false,
                outline: Parallelogram,
                edge: DottedDouble,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            NodeType::AppAllDev => Appearance {
                face: Face::Plain,
                label_size: 12,
                label_weight: 400,
                label_italic: false,
                outline: Parallelogram,
                edge: DottedDouble,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // A diagram of its own: a part of the vehicle, so rounded, with a
            // second line inside the first and a large bold name -- a page is
            // a step whose insides are drawn somewhere else.
            NodeType::Subdiagram => Appearance {
                face: Face::Plain,
                label_size: 14,
                label_weight: 700,
                label_italic: false,
                outline: Rounded,
                edge: Double,
                weight: Narrow,
                size: (WIDTH, SUBDIAGRAM_HEIGHT),
            },
            // Where the data is kept aboard: rounded, as every part of the
            // vehicle is, and told from the others by a dotted line and a small
            // italic name.
            NodeType::Log => Appearance {
                face: Face::Plain,
                label_size: 10,
                label_weight: 400,
                label_italic: true,
                outline: Rounded,
                edge: Dotted,
                weight: Narrow,
                size: (WIDTH, HEIGHT),
            },
            // The ground station: a plain rectangle with square corners,
            // which is the external entity of a data-flow diagram -- the thing
            // outside the system that data comes from and goes to. That is
            // what the ground is, and now that the devices wear the data
            // symbol the rectangle belongs to the one node it is the standard
            // mark for.
            //
            // It has had a pill and a five-sided point before this. Both said
            // "not like the others" by being unlike anything, where the
            // rectangle says it by being the one shape a reader of these
            // notations already knows the meaning of. Wide, solid, azure and
            // set in the largest italic, so it is the one that catches the eye
            // without being the one shaped oddly.
            NodeType::GatewayRadio => Appearance {
                face: Face::Plain,
                label_size: 16,
                label_weight: 700,
                label_italic: true,
                outline: Square,
                edge: Single,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // The Yamcs gateway is the ground station too, so it is its
            // rectangle, wide, set large and italic; told from it by a
            // broken second line inside the first -- the CCSDS header around
            // every packet -- and a monospaced label, its APIDs being
            // written in hexadecimal: two differences that are not colour.
            NodeType::GatewayYamcs => Appearance {
                face: Face::Mono,
                label_size: 16,
                label_weight: 700,
                label_italic: true,
                outline: Square,
                edge: DashedDouble,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // The F´ gateway is the same thing to the vehicle -- what it
            // answers to -- so it is the ground station's rectangle, wide and
            // set large; told from it by a second line inside the first and
            // an upright label, two differences that are not colour.
            NodeType::GatewayFprime => Appearance {
                face: Face::Plain,
                label_size: 16,
                label_weight: 700,
                label_italic: false,
                outline: Square,
                edge: Double,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
            // The cFS gateway likewise: the ground station's rectangle, wide
            // and set large, told from the other two by a broken line -- a
            // bus it is one peer on rather than a link of its own -- and a
            // monospaced upright label, its attributes being message IDs
            // written in hexadecimal.
            NodeType::GatewayCfs => Appearance {
                face: Face::Mono,
                label_size: 16,
                label_weight: 700,
                label_italic: false,
                outline: Square,
                edge: Dashed,
                weight: Wide,
                size: (WIDTH, HEIGHT),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The error colour drawn on the canvas is the one the windows' words
    /// are drawn in: tcs-ui's `Colors.error`, which the Slint files read and
    /// this constant states again for the Rust that paints a body.
    #[test]
    fn the_error_tint_is_tcs_uis() {
        let colours = include_str!("../../tcs-ui/ui/colors.slint");
        let said = colours
            .lines()
            .find_map(|line| {
                line.trim()
                    .strip_prefix("out property <color> error: ")?
                    .strip_suffix(';')
            })
            .expect("colors.slint states the error colour");
        assert_eq!(said, ERROR_TINT);
    }

    /// A subdiagram's edge terminals are in its margins, each on the side
    /// and in the row its corner has on a box, and a line joins each at the
    /// working panes' own edge: never in the margin, never below nought.
    #[test]
    fn the_edge_is_the_box_seen_from_inside() {
        // The Physical pane, 200 wide, left of nought and inside the page.
        let (left, width) = (-200.0, 960.0);
        for terminal in ["world-in", "world-out", "moc-in", "moc-out"] {
            let corner = corner_of(terminal).expect("a corner");
            let (x, y, w, _) =
                edge_box(terminal, (left, width)).expect("a box");
            let ((ax, ay), rightward) =
                edge_attachment(terminal, (left, width)).expect("a point");
            if corner.left {
                assert!(
                    x >= left - EDGE as f32 && x + w <= left,
                    "{terminal}: in the margin left of the Physical pane"
                );
                assert_eq!(ax, left, "{terminal}");
            } else {
                assert!(x >= width && x + w <= width + EDGE as f32);
                assert_eq!(ax, width, "{terminal}");
            }
            assert!(ay > y, "{terminal}: joined halfway down its box");
            assert_eq!(rightward, corner.rightward, "{terminal}");
        }
        let (_, readings, _, _) = edge_box("world-in", (left, width)).unwrap();
        let (_, commands, _, _) = edge_box("moc-out", (left, width)).unwrap();
        assert!(readings < commands, "the readings' row is above");
        assert_eq!(edge_box("nowhere", (left, width)), None);
    }

    /// Every outline is a polygon, stays inside its own box, and holds the
    /// terminals it is drawn with.
    ///
    /// A polygon because a polygon is what a dash and a second line are walked
    /// along: the rounded outline was a corner radius once, and could take
    /// neither, which left the vehicle's seven types two channels to be told
    /// apart by. The markup draws the paths, so an outline with no polygon
    /// would be drawn not at all and nothing would say so.
    #[test]
    fn every_outline_is_a_polygon() {
        for kind in NodeType::ALL {
            let drawn = kind.appearance();
            let (width, height) = drawn.size;
            let points = polygon_of(drawn.outline, drawn.size);
            let shape = shape_of(drawn.outline, drawn.size);
            let edge = edge_of(drawn.outline, drawn.edge, drawn.size);

            assert!(!points.is_empty(), "{} has no polygon", kind.spelling());
            assert!(
                !shape.is_empty() && !edge.is_empty(),
                "{}'s polygon and its paths disagree: {shape:?}, {edge:?}",
                kind.spelling()
            );

            // Inside its own box, every coordinate of it. A shape that
            // overhangs is a shape whose terminals and lines are all drawn
            // somewhere its outline is not.
            for (x, y) in &points {
                assert!(
                    (0.0..=width as f32).contains(x)
                        && (0.0..=height as f32).contains(y),
                    "{} has a corner at ({x}, {y}), outside {width} by \
                     {height}",
                    kind.spelling()
                );
            }

            // The second line of a doubled edge is inside the first. Inset as
            // a smaller box, so each shape insets the way it is shaped -- and
            // a parallelogram's inner line has to lean by its own slant or it
            // crosses the outer one.
            let inner = inner_of(drawn.outline, drawn.edge, drawn.size);
            assert_eq!(
                drawn.edge.doubled(),
                !inner.is_empty(),
                "{} has a {:?} edge and an inner line of {inner:?}",
                kind.spelling(),
                drawn.edge
            );
            for spot in points_of(&inner) {
                assert!(
                    within(&points, spot),
                    "{}'s inner line reaches {spot:?}, outside its own outline",
                    kind.spelling()
                );
            }

            // A broken line is the shape's own line with pieces missing, so
            // every piece of it lies on the outline. A dash walked off the
            // shape would be a line beside the node.
            for spot in points_of(&edge) {
                assert!(
                    on_edge(&points, spot, true),
                    "{}'s edge has a dash at {spot:?}, which is not on its \
                     outline",
                    kind.spelling()
                );
            }

            // And it holds every terminal it is drawn with. This is the rule
            // the shapes are chosen by: a terminal is placed in the corner of
            // the node's box, so a shape that cuts a corner off cuts a
            // terminal loose, and a terminal drawn outside its own outline
            // reads as something floating beside the node rather than part of
            // it. It is why the ground station's point was on the left -- its
            // own two terminals are both on the right -- and it is checked
            // here so that a shape kept and a terminal moved cannot pass.
            for terminal in kind
                .terminals()
                .sinks
                .iter()
                .chain(kind.terminals().sources)
            {
                let corner =
                    corner_of(terminal).expect("a terminal of a known type");
                let (x, y) =
                    terminal_at(drawn.outline, corner, drawn.size, (0, 0));
                let (wide, tall) = (TERMINAL.0 as i32, TERMINAL.1 as i32);
                for spot in
                    [(x, y), (x + wide, y), (x, y + tall), (x + wide, y + tall)]
                {
                    assert!(
                        within(&points, (spot.0 as f32, spot.1 as f32)),
                        "{}'s {terminal} reaches ({}, {}), outside its own \
                         outline: {shape}",
                        kind.spelling(),
                        spot.0,
                        spot.1
                    );
                }
            }
        }
    }

    /// Whether a spot lies on one of a polygon's sides.
    ///
    /// Within half a pixel of it, as [`within`] is, and along it rather than
    /// merely in line with it: a dash is a piece of a side, so both ends of it
    /// have to be between the side's own ends.
    ///
    /// # Arguments
    ///
    /// * `points` - The polygon's corners, in order.
    /// * `(x, y)` - The spot, in pixels.
    /// * `closes` - Whether a side runs from the last corner back to the
    ///              first.
    ///
    /// # Returns
    ///
    /// Whether the spot is within half a pixel of a side, and between its
    /// ends.
    ///
    /// # Panics
    ///
    /// If `closes` is `true` and `points` is empty.
    fn on_edge(
        points: &[(f32, f32)],
        (x, y): (f32, f32),
        closes: bool,
    ) -> bool {
        type Point = (f32, f32);
        let mut sides: Vec<(&Point, &Point)> =
            points.windows(2).map(|p| (&p[0], &p[1])).collect();
        if closes {
            sides.push((&points[points.len() - 1], &points[0]));
        }
        sides.iter().any(|((ax, ay), (bx, by))| {
            let (run_x, run_y) = (bx - ax, by - ay);
            let along = (run_x * run_x + run_y * run_y).sqrt();
            if along <= f32::EPSILON {
                return false;
            }
            let cross = (run_x * (y - ay) - run_y * (x - ax)) / along;
            let into = (run_x * (x - ax) + run_y * (y - ay)) / along;
            cross.abs() <= 0.5 && (-0.5..=along + 0.5).contains(&into)
        })
    }

    /// Whether a spot is inside a path's corners.
    ///
    /// The shapes here are convex, so this is "on the inside of every edge"
    /// rather than a crossing count: with the corners wound one way round, the
    /// cross product of an edge and the spot has one sign for every edge of a
    /// shape that holds it. On an edge counts as inside -- a terminal flush
    /// with the side of a square node is not outside it.
    ///
    /// # Arguments
    ///
    /// * `points` - The path's corners, wound clockwise.
    /// * `(x, y)` - The spot, in pixels.
    ///
    /// # Returns
    ///
    /// Whether the spot is inside every edge, allowing half a pixel.
    fn within(points: &[(f32, f32)], (x, y): (f32, f32)) -> bool {
        points.iter().zip(points.iter().cycle().skip(1)).all(
            |((ax, ay), (bx, by))| {
                let cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
                // Divided by the edge's own length, so the half pixel of
                // slack is half a pixel of distance from the edge whatever
                // the edge's length: a cross product is an area, and half a
                // unit of area beside a 128-pixel side is no slack at all.
                // Half a pixel, because every one of these shapes is inset
                // half a pixel to keep its stroke inside the node.
                let along = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
                cross / along.max(f32::EPSILON) >= -0.5
            },
        )
    }

    /// The corners of a path, read back out of its commands.
    ///
    /// Only the shapes above are read, which are moves and lines and nothing
    /// else, so this is two words at a time and not a parser.
    ///
    /// # Arguments
    ///
    /// * `shape` - The path data, made only of `M`, `L` and `Z` commands.
    ///
    /// # Returns
    ///
    /// Each point of an `M` or `L`, in order.
    ///
    /// # Panics
    ///
    /// If the path has any other command or a coordinate is not a number.
    fn points_of(shape: &str) -> Vec<(f32, f32)> {
        let words: Vec<&str> = shape.split_whitespace().collect();
        let mut points = Vec::new();
        let mut word = 0;
        while word < words.len() {
            match words[word] {
                "M" | "L" => {
                    let x = words[word + 1].parse().expect("a coordinate");
                    let y = words[word + 2].parse().expect("a coordinate");
                    points.push((x, y));
                    word += 3;
                }
                "Z" => word += 1,
                other => {
                    panic!("{other} is not a move, a line or a close: {shape}")
                }
            }
        }
        points
    }

    /// No two node types are told apart by colour alone.
    ///
    /// The rule this module exists for, and the reason it is a test rather
    /// than a sentence in a comment: a tenth node type added later with a new
    /// colour and a borrowed shape would satisfy every reviewer and nobody
    /// with deuteranopia. Two channels must differ, not one, so that losing a
    /// channel to a projector or a printer still leaves a distinction.
    ///
    /// But for the three kinds of discrete lines, which are drawn alike and
    /// told apart by colour and by the type written along each one's top, a
    /// name being a channel that is not colour: they are one device three
    /// ways round, and drawn as one family.
    #[test]
    fn every_pair_of_types_differs_in_two_things_that_are_not_colour() {
        let shares = |a: NodeType, b: NodeType| {
            SHARES_A_LINE.contains(&(a, b)) || SHARES_A_LINE.contains(&(b, a))
        };
        let lines = |t: NodeType| {
            matches!(
                t,
                NodeType::GpioIn | NodeType::GpioOut | NodeType::GpioInout
            )
        };
        for (a, b) in NodeType::ALL.iter().enumerate().flat_map(|(i, a)| {
            NodeType::ALL[i + 1..].iter().map(move |b| (*a, *b))
        }) {
            if lines(a) && lines(b) {
                continue;
            }
            // A type that came after the lines ran out differs from the one
            // it shares a line with by its label alone, and its type name.
            if shares(a, b) {
                let (one, two) = (a.appearance(), b.appearance());
                assert_eq!((one.edge, one.weight), (two.edge, two.weight));
                assert_ne!(
                    (
                        one.face,
                        one.label_size,
                        one.label_weight,
                        one.label_italic
                    ),
                    (
                        two.face,
                        two.label_size,
                        two.label_weight,
                        two.label_italic
                    ),
                    "{} and {} share a line and must differ by their labels",
                    a.spelling(),
                    b.spelling()
                );
                continue;
            }
            let one = a.appearance();
            let two = b.appearance();
            let differences = [
                one.outline != two.outline,
                one.edge != two.edge,
                one.weight != two.weight,
                one.size != two.size,
                // How the label is set, which is one channel however many
                // properties carry it: a face, a size, a weight and an italic
                // are all type, and counting them separately would let four
                // typographic tweaks take the place of a shape.
                (one.face, one.label_size, one.label_weight, one.label_italic)
                    != (
                        two.face,
                        two.label_size,
                        two.label_weight,
                        two.label_italic,
                    ),
            ]
            .iter()
            .filter(|differs| **differs)
            .count();

            assert!(
                differences >= 2,
                "{} and {} differ in {differences} ways that are not colour: \
                 {one:?} against {two:?}",
                a.spelling(),
                b.spelling()
            );
        }
    }

    /// Every type is drawn differently from every other, colour included.
    ///
    /// Weaker than the rule above and worth stating separately: this one would
    /// pass for two types that differ only in colour, which is why it is not
    /// the only test here.
    #[test]
    fn no_two_types_look_the_same() {
        for (i, a) in NodeType::ALL.iter().enumerate() {
            for b in &NodeType::ALL[i + 1..] {
                assert_ne!(
                    (a.appearance(), crate::look::tint_of(a.spelling())),
                    (b.appearance(), crate::look::tint_of(b.spelling())),
                    "{} and {} are drawn identically",
                    a.spelling(),
                    b.spelling()
                );
            }
        }
    }

    /// Every type has its own tint.
    ///
    /// Asked for, and worth a test rather than a glance down the table:
    /// Every terminal a type has is drawn somewhere, and in the right corner.
    ///
    /// The arrangement is the argument: the device's own data along the top
    /// going right, what the ground sends along the bottom going left, so
    /// every arrow points the way the data travels across a canvas whose
    /// leftmost pane is the devices and whose rightmost is the ground. A
    /// terminal in the wrong corner would make the drawing say the opposite of
    /// the file.
    #[test]
    fn every_terminal_is_drawn_in_the_corner_its_stream_runs_through() {
        for t in NodeType::ALL {
            for terminal in t.terminals().each() {
                let corner = corner_of(terminal).unwrap_or_else(|| {
                    panic!("{}: {terminal} has no corner", t.spelling())
                });
                // The top row is the device's own data, on its way to the
                // ground, and the bottom row is what the ground sends back.
                // Each row runs one way.
                let world = terminal.starts_with("world-");
                assert_eq!(corner.top, world, "{terminal}");
                assert_eq!(corner.rightward, world, "{terminal}");
                // Leaving on the side the data is going to, arriving on the
                // side it comes from: the devices are to the left of the
                // vehicle and the ground to its right.
                let from_the_left =
                    *terminal == "world-in" || *terminal == "moc-out";
                assert_eq!(corner.left, from_the_left, "{terminal}");
            }
        }
        // And a computation's own input is not a terminal: it is drawn where
        // the link arrives, with its name on it.
        assert_eq!(corner_of("in0"), None);
    }

    /// Every terminal a type has fits inside it, clear of the others.
    ///
    /// What bounds [`TERMINAL`]. An `app_all_veh` is 40 pixels tall and
    /// carries all four, so growing a terminal is growing it against that:
    /// two rows have to fit inside the height with daylight between them, and
    /// two columns inside the width. A box that overran would be a box hanging
    /// outside its node -- pressable where nothing is drawn -- or two boxes
    /// lying on top of each other, where a press means whichever happens to be
    /// on top.
    #[test]
    fn the_terminals_of_every_type_fit_inside_it() {
        let inset = TERMINAL_INSET as i32;
        let (box_width, box_height) = (TERMINAL.0 as i32, TERMINAL.1 as i32);

        // Wherever a node may be: a terminal's place in it depends on where
        // the millimetres fall in pixels, so a run of the places a node may
        // be is tried, which covers every way they can fall.
        let places: Vec<i32> =
            std::iter::successors(Some(crate::pane::node_ceil(0)), |at| {
                Some(crate::pane::node_after(*at))
            })
            .take(40)
            .collect();
        for (t, node) in NodeType::ALL.iter().flat_map(|t| {
            places
                .iter()
                .zip(places.iter().rev())
                .map(move |(x, y)| (t, (*x, *y)))
        }) {
            let (width, height) = t.appearance().size;
            let mut boxes: Vec<(i32, i32)> = Vec::new();
            for terminal in t.terminals().each() {
                let corner = corner_of(terminal).expect("a corner");
                let at = terminal_at(
                    t.appearance().outline,
                    corner,
                    (width, height),
                    node,
                );
                // On the lines five millimetres apart, where the node is.
                assert!(
                    crate::pane::is_on_line(node.0 + at.0)
                        && crate::pane::is_on_line(node.1 + at.1),
                    "{}: {terminal} at {at:?} in a node at {node:?} is off \
                     the lines",
                    t.spelling()
                );
                // Inside the node, with its inset on every side.
                assert!(at.0 >= inset && at.1 >= inset, "{terminal}: {at:?}");
                assert!(
                    at.0 + box_width <= width as i32 - inset
                        && at.1 + box_height <= height as i32 - inset,
                    "{}: {terminal} at {at:?} overruns {width}x{height}",
                    t.spelling()
                );
                boxes.push(at);
            }

            // And clear of each other, which is the rule the smallest node is
            // measured against.
            for (one, at) in boxes.iter().enumerate() {
                for theirs in boxes.iter().skip(one + 1) {
                    let over = at.0 < theirs.0 + box_width
                        && theirs.0 < at.0 + box_width
                        && at.1 < theirs.1 + box_height
                        && theirs.1 < at.1 + box_height;
                    assert!(
                        !over,
                        "{}: terminals at {at:?} and {theirs:?} overlap",
                        t.spelling()
                    );
                }
            }
        }
    }

    /// Every box carries an arrow, pointing the way its data travels.
    ///
    /// The name says whose data a terminal carries and whether it arrives or
    /// leaves -- `world-in`, `moc-out` -- and the arrow says which way
    /// that is on the screen. One statement of it, derived from the stream
    /// rather than written out per corner: the device's own data is on its way
    /// to the ground, which is rightwards, and what the ground sends is on its
    /// way to a device, which is leftwards.
    #[test]
    fn every_terminal_carries_an_arrow_the_way_its_data_goes() {
        for terminal in ["world-in", "world-out"] {
            assert!(
                corner_of(terminal).expect("a corner").rightward,
                "{terminal}: the device's own data is on its way to the ground"
            );
        }
        for terminal in ["moc-in", "moc-out"] {
            assert!(
                !corner_of(terminal).expect("a corner").rightward,
                "{terminal}: what the ground sends is on its way to a device"
            );
        }
    }

    /// The editor draws the terminals the schema says a type has.
    ///
    /// Read from `tcsprotocol` rather than copied, so this is a test that
    /// the reading happens: a terminal added to the schema has to appear on the
    /// canvas without anybody remembering to come here.
    #[test]
    fn the_canvas_shows_the_terminals_the_schema_gives_a_type() {
        for t in NodeType::ALL {
            let Some(schema) =
                tcsprotocol::graph::terminals::terminals_of(t.spelling())
            else {
                continue;
            };
            assert_eq!(t.terminals().sinks, schema.sinks, "{}", t.spelling());
            assert_eq!(
                t.terminals().sources,
                schema.sources,
                "{}",
                t.spelling()
            );
        }

        // A device is the left-hand end of both streams, so both of its
        // terminals are drawn on its right; the ground is the right-hand end,
        // and both of its are on its left. Spelled out here because it is
        // the thing a reader of the canvas sees first.
        //
        // But for discrete lines, which have terminals on their left as well,
        // facing the physical pane: what a watched line senses arrives from
        // the world it is wired to, and what a driven line drives leaves for
        // it.
        for t in NodeType::ALL.iter().filter(|t| t.is_device()) {
            for terminal in t.terminals().each() {
                let lines =
                    tcsprotocol::node::device::gpio::Kind::of(t.spelling());
                let left = corner_of(terminal).unwrap().left;
                match *terminal {
                    "world-in" | "moc-out" if lines.is_some() => {
                        assert!(left, "{} {terminal}", t.spelling());
                    }
                    _ => assert!(!left, "{} {terminal}", t.spelling()),
                }
            }
        }
        for terminal in NodeType::GatewayRadio.terminals().each() {
            assert!(corner_of(terminal).unwrap().left, "{terminal}");
        }
    }

    /// The types the schema leaves open are drawn as what they are.
    ///
    /// Every one of them has something to drag a link from or to, because a
    /// terminal is now the only thing a link can be dragged from or to: a node
    /// drawn without one is a node nothing can be linked to. A log is the
    /// exception that proves it -- nothing is read from a log, so it has no
    /// data source and nothing can be dragged out of it, which is the rule the
    /// flight software enforces anyway.
    #[test]
    fn every_type_has_something_to_link_to() {
        for t in NodeType::ALL {
            assert!(
                !t.terminals().sinks.is_empty()
                    || !t.terminals().sources.is_empty(),
                "{} has no terminal, so nothing can be linked to it",
                t.spelling()
            );
        }

        assert!(NodeType::Log.terminals().has("world-in"));
        assert!(
            NodeType::Log.terminals().sources.is_empty(),
            "nothing is read from a log"
        );
        // A computation may be on either stream in either direction, and so
        // may a page: what is inside a page may have any of the four.
        assert_eq!(NodeType::Compute.terminals().each().count(), 4);
        assert_eq!(NodeType::Subdiagram.terminals().each().count(), 4);
    }

    /// A terminal is written into a file only where it has to be.
    ///
    /// Which is where the type has two of that kind, so that the file says
    /// which of them a link means. A device and the ground link have one of
    /// each and their links name neither; a tee has two sources, and a
    /// computation and a page two of each, and theirs do.
    ///
    /// Asked of the table the canvas draws from, because the question is about
    /// a gesture: what somebody dragged a line to is one of the boxes on the
    /// screen, and a type whose terminals the schema leaves open still has
    /// them drawn.
    #[test]
    fn a_terminal_is_written_only_where_it_says_which() {
        for t in [NodeType::AppAllVeh, NodeType::Compute, NodeType::Subdiagram]
        {
            assert!(t.must_name(true), "{}", t.spelling());
            assert!(t.must_name(false), "{}", t.spelling());
        }
        // A tee has one sink, which needs no naming, and two sources, which
        // do.
        for t in [NodeType::TeeGateway, NodeType::TeeDevice] {
            assert!(!t.must_name(true), "{}", t.spelling());
            assert!(t.must_name(false), "{}", t.spelling());
        }
        // Driven lines that report what they were told have two sources,
        // the report groundward and what goes on to what they drive, and
        // their links say which; one sink, which needs no naming.
        assert!(!NodeType::GpioInout.must_name(true));
        assert!(NodeType::GpioInout.must_name(false));
        // Every other device, one data sink and one data source: nothing to
        // say which.
        for t in NodeType::ALL
            .iter()
            .filter(|t| t.is_device() && **t != NodeType::GpioInout)
        {
            assert!(!t.must_name(true), "{}", t.spelling());
            assert!(!t.must_name(false), "{}", t.spelling());
        }
        assert!(!NodeType::GatewayRadio.must_name(true));
        assert!(!NodeType::GatewayRadio.must_name(false));
        // A log receives on one and sends on none.
        assert!(!NodeType::Log.must_name(true));
        assert!(!NodeType::Log.must_name(false));
    }

    /// Which terminal a line is drawn to, where the link does not say.
    #[test]
    fn a_line_is_drawn_to_the_terminal_the_link_means() {
        // Named, and the type has it.
        assert_eq!(
            terminal_for("app_all_veh", None, Some("moc-in"), true),
            Some("moc-in")
        );
        // Named, and the type has not: a computation's own input, which is
        // not a terminal. The groundward sink is where readings arrive.
        assert_eq!(
            terminal_for("compute", None, Some("in0"), true),
            Some("world-in")
        );
        // Nothing named, and one of that kind: the one.
        assert_eq!(terminal_for("i2c", None, None, false), Some("world-out"));
        assert_eq!(
            terminal_for("gateway_radio", None, None, true),
            Some("world-in")
        );
        // Nothing named and two of that kind: the groundward one, which is
        // what a node does unless the file says otherwise. The checking
        // refuses such a file; the canvas still has to draw it.
        assert_eq!(
            terminal_for("app_all_veh", None, None, false),
            Some("world-out")
        );
        assert_eq!(
            terminal_for("app_all_veh", None, None, true),
            Some("world-in")
        );
        // Nothing to read from a log, and nothing known about a type this
        // build does not have.
        assert_eq!(terminal_for("log", None, None, false), None);
        assert_eq!(terminal_for("contraption", None, None, true), None);
    }

    /// A line joins a node at the outer edge of the terminal's own box.
    ///
    /// Which is the side of the node where the shape reaches it, and in from
    /// the side where it does not: a device leans, so the line to the
    /// terminal in its missing corner stops where the slant is rather than
    /// out in the notch beside it.
    #[test]
    fn a_line_joins_a_node_at_its_terminals_edge() {
        let drawn = NodeType::I2c.appearance();
        let (width, height) = drawn.size;
        let at = (400, 200);

        // A device's pair, both on its right: its readings leave at the top
        // going right, and what asks for them arrives at the bottom going
        // left.
        let ((x, y), rightward) =
            attachment("i2c", at, "world-out").expect("a device");
        let room =
            room_at(drawn.outline, drawn.size, corner_of("world-out").unwrap());
        assert!(
            room > 0,
            "a device leans, so its upper right is in from the side"
        );
        assert_eq!(
            x,
            (at.0 + width as i32) as f32 - room as f32,
            "a terminal on the right joins the shape's own right"
        );
        assert!(rightward, "the readings leave towards the ground");
        assert!(y < at.1 as f32 + height as f32 / 2.0, "the upper corner");

        let ((_, lower), rightward) =
            attachment("i2c", at, "moc-in").expect("a device");
        assert!(
            !rightward && lower > y,
            "what asks arrives at the lower corner"
        );

        // And the ground link's pair, both on its left.
        let ((x, _), _) =
            attachment("gateway_radio", at, "world-in").expect("the ground");
        assert_eq!(x, at.0 as f32);

        // A terminal a node does not have is not a place to join it, and
        // neither is a name that is not a terminal at all.
        assert_eq!(attachment("i2c", at, "in0"), None);
        assert_eq!(attachment("contraption", at, "world-out"), None);
        let _ = width;
    }

    /// Red is not in the palette at all.
    ///
    /// Every label is set legibly.
    ///
    /// Type is a distinguishing channel, which makes it tempting to reach for
    /// a six-pixel italic to tell two things apart. A distinction nobody can
    /// read is not one, so there is a floor.
    #[test]
    fn no_label_is_too_small_to_read() {
        for t in NodeType::ALL {
            let a = t.appearance();
            assert!(
                a.label_size >= 10,
                "{} sets its label at {}px",
                t.spelling(),
                a.label_size
            );
            assert!(
                a.label_weight == 400 || a.label_weight == 700,
                "{} asks for a weight no system face is sure to have: {}",
                t.spelling(),
                a.label_weight
            );
        }
    }

    /// Every node is drawn the same width.
    ///
    /// Alignment is the point: nodes of four widths in a column have no edge
    /// to line up on, and a diagram of them looks approximate however
    /// carefully it was laid out. A test rather than a comment because the
    /// next type added will be written by copying one of these, and the one it
    /// gets copied from is whichever was most convenient.
    #[test]
    fn every_type_is_drawn_the_same_width() {
        for t in NodeType::ALL {
            assert_eq!(
                t.appearance().size.0,
                WIDTH,
                "{} is {}px wide and everything else is {WIDTH}px",
                t.spelling(),
                t.appearance().size.0
            );
        }
    }

    /// A width that holds the longest name it has to hold.
    ///
    /// The label is a channel only while it can be read: the type name is
    /// shown under every node, and one that elides to "device-fi..." is a
    /// distinction that has stopped working. Measured generously -- a little
    /// over half the label size per character, which no system face exceeds
    /// for lower case -- because the point is a floor and not a layout.
    #[test]
    fn the_width_holds_the_longest_type_name() {
        for t in NodeType::ALL {
            let wanted = t.spelling().len() as f32 * 7.0 + 8.0;
            assert!(
                WIDTH as f32 >= wanted,
                "{} wants about {wanted:.0}px and a node is {WIDTH}px",
                t.spelling()
            );
        }
    }

    /// What is a device and what is not, said twice and agreeing.
    ///
    /// [`NodeType::is_device`] is written out type by type so that a new type
    /// has to declare which side of the canvas it belongs on. That leaves two
    /// statements of the same fact, and two statements of one fact drift: this
    /// is what stops them. The families are the shape grammar, and the grammar
    /// already divides what the vehicle carries from what the system is made
    /// of.
    ///
    /// Three families are what the vehicle carries now, the third being the
    /// devices that are programs. A family belongs to one pane or the other
    /// and never to both: that is why the apps are two families and not one
    /// heading over five types, the vehicle's three being on the vehicle pane
    /// and the device pair on the device pane.
    #[test]
    fn a_device_is_a_device_or_a_driven_line() {
        for t in NodeType::ALL {
            let by_family = matches!(
                t.family(),
                "Sensors/actuators"
                    | "Discrete lines"
                    | "Sensor/actuator programs"
            );
            assert_eq!(
                t.is_device(),
                by_family,
                "{} is in the {} family and says is_device() is {}",
                t.spelling(),
                t.family(),
                t.is_device()
            );
        }

        // And both panes have something to offer: an empty selection pane is
        // a pane nobody can tell the purpose of.
        assert!(NodeType::ALL.iter().any(|t| t.is_device()));
        assert!(NodeType::ALL.iter().any(|t| !t.is_device()));
    }

    /// Every type says what it needs, and needs something.
    ///
    /// A type with no required attribute is a node that can be placed and
    /// left meaning nothing -- which is a configuration the flight software
    /// would refuse for reasons the editor could have given on the spot.
    #[test]
    fn every_type_states_what_it_requires() {
        for t in NodeType::ALL {
            let attributes = t.attributes();
            // The null nodes and a ping node are the types with nothing to
            // say: one drops what arrives and the other answers pings, so a
            // name and a type are the whole of either, and the configuration
            // check refuses any attribute written on one. Every other type
            // that said nothing would be a node that means nothing.
            if matches!(
                t,
                NodeType::NullGateway | NodeType::NullDevice | NodeType::Ping
            ) {
                assert!(attributes.is_empty(), "{} says nothing", t.spelling());
                continue;
            }
            // A tee says only the type it carries, which may be left to be
            // bytes: see "Typed links" in the design. So does a COBS node,
            // a COBS frame having nothing else to choose.
            if matches!(
                t,
                NodeType::TeeGateway | NodeType::TeeDevice | NodeType::Cobs
            ) {
                assert_eq!(
                    attributes,
                    &[("carries", false)],
                    "{}",
                    t.spelling()
                );
                continue;
            }
            assert!(!attributes.is_empty(), "{} says nothing", t.spelling());
            assert!(
                attributes.iter().any(|(_, required)| *required),
                "{} requires nothing, so an empty one would be a node that \
                 means nothing",
                t.spelling()
            );

            // Required ones first, so the panel asks for what it must have
            // before what it may.
            let first_optional = attributes.iter().position(|(_, r)| !*r);
            if let Some(at) = first_optional {
                assert!(
                    attributes[at..].iter().all(|(_, r)| !*r),
                    "{}'s required attributes are not all first",
                    t.spelling()
                );
            }

            // And no attribute twice, which would give the panel two fields
            // writing to one value.
            let mut names: Vec<&str> =
                attributes.iter().map(|(n, _)| *n).collect();
            names.sort_unstable();
            let before = names.len();
            names.dedup();
            assert_eq!(before, names.len(), "{} lists one twice", t.spelling());
        }
    }

    /// Every label size is a step on the scale.
    ///
    /// The sizes were 9, 10, 11, 12, 13 and 15 pixels, each chosen when the
    /// type it belonged to was added. Four steps is enough to tell thirteen
    /// types apart -- the accessibility test above proves it, since it still
    /// passes -- and a window built from a scale looks composed where one
    /// built from whatever was wanted at the time looks assembled.
    #[test]
    fn every_label_size_is_on_the_scale() {
        const SCALE: [u32; 4] = [10, 12, 14, 16];
        for t in NodeType::ALL {
            let size = t.appearance().label_size;
            assert!(
                SCALE.contains(&size),
                "{} is set at {size}px, which is not a step on {SCALE:?}",
                t.spelling()
            );
        }
    }

    /// A label fits the shape it is in.
    ///
    /// A type is only a channel while the text is inside the box: a fifteen
    /// pixel label in a forty-eight pixel node leaves no room for the type
    /// name under it, and a label that overflows is a label that gets elided
    /// to nothing.
    #[test]
    fn every_label_fits_its_node() {
        for t in NodeType::ALL {
            let a = t.appearance();
            // The name, the type beneath it, the padding, and a little room:
            // whatever the face, a line takes about one and a third times its
            // size.
            let wanted = (a.label_size as f32 * 1.35) + 12.0 + 12.0;
            assert!(
                a.size.1 as f32 >= wanted,
                "{} is {}px tall and its label wants {wanted:.0}px",
                t.spelling(),
                a.size.1
            );
        }
    }

    /// Every family's members share the outline that defines it.
    ///
    /// The families are only worth showing if they mean something, and what
    /// they mean is the shape: a reader who learns that square is hardware has
    /// learned it for all eight of them or for none.
    #[test]
    fn a_family_shares_one_outline() {
        use std::collections::BTreeMap;

        let mut outlines: BTreeMap<&str, Vec<Outline>> = BTreeMap::new();
        for t in NodeType::ALL {
            outlines
                .entry(t.family())
                .or_default()
                .push(t.appearance().outline);
        }
        for (family, mut shapes) in outlines {
            shapes.sort_by_key(|o| format!("{o:?}"));
            shapes.dedup();
            assert_eq!(
                shapes.len(),
                1,
                "{family} is drawn with {} different outlines",
                shapes.len()
            );
        }
    }

    /// Every type is in a family, and every family has a name worth reading.
    #[test]
    fn every_type_belongs_somewhere() {
        for t in NodeType::ALL {
            let family = t.family();
            assert!(!family.is_empty(), "{} is in no family", t.spelling());
            assert!(
                family.chars().next().unwrap().is_uppercase(),
                "{family} is a heading and should read as one"
            );
        }
    }

    /// Every type has a spelling, and it is the configuration's word for it.
    #[test]
    fn every_type_spells_itself_as_the_configuration_does() {
        for t in NodeType::ALL {
            let spelling = t.spelling();
            assert!(!spelling.is_empty());
            assert_eq!(
                spelling,
                spelling.to_lowercase(),
                "a type's spelling is the configuration's, which is lower case"
            );
        }
        // And no two share one, which would make a palette entry ambiguous.
        let mut spellings: Vec<_> =
            NodeType::ALL.iter().map(|t| t.spelling()).collect();
        spellings.sort_unstable();
        let before = spellings.len();
        spellings.dedup();
        assert_eq!(before, spellings.len(), "two types share a spelling");
    }
}
