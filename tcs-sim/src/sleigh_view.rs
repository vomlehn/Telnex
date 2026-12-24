//! The lander drawn as a sleigh, its `appearance: sleigh`: a sleigh with
//! Santa Claus in it, sparkles where a lander's engines would show flame,
//! and wrapped presents where a crashed lander's fragments would fly.
//!
//! The flight is the lander's, unchanged: only the pictures differ. The
//! sleigh is drawn from a design of its own, here, in metres about the
//! place between its runners, facing right as the lander does; the design
//! is fitted to the lander's outline, its extent stretched onto the
//! outline's, so that what is drawn is where the outline meets the ground.
//! Xmas Lander's simulator file states as its outline the design's own
//! silhouette, which the fit leaves as it is.
//!
//! Now and then a reindeer flies across the sky behind the sleigh, one
//! in each seven with a glowing red nose: see [`reindeer_at`]. It is
//! decoration, drawn on the window's own clock, and the flight knows
//! nothing of it.
//!
//! Its stars twinkle, and some of them are red and some green: see
//! [`twinkling_stars`].
//!
//! Colour here is decoration, a picture of a place: it says nothing that
//! the pane's words do not.

use tcsprotocol::node::physical::lander::{Point, Resolved};

use crate::lander_view::{at, circle, highest_ground, ChimneyFrame};

/// One shape of the design: a closed polygon, its points in order, or a
/// circle, its centre and radius, all in metres about the place between
/// the runners.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// A polygon, closed back to its first point.
    Polygon(&'static [Point]),
    /// A circle: its centre and its radius.
    Circle(Point, f64),
}

/// One part of the design: shapes filled with one colour.
#[derive(Debug, Clone, Copy)]
struct Part {
    /// The fill, red, green and blue.
    fill: [u8; 3],
    /// Its shapes.
    shapes: &'static [Shape],
}

/// Okabe-Ito's bluish green, the sleigh's body.
const GREEN: [u8; 3] = [0x00, 0x9E, 0x73];
/// Okabe-Ito's orange, as gold: the runners, the struts and the trim.
const GOLD: [u8; 3] = [0xE6, 0x9F, 0x00];
/// Okabe-Ito's vermillion: Santa's coat and hat.
const SUIT: [u8; 3] = [0xD5, 0x5E, 0x00];
/// White: his beard, the fur on his hat and coat.
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];
/// Near black: his belt, mitten and eye.
const BLACK: [u8; 3] = [0x1A, 0x1A, 0x1A];
/// His face.
const SKIN: [u8; 3] = [0xF6, 0xC9, 0xA8];
/// His nose, a little rosier.
const NOSE: [u8; 3] = [0xE8, 0x96, 0x7A];
/// The sack of presents behind him: brown sacking.
const SACK: [u8; 3] = [0x8B, 0x5A, 0x2B];
/// Okabe-Ito's reddish purple: the present peeking out of the sack.
const GIFT: [u8; 3] = [0xCC, 0x79, 0xA7];
/// Okabe-Ito's yellow: ribbons.
const RIBBON: [u8; 3] = [0xF0, 0xE4, 0x42];

/// The design, back to front: what is behind is drawn first, so that the
/// sleigh's body covers Santa's legs and the sack's foot, and its runners'
/// struts run up behind it. The sack, at the very back, is drawn apart, as
/// [`SACK_DESIGN`], since it empties as the fuel burns.
const DESIGN: &[Part] = &[
    // Santa: his coat and the arm holding the reins out front, his hat.
    Part {
        fill: SUIT,
        shapes: &[
            Shape::Polygon(&[
                (-8.0, 12.0),
                (-8.0, 25.0),
                (-6.5, 27.5),
                (2.0, 27.5),
                (4.0, 25.0),
                (4.5, 12.0),
            ]),
            Shape::Polygon(&[
                (1.5, 25.0),
                (9.0, 21.0),
                (10.5, 19.0),
                (8.5, 17.5),
                (1.5, 21.0),
            ]),
            Shape::Polygon(&[
                (-5.6, 33.0),
                (1.4, 33.0),
                (-0.8, 37.8),
                (-5.0, 40.5),
                (-8.2, 38.7),
                (-6.2, 36.5),
            ]),
        ],
    },
    // The fur down the front of his coat.
    Part {
        fill: WHITE,
        shapes: &[Shape::Polygon(&[
            (1.4, 12.0),
            (3.0, 12.0),
            (3.0, 24.6),
            (1.4, 25.6),
        ])],
    },
    Part {
        fill: BLACK,
        shapes: &[
            // His belt and his mitten.
            Shape::Polygon(&[
                (-8.0, 18.5),
                (4.4, 18.5),
                (4.4, 20.5),
                (-8.0, 20.5),
            ]),
            Shape::Circle((9.6, 18.3), 1.4),
        ],
    },
    Part {
        fill: GOLD,
        shapes: &[Shape::Polygon(&[
            (-2.5, 18.8),
            (0.0, 18.8),
            (0.0, 20.2),
            (-2.5, 20.2),
        ])],
    },
    Part {
        fill: SKIN,
        shapes: &[Shape::Circle((-2.0, 30.8), 3.0)],
    },
    // His beard, the brim of his hat and its bobble.
    Part {
        fill: WHITE,
        shapes: &[
            Shape::Polygon(&[
                (-5.3, 30.2),
                (-5.0, 27.2),
                (-2.5, 24.3),
                (0.4, 26.6),
                (1.2, 29.8),
                (-0.5, 29.3),
                (-2.0, 28.6),
                (-3.6, 29.3),
            ]),
            Shape::Polygon(&[
                (-6.2, 31.8),
                (2.0, 31.8),
                (2.0, 33.8),
                (-6.2, 33.8),
            ]),
            Shape::Circle((-8.2, 38.6), 1.4),
        ],
    },
    Part {
        fill: BLACK,
        shapes: &[Shape::Circle((-0.6, 31.6), 0.45)],
    },
    Part {
        fill: NOSE,
        shapes: &[Shape::Circle((0.9, 30.6), 0.7)],
    },
    // The runners, curling up at the front, and the struts that carry the
    // body on them.
    Part {
        fill: GOLD,
        shapes: &[
            Shape::Polygon(&[
                (-20.0, 1.5),
                (-19.0, 0.0),
                (16.0, 0.0),
                (19.5, 1.0),
                (21.5, 3.5),
                (22.0, 6.5),
                (20.5, 8.5),
                (19.0, 8.0),
                (20.3, 6.3),
                (20.0, 4.0),
                (18.5, 2.2),
                (16.0, 1.5),
            ]),
            Shape::Polygon(&[
                (-13.8, 1.5),
                (-12.4, 1.5),
                (-12.4, 7.0),
                (-13.8, 7.0),
            ]),
            Shape::Polygon(&[(8.3, 1.5), (9.7, 1.5), (9.7, 7.0), (8.3, 7.0)]),
        ],
    },
    // The body: a high back behind the seat, and a swan's-neck curl at the
    // front.
    Part {
        fill: GREEN,
        shapes: &[Shape::Polygon(&[
            (-21.0, 7.0),
            (13.0, 7.0),
            (17.0, 9.0),
            (19.5, 13.0),
            (20.0, 17.0),
            (18.5, 19.5),
            (16.5, 19.0),
            (17.5, 16.5),
            (16.5, 13.5),
            (13.0, 12.0),
            (-12.0, 12.0),
            (-15.0, 15.0),
            (-15.0, 26.0),
            (-18.0, 27.5),
            (-21.5, 25.5),
        ])],
    },
    // Its gold trim: a stripe along its side and a boss on its back.
    Part {
        fill: GOLD,
        shapes: &[
            Shape::Polygon(&[
                (-20.8, 10.3),
                (15.0, 10.3),
                (15.8, 11.6),
                (-20.8, 11.6),
            ]),
            Shape::Circle((-18.2, 21.0), 1.6),
        ],
    },
];

