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
//! Colour here is decoration, a picture of a place: it says nothing that
//! the pane's words do not.

use tcsprotocol::node::physical::lander::{Point, Resolved};

use crate::lander_view::{at, circle};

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
/// struts run up behind it.
const DESIGN: &[Part] = &[
    // The sack, at the back, and a present peeking out of it.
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
    DESIGN
        .iter()
        .map(|part| {
            let commands = part
                .shapes
                .iter()
                .map(|shape| match *shape {
                    Shape::Polygon(points) => {
                        let mut said = String::new();
                        for (n, &point) in points.iter().enumerate() {
                            let verb = if n == 0 { "M" } else { "L" };
                            said.push_str(&format!(
                                "{verb} {} ",
                                at(f, fit.point(point, place))
                            ));
                        }
                        said.push('Z');
                        said
                    }
                    Shape::Circle(centre, radius) => {
                        circle(f, fit.point(centre, place), fit.length(radius))
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            (commands, part.fill)
        })
        .collect()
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

    /// The design's extent is what its points reach: the silhouette it is
    /// fitted by is its own.
    #[test]
    fn the_design_reaches_its_extent() {
        let mut reach = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for part in DESIGN {
            for shape in part.shapes {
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
        }
        assert_eq!(reach, DESIGN_EXTENT);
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

    /// A present is a box, and two ribbons and a bow's two loops over it.
    #[test]
    fn a_present_is_a_box_tied_with_ribbon() {
        let (wrapped, tied) = present(&figures(), (500.0, 100.0), 0.3, 5.0);
        assert_eq!(wrapped.matches('Z').count(), 1);
        assert_eq!(tied.matches('Z').count(), 4);
    }
}
