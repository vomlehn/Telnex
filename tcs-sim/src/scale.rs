//! The labels engraved along a slider's track or a bar graph's bar: which
//! values are labelled, and where along the scale each one is.
//!
//! The labels are chosen by Wilkinson's algorithm as Talbot, Lin and
//! Hanrahan extend it (*An Extension of Wilkinson's Algorithm for
//! Positioning Tick Labels on Axes*, IEEE TVCG 16(6), 2010), the method
//! R's `labeling::extended` and ggplot2's axes use. Every run of evenly
//! spaced labels whose spacing is a "nice" step -- one of `NICE` times a
//! power of ten, skipping some -- is scored on four things, weighted by
//! `WEIGHTS`: its simplicity (nicer steps, and nought among the labels),
//! its coverage (how near its ends are to the scale's), its density (how
//! near its count is to the target, which the scale's length sets: see
//! `target`) and its legibility. The search stops
//! when no run it has yet to look at could score better than the best it
//! has, by the bounds the paper gives.
//!
//! Legibility is where a scale's room is judged, which the paper leaves
//! to the implementer: a run is refused outright where two of its labels
//! overlap, where a label does not fit inside the scale's box, where a
//! label lies outside the scale (a slider cannot show a value past its
//! ends), or where a whole-number scale would have a label that is not a
//! whole number. Where no run is left, the scale's two ends are labelled
//! if they fit, and nothing otherwise.

use tcsprotocol::link_type::Basic;

/// The nice steps, in the paper's order of preference: one is simplest.
const NICE: [f64; 6] = [1.0, 5.0, 2.0, 2.5, 4.0, 3.0];

/// The weights of simplicity, coverage, density and legibility: the
/// paper's.
const WEIGHTS: [f64; 4] = [0.25, 0.2, 0.5, 0.05];

/// How far apart a vertical scale's labels are best, in label heights:
/// close enough to use the room, apart enough to read one at a glance.
const VERTICAL_PITCH: f32 = 1.5;

/// How far the search goes in each of its three loops at most: past the
/// paper's bounds, which end it far sooner, so that nothing a scale says
/// can keep it going.
const SEARCH_LIMIT: i32 = 64;

/// How wide a character of a label is, as a share of the labels' type
/// size: a digit's advance in the pane's font, a little over, so that
/// labels judged apart are apart (5.5 px at 9 px).
const CHARACTER_WIDTH: f32 = 5.5 / 9.0;

/// How tall a label is, with the room above and below it, as a share of
/// the labels' type size (12 px at 9 px).
const LABEL_HEIGHT: f32 = 12.0 / 9.0;

/// The least gap between two labels side by side, in pixels.
const GAP: f32 = 5.0;

/// One label: its text, and where it is along the scale, from 0 at the
/// least end to 1 at the most.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// The value, as the scale's type writes it.
    pub text: String,
    /// Where it is.
    pub at: f32,
}

/// What a scale runs over, and the room it has.
#[derive(Debug, Clone, Copy)]
pub struct Span {
    /// The type of its values: whole-number types are labelled with whole
    /// numbers only.
    pub basic: Basic,
    /// Its least value.
    pub low: f64,
    /// Its most value, more than `low`.
    pub high: f64,
    /// How long it is, in pixels.
    pub length: f32,
    /// How much room its box has beyond each end, in pixels, which a label
    /// at an end may run into and no further.
    pub margin: f32,
    /// How wide a label may be, in pixels, lying up the pane: the room to
    /// the side of the scale. Unused lying across, where `length` and
    /// `margin` bound it.
    pub breadth: f32,
    /// Whether it runs up the pane rather than across it.
    pub vertical: bool,
    /// The type size its labels are engraved in, in pixels, which grows
    /// with tcs-sim's own: see `ControlsScene.type-size`.
    pub type_size: f32,
}

/// Chooses a scale's labels.
///
/// # Arguments
///
/// * `span` - What it runs over and the room it has.
///
/// # Returns
///
/// The labels, from the least end to the most.
pub fn marks(span: &Span) -> Vec<Mark> {
    search(span.low, span.high, target(span), |first, step, k| {
        legible(span, first, step, k)
    })
    .unwrap_or_else(|| ends(span))
}