/// The sack of presents behind Santa, and a present peeking out of it,
/// back to front, in the design's metres: drawn behind the rest of the
/// design, at a size that shrinks as the fuel burns, the presents
/// delivered.
const SACK_DESIGN: &[Part] = &[
    Part {
        fill: SACK,
        shapes: &[Shape::Polygon(&[
            (-10.0, 13.0),
            (-19.5, 15.0),
            (-20.5, 24.0),
            (-18.5, 30.0),
            (-15.0, 32.5),
            (-13.0, 35.0),
            (-11.5, 32.0),
            (-10.0, 29.5),
            (-9.0, 22.0),
        ])],
    },
    Part {
        fill: GIFT,
        shapes: &[Shape::Polygon(&[
            (-17.0, 30.0),
            (-12.5, 30.0),
            (-12.5, 34.5),
            (-17.0, 34.5),
        ])],
    },
    Part {
        fill: RIBBON,
        shapes: &[Shape::Polygon(&[
            (-15.1, 30.0),
            (-14.4, 30.0),
            (-14.4, 34.5),
            (-15.1, 34.5),
        ])],
    },
];

/// The middle of the sack's foot, hidden behind the sleigh's body, about
/// which the sack shrinks: it stays in the sleigh.
const SACK_FOOT: Point = (-14.5, 13.0);

/// How big the sack is with the tank empty, as a share of its size with
/// it full: some presents are left for the next flight.
const EMPTY_SACK: f64 = 0.5;

/// How many sizes the sack is drawn at, from empty to full, each drawn
/// once: as many as a sack a few pixels across can show.
pub(crate) const SACK_SIZES: usize = 16;

/// The design's extent, the least and most X and Y of the silhouette its
/// outline is, in metres: what is fitted onto the lander's outline.
const DESIGN_EXTENT: (f64, f64, f64, f64) = (-21.5, 22.0, 0.0, 40.5);

/// Where the sleigh's lantern hangs, on its front curl: where the
/// lander's white strobes flash, as the vehicle drives them.
const LANTERN: Point = (18.2, 21.3);

/// The fit of the design onto the lander's outline.
#[derive(Debug, Clone, Copy)]
struct Fit {
    /// How much each axis of the design is stretched.
    scale: Point,
    /// What is added to each axis after stretching it.
    offset: Point,
}

impl Fit {
    /// The fit of the design onto a lander's outline: its extent onto the
    /// outline's.
    ///
    /// # Arguments
    ///
    /// * `f` - The lander's figures.
    ///
    /// # Returns
    ///
    /// The fit.
    fn of(f: &Resolved) -> Fit {
        let (x0, x1, y0, y1) = DESIGN_EXTENT;
        let (l0, l1, m0, m1) = f.extent();
        let scale = ((l1 - l0) / (x1 - x0), (m1 - m0) / (y1 - y0));
        Fit {
            scale,
            offset: (l0 - x0 * scale.0, m0 - y0 * scale.1),
        }
    }

    /// A point of the design as a point of the lander, where it is.
    ///
    /// # Arguments
    ///
    /// * `point` - The point, in the design's metres.
    /// * `place` - Where the place between the lander's feet is.
    ///
    /// # Returns
    ///
    /// The point, in the world's metres.
    fn point(&self, point: Point, place: Point) -> Point {
        let (x, y) = point;
        (
            place.0 + self.offset.0 + x * self.scale.0,
            place.1 + self.offset.1 + y * self.scale.1,
        )
    }

    /// A length of the design as a length of the lander: a circle's
    /// radius, stretched by the mean of the two axes' stretches.
    ///
    /// # Arguments
    ///
    /// * `length` - The length, in the design's metres.
    ///
    /// # Returns
    ///
    /// It, in the world's metres.
    fn length(&self, length: f64) -> f64 {
        length * (self.scale.0 + self.scale.1) / 2.0
    }
}

/// The sleigh with Santa in it, fitted to the lander's outline, where the
/// place between its feet is.
///
/// # Arguments
///
/// * `f`     - The lander's figures.
/// * `place` - Where the place between its feet is, in metres.
///
/// # Returns
///
/// Each part, back to front: its picture commands and its fill, red,
/// green and blue.
pub(crate) fn sleigh(f: &Resolved, place: Point) -> Vec<(String, [u8; 3])> {
    let fit = Fit::of(f);
    drawn_design(
        f,
        DESIGN,
        |point| fit.point(point, place),
        |length| fit.length(length),
    )
}

/// The sack of presents behind Santa, at one of its [`SACK_SIZES`],
/// fitted to the lander's outline as the sleigh is, where the place
/// between its feet is: drawn behind the sleigh.
///
/// # Arguments
///
/// * `f`     - The lander's figures.
/// * `place` - Where the place between its feet is, in metres.
/// * `size`  - Which size, from nought, the emptiest, to one less than
///             [`SACK_SIZES`], a full one.
///
/// # Returns
///
/// Each part, back to front: its picture commands and its fill, red,
/// green and blue.
pub(crate) fn sack(
    f: &Resolved,
    place: Point,
    size: usize,
) -> Vec<(String, [u8; 3])> {
    let fit = Fit::of(f);
    let full = size.min(SACK_SIZES - 1) as f64 / (SACK_SIZES - 1) as f64;
    let scale = EMPTY_SACK + (1.0 - EMPTY_SACK) * full;
    let (fx, fy) = SACK_FOOT;
    drawn_design(
        f,
        SACK_DESIGN,
        |(x, y)| {
            fit.point((fx + (x - fx) * scale, fy + (y - fy) * scale), place)
        },
        |length| fit.length(length * scale),
    )
}

/// Which of the sack's [`SACK_SIZES`] shows with a share of a full tank
/// left: the nearest.
///
/// # Arguments
///
/// * `fuel` - The share of a full tank left, from nought to one; any
///            other is taken as the nearer of the two.
///
/// # Returns
///
/// The size, from nought, the emptiest.
pub(crate) fn sack_size(fuel: f64) -> usize {
    let fuel = if fuel.is_nan() {
        0.0
    } else {
        fuel.clamp(0.0, 1.0)
    };
    (fuel * (SACK_SIZES - 1) as f64).round() as usize
}

