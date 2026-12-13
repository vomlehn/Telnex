//! The vehicle's status: what is wrong with what tcspecial runs beside its
//! nodes, as QUERY_STATUS answers it.
//!
//! Each thing the status answers for is an [`ErrorNumber`], nought where
//! nothing is wrong with it. The numbers are stated here, once, for the
//! vehicle and every ground station -- in Rust, and through tcsmoc-c and
//! tcsmoc-python in C, C++ and Python -- and in `xtce/link.xtce`, where a
//! test in [`crate::link`] holds the two to each other, so that a number
//! means the same at both ends.
//!
//! A beacon says, in its status flag, whether anything here is wrong, so a
//! station that only listens knows to ask: see [`crate::beacon::Beacon`].
//! Something wrong here is not a reason to stop: the vehicle runs on, and
//! says so.
//!
//! [`ErrorNumber`]: crate::status::ErrorNumber

use std::ffi::CStr;
use std::fmt;

/// What the vehicle found of one thing its status answers for.
///
/// The numbers go on the link, and are never reused for another meaning:
/// one that is no longer used is left out rather than given to a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ErrorNumber {
    /// Nothing is wrong with it.
    #[default]
    NoError,
    /// The program is not where it is looked for.
    NotFound,
    /// It is there, and this process may not run it.
    NotExecutable,
    /// It is there and runnable, and could not be started.
    NotStarted,
    /// What runs it has stopped.
    Stopped,
    /// Its thread could not be started: the system would not make it, most
    /// often for want of memory it may lock. The vehicle runs without it.
    NoThread,
}

impl ErrorNumber {
    /// Every error number, in the order of their numbers.
    pub const ALL: [ErrorNumber; 6] = [
        ErrorNumber::NoError,
        ErrorNumber::NotFound,
        ErrorNumber::NotExecutable,
        ErrorNumber::NotStarted,
        ErrorNumber::Stopped,
        ErrorNumber::NoThread,
    ];

    /// Gives the number that goes on the link.
    ///
    /// # Returns
    ///
    /// The number.
    pub fn to_u16(self) -> u16 {
        match self {
            ErrorNumber::NoError => 0,
            ErrorNumber::NotFound => 1,
            ErrorNumber::NotExecutable => 2,
            ErrorNumber::NotStarted => 3,
            ErrorNumber::Stopped => 4,
            ErrorNumber::NoThread => 5,
        }
    }

    /// Reads a number from the link: [`ErrorNumber::to_u16`] the other way.
    ///
    /// # Arguments
    ///
    /// * `value` - The number.
    ///
    /// # Returns
    ///
    /// The error number, or `None` for a number none has: one from a newer
    /// vehicle than the station reading it.
    pub fn from_u16(value: u16) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|number| number.to_u16() == value)
    }

    /// Says whether it is an error at all.
    ///
    /// # Returns
    ///
    /// `false` for [`ErrorNumber::NoError`], `true` for every other.
    pub fn is_error(self) -> bool {
        self != ErrorNumber::NoError
    }

    /// Names it as `xtce/link.xtce` labels it, which is how Yamcs shows it,
    /// nul-terminated for C: tcsmoc-c hands it over as it is.
    ///
    /// # Returns
    ///
    /// The name.
    pub fn c_name(self) -> &'static CStr {
        match self {
            ErrorNumber::NoError => c"NoError",
            ErrorNumber::NotFound => c"NotFound",
            ErrorNumber::NotExecutable => c"NotExecutable",
            ErrorNumber::NotStarted => c"NotStarted",
            ErrorNumber::Stopped => c"Stopped",
            ErrorNumber::NoThread => c"NoThread",
        }
    }

    /// Says what it means, in an operator's words, nul-terminated for C.
    ///
    /// # Returns
    ///
    /// The words.
    pub fn c_meaning(self) -> &'static CStr {
        match self {
            ErrorNumber::NoError => c"nothing is wrong",
            ErrorNumber::NotFound => c"the program is not there",
            ErrorNumber::NotExecutable => {
                c"the program is there, and may not be run"
            }
            ErrorNumber::NotStarted => {
                c"the program is there, and could not be started"
            }
            ErrorNumber::Stopped => c"what runs the program has stopped",
            ErrorNumber::NoThread => {
                c"its thread could not be started, and the vehicle runs \
                  without it"
            }
        }
    }

    /// [`ErrorNumber::c_name`], as text.
    ///
    /// # Returns
    ///
    /// The name.
    pub fn name(self) -> &'static str {
        // Written above in ASCII.
        self.c_name().to_str().unwrap_or_default()
    }

    /// [`ErrorNumber::c_meaning`], as text.
    ///
    /// # Returns
    ///
    /// The words.
    pub fn meaning(self) -> &'static str {
        // Written above in ASCII.
        self.c_meaning().to_str().unwrap_or_default()
    }
}

impl fmt::Display for ErrorNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.to_u16(), self.name(), self.meaning())
    }
}

/// What QUERY_STATUS answers: each thing the vehicle's status answers for,
/// as an error number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VehicleStatus {
    /// segsend, the program each filled telemetry log segment is handed to:
    /// whether it is there, runnable, and running. tcspecial looks for it
    /// at every start, whether or not the configuration keeps a log, and
    /// runs without it where it is wrong, leaving each filled segment in
    /// the log directory for the next start that has it. See
    /// "Where the logs' segments go" in `docs/tcspecial.rst`.
    pub segsend: ErrorNumber,
    /// The thread that takes SIGINT and SIGTERM: [`ErrorNumber::NoThread`]
    /// where it could not be started, when the two are left to end the
    /// process at once, as a signal nobody takes does, rather than stop it
    /// in order.
    pub signals: ErrorNumber,
    /// The nodes' threads: [`ErrorNumber::NoThread`] while any node's could
    /// not be started. Each such node is left disabled, and QUERY_NODE says
    /// which; enabling one tries its thread again.
    pub nodes: ErrorNumber,
}

impl VehicleStatus {
    /// Says whether anything it answers for is wrong: what a beacon's
    /// status flag says.
    ///
    /// # Returns
    ///
    /// `true` where any error number is not [`ErrorNumber::NoError`].
    pub fn any_error(&self) -> bool {
        self.segsend.is_error()
            || self.signals.is_error()
            || self.nodes.is_error()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each number reads back as itself, and no two share one.
    #[test]
    fn each_number_reads_back_as_itself() {
        for number in ErrorNumber::ALL {
            assert_eq!(ErrorNumber::from_u16(number.to_u16()), Some(number));
        }
        assert_eq!(ErrorNumber::from_u16(6), None);
    }

    /// The status asks to be read where, and only where, something in it
    /// is wrong.
    #[test]
    fn the_status_is_an_error_where_anything_in_it_is() {
        assert!(!VehicleStatus::default().any_error());
        let missing = VehicleStatus {
            segsend: ErrorNumber::NotFound,
            ..VehicleStatus::default()
        };
        assert!(missing.any_error());
        for threadless in [
            VehicleStatus {
                signals: ErrorNumber::NoThread,
                ..VehicleStatus::default()
            },
            VehicleStatus {
                nodes: ErrorNumber::NoThread,
                ..VehicleStatus::default()
            },
        ] {
            assert!(threadless.any_error(), "{threadless:?}");
        }
    }
}
