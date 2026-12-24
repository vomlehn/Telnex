//! Xmas Lander's sounds: the reindeer's sleigh bells, a shake at each
//! stride of its gallop, panned to where it flies and louder in the middle
//! of its crossing; Santa's "Ho ho ho!" when the sleigh lands; and a thump
//! when it crashes. A lander makes none.
//!
//! The sounds are made when the pane opens, at the output's rate (see
//! [`synth`]), and played by the desktop's sound output ([`desktop`], through
//! cpal) or by the browser's Web Audio ([`web`]). What plays when is decided
//! here, the same for both: [`Cues`].
//!
//! Sound is on when the pane opens; its Sound button turns it off and on.
//! Where no sound output can be had -- no device, a machine without
//! sound -- tcs-sim says so once and goes on silent: sound is decoration,
//! and a pane that would not open without it would be worse than one
//! without it.

pub(crate) mod synth;

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::Player;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub(crate) use web::Player;

use tcsprotocol::node::physical::lander::Resolved;

use crate::sleigh_view::{self, REINDEER_CROSSING, REINDEER_GALLOP};

/// A sound to play: one of the clips [`clips`] makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Clip {
    /// A shake of the bells, one of [`synth::JINGLES`] variants.
    Bells(usize),
    /// "Ho ho ho!", on a landing.
    Laugh,
    /// A thump, on a crash.
    Thump,
}

impl Clip {
    /// Where the clip is among those [`clips`] makes.
    ///
    /// # Returns
    ///
    /// Its index.
    pub(crate) fn index(self) -> usize {
        match self {
            Clip::Bells(variant) => variant % synth::JINGLES,
            Clip::Laugh => synth::JINGLES,
            Clip::Thump => synth::JINGLES + 1,
        }
    }
}

/// Every clip, made at a rate: the bells' variants, the laugh and the
/// thump, in the order [`Clip::index`] gives.
///
/// # Arguments
///
/// * `rate` - The sample rate, in hertz.
///
/// # Returns
///
/// The clips, each mono.
pub(crate) fn clips(rate: f64) -> Vec<Vec<f32>> {
    let mut made: Vec<Vec<f32>> =
        (0..synth::JINGLES).map(|v| synth::bells(rate, v)).collect();
    made.push(synth::laugh(rate));
    made.push(synth::thump(rate));
    made
}

/// One sound to play: which, how loud, and where between the speakers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cue {
    /// The sound.
    pub clip: Clip,
    /// How loud, from nought to one, as a share of the clip's own level.
    pub gain: f32,
    /// Where, from minus one, the left speaker only, to one, the right.
    pub pan: f32,
}

/// How loud a reindeer's bells are at the ends of its crossing, as a
/// share of how loud in its middle: faint as it comes into view and as it
/// goes.
const BELLS_AT_ENDS: f64 = 0.3;

/// Where in a stride a hoof lands, as a share of the stride from where
/// the reindeer's bob is at its middle going up: at its lowest, three
/// quarters of the way round, which is when the harness shakes.
const HOOF_LANDS: f64 = 0.75;

/// Decides what plays when, from what the pane shows: a shake of the bells
/// at each stride of a reindeer's gallop, and the laugh and the thump as
/// the sleigh lands and crashes.
#[derive(Debug, Default)]
pub(crate) struct Cues {
    /// The last stride the bells shook for: its reindeer's crossing and
    /// its count within the crossing.
    stride: Option<(u64, u64)>,
}

