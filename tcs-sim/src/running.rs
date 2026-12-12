//! Whether a simulated device is to go on running, and the waits it takes.
//!
//! A device's thread waits as long as its simulator file says, up to ten
//! seconds, and a Stop has to end it sooner. So it waits on being stopped,
//! for as long as it means to wait, rather than sleeping a little at a time
//! and looking in between: the thread that stops it pokes it, as another
//! thread pokes a node of tcspecial.

use tcsos::sync::atomic::{AtomicBool, Ordering};
use tcsos::thread;
use tcsos::time::{Duration, Instant};
use tcsos::wait::{wait, Ready, Source, Wakeup, Watch};

/// The shortest wait the system's wait on sources takes: it counts whole
/// milliseconds.
const SHORTEST: Duration = Duration::from_millis(1);

/// Whether a simulated device is to go on running, and what wakes its
/// thread: shared by the thread and whatever stops it or has news for it.
#[derive(Debug)]
pub struct Running {
    /// Cleared to stop it, and never set again: a device started again has
    /// another of these.
    on: AtomicBool,
    /// Poked once `on` is cleared, or when there is something for the
    /// thread to look at.
    woken: Wakeup,
}

impl Running {
    /// Makes one for a device about to run.
    ///
    /// # Returns
    ///
    /// It, running.
    ///
    /// # Errors
    ///
    /// What the system said where there is nothing to be woken through, such
    /// as running out of descriptors.
    pub fn new() -> std::io::Result<Running> {
        Ok(Running {
            on: AtomicBool::new(true),
            woken: Wakeup::new()?,
        })
    }

    /// Says whether the device is to go on.
    ///
    /// # Returns
    ///
    /// False once it has been stopped.
    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }

    /// Stops the device, and ends whatever wait of this its thread is in.
    pub fn stop(&self) {
        self.on.store(false, Ordering::SeqCst);
        self.woken.poke();
    }

    /// Has the device's thread look again at what it goes by, which has
    /// changed: a setting of its panel, or the physical model.
    pub fn look_again(&self) {
        self.woken.poke();
    }

    /// Waits a time out, giving up at once if the device is stopped.
    ///
    /// # Arguments
    ///
    /// * `how_long` - How long to wait.
    ///
    /// # Returns
    ///
    /// Whether it is still running, so a caller can abandon the rest of
    /// what it was doing.
    pub fn wait(&self, how_long: Duration) -> bool {
        let until = Instant::now() + how_long;
        while self.is_on() {
            if Instant::now() >= until {
                return true;
            }
            self.wait_on(Source::NONE, Some(until));
        }
        false
    }

    /// Waits until there is something to read, a moment has come, or the
    /// device is stopped or has something to look at.
    ///
    /// It may also end early for none of these, and the caller, which looks
    /// at them all when it does, waits again.
    ///
    /// # Arguments
    ///
    /// * `from`  - What is to be read.
    /// * `until` - The moment; `None` for as long as it takes.
    pub fn wait_on(&self, from: Source, until: Option<Instant>) {
        // Looked at first, since the poke that came with a stop may have
        // been taken by a wait before this one.
        if !self.is_on() {
            return;
        }
        let left = until.map(|at| at.saturating_duration_since(Instant::now()));
        if let Some(left) = left.filter(|left| *left < SHORTEST) {
            // Slept, so that a packet is not up to a millisecond early or
            // late; whatever else happens can wait as long.
            thread::sleep(left);
            return;
        }
        let mut set = [
            Watch::new(self.woken.source(), Ready::READ),
            Watch::new(from, Ready::READ),
        ];
        // It fails only where a signal cuts it short, which is a wait that
        // ended early.
        let _ = wait(&mut set, left);
        self.woken.drain();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsos::sync::{mpsc, Arc};

    /// An hour's wait ends when the device is stopped, whichever wait it is,
    /// and one taken after that does not begin.
    #[test]
    fn a_stop_ends_a_wait_however_long() {
        let hour = Duration::from_secs(3600);
        let waits: [fn(&Running, Duration); 2] = [
            |running, hour| assert!(!running.wait(hour)),
            |running, hour| {
                running.wait_on(Source::NONE, Some(Instant::now() + hour))
            },
        ];
        for waits in waits {
            let running = Arc::new(Running::new().expect("a wakeup"));
            let (ended, end) = mpsc::channel();
            let waiting = running.clone();
            thread::spawn(move || {
                waits(&waiting, hour);
                waits(&waiting, hour);
                let _ = ended.send(());
            });
            running.stop();
            end.recv_timeout(crate::device::MOST)
                .expect("the stop ended the waits");
        }
    }

    /// A wait nothing stops is as long as was asked, and says it is still
    /// running.
    #[test]
    fn a_wait_is_as_long_as_asked() {
        let running = Running::new().expect("a wakeup");
        let asked = Duration::from_micros(3500);
        let started = Instant::now();
        assert!(running.wait(asked));
        assert!(started.elapsed() >= asked);
    }
}
