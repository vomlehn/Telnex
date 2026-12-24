//! Xmas Lander's sounds on the desktop: the clips mixed into the default
//! sound output, through cpal (on Linux, ALSA's libasound).
//!
//! The pane's timer, on the window's thread, sends each cue through a
//! bounded channel; the output's own thread, which cpal calls for each
//! buffer of samples, takes the cues, starts each in one of a fixed set of
//! voices, and mixes the voices playing. Everything the output's thread
//! uses is made before the output starts: the clips, the voices and the
//! channel's slots, so that nothing is allocated while sound plays, and
//! nothing there waits on the window's thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

use super::{clips, Cue};

/// How many sounds may play at once: the bells' shakes overlapping, with
/// a laugh or a thump over them. A cue beyond them takes the voice that
/// has played longest.
const VOICES: usize = 8;

/// How many cues may wait for the output's thread: more than a frame's
/// worth ever makes. One past them is dropped, unheard, rather than wait.
const WAITING: usize = 16;

/// The desktop's sound output, playing cues: kept by the pane's timer, on
/// the window's thread, which is the only one that uses it. Its stream is
/// not to be sent to another thread: cpal's streams are not, on every
/// platform.
pub(crate) struct Player {
    /// The output's stream, which plays while it is kept.
    _stream: cpal::Stream,
    /// Where cues are sent to the output's thread.
    cues: SyncSender<Cue>,
    /// Whether sound is on: shared with the output's thread, which goes
    /// silent at once when it is turned off.
    on: Arc<AtomicBool>,
}

impl Player {
    /// Opens the default sound output and starts it playing, silent until
    /// a cue comes, with sound on.
    ///
    /// # Returns
    ///
    /// The player.
    ///
    /// # Errors
    ///
    /// Where there is no sound output, or it cannot be opened, or it
    /// takes samples in a form this does not make: the reason, in words.
    pub(crate) fn start() -> Result<Player, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or("no sound output device was found")?;
        let supported = device.default_output_config().map_err(|e| {
            format!("the sound output has no usable setting: {e}")
        })?;
        let config = supported.config();
        let (sender, receiver) = mpsc::sync_channel(WAITING);
        let on = Arc::new(AtomicBool::new(true));
        let mixer = Mixer {
            clips: clips(f64::from(config.sample_rate)),
            voices: [None; VOICES],
            cues: receiver,
            on: Arc::clone(&on),
        };
        let stream = match supported.sample_format() {
            SampleFormat::F32 => open::<f32>(&device, &config, mixer),
            SampleFormat::I16 => open::<i16>(&device, &config, mixer),
            SampleFormat::U16 => open::<u16>(&device, &config, mixer),
            SampleFormat::I32 => open::<i32>(&device, &config, mixer),
            other => Err(format!(
                "the sound output takes {other} samples, which tcs-sim \
                 does not make; it makes f32, i16, u16 and i32"
            )),
        }?;
        stream
            .play()
            .map_err(|e| format!("the sound output would not start: {e}"))?;
        Ok(Player {
            _stream: stream,
            cues: sender,
            on,
        })
    }

    /// Plays a cue, if sound is on.
    ///
    /// # Arguments
    ///
    /// * `cue` - What to play.
    pub(crate) fn play(&self, cue: Cue) {
        if self.on.load(Ordering::Relaxed) {
            // Full only if the output's thread has stopped taking cues; a
            // sound dropped then is better than the window waiting.
            let _ = self.cues.try_send(cue);
        }
    }

    /// Turns sound on or off; off silences what is playing at once.
    ///
    /// # Arguments
    ///
    /// * `on` - Whether sound is on.
    pub(crate) fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }
}

/// Builds the output's stream for its samples' form.
///
/// # Arguments
///
/// * `device` - The output.
/// * `config` - Its setting.
/// * `mixer`  - What fills its buffers.
///
/// # Returns
///
/// The stream, not yet playing.
///
/// # Errors
///
/// Where the stream cannot be made: the reason, in words.
fn open<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut mixer: Mixer,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels);
    device
        .build_output_stream(
            *config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                mixer.fill(out, channels);
            },
            // An underrun or a lost device: said, and sound goes on as it
            // can, since it is decoration.
            |e| eprintln!("tcs-sim: sound: {e}"),
            None,
        )
        .map_err(|e| format!("the sound output could not be opened: {e}"))
}

