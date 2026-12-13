//! PTP hardware clocks, `/dev/ptpN`: a clock a network interface or a
//! timing card keeps, which the Precision Time Protocol steers.
//!
//! What a node does with one -- how a reading is said on the wire -- is the
//! node's. This is the kernel's part alone: the ioctls of
//! `linux/ptp_clock.h` that read the clock together with the system's
//! clock, so that the one's offset from the other can be told. There are
//! three, and a clock's driver gives some of them:
//!
//! 1. `PTP_SYS_OFFSET_PRECISE`, a cross-timestamp the hardware takes of both
//!    clocks at one instant;
//! 2. `PTP_SYS_OFFSET_EXTENDED`, the clock read between two readings of the
//!    system's, as close about it as the driver can;
//! 3. `PTP_SYS_OFFSET`, the same from further off, which every driver
//!    gives.
//!
//! The first a clock gives is used, as linuxptp's `phc2sys` chooses. Linux
//! alone.

use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;

use crate::linux::ioctl::{ioc, IOC_READ, IOC_WRITE};

/// `PTP_MAX_SAMPLES`: the most samples one request may ask for.
const MAX_SAMPLES: usize = 25;

/// How many samples a reading asks for: the narrowest is used, so a few
/// make a delay between the reads of the two clocks less likely to count.
const SAMPLES: usize = 5;

/// `struct ptp_clock_time`: a time, as the PTP ioctls give one.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct ClockTime {
    /// Seconds.
    sec: i64,
    /// Nanoseconds within the second.
    nsec: u32,
    /// Reserved.
    reserved: u32,
}

/// `struct ptp_sys_offset_precise`: the clock and the system's, at one
/// instant.
#[repr(C)]
#[derive(Debug, Default)]
struct OffsetPrecise {
    /// The PTP clock.
    device: ClockTime,
    /// The system's realtime clock.
    sys_realtime: ClockTime,
    /// The system's raw monotonic clock.
    sys_monoraw: ClockTime,
    /// Reserved.
    rsv: [u32; 4],
}

/// `struct ptp_sys_offset_extended`: samples of the clock, each between two
/// readings of a system clock.
#[repr(C)]
#[derive(Debug)]
struct OffsetExtended {
    /// How many samples are asked for.
    n_samples: u32,
    /// Which system clock: `CLOCK_REALTIME`, nought.
    clockid: libc::clockid_t,
    /// Reserved.
    rsv: [u32; 2],
    /// Each sample: the system's clock, the PTP clock, the system's again.
    ts: [[ClockTime; 3]; MAX_SAMPLES],
}

/// `struct ptp_sys_offset`: the system's clock and the PTP clock read in
/// turn, the system's first and last.
#[repr(C)]
#[derive(Debug)]
struct OffsetBasic {
    /// How many samples are asked for.
    n_samples: u32,
    /// Reserved.
    rsv: [u32; 3],
    /// The system's clock, then each sample's PTP clock and system clock.
    ts: [ClockTime; 2 * MAX_SAMPLES + 1],
}

// The kernel's layouts, which a request number carries the size of.
const _: () = assert!(std::mem::size_of::<OffsetPrecise>() == 64);
const _: () = assert!(std::mem::size_of::<OffsetExtended>() == 1216);
const _: () = assert!(std::mem::size_of::<OffsetBasic>() == 832);

/// `PTP_SYS_OFFSET`.
const PTP_SYS_OFFSET: libc::c_ulong =
    ioc(IOC_WRITE, b'=', 5, std::mem::size_of::<OffsetBasic>());
/// `PTP_SYS_OFFSET_PRECISE`.
const PTP_SYS_OFFSET_PRECISE: libc::c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'=',
    8,
    std::mem::size_of::<OffsetPrecise>(),
);
/// `PTP_SYS_OFFSET_EXTENDED`.
const PTP_SYS_OFFSET_EXTENDED: libc::c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'=',
    9,
    std::mem::size_of::<OffsetExtended>(),
);

/// How a clock is read together with the system's: the first of these its
/// driver gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// `PTP_SYS_OFFSET_PRECISE`: both clocks at one instant.
    Precise,
    /// `PTP_SYS_OFFSET_EXTENDED`: the clock between two close readings of
    /// the system's.
    Extended,
    /// `PTP_SYS_OFFSET`: the clock between two readings of the system's.
    Basic,
}