/// How many labels a scale is best with: as many as its length has room
/// for, a label's size and a gap apart -- the paper's density target,
/// which it fixes at five, set by the room instead. A label's width across
/// the pane is judged by the wider of the scale's ends written out, which
/// are as long as its labels come.
///
/// # Arguments
///
/// * `span` - The scale.
///
/// # Returns
///
/// The target, two at least.
fn target(span: &Span) -> f64 {
    let pitch = if span.vertical {
        LABEL_HEIGHT * span.type_size * VERTICAL_PITCH
    } else {
        let decimals = decimals_of((span.high - span.low) / 100.0);
        let widest = width(span, &mark(span, span.low, decimals).text)
            .max(width(span, &mark(span, span.high, decimals).text));
        widest + 2.0 * GAP
    };
    f64::from(1.0 + (span.length / pitch).floor()).max(2.0)
}

/// Wilkinson's extended search: the best-scoring run of labels from `low`
/// to `high` that `accept` takes.
///
/// # Arguments
///
/// * `low`    - The scale's least.
/// * `high`   - Its most.
/// * `target` - How many labels it is best with.
/// * `accept` - Given a run's first label, its step and how many labels it
///              has, gives what is made of it where it is legible, and
///              `None` where it is not: legibility, full marks or none.
///
/// # Returns
///
/// What `accept` made of the best run it took, or `None` where it took
/// none.
fn search<T>(
    low: f64,
    high: f64,
    target: f64,
    mut accept: impl FnMut(f64, f64, f64) -> Option<T>,
) -> Option<T> {
    let [w_simple, w_cover, w_dense, w_legible] = WEIGHTS;
    let mut best_score = -2.0;
    let mut best: Option<T> = None;
    'skips: for j in 1..=SEARCH_LIMIT {
        let j = f64::from(j);
        for (index, q) in NICE.iter().enumerate() {
            let simple_most = simplicity_most(index, j);
            if w_simple * simple_most + w_cover + w_dense + w_legible
                < best_score
            {
                break 'skips;
            }
            for k in 2..=SEARCH_LIMIT {
                let k = f64::from(k);
                let dense_most = density_most(k, target);
                if w_simple * simple_most
                    + w_cover
                    + w_dense * dense_most
                    + w_legible
                    < best_score
                {
                    break;
                }
                let delta = (high - low) / (k + 1.0) / j / q;
                let first_z = delta.log10().ceil() as i32;
                for z in first_z..first_z + SEARCH_LIMIT {
                    let step = j * q * 10f64.powi(z);
                    let cover_most = coverage_most(low, high, step * (k - 1.0));
                    if w_simple * simple_most
                        + w_cover * cover_most
                        + w_dense * dense_most
                        + w_legible
                        < best_score
                    {
                        break;
                    }
                    let least_start = (high / step).floor() * j - (k - 1.0) * j;
                    let most_start = (low / step).ceil() * j;
                    let mut start = least_start;
                    while start <= most_start {
                        let first = start * (step / j);
                        let last = first + step * (k - 1.0);
                        start += 1.0;
                        let score = w_simple
                            * simplicity(index, j, first, last, step)
                            + w_cover * coverage(low, high, first, last)
                            + w_dense
                                * density(k, target, low, high, first, last)
                            + w_legible;
                        if score <= best_score {
                            continue;
                        }
                        // Legibility: refused outright, or full marks.
                        if let Some(made) = accept(first, step, k) {
                            best_score = score;
                            best = Some(made);
                        }
                    }
                }
            }
        }
    }
    best
}

/// Simplicity: how nice a run's step is, less for skipping, more for
/// having nought among its labels.
///
/// # Arguments
///
/// * `index` - Its nice step's place in [`NICE`].
/// * `j`     - How many nice steps one of its steps skips.
/// * `first` - Its first label.
/// * `last`  - Its last label.
/// * `step`  - Its step.
///
/// # Returns
///
/// The score, at most 1.
fn simplicity(index: usize, j: f64, first: f64, last: f64, step: f64) -> f64 {
    let eps = 1e-10;
    let rest = first.rem_euclid(step);
    let nought =
        (rest < eps || step - rest < eps) && first <= 0.0 && last >= 0.0;
    1.0 - index as f64 / (NICE.len() - 1) as f64 - j
        + f64::from(u8::from(nought))
}