impl Cues {
    /// The bells' shake to play now, if a stride of a reindeer's gallop
    /// has landed since the last look.
    ///
    /// # Arguments
    ///
    /// * `f`       - The lander's figures.
    /// * `seconds` - The window's time, in seconds, which the reindeer
    ///               flies by.
    ///
    /// # Returns
    ///
    /// The shake, or `None` where no stride has landed: none flies, or
    /// its stride is the one last shaken for.
    pub(crate) fn bells(&mut self, f: &Resolved, seconds: f64) -> Option<Cue> {
        let reindeer = sleigh_view::reindeer_at(f, seconds)?;
        let strides = reindeer.crossed * REINDEER_GALLOP - HOOF_LANDS;
        if strides < 0.0 {
            return None;
        }
        let stride = (reindeer.crossing, strides as u64);
        if self.stride == Some(stride) {
            return None;
        }
        self.stride = Some(stride);
        let middle =
            (std::f64::consts::PI * reindeer.crossed / REINDEER_CROSSING).sin();
        let gain = BELLS_AT_ENDS + (1.0 - BELLS_AT_ENDS) * middle;
        let pan = (2.0 * reindeer.place.0 / f.width - 1.0).clamp(-1.0, 1.0);
        // A variant for each stride, so that the gallop does not ring
        // one shake again and again.
        let variant = (stride.0 * 3 + stride.1) as usize % synth::JINGLES;
        Some(Cue {
            clip: Clip::Bells(variant),
            gain: gain as f32,
            pan: pan as f32,
        })
    }
}