impl Measure {
    /// How a log says it.
    ///
    /// # Returns
    ///
    /// Its description.
    pub fn described(self) -> &'static str {
        match self {
            Measure::Precise => {
                "a precise cross-timestamp (PTP_SYS_OFFSET_PRECISE)"
            }
            Measure::Extended => {
                "the clock read between close readings of the system's \
                 (PTP_SYS_OFFSET_EXTENDED)"
            }
            Measure::Basic => {
                "the clock read between readings of the system's \
                 (PTP_SYS_OFFSET)"
            }
        }
    }
}

/// One reading of a clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// The clock's time, in nanoseconds since its epoch, as the clock says
    /// it: TAI for a clock PTP steers, which is ahead of the system's UTC.
    pub time: i64,
    /// The clock's time less the system's realtime clock's at the same
    /// moment, in nanoseconds.
    pub offset: i64,
}

/// A PTP hardware clock, open for reading.
#[derive(Debug)]
pub struct Clock {
    /// The clock's device.
    file: File,
    /// How it is read with the system's clock.
    measure: Measure,
}

impl Clock {
    /// Opens a clock and finds how it can be read with the system's clock.
    ///
    /// # Arguments
    ///
    /// * `path` - Its device: `/dev/ptpN`.
    ///
    /// # Returns
    ///
    /// The clock.
    ///
    /// # Errors
    ///
    /// What the system said where it cannot be opened, or is not a PTP
    /// clock, or can be read in none of the three ways.
    pub fn open(path: &str) -> std::io::Result<Clock> {
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_CLOEXEC)
            .open(path)?;
        for measure in [Measure::Precise, Measure::Extended, Measure::Basic] {
            let clock = Clock { file, measure };
            match clock.read() {
                Ok(_) => return Ok(clock),
                // The driver does not give this one: the next is tried.
                Err(e) if e.raw_os_error() == Some(libc::EOPNOTSUPP) => {
                    file = clock.file;
                }
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::from_raw_os_error(libc::EOPNOTSUPP))
    }

    /// How it is read with the system's clock.
    ///
    /// # Returns
    ///
    /// The way found as it was opened.
    pub fn measure(&self) -> Measure {
        self.measure
    }

    /// A second handle on the same clock.
    ///
    /// # Returns
    ///
    /// It.
    ///
    /// # Errors
    ///
    /// What the system said.
    pub fn try_clone(&self) -> std::io::Result<Clock> {
        Ok(Clock {
            file: self.file.try_clone()?,
            measure: self.measure,
        })
    }

    /// Reads the clock with the system's.
    ///
    /// # Returns
    ///
    /// Its time and its offset from the system's realtime clock.
    ///
    /// # Errors
    ///
    /// What the system said; `EOPNOTSUPP` where the driver does not give
    /// this clock's way of reading, and `ERANGE` for a time past what
    /// nanoseconds in 64 bits hold, in the year 2262.
    pub fn read(&self) -> std::io::Result<Reading> {
        match self.measure {
            Measure::Precise => {
                let mut asked = OffsetPrecise::default();
                self.ask(PTP_SYS_OFFSET_PRECISE, &mut asked)?;
                let time = nanoseconds(asked.device)?;
                Ok(Reading {
                    time,
                    offset: time - nanoseconds(asked.sys_realtime)?,
                })
            }
            Measure::Extended => {
                let mut asked = OffsetExtended {
                    n_samples: SAMPLES as u32,
                    clockid: libc::CLOCK_REALTIME,
                    rsv: [0; 2],
                    ts: [[ClockTime::default(); 3]; MAX_SAMPLES],
                };
                self.ask(PTP_SYS_OFFSET_EXTENDED, &mut asked)?;
                let mut samples = [[0i64; 3]; SAMPLES];
                for (sample, times) in samples.iter_mut().zip(&asked.ts) {
                    for (ns, time) in sample.iter_mut().zip(times) {
                        *ns = nanoseconds(*time)?;
                    }
                }
                Ok(narrowest(&samples))
            }
            Measure::Basic => {
                let mut asked = OffsetBasic {
                    n_samples: SAMPLES as u32,
                    rsv: [0; 3],
                    ts: [ClockTime::default(); 2 * MAX_SAMPLES + 1],
                };
                self.ask(PTP_SYS_OFFSET, &mut asked)?;
                let mut samples = [[0i64; 3]; SAMPLES];
                for (i, sample) in samples.iter_mut().enumerate() {
                    for (j, ns) in sample.iter_mut().enumerate() {
                        *ns = nanoseconds(asked.ts[2 * i + j])?;
                    }
                }
                Ok(narrowest(&samples))
            }
        }
    }

