//! The sounds Xmas Lander makes, made from nothing but arithmetic when the
//! pane opens: no recording is played, so there is nothing to license and
//! nothing to ship.
//!
//! * A shake of the reindeer's sleigh bells, in [`JINGLES`] variants: a
//!   PhISEM model, after Perry Cook, "Physically Informed Sonic Modeling
//!   (PhISEM): Synthesis of Percussive Sounds", Computer Music Journal
//!   21:3 (1997), its strikes ringing modes of their own. A shake puts
//!   energy into the bells, swinging forward and back, which dies away;
//!   while it lasts the bells' pellets strike them at random, more often
//!   the more energy is left, and each strike sets one of several small
//!   bells ringing in its own inharmonic partials, a little out of tune
//!   with the others, as a string of bells is, so that they shimmer.
//! * Santa's "Ho ho ho!": a formant synthesizer after Dennis Klatt,
//!   "Software for a cascade/parallel formant synthesizer", JASA 67:3
//!   (1980): a glottal pulse train, each pulse shaped as Aaron Rosenberg's,
//!   "Effect of glottal pulse shape on the quality of natural vowels",
//!   JASA 49:2 (1971), and breath noise for each "h", through resonators
//!   in cascade set to the formants of the vowel in "boat" for men, as
//!   James Hillenbrand and others measured them, "Acoustic
//!   characteristics of American English vowels", JASA 97:5 (1995).
//! * A crash's thump: a low sine falling in pitch and dying away, with a
//!   short burst of low noise at its start.
//!
//! Every sound is mono, its samples from minus one to one, at the rate it
//! is asked for: the output's own, so that nothing is resampled.

use crate::sleigh_view::Draws;

/// How many variants of a bells' shake there are, each from its own
/// seed, so that a reindeer's gallop does not ring the same shake again
/// and again.
pub const JINGLES: usize = 4;

/// How loud each sound is at its loudest, from nought to one: the bells
/// quieter than the voice, which is the point of a landing, and the thump
/// loudest, as a crash should be. The output adds what plays at once.
pub const BELLS_PEAK: f32 = 0.45;
pub const LAUGH_PEAK: f32 = 0.8;
pub const THUMP_PEAK: f32 = 0.9;

/// A two-pole resonator, as Klatt's synthesizer has: it rings at a
/// frequency for a time its bandwidth sets, and passes a steady input
/// unchanged, so that resonators in cascade keep the source's level.
#[derive(Debug, Clone, Copy)]
struct Resonator {
    /// The input's weight.
    a: f64,
    /// The last output's weight.
    b: f64,
    /// The output before it's weight.
    c: f64,
    /// The last output.
    y1: f64,
    /// The output before it.
    y2: f64,
}

impl Resonator {
    /// A resonator, silent.
    ///
    /// # Arguments
    ///
    /// * `rate`      - The sample rate, in hertz.
    /// * `frequency` - Where it rings, in hertz.
    /// * `bandwidth` - How wide its peak is, in hertz: the wider, the
    ///                 sooner it dies away.
    ///
    /// # Returns
    ///
    /// The resonator.
    fn new(rate: f64, frequency: f64, bandwidth: f64) -> Resonator {
        let r = (-std::f64::consts::PI * bandwidth / rate).exp();
        let b = 2.0 * r * (std::f64::consts::TAU * frequency / rate).cos();
        let c = -r * r;
        Resonator {
            a: 1.0 - b - c,
            b,
            c,
            y1: 0.0,
            y2: 0.0,
        }
    }

    /// Moves where it rings and how long, keeping what it holds, so that a
    /// formant can glide without a click.
    ///
    /// # Arguments
    ///
    /// * `rate`      - The sample rate, in hertz.
    /// * `frequency` - Where it rings, in hertz.
    /// * `bandwidth` - How wide its peak is, in hertz.
    fn tune(&mut self, rate: f64, frequency: f64, bandwidth: f64) {
        let Resonator { a, b, c, .. } =
            Resonator::new(rate, frequency, bandwidth);
        (self.a, self.b, self.c) = (a, b, c);
    }