/// The most simplicity any run with this nice step and skip can have.
///
/// # Arguments
///
/// * `index` - The nice step's place in [`NICE`].
/// * `j`     - How many nice steps are skipped.
///
/// # Returns
///
/// The bound.
fn simplicity_most(index: usize, j: f64) -> f64 {
    1.0 - index as f64 / (NICE.len() - 1) as f64 - j + 1.0
}

/// Coverage: how near a run's ends are to the scale's, as a share of a
/// tenth of its range.
///
/// # Arguments
///
/// * `low`   - The scale's least.
/// * `high`  - Its most.
/// * `first` - The run's first label.
/// * `last`  - Its last.
///
/// # Returns
///
/// The score, at most 1.
fn coverage(low: f64, high: f64, first: f64, last: f64) -> f64 {
    let tenth = 0.1 * (high - low);
    1.0 - 0.5 * ((high - last).powi(2) + (low - first).powi(2)) / tenth.powi(2)
}

/// The most coverage any run as long as this can have.
///
/// # Arguments
///
/// * `low`    - The scale's least.
/// * `high`   - Its most.
/// * `length` - The run's length, its last label less its first.
///
/// # Returns
///
/// The bound.
fn coverage_most(low: f64, high: f64, length: f64) -> f64 {
    let range = high - low;
    if length > range {
        let half = (length - range) / 2.0;
        1.0 - 0.5 * (2.0 * half * half) / (0.1 * range).powi(2)
    } else {
        1.0
    }
}

/// Density: how near a run's labels per unit are to the target's over the
/// scale.
///
/// # Arguments
///
/// * `k`      - How many labels it has.
/// * `target` - How many it is best with.
/// * `low`   - The scale's least.
/// * `high`  - Its most.
/// * `first` - Its first label.
/// * `last`  - Its last.
///
/// # Returns
///
/// The score, at most 1.
fn density(
    k: f64,
    target: f64,
    low: f64,
    high: f64,
    first: f64,
    last: f64,
) -> f64 {
    let r = (k - 1.0) / (last - first);
    let wanted = (target - 1.0) / (last.max(high) - first.min(low));
    2.0 - (r / wanted).max(wanted / r)
}

/// The most density any run of this many labels can have.
///
/// # Arguments
///
/// * `k`      - How many labels.
/// * `target` - How many it is best with.
///
/// # Returns
///
/// The bound.
fn density_most(k: f64, target: f64) -> f64 {
    if k >= target {
        2.0 - (k - 1.0) / (target - 1.0)
    } else {
        1.0
    }
}

/// Legibility: makes a run's labels, and says whether they can be read
/// where the scale has room for them.
///
/// # Arguments
///
/// * `span`  - The scale.
/// * `first` - The run's first label.
/// * `step`  - Its step.
/// * `k`     - How many labels it has.
///
/// # Returns
///
/// The labels, or `None` where one lies outside the scale, is not a whole
/// number on a whole-number scale, does not fit its box, or overlaps
/// another.
fn legible(span: &Span, first: f64, step: f64, k: f64) -> Option<Vec<Mark>> {
    let slack = (span.high - span.low) * 1e-9;
    let last = first + step * (k - 1.0);
    if first < span.low - slack || last > span.high + slack {
        return None;
    }
    let whole = !span.basic.is_float();
    if whole && (step.fract() != 0.0 || first.fract() != 0.0) {
        return None;
    }
    let decimals = decimals_of(step);
    let marks: Vec<Mark> = (0..k as usize)
        .map(|n| mark(span, first + n as f64 * step, decimals))
        .collect();
    fits(span, &marks).then_some(marks)
}