    /// Makes one of the offset requests.
    ///
    /// # Arguments
    ///
    /// * `request` - The request number.
    /// * `asked`   - What it carries, of the size the number says.
    ///
    /// # Errors
    ///
    /// What the system said.
    fn ask<T>(
        &self,
        request: libc::c_ulong,
        asked: &mut T,
    ) -> std::io::Result<()> {
        // SAFETY: each request is made with the structure whose size its
        // number carries, laid out as the kernel's, which lives across the
        // call; the descriptor is open.
        if unsafe {
            libc::ioctl(self.file.as_raw_fd(), request, asked as *mut T)
        } < 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

impl AsRawFd for Clock {
    /// The clock's descriptor.
    ///
    /// # Returns
    ///
    /// It.
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.file.as_raw_fd()
    }
}

/// A time in nanoseconds.
///
/// # Arguments
///
/// * `time` - The time, as an ioctl gave it.
///
/// # Returns
///
/// Its nanoseconds.
///
/// # Errors
///
/// `ERANGE` for one past what 64 bits hold.
fn nanoseconds(time: ClockTime) -> std::io::Result<i64> {
    time.sec
        .checked_mul(1_000_000_000)
        .and_then(|ns| ns.checked_add(i64::from(time.nsec)))
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::ERANGE))
}

/// The reading the narrowest sample gives: the one whose two readings of
/// the system's clock are closest, the PTP clock being taken to have been
/// read halfway between them, as `phc2sys` takes it.
///
/// # Arguments
///
/// * `samples` - Each: the system's clock, the PTP clock, the system's
///               again, in nanoseconds.
///
/// # Returns
///
/// The narrowest sample's PTP clock, and its offset from the system's.
fn narrowest(samples: &[[i64; 3]]) -> Reading {
    let mut best = samples[0];
    for sample in samples {
        if sample[2] - sample[0] < best[2] - best[0] {
            best = *sample;
        }
    }
    let [before, time, after] = best;
    Reading {
        time,
        offset: time - (before + (after - before) / 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request numbers are the kernel's, as its headers give them.
    #[test]
    fn the_request_numbers_are_the_kernels() {
        assert_eq!(PTP_SYS_OFFSET, 0x4340_3d05);
        assert_eq!(PTP_SYS_OFFSET_PRECISE, 0xc040_3d08);
        assert_eq!(PTP_SYS_OFFSET_EXTENDED, 0xc4c0_3d09);
    }

    /// The narrowest sample is used, the clock taken to be read halfway
    /// between the system's readings.
    #[test]
    fn the_narrowest_sample_gives_the_offset() {
        let reading = narrowest(&[
            [1_000, 1_600, 1_400],
            [2_000, 2_550, 2_100],
            [3_000, 3_900, 3_500],
        ]);
        assert_eq!(
            reading,
            Reading {
                time: 2_550,
                offset: 500
            }
        );
    }

    /// A time is in nanoseconds, and one past 2262 is refused.
    #[test]
    fn a_time_is_in_nanoseconds_and_too_late_is_refused() {
        let time = ClockTime {
            sec: 2,
            nsec: 5,
            reserved: 0,
        };
        assert_eq!(nanoseconds(time).expect("in range"), 2_000_000_005);
        let late = ClockTime {
            sec: i64::MAX / 2,
            nsec: 0,
            reserved: 0,
        };
        assert_eq!(
            nanoseconds(late).map_err(|e| e.raw_os_error()),
            Err(Some(libc::ERANGE))
        );
    }

    /// What is not a PTP clock is refused as it is opened: a device that
    /// knows none of the requests.
    #[test]
    fn a_device_that_is_not_a_clock_is_refused() {
        assert!(Clock::open("/dev/null").is_err());
    }
}
