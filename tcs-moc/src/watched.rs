//! A value shared between threads that a thread can sleep on until it
//! changes: what a receiving thread fills and the window reads on its own
//! timer, and a test waits for rather than looking now and then.

use tcsos::sync::{Condvar, LockResult, Mutex, MutexGuard, PoisonError};
#[cfg(test)]
use tcsos::time::{Duration, Instant};

/// A value behind a lock, whose waiters are told each time a hold of it
/// ends.
#[derive(Debug, Default)]
pub struct Watched<T> {
    /// The value.
    value: Mutex<T>,
    /// Told as each hold of it ends.
    changed: Condvar,
}

/// A hold of a [`Watched`] value, which tells its waiters as it ends:
/// whoever held it may have changed it.
pub struct Held<'a, T> {
    /// The lock's own guard; `None` only once given to a wait.
    guard: Option<MutexGuard<'a, T>>,
    /// Whose waiters to tell.
    changed: &'a Condvar,
}

impl<T> Watched<T> {
    /// A value, with nobody waiting on it.
    ///
    /// # Arguments
    ///
    /// * `value` - The value.
    ///
    /// # Returns
    ///
    /// It, watched.
    pub fn new(value: T) -> Watched<T> {
        Watched {
            value: Mutex::new(value),
            changed: Condvar::new(),
        }
    }

    /// Holds the value, as a mutex's lock does.
    ///
    /// # Returns
    ///
    /// The hold; poisoned where a holder panicked, as a mutex's is.
    ///
    /// # Errors
    ///
    /// The hold, poisoned, where a holder panicked.
    pub fn lock(&self) -> LockResult<Held<'_, T>> {
        let held = |guard| Held {
            guard: Some(guard),
            changed: &self.changed,
        };
        self.value
            .lock()
            .map(held)
            .map_err(|e| PoisonError::new(held(e.into_inner())))
    }

    /// Sleeps until `wanted` says the value is as wanted, for `patience` at
    /// most, looking again each time a hold of it ends. Only the tests wait:
    /// the window reads on its own timer.
    ///
    /// # Arguments
    ///
    /// * `patience` - How long at most.
    /// * `wanted`   - Whether the value is as wanted.
    ///
    /// # Returns
    ///
    /// A hold of the value, and whether it was as wanted before the time
    /// ran out.
    #[cfg(test)]
    pub fn until(
        &self,
        patience: Duration,
        mut wanted: impl FnMut(&T) -> bool,
    ) -> (MutexGuard<'_, T>, bool) {
        let deadline = Instant::now() + patience;
        let mut value = self.value.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if wanted(&value) {
                return (value, true);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return (value, false);
            }
            value = self
                .changed
                .wait_timeout(value, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

impl<T> std::ops::Deref for Held<'_, T> {
    type Target = T;

    /// The value held.
    ///
    /// # Returns
    ///
    /// It.
    fn deref(&self) -> &T {
        self.guard.as_ref().expect("held")
    }
}

impl<T> std::ops::DerefMut for Held<'_, T> {
    /// The value held, to change.
    ///
    /// # Returns
    ///
    /// It.
    fn deref_mut(&mut self) -> &mut T {
        self.guard.as_mut().expect("held")
    }
}

impl<T> Drop for Held<'_, T> {
    /// Lets the value go and tells its waiters.
    fn drop(&mut self) {
        drop(self.guard.take());
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsos::sync::Arc;

    /// A waiter wakes when another thread's hold that changed the value
    /// ends, and one that waits for what never comes gives up.
    #[test]
    fn a_waiter_wakes_when_a_hold_ends() {
        let watched = Arc::new(Watched::new(0));
        let changing = Arc::clone(&watched);
        let changer = tcsos::thread::spawn(move || {
            *changing.lock().expect("held") = 7;
        });
        let (value, came) =
            watched.until(Duration::from_secs(5), |value| *value == 7);
        assert!(came && *value == 7);
        drop(value);
        changer.join().expect("it ends");
        let (value, came) = watched.until(Duration::ZERO, |value| *value == 8);
        assert!(!came && *value == 7, "nothing made it 8");
    }
}