    /// Takes one sample in and gives one out.
    ///
    /// # Arguments
    ///
    /// * `x` - The sample in.
    ///
    /// # Returns
    ///
    /// The sample out.
    fn step(&mut self, x: f64) -> f64 {
        let y = self.a * x + self.b * self.y1 + self.c * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Scales a sound so that its loudest sample is a peak, and turns it into
/// the output's numbers.
///
/// # Arguments
///
/// * `samples` - The sound.
/// * `peak`    - How loud its loudest sample is to be.
///
/// # Returns
///
/// The sound, scaled.
fn scaled(samples: &[f64], peak: f32) -> Vec<f32> {
    let most = samples.iter().fold(0.0_f64, |m, s| m.max(s.abs()));
    let by = if most > 0.0 {
        f64::from(peak) / most
    } else {
        0.0
    };
    samples.iter().map(|s| (s * by) as f32).collect()
}

/// A noise sample, evenly from minus one to one.
///
/// # Arguments
///
/// * `draws` - Where it is drawn from.
///
/// # Returns
///
/// The sample.
fn noise(draws: &mut Draws) -> f64 {
    draws.next() * 2.0 - 1.0
}

/// How long a bells' shake sounds, in seconds: long enough for the last
/// strike to ring out.
const SHAKE_LENGTH: f64 = 1.1;

/// How long the shake's end is faded over, in seconds, so that what still
/// rings stops without a click.
const SHAKE_FADE: f64 = 0.15;

/// The shake's swings: when each starts, in seconds, and how hard it is.
/// The harness swings forward as a hoof lands and back after it, a little
/// less hard: the two jingles of a sleigh bell's "ching-ching".
const SWINGS: [(f64, f64); 2] = [(0.0, 1.0), (0.13, 0.7)];

/// How long a swing goes on putting energy into the bells, in seconds.
const SWING_PUSH: f64 = 0.03;

/// How quickly the shake's energy dies away once a swing's push is over:
/// the time it takes to fall to about a third, in seconds.
const SHAKE_DECAY: f64 = 0.04;

/// How many strikes a second there are at full energy.
const STRIKES_A_SECOND: f64 = 150.0;

/// The bells' fundamentals, in hertz: six small bells, each a little out
/// of tune with its neighbours.
const BELLS: [f64; 6] = [2_110.0, 2_370.0, 2_640.0, 2_890.0, 3_170.0, 3_490.0];

/// Each bell's partials, as multiples of its fundamental, and how loud
/// each rings beside the fundamental: inharmonic, as a small bell's are,
/// which is what makes it a bell and not a tone.
const PARTIALS: [(f64, f64); 4] =
    [(1.0, 1.0), (1.58, 0.7), (2.17, 0.5), (2.73, 0.35)];

/// How long a bell's fundamental rings, in seconds, to about a third;
/// higher partials die sooner.
const BELL_RING: f64 = 0.25;

/// The click of a pellet striking a bell: how loud beside the bell's
/// ring, and how quickly it dies away, in seconds.
const CLICK_LEVEL: f64 = 0.25;
const CLICK_DECAY: f64 = 0.0008;

/// A salt for the bells' draws.
const BELLS_SALT: u64 = 0xB311_5000;

/// One partial of one bell, ringing: a sine whose amplitude a strike
/// raises and which dies away.
#[derive(Debug, Clone, Copy)]
struct Mode {
    /// How far round its sine it is, from nought to one.
    phase: f64,
    /// How far round it goes each sample.
    step: f64,
    /// How loud it is now.
    amplitude: f64,
    /// What its amplitude is multiplied by each sample.
    decay: f64,
    /// How loud a strike makes it, beside the strike's own strength.
    weight: f64,
}

/// One shake of the sleigh bells.
///
/// # Arguments
///
/// * `rate`    - The sample rate, in hertz.
/// * `variant` - Which of the [`JINGLES`] variants.
///
/// # Returns
///
/// The shake, its loudest sample [`BELLS_PEAK`].
pub fn bells(rate: f64, variant: usize) -> Vec<f32> {
    let mut draws = Draws::new(BELLS_SALT ^ variant as u64);
    // Each bell's partials, BELLS.len() runs of PARTIALS.len().
    let mut modes: Vec<Mode> = BELLS
        .iter()
        .flat_map(|&fundamental| {
            PARTIALS.iter().map(move |&(ratio, weight)| {
                let ring = BELL_RING / ratio.powf(0.7);
                Mode {
                    phase: 0.0,
                    step: fundamental * ratio / rate,
                    amplitude: 0.0,
                    decay: (-1.0 / (ring * rate)).exp(),
                    weight,
                }
            })
        })
        .collect();
    let length = (SHAKE_LENGTH * rate) as usize;
    let decay = (-1.0 / (SHAKE_DECAY * rate)).exp();
    let click_decay = (-1.0 / (CLICK_DECAY * rate)).exp();
    let mut energy = 0.0_f64;
    let mut click = 0.0_f64;
    let mut out = Vec::with_capacity(length);
    for n in 0..length {
        let t = n as f64 / rate;
        let pushed = SWINGS
            .iter()
            .filter(|&&(at, _)| (at..at + SWING_PUSH).contains(&t))
            .map(|&(_, hard)| hard)
            .fold(0.0, f64::max);
        energy = (energy * decay).max(pushed);
        if draws.next() < STRIKES_A_SECOND * energy / rate {
            // A pellet strikes one bell, as hard as the energy left, give
            // or take, and the bell rings in all its partials.
            let bell = (draws.next() * BELLS.len() as f64) as usize;
            let bell = bell.min(BELLS.len() - 1);
            let hard = energy * (0.5 + draws.next());
            for mode in &mut modes[bell * PARTIALS.len()..][..PARTIALS.len()] {
                mode.amplitude += hard * mode.weight;
            }
            click += hard * CLICK_LEVEL;
        }
        let mut y = noise(&mut draws) * click;
        click *= click_decay;
        for mode in &mut modes {
            y += mode.amplitude * (mode.phase * std::f64::consts::TAU).sin();
            mode.phase = (mode.phase + mode.step).fract();
            mode.amplitude *= mode.decay;
        }
        let left = SHAKE_LENGTH - t;
        out.push(y * (left / SHAKE_FADE).min(1.0));
    }
    scaled(&out, BELLS_PEAK)
}

/// The formants of each "o", in hertz, and each one's bandwidth: where
/// it starts, near the vowel in "boat" as Hillenbrand and others (1995)
/// measured it for men, but rounder and further back, as a hearty "ho" is
/// said; and where it ends, rounder still, toward the "oo" English glides
/// "oh" into, the mouth nearly closed and the lips rounded, which lowers
/// the first two formants. The higher formants are at Klatt's defaults, the sixth
/// so that the voice has its highest harmonics too. The bandwidths
/// are narrow, so that the formants, which make it an "o", stand out.
const FORMANTS_FROM: [(f64, f64); 6] = [
    (520.0, 60.0),
    (860.0, 70.0),
    (2_450.0, 100.0),
    (3_300.0, 150.0),
    (3_750.0, 200.0),
    (4_900.0, 1_000.0),
];
const FORMANTS_TO: [(f64, f64); 6] = [
    (320.0, 60.0),
    (680.0, 70.0),
    (2_250.0, 100.0),
    (3_300.0, 150.0),
    (3_750.0, 200.0),
    (4_900.0, 1_000.0),
];

/// Each "ho": how long its "h" is, how long its vowel, and the pitch it
/// falls from and to, in seconds and hertz; and the silence after it. Deep,
/// as Santa's voice is, and the last the longest and falling furthest, as
/// a hearty laugh ends.
const HOS: [(f64, f64, f64, f64, f64); 3] = [
    (0.07, 0.32, 96.0, 84.0, 0.10),
    (0.07, 0.32, 94.0, 81.0, 0.10),
    (0.08, 0.60, 92.0, 66.0, 0.05),
];

/// Where in its vowel each "ho" leaves its "o" for its "oo", and where it
/// reaches it, as shares of the vowel: a short "o", and a long "oo" held
/// to the end.
const GLIDE_FROM: f64 = 0.3;
const GLIDE_TO: f64 = 0.6;

/// Where in each pitch period the glottis is fully open, and how long it
/// takes to close after, as shares of the period: Rosenberg's pulse.
/// The closing is quick: the sharper the glottis shuts, the more of the
/// voice's higher harmonics there are, and the less muffled it sounds.
const OPENING: f64 = 0.45;
const CLOSING: f64 = 0.025;

/// How far the voice is brightened, by taking this share of each sample
/// before from each: a first-order boost of the higher frequencies, the
/// pre-emphasis speech synthesizers commonly give their output.
const BRIGHTEN: f64 = 0.96;

/// How much breath noise the vowel has beside its voicing, as a share of
/// the "h"'s: a little, so that it is a warm voice, not a buzz.
const BREATHINESS: f64 = 0.06;

/// How long the voicing takes to start and to stop, in seconds.
const VOICE_ATTACK: f64 = 0.03;
const VOICE_RELEASE: f64 = 0.10;

/// A salt for the voice's draws.
const VOICE_SALT: u64 = 0x5A27_A000;

/// The glottal flow, by Rosenberg's pulse, at a point in a pitch period.
///
/// # Arguments
///
/// * `phase` - Where in the period, from nought to one.
///
/// # Returns
///
/// The flow, from nought, closed, to one, fully open.
fn glottal_flow(phase: f64) -> f64 {
    use std::f64::consts::PI;
    if phase < OPENING {
        0.5 * (1.0 - (PI * phase / OPENING).cos())
    } else if phase < OPENING + CLOSING {
        (PI / 2.0 * (phase - OPENING) / CLOSING).cos()
    } else {
        0.0
    }
}

/// Santa's "Ho ho ho!".
///
/// # Arguments
///
/// * `rate` - The sample rate, in hertz.
///
/// # Returns
///
/// The laugh, its loudest sample [`LAUGH_PEAK`].
pub fn laugh(rate: f64) -> Vec<f32> {
    let mut draws = Draws::new(VOICE_SALT);
    let mut tract: Vec<Resonator> = FORMANTS_FROM
        .iter()
        .map(|&(frequency, bandwidth)| {
            Resonator::new(rate, frequency, bandwidth)
        })
        .collect();
    let mut out = Vec::new();
    let mut phase = 0.0_f64;
    let mut flow_before = 0.0_f64;
    let mut said_before = 0.0_f64;
    for &(h, vowel, from, to, after) in &HOS {
        let whole = h + vowel;
        let samples = ((whole + after) * rate) as usize;
        for n in 0..samples {
            let t = n as f64 / rate;
            // The breath: rising through the "h", then a little under the
            // voice, and gone with it.
            let breath = if t < h {
                t / h
            } else if t < whole {
                // Fading into the voice as it starts, with no gap between
                // the "h" and the "o".
                (1.0 - (t - h) / VOICE_ATTACK).max(BREATHINESS)
            } else {
                0.0
            };
            // The voice: starting at the vowel, its pitch falling, and
            // dying away at its end.
            let voicing = if t < h {
                0.0
            } else {
                let into = t - h;
                let left = whole - t;
                (into / VOICE_ATTACK).min(1.0)
                    * (left / VOICE_RELEASE).clamp(0.0, 1.0)
            };
            let along = ((t - h) / vowel).clamp(0.0, 1.0);
            let pitch = from + (to - from) * along;
            // The vowel's glide, from "o" to "oo", smoothly.
            let glide = ((along - GLIDE_FROM) / (GLIDE_TO - GLIDE_FROM))
                .clamp(0.0, 1.0);
            let glide = glide * glide * (3.0 - 2.0 * glide);
            for (r, (&(f0, b0), &(f1, b1))) in
                tract.iter_mut().zip(FORMANTS_FROM.iter().zip(&FORMANTS_TO))
            {
                r.tune(rate, f0 + (f1 - f0) * glide, b0 + (b1 - b0) * glide);
            }
            phase = (phase + pitch / rate).fract();
            let flow = glottal_flow(phase);
            // The flow's change is what the lips radiate.
            let source = (flow - flow_before) * voicing * 20.0
                + noise(&mut draws) * breath * 0.3;
            flow_before = flow;
            let said = tract.iter_mut().fold(source, |x, r| r.step(x));
            // Brightened: the cascade leaves the voice darker than a
            // voice heard in a room, and so muffled.
            out.push(said - BRIGHTEN * said_before);
            said_before = said;
        }
    }
    scaled(&out, LAUGH_PEAK)
}

/// How long a thump sounds, in seconds.
const THUMP_LENGTH: f64 = 0.7;

/// The thump's pitch: where it settles, how far above that it starts, and
/// how quickly it falls, in hertz and seconds.
const THUMP_LOW: f64 = 42.0;
const THUMP_DROP: f64 = 70.0;
const THUMP_FALL: f64 = 0.04;

/// How quickly the thump dies away, and how long it takes to start, in
/// seconds: started at once, a sine clicks.
const THUMP_DECAY: f64 = 0.16;
const THUMP_ATTACK: f64 = 0.003;

/// The burst of noise at the thump's start: how quickly it dies away, in
/// seconds, how loud it is beside the sine, and below what frequency, in
/// hertz, it is kept.
const THUD_DECAY: f64 = 0.025;
const THUD_LEVEL: f64 = 0.6;
const THUD_BELOW: f64 = 350.0;

/// A salt for the thump's draws.
const THUMP_SALT: u64 = 0x7409_0000;

/// A crash's thump.
///
/// # Arguments
///
/// * `rate` - The sample rate, in hertz.
///
/// # Returns
///
/// The thump, its loudest sample [`THUMP_PEAK`].
pub fn thump(rate: f64) -> Vec<f32> {
    let mut draws = Draws::new(THUMP_SALT);
    let length = (THUMP_LENGTH * rate) as usize;
    // A one-pole low-pass for the noise.
    let keep = (-std::f64::consts::TAU * THUD_BELOW / rate).exp();
    let mut low = 0.0_f64;
    let mut phase = 0.0_f64;
    let mut out = Vec::with_capacity(length);
    for n in 0..length {
        let t = n as f64 / rate;
        let pitch = THUMP_LOW + THUMP_DROP * (-t / THUMP_FALL).exp();
        phase += pitch / rate;
        let swell = (t / THUMP_ATTACK).min(1.0) * (-t / THUMP_DECAY).exp();
        low = keep * low + (1.0 - keep) * noise(&mut draws);
        let thud = low * THUD_LEVEL * 4.0 * (-t / THUD_DECAY).exp();
        out.push((phase * std::f64::consts::TAU).sin() * swell + thud);
    }
    scaled(&out, THUMP_PEAK)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The rate the tests make sounds at.
    pub(crate) const RATE: f64 = 48_000.0;

    /// How strong a sound is at one frequency: Goertzel's algorithm, one
    /// bin of a Fourier transform.
    ///
    /// # Arguments
    ///
    /// * `samples`   - The sound.
    /// * `frequency` - The frequency, in hertz.
    ///
    /// # Returns
    ///
    /// Its magnitude there.
    fn strength(samples: &[f32], frequency: f64) -> f64 {
        let w = std::f64::consts::TAU * frequency / RATE;
        let k = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0, 0.0);
        for &x in samples {
            let s = f64::from(x) + k * s1 - s2;
            s2 = s1;
            s1 = s;
        }
        (s1 * s1 + s2 * s2 - k * s1 * s2).sqrt()
    }

    /// A sound's loudness over windows of ten milliseconds.
    ///
    /// # Arguments
    ///
    /// * `samples` - The sound.
    ///
    /// # Returns
    ///
    /// Each window's root mean square.
    fn loudness(samples: &[f32]) -> Vec<f64> {
        samples
            .chunks((RATE / 100.0) as usize)
            .map(|w| {
                (w.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>()
                    / w.len() as f64)
                    .sqrt()
            })
            .collect()
    }

    /// Each sound is finite, as loud at its loudest as it is meant to be,
    /// and silent, or nearly, by its end, so that it does not stop with a
    /// click.
    #[test]
    fn every_sound_peaks_and_dies_away() {
        let mut sounds: Vec<(Vec<f32>, f32)> =
            (0..JINGLES).map(|v| (bells(RATE, v), BELLS_PEAK)).collect();
        sounds.push((laugh(RATE), LAUGH_PEAK));
        sounds.push((thump(RATE), THUMP_PEAK));
        for (sound, peak) in sounds {
            assert!(sound.iter().all(|s| s.is_finite()));
            let most = sound.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!((most - peak).abs() < 1e-4, "{most} not {peak}");
            let end = loudness(&sound);
            let last = *end.last().unwrap();
            assert!(last < f64::from(peak) * 0.03, "ends at {last}");
        }
    }

    /// The bells ring high: far more of them in their partials than in
    /// the low hundreds of hertz; and the variants differ.
    #[test]
    fn bells_ring_high() {
        let shake = bells(RATE, 0);
        let high: f64 = BELLS
            .iter()
            .flat_map(|&f| PARTIALS.iter().map(move |&(r, _)| f * r))
            .map(|f| strength(&shake, f))
            .sum();
        let low = strength(&shake, 200.0) + strength(&shake, 400.0);
        assert!(high > 20.0 * low, "{high} against {low}");
        for v in 1..JINGLES {
            assert_ne!(bells(RATE, v), shake, "variant {v}");
        }
    }

    /// A shake rings: half a second after it starts, long after its
    /// strikes have stopped, the bells are still to be heard, where a
    /// strike that rang for a few milliseconds would be a hiss.
    #[test]
    fn bells_ring_on() {
        for v in 0..JINGLES {
            let level = loudness(&bells(RATE, v));
            let loudest = level.iter().cloned().fold(0.0, f64::max);
            assert!(level[50] > loudest * 0.08, "variant {v}: {level:?}");
        }
    }

    /// The laugh is three bursts, "ho", "ho", "ho", the last the longest,
    /// each voiced at a man's low pitch.
    #[test]
    fn the_laugh_is_three_hos() {
        let ho = laugh(RATE);
        let level = loudness(&ho);
        let loudest = level.iter().cloned().fold(0.0, f64::max);
        // The "ho"s: runs of windows that sound, split only where at least
        // fifty milliseconds are silent, so that a noisy "h" rising and
        // a voice dying away are each part of their "ho". Each run's
        // length, in windows, from its first sounding window to its last.
        let sounding: Vec<bool> =
            level.iter().map(|&l| l > loudest * 0.03).collect();
        let mut runs: Vec<usize> = Vec::new();
        let mut start: Option<usize> = None;
        let mut last = 0;
        for (n, &on) in sounding.iter().enumerate() {
            if !on {
                continue;
            }
            match start {
                Some(s) if n - last >= 6 => {
                    runs.push(last - s + 1);
                    start = Some(n);
                }
                None => start = Some(n),
                Some(_) => {}
            }
            last = n;
        }
        if let Some(s) = start {
            runs.push(last - s + 1);
        }
        assert_eq!(runs.len(), 3, "{runs:?}");
        assert!(runs[2] > runs[0] && runs[2] > runs[1], "{runs:?}");

        // The pitch in the first vowel's middle, by where it best matches
        // itself one period on.
        let (h, vowel, ..) = HOS[0];
        let middle = ((h + vowel / 2.0) * RATE) as usize;
        let piece = &ho[middle - 2000..middle + 2000];
        let lag = (RATE / 160.0) as usize..(RATE / 55.0) as usize;
        let best = lag
            .max_by(|&a, &b| {
                let at = |l: usize| -> f64 {
                    piece[..piece.len() - l]
                        .iter()
                        .zip(&piece[l..])
                        .map(|(&x, &y)| f64::from(x) * f64::from(y))
                        .sum()
                };
                at(a).total_cmp(&at(b))
            })
            .unwrap();
        let pitch = RATE / best as f64;
        assert!((80.0..100.0).contains(&pitch), "pitch {pitch}");
    }

    /// A sound's energy in a band, in decibels below a reference: the sum
    /// of its strength squared every ten hertz across the band.
    ///
    /// # Arguments
    ///
    /// * `samples` - The sound.
    /// * `from`    - The band's bottom, in hertz.
    /// * `to`      - Its top, in hertz.
    ///
    /// # Returns
    ///
    /// The energy.
    fn band(samples: &[f32], from: f64, to: f64) -> f64 {
        let mut f = from;
        let mut sum = 0.0;
        while f < to {
            sum += strength(samples, f).powi(2);
            f += 10.0;
        }
        sum
    }

    /// The laugh is an "o", bright enough not to be muffled: its first two
    /// formants' bands the loudest, the band between them and the third
    /// well below, and the band from 2 to 4.5 kHz, where a voice's
    /// clearness is, no more than 30 dB below the loudest.
    #[test]
    fn the_laugh_is_a_clear_o() {
        let ho = laugh(RATE);
        let db = |from, to| 10.0 * band(&ho, from, to).log10();
        let f1 = db(300.0, 650.0);
        let f2 = db(650.0, 1_100.0);
        let between = db(1_100.0, 2_000.0);
        let clear = db(2_000.0, 4_500.0);
        let loudest = f1.max(f2);
        assert!(f1 > loudest - 6.0 && f2 > loudest - 6.0, "{f1} {f2}");
        assert!(between < loudest - 12.0, "{between} against {loudest}");
        assert!(clear > loudest - 30.0, "{clear} against {loudest}");
    }

    /// The thump is low: far more of it below a hundred hertz than in the
    /// bells' range.
    #[test]
    fn the_thump_is_low() {
        let thud = thump(RATE);
        let low = strength(&thud, 45.0) + strength(&thud, 60.0);
        let high = strength(&thud, 2_500.0) + strength(&thud, 5_000.0);
        assert!(low > 50.0 * high, "{low} against {high}");
    }
}