/// Says whether labels fit their scale's box without overlapping.
///
/// # Arguments
///
/// * `span`  - The scale.
/// * `marks` - The labels, from the least end.
///
/// # Returns
///
/// Whether they fit: each inside the box once kept from running past its
/// ends, as the pane keeps it, and none overlapping the next.
fn fits(span: &Span, marks: &[Mark]) -> bool {
    let room = span.length + 2.0 * span.margin;
    // Where the last label reached, from the box's least end.
    let mut reach = f32::NEG_INFINITY;
    for mark in marks {
        let (size, gap) = if span.vertical {
            if width(span, &mark.text) > span.breadth {
                return false;
            }
            (LABEL_HEIGHT * span.type_size, 0.0)
        } else {
            (width(span, &mark.text), GAP)
        };
        if size > room {
            return false;
        }
        let centre = span.margin + mark.at * span.length;
        let start = (centre - size / 2.0).clamp(0.0, room - size);
        if start < reach + gap {
            return false;
        }
        reach = start + size;
    }
    true
}

/// The scale's two ends labelled, where no run is legible: if they fit.
///
/// # Arguments
///
/// * `span` - The scale.
///
/// # Returns
///
/// Its ends' labels, or none.
fn ends(span: &Span) -> Vec<Mark> {
    let decimals = decimals_of(span.high - span.low);
    let marks = vec![
        mark(span, span.low, decimals),
        mark(span, span.high, decimals),
    ];
    if fits(span, &marks) {
        marks
    } else {
        Vec::new()
    }
}

/// Makes one label.
///
/// # Arguments
///
/// * `span`     - The scale.
/// * `value`    - The value labelled.
/// * `decimals` - How many decimal places it is written with.
///
/// # Returns
///
/// The label.
fn mark(span: &Span, value: f64, decimals: usize) -> Mark {
    let decimals = if span.basic.is_float() { decimals } else { 0 };
    let mut text = format!("{value:.decimals$}");
    // No noughts after the point that say nothing: 1, not 1.0.
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    // No "-0" for a nought arrived at from below.
    if text
        .trim_start_matches('-')
        .chars()
        .all(|c| c == '0' || c == '.')
    {
        text = text.trim_start_matches('-').to_string();
    }
    Mark {
        text,
        at: ((value - span.low) / (span.high - span.low)) as f32,
    }
}

/// How many decimal places a step's multiples need.
///
/// # Arguments
///
/// * `step` - The step.
///
/// # Returns
///
/// The places: none for a whole step, and otherwise as many as write it
/// exactly, as `0.25` needs two.
fn decimals_of(step: f64) -> usize {
    (0..=12)
        .find(|places| {
            let scaled = step * 10f64.powi(*places);
            (scaled - scaled.round()).abs() < 1e-6 * scaled.max(1.0)
        })
        .unwrap_or(12) as usize
}