/// A design drawn part by part, each of its points and lengths taken into
/// the world's metres.
///
/// # Arguments
///
/// * `f`      - The lander's figures, which give the display's height.
/// * `design` - The design's parts, back to front.
/// * `point`  - Takes a point of the design to the world's.
/// * `length` - Takes a circle's radius in the design to the world's.
///
/// # Returns
///
/// Each part, back to front: its picture commands and its fill, red,
/// green and blue.
fn drawn_design(
    f: &Resolved,
    design: &[Part],
    point: impl Fn(Point) -> Point,
    length: impl Fn(f64) -> f64,
) -> Vec<(String, [u8; 3])> {
    design
        .iter()
        .map(|part| {
            let commands = part
                .shapes
                .iter()
                .map(|shape| match *shape {
                    Shape::Polygon(points) => {
                        polygon(f, points.iter().map(|&each| point(each)))
                    }
                    Shape::Circle(centre, radius) => {
                        circle(f, point(centre), length(radius))
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            (commands, part.fill)
        })
        .collect()
}

/// A closed polygon's picture commands.
///
/// # Arguments
///
/// * `f`      - The lander's figures.
/// * `points` - Its points in order, in metres.
///
/// # Returns
///
/// The picture's commands, closed back to the first point.
fn polygon(f: &Resolved, points: impl IntoIterator<Item = Point>) -> String {
    let mut said = String::new();
    for (n, each) in points.into_iter().enumerate() {
        let verb = if n == 0 { "M" } else { "L" };
        said.push_str(&format!("{verb} {} ", at(f, each)));
    }
    said.push('Z');
    said
}

/// The sleigh's lantern, where the place between its feet is.
///
/// # Arguments
///
/// * `f`      - The lander's figures.
/// * `place`  - Where the place between its feet is, in metres.
/// * `radius` - The lantern's radius, in metres.
///
/// # Returns
///
/// Its picture commands.
pub(crate) fn lantern(f: &Resolved, place: Point, radius: f64) -> String {
    circle(f, Fit::of(f).point(LANTERN, place), radius)
}

/// The reindeer's coat, a light brown: light enough to show against the
/// black sky at the size it is drawn, as a darker one does not.
const COAT: [u8; 3] = [0xB5, 0x82, 0x4F];
/// Its legs and ear, a darker brown, still light enough to show.
const LEGS: [u8; 3] = [0x8B, 0x5A, 0x2B];
/// Its antlers, pale horn.
const HORN: [u8; 3] = [0xE8, 0xD3, 0xAE];
/// Its tail, pale.
const TAIL: [u8; 3] = [0xEE, 0xE2, 0xCF];

/// A reindeer in full gallop, facing right as the sleigh does, in units of
/// its own: the far legs first, then the body, the near legs over it, and
/// the head with its antlers, collar and bell. Its nose is apart from it,
/// [`REINDEER_NOSE`], since its colour changes from one reindeer to the
/// next.
const REINDEER: &[Part] = &[
    Part {
        fill: LEGS,
        shapes: &[
            Shape::Polygon(&[(9.0, 10.0), (11.0, 8.0), (2.0, 4.5), (0.5, 5.5)]),
            Shape::Polygon(&[
                (25.0, 9.0),
                (27.0, 10.0),
                (37.0, 6.5),
                (36.0, 5.0),
            ]),
        ],
    },
    Part {
        fill: TAIL,
        shapes: &[Shape::Polygon(&[
            (8.5, 13.0),
            (5.5, 15.5),
            (6.0, 13.0),
            (8.2, 11.8),
        ])],
    },
    Part {
        fill: COAT,
        shapes: &[
            // The body, an ellipse 20 across and 9 high.
            Shape::Polygon(&[
                (28.0, 12.0),
                (26.66, 14.25),
                (23.0, 15.9),
                (18.0, 16.5),
                (13.0, 15.9),
                (9.34, 14.25),
                (8.0, 12.0),
                (9.34, 9.75),
                (13.0, 8.1),
                (18.0, 7.5),
                (23.0, 8.1),
                (26.66, 9.75),
            ]),
            // The neck and the head.
            Shape::Polygon(&[
                (24.0, 13.5),
                (27.5, 11.0),
                (31.0, 18.5),
                (28.5, 20.5),
            ]),
            Shape::Polygon(&[
                (28.5, 20.5),
                (30.0, 22.0),
                (33.0, 22.0),
                (36.5, 20.5),
                (37.0, 19.3),
                (35.0, 18.5),
                (31.0, 18.5),
            ]),
        ],
    },
    Part {
        fill: LEGS,
        shapes: &[
            Shape::Polygon(&[
                (11.0, 10.0),
                (13.0, 9.0),
                (5.0, 3.5),
                (3.5, 4.5),
            ]),
            Shape::Polygon(&[
                (24.0, 10.0),
                (26.0, 9.0),
                (36.0, 5.2),
                (35.0, 4.0),
            ]),
            // The ear.
            Shape::Polygon(&[(30.0, 22.0), (28.5, 23.8), (31.0, 22.6)]),
        ],
    },
    Part {
        fill: HORN,
        shapes: &[
            Shape::Polygon(&[
                (31.0, 21.8),
                (32.0, 21.8),
                (30.5, 26.0),
                (28.0, 28.5),
                (27.5, 27.8),
                (29.7, 25.6),
            ]),
            Shape::Polygon(&[
                (30.0, 25.2),
                (30.8, 25.6),
                (31.8, 28.0),
                (31.2, 28.3),
            ]),
            Shape::Polygon(&[
                (32.3, 21.8),
                (33.3, 21.8),
                (33.5, 25.5),
                (32.0, 29.0),
                (31.4, 28.7),
                (32.6, 25.5),
            ]),
            Shape::Polygon(&[
                (33.3, 25.0),
                (34.0, 25.3),
                (35.5, 27.3),
                (35.0, 27.7),
            ]),
        ],
    },
    // A collar in the sleigh's green, with a gold bell on it.
    Part {
        fill: GREEN,
        shapes: &[Shape::Polygon(&[
            (25.1, 15.2),
            (28.4, 12.9),
            (29.0, 14.1),
            (25.7, 16.4),
        ])],
    },
    Part {
        fill: GOLD,
        shapes: &[Shape::Circle((27.4, 14.1), 0.9)],
    },
    Part {
        fill: BLACK,
        shapes: &[Shape::Circle((33.2, 20.9), 0.45)],
    },
];

/// The reindeer's extent, the least and most X and Y of its design and its
/// nose, in its own units.
const REINDEER_EXTENT: (f64, f64, f64, f64) = (0.5, 38.1, 3.5, 29.0);

/// Where its nose is, and the nose's radius, in its own units.
const REINDEER_NOSE: Point = (37.0, 19.6);
const NOSE_RADIUS: f64 = 1.1;

/// The radius of the glow about a red nose, in the reindeer's units: the
/// glow, not only the colour, is what marks the red-nosed one.
const NOSE_GLOW: f64 = 3.0;

/// How long a reindeer is, as a share of the lander's outline's width:
/// larger than the sleigh, as a reindeer is not, so that its legs and
/// antlers are seen at the size the pane is drawn.
const REINDEER_SIZE: f64 = 1.2;

/// A reindeer drawn once, at the middle of the display, facing one way;
/// the pane moves it to where it flies.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ReindeerPicture {
    /// Its parts, back to front: picture commands and fill.
    pub parts: Vec<(String, [u8; 3])>,
    /// Its nose: picture commands.
    pub nose: String,
    /// The glow about its nose, shown only for a red one.
    pub glow: String,
}

/// How much the reindeer's design is stretched into metres, for a lander.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// Metres to one of the design's units.
fn reindeer_scale(f: &Resolved) -> f64 {
    let (l0, l1, _, _) = f.extent();
    let (x0, x1, _, _) = REINDEER_EXTENT;
    REINDEER_SIZE * (l1 - l0) / (x1 - x0)
}

/// The middle of the display, in metres: where the reindeer is drawn
/// once, and moved from.
///
/// # Arguments
///
/// * `f` - The lander's figures.
///
/// # Returns
///
/// The middle.
pub(crate) fn display_middle(f: &Resolved) -> Point {
    (f.width / 2.0, f.height / 2.0)
}

/// The reindeer drawn at the middle of the display, facing one way.
///
/// # Arguments
///
/// * `f`        - The lander's figures.
/// * `leftward` - Whether it faces left, as one flying leftward does; it
///                faces right otherwise.
///
/// # Returns
///
/// Its picture.
pub(crate) fn reindeer_picture(
    f: &Resolved,
    leftward: bool,
) -> ReindeerPicture {
    let scale = reindeer_scale(f);
    let (x0, x1, y0, y1) = REINDEER_EXTENT;
    let centre = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (mx, my) = display_middle(f);
    let across = if leftward { -scale } else { scale };
    let point = |(x, y): Point| {
        (mx + (x - centre.0) * across, my + (y - centre.1) * scale)
    };
    let nose = point(REINDEER_NOSE);
    ReindeerPicture {
        parts: drawn_design(f, REINDEER, point, |length| length * scale),
        nose: circle(f, nose, NOSE_RADIUS * scale),
        glow: circle(f, nose, NOSE_GLOW * scale),
    }
}

/// How often a reindeer flies across, in seconds of the window's clock:
/// one in each period, at a moment in it drawn at random.
pub(crate) const REINDEER_EVERY: f64 = 30.0;

/// How long one takes to fly across the display, in seconds.
pub(crate) const REINDEER_CROSSING: f64 = 12.0;

/// How far above the highest ground a reindeer flies, at the least, in
/// metres, and how far below the top of the display, at the least.
const REINDEER_ABOVE_GROUND: f64 = 40.0;
const REINDEER_BELOW_TOP: f64 = 20.0;

/// How high a reindeer bobs as it gallops, in metres, and how often, in
/// times a second.
const REINDEER_BOB: f64 = 3.0;
pub(crate) const REINDEER_GALLOP: f64 = 1.5;

/// In each run of this many reindeer, one has a red nose.
pub(crate) const RED_NOSE_ONE_IN: u64 = 7;

/// Mixed into a crossing's seed, and into a run's, so that the draws for
/// the two differ.
const CROSSING_SALT: u64 = 0x5EED_0001;
const RUN_SALT: u64 = 0x5EED_0002;

/// A reindeer flying across the display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reindeer {
    /// Where its middle is, in metres.
    pub place: Point,
    /// Whether it flies leftward, and so faces left.
    pub leftward: bool,
    /// Whether its nose is red, and glows.
    pub red_nose: bool,
    /// Which crossing it is: the count of [`REINDEER_EVERY`] periods
    /// before the one it flies in.
    pub crossing: u64,
    /// How far into its crossing it is, in seconds.
    pub crossed: f64,
}

/// Which reindeer, if any, is flying across the display at a moment: one
/// in each [`REINDEER_EVERY`] seconds, starting at a moment in the period
/// drawn at random, flying leftward or rightward at a height drawn at
/// random in the sky above the highest ground, and taking
/// [`REINDEER_CROSSING`] seconds from just off one side to just off the
/// other. In each run of [`RED_NOSE_ONE_IN`] reindeer, the periods taken
/// in turn from the first, one drawn at random has a red nose. The same
/// moment gives the same reindeer.
///
/// # Arguments
///
/// * `f`       - The lander's figures.
/// * `seconds` - The window's clock, in seconds.
///
/// # Returns
///
/// The reindeer, or `None` while none flies.
pub(crate) fn reindeer_at(f: &Resolved, seconds: f64) -> Option<Reindeer> {
    let seconds = seconds.max(0.0);
    let period = (seconds / REINDEER_EVERY).floor();
    let n = period as u64;
    let mut draws = Draws::new(n ^ CROSSING_SALT);
    let start = draws.next() * (REINDEER_EVERY - REINDEER_CROSSING);
    let t = seconds - period * REINDEER_EVERY - start;
    if !(0.0..REINDEER_CROSSING).contains(&t) {
        return None;
    }
    let leftward = draws.next() < 0.5;
    let scale = reindeer_scale(f);
    let (x0, x1, y0, y1) = REINDEER_EXTENT;
    let (half_long, half_high) =
        ((x1 - x0) / 2.0 * scale, (y1 - y0) / 2.0 * scale);
    let lowest =
        highest_ground(f, 0.0, f.width) + REINDEER_ABOVE_GROUND + half_high;
    let highest = f.height - REINDEER_BELOW_TOP - half_high;
    let height = if highest > lowest {
        lowest + draws.next() * (highest - lowest)
    } else {
        highest
    };
    let flown = t / REINDEER_CROSSING;
    let from = -half_long;
    let to = f.width + half_long;
    let x = if leftward {
        to + (from - to) * flown
    } else {
        from + (to - from) * flown
    };
    let bob =
        REINDEER_BOB * (t * REINDEER_GALLOP * std::f64::consts::TAU).sin();
    let run = n / RED_NOSE_ONE_IN;
    let red =
        (Draws::new(run ^ RUN_SALT).next() * RED_NOSE_ONE_IN as f64) as u64;
    Some(Reindeer {
        place: (x, height + bob),
        leftward,
        red_nose: n % RED_NOSE_ONE_IN == red,
        crossing: n,
        crossed: t,
    })
}

/// The most sparkles a plume's glow has, at full thrust; its core has half
/// as many.
const SPARKLES: f64 = 30.0;

/// The smallest and largest sparkle, the length of a point from its
/// middle, in metres: large enough that one reads as a star, not a dot, in
/// a pane 600 pixels across a display 1000 m wide.
const SMALLEST_SPARKLE: f64 = 2.0;
const LARGEST_SPARKLE: f64 = 5.0;

/// How far a sparkle's waist is from its middle, as a share of a point's
/// length: small, so that it reads as a four-pointed star.
const WAIST: f64 = 0.25;

/// A random number generator for sparkles and presents: xorshift64, from a
/// seed, so that the same moment draws the same sparkles.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Draws(u64);

impl Draws {
    /// A generator from a seed.
    ///
    /// # Arguments
    ///
    /// * `seed` - The seed; any, nought too.
    ///
    /// # Returns
    ///
    /// The generator.
    pub(crate) fn new(seed: u64) -> Draws {
        // Never nought, which xorshift would keep.
        Draws(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// The next number.
    ///
    /// # Returns
    ///
    /// A number from nought up to one.
    pub(crate) fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Where a plume streams from and how far: the region a plume of flame
/// fills, and a plume of sparkles scatters over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stream {
    /// The middle of the engine's mouth, in metres.
    pub mouth: Point,
    /// Which way it goes, a unit vector.
    pub toward: Point,
    /// How wide the mouth is, in metres.
    pub width: f64,
    /// How long it is, in metres; nought for none.
    pub length: f64,
    /// How much wider it is at its tip than at its mouth.
    pub spreads: f64,
}

/// Sparkles scattered over a stream, twinkling: a new scatter at each
/// twinkle, the same for the same one.
///
/// # Arguments
///
/// * `f`       - The lander's figures.
/// * `stream`  - Where they stream.
/// * `count`   - How many.
/// * `seed`    - Which scatter: the twinkle, and which stream.
///
/// # Returns
///
/// Their picture commands, each a four-pointed star; empty for a stream of
/// no length.
pub(crate) fn sparkles(
    f: &Resolved,
    stream: Stream,
    count: usize,
    seed: u64,
) -> String {
    if stream.length <= 0.0 {
        return String::new();
    }
    let mut draws = Draws::new(seed);
    let across = (-stream.toward.1, stream.toward.0);
    let mut said = String::new();
    for _ in 0..count {
        // How far along, and across, at that distance's width; smaller
        // towards the tip, as the dust thins.
        let along = draws.next();
        let half = stream.width / 2.0 * (1.0 + (stream.spreads - 1.0) * along);
        let side = (2.0 * draws.next() - 1.0) * half;
        let size = (SMALLEST_SPARKLE
            + draws.next() * (LARGEST_SPARKLE - SMALLEST_SPARKLE))
            * (1.0 - 0.5 * along);
        let (x, y) = (
            stream.mouth.0
                + stream.toward.0 * stream.length * along
                + across.0 * side,
            stream.mouth.1
                + stream.toward.1 * stream.length * along
                + across.1 * side,
        );
        let waist = size * WAIST;
        let corners = [
            (x, y + size),
            (x + waist, y + waist),
            (x + size, y),
            (x + waist, y - waist),
            (x, y - size),
            (x - waist, y - waist),
            (x - size, y),
            (x - waist, y + waist),
        ];
        for (n, &corner) in corners.iter().enumerate() {
            let verb = if n == 0 { "M" } else { "L" };
            said.push_str(&format!("{verb} {} ", at(f, corner)));
        }
        said.push_str("Z ");
    }
    said.truncate(said.trim_end().len());
    said
}

/// How many sparkles a plume of a strength has: none at none, and at
/// least a few at any.
///
/// # Arguments
///
/// * `strength` - How hard the engine fires, from nought to one.
/// * `share`    - The share of the most a plume has: one for a glow, a
///                half for a core.
///
/// # Returns
///
/// The count.
pub(crate) fn sparkle_count(strength: f64, share: f64) -> usize {
    if strength <= 0.0 {
        0
    } else {
        (SPARKLES * share * strength).round().max(3.0) as usize
    }
}

/// How many colours the presents come in: each takes its own picture, as a
/// path has one fill.
pub(crate) const PRESENT_COLOURS: usize = 3;

/// A wrapped present, tumbling: its box, and its ribbons and bow, each as
/// picture commands.
///
/// # Arguments
///
/// * `f`     - The lander's figures.
/// * `place` - Its middle, in metres.
/// * `angle` - How far it has tumbled, in radians.
/// * `size`  - Half its side, in metres.
///
/// # Returns
///
/// The box's commands, and the ribbons' and bow's.
pub(crate) fn present(
    f: &Resolved,
    place: Point,
    angle: f64,
    size: f64,
) -> (String, String) {
    let (sin, cos) = angle.sin_cos();
    let point = |(u, v): Point| {
        at(
            f,
            (
                place.0 + size * (u * cos - v * sin),
                place.1 + size * (u * sin + v * cos),
            ),
        )
    };
    let polygon = |points: &[Point]| {
        let mut said = String::new();
        for (n, &p) in points.iter().enumerate() {
            let verb = if n == 0 { "M" } else { "L" };
            said.push_str(&format!("{verb} {} ", point(p)));
        }
        said.push('Z');
        said
    };
    let ribbon = 0.18;
    let wrapped =
        polygon(&[(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]);
    let tied = [
        // A band up the middle and one across it.
        polygon(&[
            (-ribbon, -1.0),
            (ribbon, -1.0),
            (ribbon, 1.0),
            (-ribbon, 1.0),
        ]),
        polygon(&[
            (-1.0, -ribbon),
            (1.0, -ribbon),
            (1.0, ribbon),
            (-1.0, ribbon),
        ]),
        // The bow: a loop either side of the knot, on top.
        polygon(&[(0.0, 1.0), (-0.65, 1.5), (-0.55, 0.95)]),
        polygon(&[(0.0, 1.0), (0.65, 1.5), (0.55, 0.95)]),
    ]
    .join(" ");
    (wrapped, tied)
}

/// How wide each swag of the chimney's garland is at most, from one hook
/// to the next, how far it sags below its hooks at its middle, and how
/// thick it is, in metres: deep enough to read as a swag on a crown 9 m
/// deep, its lowest edge within the crown's bricks.
const SWAG_LONG: f64 = 45.0;
const SWAG_SAG: f64 = 3.5;
const GARLAND_THICK: f64 = 3.0;

/// How many straight pieces each swag of the garland is drawn with.
const SWAG_PIECES: usize = 12;

/// The radius of the gold bauble on each hook of the garland, in metres.
const BAUBLE: f64 = 2.2;

/// How far apart the stockings hang at least, in metres, and how many
/// there are at most.
const STOCKING_APART: f64 = 40.0;
const STOCKINGS_MOST: usize = 5;

/// A stocking's design, in metres about the middle of its cuff's top,
/// where it hangs from the crown's underside: its leg, its foot with the
/// toe to the right, and the white cuff over the leg's top.
const STOCKING_LEG: &[Point] = &[
    (-4.0, 0.0),
    (4.0, 0.0),
    (4.0, -12.0),
    (9.0, -13.0),
    (10.0, -16.0),
    (8.0, -19.0),
    (-1.0, -19.0),
    (-4.0, -16.0),
];
const STOCKING_CUFF: &[Point] =
    &[(-5.0, 0.0), (5.0, 0.0), (5.0, -4.0), (-5.0, -4.0)];

/// How long a stocking is, its leg and foot, in metres: the shaft must be
/// this much longer than it, and a little more, for it to be hung.
const STOCKING_LONG: f64 = 19.0;
const STOCKING_CLEAR: f64 = 2.0;

/// The stockings' colours, one after another along the chimney.
const STOCKING_FILLS: [[u8; 3]; 3] = [SUIT, GREEN, GIFT];

/// What a sleigh's chimney is dressed in for Christmas: a garland hung in
/// swags along its crown, from hooks under its cap, a gold bauble on each
/// hook, and stockings hung from the crown's underside, spread along the
/// shaft, each with a white cuff. A shaft too short for a stocking has
/// none. Decoration only: the chimney's walls are what meets a sleigh.
///
/// # Arguments
///
/// * `f`       - The lander's figures.
/// * `chimney` - Where the chimney's parts are.
///
/// # Returns
///
/// Each part, back to front: its picture commands and its fill, red,
/// green and blue.
pub(crate) fn chimney_decorations(
    f: &Resolved,
    chimney: &ChimneyFrame,
) -> Vec<(String, [u8; 3])> {
    let (x0, x1) = chimney.crown;
    let hook = chimney.cap;
    let swags = ((x1 - x0) / SWAG_LONG).ceil().max(1.0) as usize;
    let swag = (x1 - x0) / swags as f64;
    // The garland's upper edge, left to right along every swag, then its
    // lower edge back, the same curve lowered by its thickness.
    let pieces = swags * SWAG_PIECES;
    let edge = |n: usize| {
        let along = n as f64 / SWAG_PIECES as f64;
        // Where along its swag the point is, 0 at one hook to 1 at the
        // next; both ends of a swag sag nothing, so a hook may be either.
        let t = along.fract();
        let x = x0 + along * swag;
        (x, hook - SWAG_SAG * 4.0 * t * (1.0 - t))
    };
    let upper = (0..=pieces).map(edge);
    let lower = (0..=pieces)
        .rev()
        .map(edge)
        .map(|(x, y)| (x, y - GARLAND_THICK));
    let garland = polygon(f, upper.chain(lower));
    let baubles = (0..=swags)
        .map(|n| {
            let x = (x0 + n as f64 * swag).clamp(x0 + BAUBLE, x1 - BAUBLE);
            circle(f, (x, hook - BAUBLE), BAUBLE)
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut parts = vec![(garland, GREEN), (baubles, GOLD)];
    let (s0, s1) = chimney.shaft;
    let shaft = chimney.crown_bottom - chimney.foot;
    if shaft >= STOCKING_LONG + STOCKING_CLEAR {
        let count = ((s1 - s0) / STOCKING_APART)
            .floor()
            .clamp(1.0, STOCKINGS_MOST as f64) as usize;
        let apart = (s1 - s0) / count as f64;
        let hung =
            |n: usize| (s0 + (n as f64 + 0.5) * apart, chimney.crown_bottom);
        let placed = |shape: &'static [Point], (cx, cy): Point| {
            polygon(f, shape.iter().map(move |&(x, y)| (cx + x, cy + y)))
        };
        for (k, fill) in STOCKING_FILLS.iter().enumerate() {
            let legs = (k..count)
                .step_by(STOCKING_FILLS.len())
                .map(|n| placed(STOCKING_LEG, hung(n)))
                .collect::<Vec<_>>();
            if !legs.is_empty() {
                parts.push((legs.join(" "), *fill));
            }
        }
        let cuffs = (0..count)
            .map(|n| placed(STOCKING_CUFF, hung(n)))
            .collect::<Vec<_>>()
            .join(" ");
        parts.push((cuffs, WHITE));
    }
    parts
}

/// One star of a sleigh's sky, which twinkles: where it is and how large,
/// its colour, and how it twinkles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TwinklingStar {
    /// Its middle, in metres.
    pub place: Point,
    /// Its radius, in the pixels of a scene `SKY_WIDTH` pixels wide.
    pub radius: f64,
    /// Its brightness at its brightest, from nought to one.
    pub brightness: f32,
    /// Its colour, red, green and blue: white, or for some of the stars
    /// red or green.
    pub colour: [u8; 3],
    /// How many times it twinkles in one round of the sky's views: one or
    /// two, so that some twinkle twice as fast as others, and each is back
    /// where it began when the views start again.
    pub cycles: u32,
    /// Where in its twinkle it is in the first view, as a share of a
    /// twinkle.
    pub phase: f64,
}

/// One star in each this many is red, and one in each this many green;
/// the rest are white.
pub(crate) const RED_STAR_ONE_IN: f64 = 5.0;
pub(crate) const GREEN_STAR_ONE_IN: f64 = 5.0;

/// The red and the green a coloured star is drawn in: the vermillion and
/// bluish green of the Okabe-Ito palette, as Santa's suit and the
/// sleigh's body are. Red is otherwise kept for what is safety-critical;
/// here it is Christmas decoration, telling nobody anything, at the
/// user's asking (2026-12-23).
pub(crate) const STAR_RED: [u8; 3] = SUIT;
pub(crate) const STAR_GREEN: [u8; 3] = GREEN;
pub(crate) const STAR_WHITE: [u8; 3] = WHITE;

/// The least radius of a red or green star, in the pixels of a scene
/// `SKY_WIDTH` pixels wide, and its brightness: a coloured star drawn as
/// a single pixel, as most stars are, is too dark on the black sky to be
/// told from a faint white one, and so each is drawn as a small disk, as
/// bright as the brightest stars.
const COLOURED_STAR_RADIUS: f64 = 1.0;
const COLOURED_STAR_BRIGHTNESS: f32 = 1.0;

/// How many views of the sky a sleigh's pane steps through, each with
/// every star at a different point in its twinkle. Painted once, they
/// cost each frame what the one still sky does, where a star drawn on
/// its own and faded each frame would cost the window a shape for each
/// of hundreds of stars; ten pictures of the sky take about 35 MB.
pub(crate) const TWINKLE_VIEWS: usize = 10;

/// How long each view of the sky shows, in seconds: a round of the views
/// takes a second and a half, and so a star twinkles once in that, or
/// twice.
pub(crate) const TWINKLE_VIEW_SECONDS: f64 = 0.15;

/// How far a star dims at the darkest of its twinkle, as a share of its
/// brightness: enough to be seen in the faintest, not so far that a star
/// goes out.
pub(crate) const TWINKLE_DEPTH: f64 = 0.7;

/// A salt for the stars' draws, so that they are not the sparkles'.
const STAR_SALT: u64 = 0x5EED_0003;

/// The stars of a sleigh's sky, made to twinkle: each given a colour and a
/// twinkle of its own, drawn from its place, so that tcs-sim's pane and a
/// ground station that draws the stars the vehicle sends give each star
/// the same ones, in whatever order the stars come.
///
/// # Arguments
///
/// * `stars` - Each star: its place, in metres; its radius, in the pixels
///             of a scene `SKY_WIDTH` pixels wide; and its brightness,
///             from nought to one. See `node::physical::sky::stars`.
///
/// # Returns
///
/// Each star, in the order given.
pub(crate) fn twinkling_stars(
    stars: impl IntoIterator<Item = (Point, f64, f32)>,
) -> Vec<TwinklingStar> {
    stars
        .into_iter()
        .map(|(place, radius, brightness)| {
            let seed = place.0.to_bits().rotate_left(29)
                ^ place.1.to_bits()
                ^ STAR_SALT;
            let mut draws = Draws::new(seed);
            let hue = draws.next();
            let colour = if hue < 1.0 / RED_STAR_ONE_IN {
                STAR_RED
            } else if hue < 1.0 / RED_STAR_ONE_IN + 1.0 / GREEN_STAR_ONE_IN {
                STAR_GREEN
            } else {
                STAR_WHITE
            };
            let cycles = if draws.next() < 0.5 { 1 } else { 2 };
            let (radius, brightness) = if colour == STAR_WHITE {
                (radius, brightness)
            } else {
                (radius.max(COLOURED_STAR_RADIUS), COLOURED_STAR_BRIGHTNESS)
            };
            TwinklingStar {
                place,
                radius,
                brightness,
                colour,
                cycles,
                phase: draws.next(),
            }
        })
        .collect()
}

/// How bright a twinkling star is in one of the sky's views.
///
/// # Arguments
///
/// * `star` - The star.
/// * `view` - The view, from nought to `TWINKLE_VIEWS`.
///
/// # Returns
///
/// Its brightness there, from nought to one: its own at the brightest of
/// its twinkle, `1 - TWINKLE_DEPTH` of that at the darkest.
pub(crate) fn twinkled(star: &TwinklingStar, view: usize) -> f32 {
    let turn = f64::from(star.cycles) * view as f64 / TWINKLE_VIEWS as f64
        + star.phase;
    let dim =
        TWINKLE_DEPTH * (0.5 + 0.5 * (turn * std::f64::consts::TAU).sin());
    (f64::from(star.brightness) * (1.0 - dim)) as f32
}

/// Which of the sky's views a sleigh's pane shows at a moment.
///
/// # Arguments
///
/// * `seconds` - The window's time, in seconds.
///
/// # Returns
///
/// The view, from nought to `TWINKLE_VIEWS`.
pub(crate) fn sky_view_at(seconds: f64) -> usize {
    (seconds.max(0.0) / TWINKLE_VIEW_SECONDS) as usize % TWINKLE_VIEWS
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsprotocol::node::physical::lander::Appearance;

    /// A lander whose outline is the design's own extent, as Xmas Lander's
    /// is.
    ///
    /// # Returns
    ///
    /// Its figures.
    fn figures() -> Resolved {
        let (x0, x1, y0, y1) = DESIGN_EXTENT;
        Resolved {
            width: 1000.0,
            height: 600.0,
            outline: vec![vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]],
            appearance: Appearance::Sleigh,
            ..Resolved::default()
        }
    }

    /// A chimney as Xmas Lander's is: a crown 180 m wide, a shaft 5 m
    /// narrower each side, a cap 2 m and a crown 9 m deep, 40 m high.
    const CHIMNEY: ChimneyFrame = ChimneyFrame {
        crown: (400.0, 580.0),
        shaft: (405.0, 575.0),
        cap: 98.0,
        crown_bottom: 91.0,
        foot: 60.0,
    };

    /// The points of picture commands, in metres, the display's height
    /// turned back into the ground's upward heights.
    ///
    /// # Arguments
    ///
    /// * `f`        - The lander's figures.
    /// * `commands` - The picture's commands.
    ///
    /// # Returns
    ///
    /// Every point the commands name, an arc's radii among them.
    fn points(f: &Resolved, commands: &str) -> Vec<Point> {
        let numbers: Vec<f64> = commands
            .split_whitespace()
            .filter_map(|word| word.parse().ok())
            .collect();
        numbers
            .chunks(2)
            .map(|pair| (pair[0], f.height - pair[1]))
            .collect()
    }

    /// The garland hangs in swags no wider than SWAG_LONG along the whole
    /// crown, under its cap and within its bricks, a bauble on each hook;
    /// four stockings hang from the crown's underside, within the shaft,
    /// in turn vermillion, green and purple, each with a white cuff.
    #[test]
    fn a_chimney_is_dressed_with_a_garland_and_stockings() {
        let f = figures();
        let parts = chimney_decorations(&f, &CHIMNEY);
        let fills: Vec<[u8; 3]> = parts.iter().map(|(_, fill)| *fill).collect();
        assert_eq!(fills, [GREEN, GOLD, SUIT, GREEN, GIFT, WHITE]);
        let (x0, x1) = CHIMNEY.crown;
        let garland = points(&f, &parts[0].0);
        assert!(garland.contains(&(x0, CHIMNEY.cap)), "{garland:?}");
        assert!(garland.contains(&(x1, CHIMNEY.cap)), "{garland:?}");
        let lowest = CHIMNEY.cap - SWAG_SAG - GARLAND_THICK;
        assert!(lowest > CHIMNEY.crown_bottom);
        for (x, y) in garland {
            assert!((x0..=x1).contains(&x), "{x}");
            assert!(y <= CHIMNEY.cap + 0.01 && y >= lowest - 0.01, "{y}");
        }
        // Four swags, 45 m each, and so five hooks.
        assert_eq!(parts[1].0.matches('M').count(), 5);
        let (s0, s1) = CHIMNEY.shaft;
        for (commands, _) in &parts[2..] {
            for (x, y) in points(&f, commands) {
                assert!((s0..=s1).contains(&x), "{x}");
                assert!(y <= CHIMNEY.crown_bottom + 0.01, "{y}");
                assert!(y >= CHIMNEY.foot, "{y}");
            }
        }
        assert_eq!(parts[2].0.matches('M').count(), 2);
        assert_eq!(parts[5].0.matches('M').count(), 4);
    }

    /// A shaft too short for a stocking has the garland and no stockings;
    /// a shaft narrower than STOCKING_APART still has one.
    #[test]
    fn stockings_hang_only_where_they_fit() {
        let f = figures();
        let short = ChimneyFrame {
            foot: CHIMNEY.crown_bottom - STOCKING_LONG - STOCKING_CLEAR + 0.5,
            ..CHIMNEY
        };
        let fills: Vec<[u8; 3]> = chimney_decorations(&f, &short)
            .iter()
            .map(|(_, fill)| *fill)
            .collect();
        assert_eq!(fills, [GREEN, GOLD]);
        let narrow = ChimneyFrame {
            crown: (400.0, 440.0),
            shaft: (405.0, 435.0),
            ..CHIMNEY
        };
        let parts = chimney_decorations(&f, &narrow);
        let fills: Vec<[u8; 3]> = parts.iter().map(|(_, fill)| *fill).collect();
        assert_eq!(fills, [GREEN, GOLD, SUIT, WHITE]);
        assert_eq!(parts[1].0.matches('M').count(), 2);
    }

    /// The design's extent is what its points reach: the silhouette it is
    /// fitted by is its own.
    #[test]
    fn the_design_reaches_its_extent() {
        let all: Vec<Part> =
            SACK_DESIGN.iter().chain(DESIGN).copied().collect();
        assert_eq!(reach(&all, &[]), DESIGN_EXTENT);
    }

    /// The reindeer's extent is what its points and its nose reach.
    #[test]
    fn the_reindeer_reaches_its_extent() {
        let nose = [Shape::Circle(REINDEER_NOSE, NOSE_RADIUS)];
        assert_eq!(reach(REINDEER, &nose), REINDEER_EXTENT);
    }

    /// The least and most X and Y a design's shapes reach.
    ///
    /// # Arguments
    ///
    /// * `design` - Its parts.
    /// * `more`   - Shapes drawn apart from them.
    ///
    /// # Returns
    ///
    /// The least X, the most, the least Y and the most.
    fn reach(design: &[Part], more: &[Shape]) -> (f64, f64, f64, f64) {
        let mut reach = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        let shapes = design.iter().flat_map(|part| part.shapes).chain(more);
        for shape in shapes {
            let points: Vec<Point> = match *shape {
                Shape::Polygon(points) => points.to_vec(),
                Shape::Circle((x, y), r) => {
                    vec![(x - r, y - r), (x + r, y + r)]
                }
            };
            for (x, y) in points {
                reach = (
                    reach.0.min(x),
                    reach.1.max(x),
                    reach.2.min(y),
                    reach.3.max(y),
                );
            }
        }
        // Rounded, as the extent is written.
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        (
            round(reach.0),
            round(reach.1),
            round(reach.2),
            round(reach.3),
        )
    }

    /// On an outline of the design's own extent the design is drawn as it
    /// is, moved to where the lander is; on one twice as wide, twice as
    /// wide.
    #[test]
    fn the_design_is_fitted_to_the_outline() {
        let f = figures();
        let fit = Fit::of(&f);
        assert_eq!(fit.point((1.0, 2.0), (100.0, 50.0)), (101.0, 52.0));
        let mut wide = f.clone();
        wide.outline = vec![vec![(-43.0, 0.0), (44.0, 0.0), (44.0, 40.5)]];
        let fit = Fit::of(&wide);
        assert_eq!(fit.point((22.0, 40.5), (0.0, 0.0)), (44.0, 40.5));
        assert_eq!(fit.point((-21.5, 0.0), (0.0, 0.0)), (-43.0, 0.0));
    }

    /// Every part of the sleigh is drawn, closed, in its own colour.
    #[test]
    fn the_sleigh_is_drawn_part_by_part() {
        let parts = sleigh(&figures(), (500.0, 100.0));
        assert_eq!(parts.len(), DESIGN.len());
        for (commands, _) in &parts {
            assert!(commands.starts_with('M'), "{commands}");
            assert!(commands.ends_with('Z'), "{commands}");
        }
        assert!(parts.iter().any(|(_, fill)| *fill == SUIT));
        assert!(parts.iter().any(|(_, fill)| *fill == GREEN));
    }

    /// A stream of sparkles has as many stars as it is asked for, eight
    /// points each, within the stream; the same seed scatters them the
    /// same, and another seed otherwise; and a stream of no length has
    /// none.
    #[test]
    fn sparkles_scatter_over_their_stream() {
        let f = figures();
        let stream = Stream {
            mouth: (500.0, 100.0),
            toward: (0.0, -1.0),
            width: 10.0,
            length: 40.0,
            spreads: 2.0,
        };
        let said = sparkles(&f, stream, 12, 7);
        assert_eq!(said.matches('Z').count(), 12);
        assert_eq!(said.matches('L').count(), 12 * 7);
        assert_eq!(said, sparkles(&f, stream, 12, 7));
        assert_ne!(said, sparkles(&f, stream, 12, 8));
        // Every point within the stream's box, a sparkle's size beyond.
        let numbers: Vec<f64> = said
            .split(' ')
            .filter_map(|word| word.parse().ok())
            .collect();
        for pair in numbers.chunks(2) {
            let (x, y) = (pair[0], f.height - pair[1]);
            assert!((485.0 - LARGEST_SPARKLE..=515.0 + LARGEST_SPARKLE)
                .contains(&x));
            assert!(
                (60.0 - LARGEST_SPARKLE..=100.0 + LARGEST_SPARKLE).contains(&y)
            );
        }
        let none = Stream {
            length: 0.0,
            ..stream
        };
        assert_eq!(sparkles(&f, none, 12, 7), "");
    }

    /// No thrust, no sparkles; a little, a few; full thrust, the most.
    #[test]
    fn sparkles_grow_with_thrust() {
        assert_eq!(sparkle_count(0.0, 1.0), 0);
        assert_eq!(sparkle_count(0.01, 1.0), 3);
        assert_eq!(sparkle_count(1.0, 1.0), 30);
        assert_eq!(sparkle_count(1.0, 0.5), 15);
    }

    /// A reindeer flies across now and then, one crossing in each
    /// period, always within the sky: above the highest ground, below the
    /// display's top, and no further off either side than its length.
    #[test]
    fn a_reindeer_flies_across_now_and_then() {
        let f = figures();
        let tenths = (10.0 * REINDEER_EVERY * 10.0) as usize;
        let shown: Vec<Option<Reindeer>> = (0..tenths)
            .map(|tenth| reindeer_at(&f, tenth as f64 / 10.0))
            .collect();
        let flying = shown.iter().filter(|r| r.is_some()).count();
        // Ten periods, each with one crossing of 12 s, give 120 s of
        // flying, near enough: each crossing is 120 tenths, the last
        // tenth's moment counted or not.
        assert!((1100..=1300).contains(&flying), "{flying} tenths");
        for r in shown.iter().flatten() {
            let (x, y) = r.place;
            assert!(x > -f.width && x < 2.0 * f.width, "{x}");
            assert!(y > highest_ground(&f, 0.0, f.width), "{y}");
            assert!(y < f.height, "{y}");
        }
    }

    /// A reindeer flies the way it faces, and some fly each way.
    #[test]
    fn a_reindeer_crosses_the_way_it_faces() {
        let f = figures();
        let mut seen = [false, false];
        for tenth in 0..4000 {
            let now = tenth as f64 / 10.0;
            let (Some(a), Some(b)) =
                (reindeer_at(&f, now), reindeer_at(&f, now + 0.1))
            else {
                continue;
            };
            if a.leftward != b.leftward {
                continue;
            }
            assert_eq!(b.place.0 < a.place.0, a.leftward, "at {now} s");
            seen[a.leftward as usize] = true;
        }
        assert_eq!(seen, [true, true], "both ways seen");
    }

    /// In each run of seven periods, exactly one reindeer has a red nose.
    #[test]
    fn one_reindeer_in_seven_has_a_red_nose() {
        let f = figures();
        for run in 0..20u64 {
            let reds = (0..RED_NOSE_ONE_IN)
                .filter(|k| {
                    let period = run * RED_NOSE_ONE_IN + k;
                    let start = period as f64 * REINDEER_EVERY;
                    (0..(REINDEER_EVERY * 10.0) as usize).any(|tenth| {
                        reindeer_at(&f, start + tenth as f64 / 10.0)
                            .is_some_and(|r| r.red_nose)
                    })
                })
                .count();
            assert_eq!(reds, 1, "run {run}");
        }
    }

    /// A reindeer is drawn whole facing each way, every part of it, its
    /// nose leading the way it faces.
    #[test]
    fn a_reindeer_is_drawn_facing_its_way() {
        let f = figures();
        let right = reindeer_picture(&f, false);
        let left = reindeer_picture(&f, true);
        assert_eq!(right.parts.len(), REINDEER.len());
        assert!(right.nose.starts_with('M') && right.glow.starts_with('M'));
        // The nose leads: right of the middle facing right, left of it
        // facing left.
        let nose_x = |p: &ReindeerPicture| {
            p.nose.split(' ').nth(1).unwrap().parse::<f64>().unwrap()
        };
        let (mx, _) = display_middle(&f);
        assert!(nose_x(&right) > mx && nose_x(&left) < mx);
    }

    /// A present is a box, and two ribbons and a bow's two loops over it.
    #[test]
    fn a_present_is_a_box_tied_with_ribbon() {
        let (wrapped, tied) = present(&figures(), (500.0, 100.0), 0.3, 5.0);
        assert_eq!(wrapped.matches('Z').count(), 1);
        assert_eq!(tied.matches('Z').count(), 4);
    }

    /// A sleigh's stars are white, but for about one in
    /// [`RED_STAR_ONE_IN`] red and one in [`GREEN_STAR_ONE_IN`] green.
    #[test]
    fn some_stars_are_red_and_some_green() {
        let sky = crate::node::physical::sky::stars(&figures());
        let twinkling = twinkling_stars(sky.iter().copied());
        assert_eq!(twinkling.len(), sky.len());
        let share = |colour| {
            twinkling.iter().filter(|s| s.colour == colour).count() as f64
                / twinkling.len() as f64
        };
        let (red, green) = (share(STAR_RED), share(STAR_GREEN));
        assert!((red - 1.0 / RED_STAR_ONE_IN).abs() < 0.07, "{red}");
        assert!((green - 1.0 / GREEN_STAR_ONE_IN).abs() < 0.07, "{green}");
        assert!(
            (share(STAR_WHITE) + red + green - 1.0).abs() < 1e-9,
            "every star white, red or green"
        );
        // Each coloured one large and bright enough to be seen as red or
        // green; the white ones as the sky has them.
        for (star, &(_, radius, brightness)) in twinkling.iter().zip(&sky) {
            if star.colour == STAR_WHITE {
                assert_eq!(
                    (star.radius, star.brightness),
                    (radius, brightness)
                );
            } else {
                assert!(star.radius >= COLOURED_STAR_RADIUS);
                assert_eq!(star.brightness, COLOURED_STAR_BRIGHTNESS);
            }
        }
    }

    /// A star's colour and twinkle are drawn from its place, so that a
    /// ground station, whose stars come in whatever order the link brings
    /// them, gives each star the ones tcs-sim's pane does.
    #[test]
    fn a_stars_twinkle_is_its_own_in_any_order() {
        let sky = crate::node::physical::sky::stars(&figures());
        let forward = twinkling_stars(sky.iter().copied());
        let mut backward = twinkling_stars(sky.iter().rev().copied());
        backward.reverse();
        assert_eq!(forward, backward);
    }

    /// A star twinkles between its own brightness and `1 - TWINKLE_DEPTH`
    /// of it, back where it began when the views start again; some stars
    /// twinkle once a round and some twice, not all in step.
    #[test]
    fn stars_twinkle_round_the_views() {
        let sky = crate::node::physical::sky::stars(&figures());
        let twinkling = twinkling_stars(sky.iter().copied());
        for star in &twinkling {
            let b = f64::from(star.brightness);
            for view in 0..TWINKLE_VIEWS {
                let now = f64::from(twinkled(star, view));
                assert!(now <= b + 1e-6, "{now} past {b}");
                assert!(now >= b * (1.0 - TWINKLE_DEPTH) - 1e-6, "{now}");
            }
            let again = twinkled(star, TWINKLE_VIEWS);
            assert!((again - twinkled(star, 0)).abs() < 1e-6);
        }
        assert!(twinkling.iter().any(|s| s.cycles == 1));
        assert!(twinkling.iter().any(|s| s.cycles == 2));
        // Not in step: the first view finds some bright and some dim.
        let firsts: Vec<f64> = twinkling
            .iter()
            .map(|s| f64::from(twinkled(s, 0)) / f64::from(s.brightness))
            .collect();
        assert!(firsts.iter().any(|&f| f > 0.9));
        assert!(firsts.iter().any(|&f| f < 0.5));
    }

    /// The pane steps through the views one each
    /// [`TWINKLE_VIEW_SECONDS`], round and round.
    #[test]
    fn the_sky_steps_through_its_views() {
        assert_eq!(sky_view_at(0.0), 0);
        assert_eq!(sky_view_at(TWINKLE_VIEW_SECONDS * 1.5), 1);
        let round = TWINKLE_VIEW_SECONDS * TWINKLE_VIEWS as f64;
        assert_eq!(sky_view_at(round - 0.01), TWINKLE_VIEWS - 1);
        assert_eq!(sky_view_at(round + 0.01), 0);
        assert_eq!(sky_view_at(-1.0), 0);
    }
}