/// What plays as the sleigh comes to rest or crashes: "Ho ho ho!" on a
/// landing, from the middle, and a thump on a crash.
///
/// # Arguments
///
/// * `landed`  - Whether the sleigh has landed since the last look:
///               it was flying, and is on the pad now.
/// * `crashed` - Whether it has crashed since the last look.
///
/// # Returns
///
/// The sound, or `None` for neither.
pub(crate) fn on_touchdown(landed: bool, crashed: bool) -> Option<Cue> {
    let clip = if crashed {
        Clip::Thump
    } else if landed {
        Clip::Laugh
    } else {
        return None;
    };
    Some(Cue {
        clip,
        gain: 1.0,
        pan: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sleigh_view::{reindeer_at, REINDEER_EVERY};
    use tcsprotocol::node::physical::lander::Appearance;

    /// A sleigh's figures.
    ///
    /// # Returns
    ///
    /// Them.
    fn sleigh() -> Resolved {
        Resolved {
            appearance: Appearance::Sleigh,
            ..crate::lander_view::tests::figures()
        }
    }

    /// The bells shake once a stride, as many times in a crossing as the
    /// gallop has strides, looked at every frame or every few, and never
    /// while no reindeer flies.
    #[test]
    fn the_bells_shake_once_a_stride() {
        let f = sleigh();
        for step in [1.0 / 60.0, 0.05, 0.2] {
            let mut cues = Cues::default();
            let mut shakes = 0;
            let mut t = 0.0;
            while t < REINDEER_EVERY {
                if let Some(cue) = cues.bells(&f, t) {
                    assert!(reindeer_at(&f, t).is_some());
                    assert!(matches!(cue.clip, Clip::Bells(_)));
                    shakes += 1;
                }
                t += step;
            }
            let strides =
                (REINDEER_CROSSING * REINDEER_GALLOP - HOOF_LANDS).ceil();
            assert!(
                (shakes as f64 - strides).abs() <= 1.0,
                "{shakes} shakes, {strides} strides, a look each {step} s"
            );
        }
    }

    /// The bells are panned to where the reindeer flies, and are louder in
    /// the middle of its crossing than at its ends.
    #[test]
    fn the_bells_follow_the_reindeer() {
        let f = sleigh();
        let mut cues = Cues::default();
        let mut heard = Vec::new();
        let mut t = 0.0;
        while t < REINDEER_EVERY {
            if let Some(cue) = cues.bells(&f, t) {
                let r = reindeer_at(&f, t).unwrap();
                heard.push((r, cue));
            }
            t += 0.01;
        }
        for (r, cue) in &heard {
            let expected = 2.0 * r.place.0 / f.width - 1.0;
            assert!(
                (f64::from(cue.pan) - expected.clamp(-1.0, 1.0)).abs() < 1e-6
            );
        }
        let first = heard.first().unwrap().1.gain;
        let last = heard.last().unwrap().1.gain;
        let loudest = heard.iter().map(|h| h.1.gain).fold(0.0, f32::max);
        assert!(loudest > 0.95, "{loudest}");
        assert!(first < 0.6 && last < 0.6, "{first} {last}");
        // Not one shake again and again.
        let variants: std::collections::BTreeSet<usize> =
            heard.iter().map(|h| h.1.clip.index()).collect();
        assert_eq!(variants.len(), synth::JINGLES);
    }

    /// A landing laughs, a crash thumps, and nothing else makes a sound.
    #[test]
    fn a_landing_laughs_and_a_crash_thumps() {
        assert_eq!(on_touchdown(false, false), None);
        assert_eq!(on_touchdown(true, false).unwrap().clip, Clip::Laugh);
        assert_eq!(on_touchdown(false, true).unwrap().clip, Clip::Thump);
    }

    /// Each clip has its own place among those made.
    #[test]
    fn each_clip_has_its_place() {
        let made = clips(synth::tests::RATE);
        assert_eq!(made.len(), synth::JINGLES + 2);
        assert_eq!(made[Clip::Laugh.index()], synth::laugh(synth::tests::RATE));
        assert_eq!(made[Clip::Thump.index()], synth::thump(synth::tests::RATE));
        for v in 0..synth::JINGLES {
            assert_eq!(
                made[Clip::Bells(v).index()],
                synth::bells(synth::tests::RATE, v)
            );
        }
    }

    /// Writes a sound as a WAV file: sixteen-bit, at the tests' rate.
    ///
    /// # Arguments
    ///
    /// * `path`     - Where.
    /// * `samples`  - The samples, interleaved.
    /// * `channels` - How many channels.
    fn write_wav(path: &std::path::Path, samples: &[f32], channels: u16) {
        let rate = synth::tests::RATE as u32;
        let data = (samples.len() * 2) as u32;
        let mut bytes = Vec::with_capacity(44 + data as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes
            .extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for &s in samples {
            let v = (s.clamp(-1.0, 1.0) * 32_767.0) as i16;
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        tcsos::fs::write(path, bytes)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        eprintln!("wrote {}", path.display());
    }

    /// Writes Xmas Lander's sounds as WAV files to listen to, in
    /// target/xmas-sounds: each clip, and a reindeer's whole crossing as
    /// the pane cues it, its bells panned as it flies; never by an
    /// ordinary `cargo test`, but by `make sounds-xmas`.
    #[test]
    #[ignore = "writes the sounds to listen to: make sounds-xmas"]
    fn sounds_to_listen_to() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/xmas-sounds");
        tcsos::fs::create_dir_all(&dir).unwrap();
        let rate = synth::tests::RATE;
        let made = clips(rate);
        write_wav(&dir.join("laugh.wav"), &made[Clip::Laugh.index()], 1);
        write_wav(&dir.join("thump.wav"), &made[Clip::Thump.index()], 1);
        for v in 0..synth::JINGLES {
            let name = format!("bells-{v}.wav");
            write_wav(&dir.join(name), &made[Clip::Bells(v).index()], 1);
        }

        // The first reindeer's crossing, looked at sixty times a second.
        let f = sleigh();
        let first = (0..)
            .map(|n| f64::from(n) / 60.0)
            .find(|&t| reindeer_at(&f, t).is_some())
            .unwrap();
        let length = REINDEER_CROSSING + 1.0;
        let mut mix = vec![0.0_f32; (length * rate) as usize * 2];
        let mut cues = Cues::default();
        for frame in 0..(length * 60.0) as usize {
            let t = frame as f64 / 60.0;
            let Some(cue) = cues.bells(&f, first + t) else {
                continue;
            };
            let angle =
                (f64::from(cue.pan) + 1.0) * std::f64::consts::FRAC_PI_4;
            let (l, r) =
                (angle.cos() as f32 * cue.gain, angle.sin() as f32 * cue.gain);
            let at = (t * rate) as usize;
            for (n, s) in made[cue.clip.index()].iter().enumerate() {
                if let Some(pair) = mix.get_mut((at + n) * 2..(at + n) * 2 + 2)
                {
                    pair[0] += s * l;
                    pair[1] += s * r;
                }
            }
        }
        write_wav(&dir.join("crossing.wav"), &mix, 2);
    }
}