/// How wide a label is, in pixels.
///
/// # Arguments
///
/// * `span` - Its scale, which gives the type size.
/// * `text` - The label.
///
/// # Returns
///
/// Its width, estimated: see [`CHARACTER_WIDTH`].
fn width(span: &Span, text: &str) -> f32 {
    text.chars().count() as f32 * CHARACTER_WIDTH * span.type_size
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A horizontal scale as the pane makes one.
    ///
    /// # Arguments
    ///
    /// * `basic` - Its type.
    /// * `low`   - Its least.
    /// * `high`  - Its most.
    ///
    /// # Returns
    ///
    /// The scale.
    fn across(basic: Basic, low: f64, high: f64) -> Span {
        Span {
            basic,
            low,
            high,
            length: 136.0,
            margin: 8.0,
            breadth: 0.0,
            vertical: false,
            type_size: 9.0,
        }
    }

    /// The labels' text.
    ///
    /// # Arguments
    ///
    /// * `span` - The scale.
    ///
    /// # Returns
    ///
    /// Them.
    fn texts(span: &Span) -> Vec<String> {
        marks(span).into_iter().map(|m| m.text).collect()
    }

    /// The search, with nothing refused, gives what the paper and R's
    /// `labeling::extended` give: its worked case, 8.1 to 14.1 with four
    /// labels wanted, is labelled 8 to 14 in twos, past the data's low
    /// end; and nought to a hundred, five wanted, in quarters.
    #[test]
    fn the_search_gives_the_references_labels() {
        let run = |low, high, target| {
            search(low, high, target, |first, step, k| Some((first, step, k)))
        };
        assert_eq!(run(8.1, 14.1, 4.0), Some((8.0, 2.0, 4.0)));
        assert_eq!(run(0.0, 100.0, 5.0), Some((0.0, 25.0, 5.0)));
    }

    /// A scale's labels lie inside it, as a slider's must: 8.1 to 14.1
    /// is labelled from 9, where the search alone would start at 8.
    #[test]
    fn labels_lie_inside_the_scale() {
        let found = marks(&across(Basic::F64, 8.1, 14.1));
        assert!(found.iter().all(|m| (0.0..=1.0).contains(&m.at)));
        assert_eq!(found.first().map(|m| m.text.as_str()), Some("9"));
    }

    /// The length sets how many labels a scale aims for: a longer one has
    /// more.
    #[test]
    fn a_longer_scale_has_more_labels() {
        let short = Span {
            length: 60.0,
            ..across(Basic::U8, 0.0, 83.0)
        };
        let long = across(Basic::U8, 0.0, 83.0);
        assert!(marks(&short).len() < marks(&long).len());
    }

    /// From nought to 83: round numbers, inside the scale.
    #[test]
    fn nought_to_eighty_three_is_labelled_in_round_numbers() {
        let found = texts(&across(Basic::U8, 0.0, 83.0));
        assert_eq!(
            found,
            ["0", "10", "20", "30", "40", "50", "60", "70", "80"]
        );
    }

    /// A whole-number scale has whole-number labels only.
    #[test]
    fn a_whole_number_scale_has_whole_labels() {
        let found = texts(&across(Basic::U8, 0.0, 1.0));
        assert_eq!(found, ["0", "1"]);
        let found = texts(&across(Basic::F32, 0.0, 1.0));
        assert!(found.iter().any(|t| t.contains('.')), "{found:?}");
    }

    /// No two labels overlap, and every one fits its box, however long
    /// they are.
    #[test]
    fn labels_fit_and_never_overlap() {
        for (low, high) in [
            (0.0, 83.0),
            (0.0, 1e6),
            (-40.0, 60.0),
            (1e9, 1e9 + 7.0),
            (-9.2e18, 9.2e18),
        ] {
            let span = across(Basic::I64, low, high);
            let found = marks(&span);
            assert!(fits(&span, &found), "{low}..{high}: {found:?}");
            assert!(
                found.iter().all(|m| (0.0..=1.0).contains(&m.at)),
                "{found:?}"
            );
        }
    }

    /// A vertical scale fits by the labels' height, and by its breadth
    /// for their width; where none fit, there are none.
    #[test]
    fn a_vertical_scale_fits_by_height_and_breadth() {
        let span = Span {
            basic: Basic::U8,
            low: 0.0,
            high: 83.0,
            length: 100.0,
            margin: 8.0,
            breadth: 120.0,
            vertical: true,
            type_size: 9.0,
        };
        let found = marks(&span);
        assert!(found.len() >= 3 && fits(&span, &found), "{found:?}");
        let narrow = Span {
            basic: Basic::U64,
            low: 1e18,
            high: 1.8e19,
            breadth: 30.0,
            ..span
        };
        let found = marks(&narrow);
        assert!(found.is_empty(), "{found:?}");
    }

    /// Overlap is caught, the pane's keeping a label inside its box at the
    /// ends counted.
    #[test]
    fn overlapping_labels_are_refused() {
        let span = across(Basic::U32, 0.0, 100.0);
        let at = |text: &str, at| Mark {
            text: text.to_string(),
            at,
        };
        assert!(fits(&span, &[at("0", 0.0), at("50", 0.5), at("100", 1.0)]));
        assert!(!fits(&span, &[at("0", 0.0), at("1", 0.01)]));
        // Kept from running past the box's end, a long last label is
        // pushed back onto the one before.
        assert!(!fits(&span, &[at("90", 0.9), at("1000000", 1.0)]));
    }
}