/// How loud a cue is in the left and the right speaker: an equal-power
/// pan, as Web Audio's stereo panner is, so that a sound moving across is
/// as loud in the middle as at the sides.
///
/// # Arguments
///
/// * `cue` - The cue.
///
/// # Returns
///
/// The left speaker's gain and the right's.
fn speakers(cue: &Cue) -> (f32, f32) {
    let angle = (f64::from(cue.pan.clamp(-1.0, 1.0)) + 1.0)
        * std::f64::consts::FRAC_PI_4;
    let gain = f64::from(cue.gain);
    ((gain * angle.cos()) as f32, (gain * angle.sin()) as f32)
}

/// One sound playing.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Voice {
    /// Its clip's index among the clips.
    clip: usize,
    /// How far through it, in samples.
    at: usize,
    /// How loud it is in the left speaker.
    left: f32,
    /// And in the right.
    right: f32,
}

/// What fills the output's buffers, on the output's thread.
struct Mixer {
    /// The clips, made at the output's rate.
    clips: Vec<Vec<f32>>,
    /// The voices, each playing a clip or free.
    voices: [Option<Voice>; VOICES],
    /// The cues the window's thread sends.
    cues: Receiver<Cue>,
    /// Whether sound is on.
    on: Arc<AtomicBool>,
}

impl Mixer {
    /// Starts a cue in a free voice, or in the one that has played
    /// longest where none is free.
    ///
    /// # Arguments
    ///
    /// * `cue` - The cue.
    fn start(&mut self, cue: &Cue) {
        let (left, right) = speakers(cue);
        let voice = Voice {
            clip: cue.clip.index(),
            at: 0,
            left,
            right,
        };
        let slot = match self.voices.iter().position(Option::is_none) {
            Some(free) => free,
            None => self
                .voices
                .iter()
                .enumerate()
                .max_by_key(|(_, v)| v.map_or(0, |v| v.at))
                .map_or(0, |(n, _)| n),
        };
        self.voices[slot] = Some(voice);
    }

