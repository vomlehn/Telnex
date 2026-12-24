//! Xmas Lander's sounds in a web page: the clips played by the browser's
//! Web Audio, which mixes them itself.
//!
//! Each clip is copied into the browser once, as an `AudioBuffer`, when
//! the pane opens. A cue then plays its buffer through a stereo panner
//! and a gain of its own into one master gain, which the Sound button
//! turns down to nothing and up again. Web Audio's sources play only
//! once, and so each cue makes a source, a panner and a gain in the
//! browser: unavoidable, as Web Audio is made, and the browser's to free
//! when the sound ends.
//!
//! A browser starts a page's sound suspended until the page is touched,
//! so that no page makes a sound its reader did not ask for: the first
//! press, touch or key on the page resumes it, and cues before then are
//! not played.
//!
//! Everything here is the browser's, used on the page's main thread, which
//! the windows are drawn on; none of it is sent to another thread.

use std::cell::Cell;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{AudioBuffer, AudioContext, AudioContextState, GainNode};

use super::{clips, Cue};

/// The page's events that count as its reader asking for sound.
const UNLOCKING: [&str; 3] = ["pointerdown", "keydown", "touchend"];

/// The page's sound, playing cues.
pub(crate) struct Player {
    /// The page's audio context.
    context: AudioContext,
    /// The gain every sound goes through: one while sound is on, nought
    /// while off.
    master: GainNode,
    /// The clips, in the browser, in [`super::Clip::index`]'s order.
    buffers: Vec<AudioBuffer>,
    /// Whether sound is on.
    on: Cell<bool>,
    /// What resumes the context on the page's first press, touch or key:
    /// kept while the player is, as the page calls it.
    _unlock: Closure<dyn FnMut()>,
}

impl Player {
    /// Makes the page's audio context and puts the clips in it, with sound
    /// on, to start at the page's first press, touch or key.
    ///
    /// # Returns
    ///
    /// The player.
    ///
    /// # Errors
    ///
    /// Where the browser has no Web Audio, or refuses a part of it: the
    /// reason, in words.
    pub(crate) fn start() -> Result<Player, String> {
        let said = |what: &str, e: JsValue| format!("{what}: {e:?}");
        let context = AudioContext::new()
            .map_err(|e| said("this browser gives the page no sound", e))?;
        let rate = context.sample_rate();
        let mut buffers = Vec::new();
        for clip in clips(f64::from(rate)) {
            let buffer = context
                .create_buffer(1, clip.len() as u32, rate)
                .map_err(|e| said("the browser refused a sound", e))?;
            // Copied into an array of the browser's own first: the page's
            // memory is shared between its threads, and the browser
            // refuses a view of shared memory here.
            let copy = js_sys::Float32Array::new_with_length(clip.len() as u32);
            copy.copy_from(&clip);
            buffer
                .copy_to_channel_with_f32_array(&copy, 0)
                .map_err(|e| said("the browser refused a sound", e))?;
            buffers.push(buffer);
        }
        let master = context
            .create_gain()
            .map_err(|e| said("the browser refused a gain", e))?;
        master
            .connect_with_audio_node(&context.destination())
            .map_err(|e| said("the browser refused the speakers", e))?;
        let resumed = context.clone();
        let unlock = Closure::<dyn FnMut()>::new(move || {
            // A promise, which the page needs nothing from: resumed or
            // not, the next cue looks at the context's state.
            let _ = resumed.resume();
        });
        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or("the page has no document to listen to")?;
        for event in UNLOCKING {
            document
                .add_event_listener_with_callback(
                    event,
                    unlock.as_ref().unchecked_ref(),
                )
                .map_err(|e| said("the page would not listen", e))?;
        }
        Ok(Player {
            context,
            master,
            buffers,
            on: Cell::new(true),
            _unlock: unlock,
        })
    }

    /// Plays a cue, if sound is on and the page has been touched.
    ///
    /// # Arguments
    ///
    /// * `cue` - What to play.
    pub(crate) fn play(&self, cue: Cue) {
        if !self.on.get() || self.context.state() != AudioContextState::Running
        {
            return;
        }
        // A sound the browser will not play is left unplayed: it is
        // decoration, and the next may play.
        let _ = self.sounded(&cue);
    }

    /// Plays a cue's clip through a panner and a gain of its own.
    ///
    /// # Arguments
    ///
    /// * `cue` - What to play.
    ///
    /// # Returns
    ///
    /// Nothing.
    ///
    /// # Errors
    ///
    /// Where the browser refuses a part: what it said.
    fn sounded(&self, cue: &Cue) -> Result<(), JsValue> {
        let source = self.context.create_buffer_source()?;
        source.set_buffer(Some(&self.buffers[cue.clip.index()]));
        let panner = self.context.create_stereo_panner()?;
        panner.pan().set_value(cue.pan);
        let gain = self.context.create_gain()?;
        gain.gain().set_value(cue.gain);
        source.connect_with_audio_node(&panner)?;
        panner.connect_with_audio_node(&gain)?;
        gain.connect_with_audio_node(&self.master)?;
        source.start()
    }

    /// Turns sound on or off; off silences what is playing at once.
    ///
    /// # Arguments
    ///
    /// * `on` - Whether sound is on.
    pub(crate) fn set_on(&self, on: bool) {
        self.on.set(on);
        self.master.gain().set_value(if on { 1.0 } else { 0.0 });
    }
}