    /// The next sample for each speaker, every voice added, each moved on
    /// one sample and freed at its clip's end.
    ///
    /// # Returns
    ///
    /// The left speaker's sample and the right's, each held to minus one
    /// to one.
    fn next(&mut self) -> (f32, f32) {
        let (mut l, mut r) = (0.0_f32, 0.0_f32);
        for slot in &mut self.voices {
            let Some(voice) = slot else { continue };
            let clip = &self.clips[voice.clip];
            match clip.get(voice.at) {
                Some(&s) => {
                    l += s * voice.left;
                    r += s * voice.right;
                    voice.at += 1;
                }
                None => *slot = None,
            }
        }
        (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0))
    }

    /// Fills a buffer of the output's: takes the cues waiting, then mixes,
    /// frame by frame; silence, every voice stopped, while sound is off.
    ///
    /// # Arguments
    ///
    /// * `out`      - The buffer, its channels interleaved.
    /// * `channels` - How many channels it has: one, the speakers'
    ///                average; two, left and right; more, the rest silent.
    fn fill<T>(&mut self, out: &mut [T], channels: usize)
    where
        T: SizedSample + FromSample<f32>,
    {
        while let Ok(cue) = self.cues.try_recv() {
            self.start(&cue);
        }
        if !self.on.load(Ordering::Relaxed) {
            self.voices = [None; VOICES];
        }
        for frame in out.chunks_mut(channels.max(1)) {
            let (l, r) = self.next();
            for (c, sample) in frame.iter_mut().enumerate() {
                let value = match (channels, c) {
                    (1, _) => (l + r) * 0.5,
                    (_, 0) => l,
                    (_, 1) => r,
                    _ => 0.0,
                };
                *sample = T::from_sample(value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Clip;

    /// A mixer with two short clips, a ramp up and a steady half, and
    /// sound on; and where its cues are sent.
    ///
    /// # Returns
    ///
    /// The mixer, the sender, and whether sound is on.
    fn mixer() -> (Mixer, SyncSender<Cue>, Arc<AtomicBool>) {
        let (sender, receiver) = mpsc::sync_channel(WAITING);
        let on = Arc::new(AtomicBool::new(true));
        let mut clips = vec![vec![0.0; 4]; Clip::Thump.index() + 1];
        clips[Clip::Laugh.index()] = vec![0.1, 0.2, 0.3];
        clips[Clip::Thump.index()] = vec![0.5; 5];
        let mixer = Mixer {
            clips,
            voices: [None; VOICES],
            cues: receiver,
            on: Arc::clone(&on),
        };
        (mixer, sender, on)
    }

    /// A cue played from the left.
    ///
    /// # Arguments
    ///
    /// * `clip` - Its clip.
    ///
    /// # Returns
    ///
    /// The cue.
    fn left(clip: Clip) -> Cue {
        Cue {
            clip,
            gain: 1.0,
            pan: -1.0,
        }
    }

    /// The pan is equal-power: all in one speaker at either end, the same
    /// in both in the middle, and as loud overall wherever it is.
    #[test]
    fn the_pan_keeps_the_power() {
        let at = |pan| {
            speakers(&Cue {
                clip: Clip::Laugh,
                gain: 1.0,
                pan,
            })
        };
        let (l, r) = at(-1.0);
        assert!((l - 1.0).abs() < 1e-6 && r.abs() < 1e-6);
        let (l, r) = at(1.0);
        assert!(l.abs() < 1e-6 && (r - 1.0).abs() < 1e-6);
        let (l, r) = at(0.0);
        assert!((l - r).abs() < 1e-6);
        for pan in [-0.7, -0.2, 0.3, 0.9] {
            let (l, r) = at(pan);
            assert!((l * l + r * r - 1.0).abs() < 1e-5);
        }
    }

    /// A cue is played into the left channel when panned left, voices add,
    /// and each ends at its clip's end, leaving silence.
    #[test]
    fn cues_are_mixed_and_end() {
        let (mut mixer, sender, _) = mixer();
        sender.send(left(Clip::Laugh)).unwrap();
        sender.send(left(Clip::Thump)).unwrap();
        let mut out = [0.0_f32; 14];
        mixer.fill(&mut out, 2);
        let lefts: Vec<f32> = out.iter().step_by(2).copied().collect();
        let rights: Vec<f32> = out.iter().skip(1).step_by(2).copied().collect();
        let expected = [0.6, 0.7, 0.8, 0.5, 0.5, 0.0, 0.0];
        for (got, want) in lefts.iter().zip(expected) {
            assert!((got - want).abs() < 1e-6, "{lefts:?}");
        }
        assert!(rights.iter().all(|r| r.abs() < 1e-6), "{rights:?}");
        assert!(mixer.voices.iter().all(Option::is_none));
    }

    /// A mono output takes the speakers' average; one of more than two
    /// channels has its others silent.
    #[test]
    fn other_channel_counts() {
        let (mut mixer, sender, _) = mixer();
        sender.send(left(Clip::Thump)).unwrap();
        let mut mono = [0.0_f32; 2];
        mixer.fill(&mut mono, 1);
        assert!((mono[0] - 0.25).abs() < 1e-6, "{mono:?}");
        let mut four = [1.0_f32; 4];
        mixer.fill(&mut four, 4);
        assert_eq!(four[2..], [0.0, 0.0]);
    }

    /// Turned off, the mixer is silent at once and forgets what played.
    #[test]
    fn off_is_silent() {
        let (mut mixer, sender, on) = mixer();
        sender.send(left(Clip::Thump)).unwrap();
        on.store(false, Ordering::Relaxed);
        let mut out = [1.0_f32; 4];
        mixer.fill(&mut out, 2);
        assert_eq!(out, [0.0; 4]);
        assert!(mixer.voices.iter().all(Option::is_none));
    }

    /// With every voice busy, a new cue takes the one that has played
    /// longest; and what is mixed is held within minus one to one.
    #[test]
    fn a_new_cue_takes_the_oldest_voice() {
        let (mut mixer, sender, _) = mixer();
        mixer.clips[Clip::Thump.index()] = vec![0.5; 100];
        sender.send(left(Clip::Thump)).unwrap();
        let mut out = [0.0_f32; 2];
        mixer.fill(&mut out, 2);
        for _ in 1..VOICES {
            sender.send(left(Clip::Thump)).unwrap();
        }
        mixer.fill(&mut out, 2);
        assert!((out[0] - 1.0).abs() < 1e-6, "held to one: {out:?}");
        sender.send(left(Clip::Laugh)).unwrap();
        mixer.fill(&mut out, 2);
        let oldest = mixer.voices.iter().flatten().filter(|v| v.at > 2);
        assert_eq!(oldest.count(), 0, "the first voice was taken");
        assert!(mixer
            .voices
            .iter()
            .flatten()
            .any(|v| v.clip == Clip::Laugh.index()));
    }
}
