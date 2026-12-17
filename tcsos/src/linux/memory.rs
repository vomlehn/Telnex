//! Locking a process's memory into RAM, what it has, and ending it when
//! memory runs out.

use std::io::Read;

/// What a process has of memory, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Figures {
    /// What it has mapped.
    pub mapped: u64,
    /// What of that is in RAM.
    pub resident: u64,
    /// What of that is locked into RAM.
    pub locked: u64,
    /// The program's own file, mapped: its code, its constants and its
    /// initialised data.
    pub code: u64,
    /// Every other file mapped: the shared libraries, the C library and the
    /// loader among them.
    pub libraries: u64,
    /// The first thread's stack, which the kernel grows as it is used.
    pub main_stack: u64,
    /// What the allocator has handed out of its heap and not had back.
    pub heap_in_use: u64,
    /// What the allocator holds in its heap free, for later allocations: it
    /// stays mapped, and so locked, until handed back.
    pub heap_free: u64,
    /// Blocks so large the allocator mapped each on its own, outside the
    /// heap.
    pub large_blocks: u64,
}

/// Locks everything the process has, and everything it will have, into
/// RAM.
///
/// # Errors
///
/// Why the system refused: commonly, the limit on what the process may
/// lock, which [`lock_limit`] gives.
pub fn lock_all() -> std::io::Result<()> {
    // glibc grows its heap by what is asked and 128 KiB more, its top pad,
    // so that a run of small allocations need not each ask the kernel. A
    // process whose memory is locked has that pad locked too, free, under
    // its limit: about an eighth of a megabyte that a program allocating
    // nothing once it has started never uses. So the heap grows by what is
    // asked alone. Asked before the lock, so that every growth after it is
    // held to it.
    #[cfg(target_env = "gnu")]
    // SAFETY: mallopt sets one of the allocator's parameters, and takes
    // effect at its next growth; nothing else is touched.
    unsafe {
        libc::mallopt(libc::M_TOP_PAD, 0);
    }
    // SAFETY: mlockall takes flags and changes only how the kernel keeps
    // this process's pages.
    if unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// What to change for a lock refused for want of room, in words for the
/// person who starts the program.
pub const RAISE_THE_LIMIT: &str = "Raise the limit -- LimitMEMLOCK=infinity \
     in its systemd unit, ulimit -l unlimited in the shell that starts it";

/// The limit on what this process may lock, in bytes, `u64::MAX` where
/// there is none.
///
/// # Returns
///
/// The soft limit, or `None` where it cannot be read.
pub fn lock_limit() -> Option<u64> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes the limit it is asked for into `limit`.
    if unsafe { libc::getrlimit(libc::RLIMIT_MEMLOCK, &mut limit) } != 0 {
        return None;
    }
    Some(if limit.rlim_cur == libc::RLIM_INFINITY {
        u64::MAX
    } else {
        limit.rlim_cur
    })
}

/// What the process has of memory now, and where it is, without
/// allocating, since it is asked from a loop that must not.
///
/// `/proc/self/status` and `/proc/self/maps` are read into buffers on the
/// stack: the standard library's `File::open` makes the path's C string on
/// the stack too, for a path as short as these. The allocator's figures are
/// glibc's `mallinfo2`, which counts and allocates nothing.
///
/// # Returns
///
/// The figures; a figure that cannot be read is nought.
pub fn figures() -> Figures {
    // No program is started while this is measured: a start maps a stack
    // for the new process until the program runs, and a measurement that
    // caught one would count it. See `crate::linux::process::no_starts`.
    let _no_starts = crate::linux::process::no_starts();
    #[cfg(test)]
    OVERLAPPED.fetch_max(
        crate::linux::process::STARTING
            .load(std::sync::atomic::Ordering::SeqCst),
        std::sync::atomic::Ordering::SeqCst,
    );
    let mut buffer = [0u8; 4096];
    let status = status(&mut buffer);
    let mut figures = Figures {
        mapped: field_of(status, b"VmSize:"),
        resident: field_of(status, b"VmRSS:"),
        locked: field_of(status, b"VmLck:"),
        ..Figures::default()
    };
    mappings(&mut figures);
    // SAFETY: mallinfo2 takes nothing and returns a structure by value; it
    // reads the allocator's own counts under the allocator's lock.
    let heap = unsafe { libc::mallinfo2() };
    figures.heap_in_use = heap.uordblks as u64;
    figures.heap_free = heap.fordblks as u64;
    figures.large_blocks = heap.hblkhd as u64;
    figures
}

/// The most starts of programs a measurement has found under way, for the
/// tests: always nought, since [`figures`] holds starts off.
#[cfg(test)]
static OVERLAPPED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// What this process has locked into RAM now, in bytes, without
/// allocating: `/proc/self/status`'s `VmLck`, the figure the kernel holds
/// against the limit [`lock_limit`] gives.
///
/// # Returns
///
/// The bytes, or `None` where the figure cannot be read.
pub fn locked() -> Option<u64> {
    let mut buffer = [0u8; 4096];
    let status = status(&mut buffer);
    status
        .split(|&byte| byte == b'\n')
        .any(|line| line.starts_with(b"VmLck:"))
        .then(|| field_of(status, b"VmLck:"))
}

/// Reads `/proc/self/status` into a buffer, as much of it as fits.
///
/// # Arguments
///
/// * `buffer` - Where it is read: 4 KiB holds the whole of it.
///
/// # Returns
///
/// What was read; empty where the file cannot be opened.
fn status(buffer: &mut [u8]) -> &[u8] {
    let mut filled = 0;
    if let Ok(mut file) = std::fs::File::open("/proc/self/status") {
        while filled < buffer.len() {
            match file.read(&mut buffer[filled..]) {
                Ok(0) | Err(_) => break,
                Ok(got) => filled += got,
            }
        }
    }
    &buffer[..filled]
}

/// Adds up what `/proc/self/maps` says is mapped of the program's own
/// file, of every other file, and of the first thread's stack, read a
/// buffer at a time.
///
/// # Arguments
///
/// * `figures` - Where the sums go: `code`, `libraries` and `main_stack`.
fn mappings(figures: &mut Figures) {
    use std::os::unix::fs::MetadataExt;

    // The program's file is told from the others by its inode, which every
    // line of the maps gives: its path may be any length, or deleted.
    let program = std::fs::metadata("/proc/self/exe").map_or(0, |m| m.ino());
    let Ok(mut file) = std::fs::File::open("/proc/self/maps") else {
        return;
    };
    let mut buffer = [0u8; 4096];
    let mut kept = 0;
    loop {
        // A read that fails ends the mappings as the end of the file does.
        let got = file.read(&mut buffer[kept..]).unwrap_or_default();
        let filled = kept + got;
        let mut start = 0;
        while let Some(end) =
            buffer[start..filled].iter().position(|&b| b == b'\n')
        {
            mapping(&buffer[start..start + end], program, figures);
            start += end + 1;
        }
        // A line longer than the buffer, which only a path of thousands of
        // bytes makes, is counted from what of it fits.
        if start == 0 && filled == buffer.len() {
            mapping(&buffer[..filled], program, figures);
            start = filled;
        }
        buffer.copy_within(start..filled, 0);
        kept = filled - start;
        if got == 0 {
            if kept > 0 {
                mapping(&buffer[..kept], program, figures);
            }
            return;
        }
    }
}

/// Adds one line of `/proc/self/maps` to the sum it belongs to.
///
/// # Arguments
///
/// * `line`    - The line: `start-end perms offset device inode path`.
/// * `program` - The inode of the program's own file.
/// * `figures` - Where the sums go.
fn mapping(line: &[u8], program: u64, figures: &mut Figures) {
    let mut fields =
        line.split(|&b| b == b' ').filter(|field| !field.is_empty());
    let Some(range) = fields.next() else {
        return;
    };
    let mut ends = range.split(|&b| b == b'-').map(hex);
    let (Some(start), Some(end)) = (ends.next(), ends.next()) else {
        return;
    };
    let size = end.saturating_sub(start);
    let inode = fields.nth(3).map_or(0, decimal);
    let path = fields.next().unwrap_or(b"");
    if path == b"[stack]" {
        figures.main_stack += size;
    } else if inode != 0 && path.first() == Some(&b'/') {
        if inode == program {
            figures.code += size;
        } else {
            figures.libraries += size;
        }
    }
}

/// A number written in hexadecimal.
///
/// # Arguments
///
/// * `digits` - Its digits.
///
/// # Returns
///
/// The number; what is not a hexadecimal digit counts as nought.
fn hex(digits: &[u8]) -> u64 {
    digits.iter().fold(0u64, |sum, &d| {
        let value = (d as char).to_digit(16).unwrap_or(0);
        sum.wrapping_mul(16).wrapping_add(u64::from(value))
    })
}

/// A number written in decimal.
///
/// # Arguments
///
/// * `digits` - Its digits.
///
/// # Returns
///
/// The number; what is not a digit counts as nought.
fn decimal(digits: &[u8]) -> u64 {
    digits.iter().fold(0u64, |sum, &d| {
        let value = (d as char).to_digit(10).unwrap_or(0);
        sum.saturating_mul(10).saturating_add(u64::from(value))
    })
}

/// One of `/proc/self/status`'s sizes, in bytes.
///
/// # Arguments
///
/// * `status` - The file's text.
/// * `label`  - The field's label, its colon included: `VmSize:`.
///
/// # Returns
///
/// The size, which the file gives in KiB; nought where there is none.
fn field_of(status: &[u8], label: &[u8]) -> u64 {
    for line in status.split(|&byte| byte == b'\n') {
        if let Some(rest) = line.strip_prefix(label) {
            let kib = rest
                .iter()
                .skip_while(|byte| byte.is_ascii_whitespace())
                .take_while(|byte| byte.is_ascii_digit())
                .fold(0u64, |sum, digit| {
                    sum.saturating_mul(10)
                        .saturating_add(u64::from(digit - b'0'))
                });
            return kib.saturating_mul(1024);
        }
    }
    0
}

/// Writes a message to the error output and ends the process at once,
/// without allocating and without running what an orderly exit would,
/// which might allocate: for when memory has run out.
///
/// # Arguments
///
/// * `said`   - The message.
/// * `status` - What the process exits with.
pub fn say_and_end(said: &[u8], status: i32) -> ! {
    // SAFETY: writes bytes from the caller's buffer to the error output, and
    // ends the process.
    unsafe {
        libc::write(libc::STDERR_FILENO, said.as_ptr().cast(), said.len());
        libc::_exit(status);
    }
}

/// Has the allocator keep one arena for every thread, rather than one for
/// each, which is memory locking would count against its limit. To be
/// called while the process has one thread.
///
/// # Returns
///
/// Whether the allocator took the setting.
pub fn one_arena() -> bool {
    // SAFETY: mallopt takes two integers and changes only malloc's own
    // settings; called while the process has one thread.
    unsafe { libc::mallopt(libc::M_ARENA_MAX, 1) == 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A measurement never catches a program being started: a start maps a
    /// stack for the new process until the program runs, and a measurement
    /// made meanwhile counted it, so that tcs-memory found ping 36 KiB over
    /// its baseline now and then. Programs are started on one thread while
    /// the other measures.
    #[test]
    fn a_measurement_waits_for_a_start_of_a_program() {
        use std::sync::atomic::Ordering;

        let starter = std::thread::spawn(|| {
            for _ in 0..200 {
                let ended = crate::linux::child::run(c"/usr/bin/true", c"x")
                    .expect("true starts");
                assert_eq!(ended, 0);
            }
        });
        // As many measurements as the starts take about as long to make,
        // and then the starts are waited for.
        for _ in 0..2_000 {
            let _ = figures();
        }
        starter.join().expect("the starts");
        assert_eq!(
            OVERLAPPED.load(Ordering::SeqCst),
            0,
            "a measurement was made while a program was being started"
        );
    }

    /// Each line of the maps goes to the sum it belongs to: the program's
    /// file by its inode, whatever its path says, every other file to the
    /// libraries, the first stack to its own, and the rest to none.
    #[test]
    fn each_mapping_is_summed_where_it_belongs() {
        let mut f = Figures::default();
        for line in [
            &b"5600-5800 r-xp 00000000 08:02 77 /opt/tcs/bin/tcspecial"[..],
            b"5800-5900 r--p 00002000 08:02 77 /tmp/x (deleted)",
            b"7f00-7f40 r-xp 00000000 08:02 12 /usr/lib/libc.so.6",
            b"7ffd0-7fff0 rw-p 00000000 00:00 0  [stack]",
            b"6000-6400 rw-p 00000000 00:00 0  [heap]",
            b"7e00-7e10 rw-p 00000000 00:00 0",
            b"ffff-1000 ---p 00000000 00:00 0",
        ] {
            mapping(line, 77, &mut f);
        }
        assert_eq!(f.code, 0x300);
        assert_eq!(f.libraries, 0x40);
        assert_eq!(f.main_stack, 0x20);
    }

    /// The process's figures are read from its status, the mapped at least
    /// as large as the resident, and a field the status lacks is nought.
    #[test]
    fn the_process_memory_is_read() {
        let memory = figures();
        assert!(memory.mapped > 0, "{memory:?}");
        assert!(memory.resident > 0, "{memory:?}");
        assert!(memory.mapped >= memory.resident, "{memory:?}");
        // The test program is a file of its own, the C library another,
        // and the main thread has a stack; all of it within what is mapped.
        assert!(memory.code > 0, "{memory:?}");
        assert!(memory.libraries > 0, "{memory:?}");
        assert!(memory.main_stack > 0, "{memory:?}");
        assert!(memory.heap_in_use > 0, "{memory:?}");
        assert!(
            memory.code + memory.libraries + memory.main_stack <= memory.mapped,
            "{memory:?}"
        );
        assert!(lock_limit().is_some_and(|limit| limit > 0));
        assert_eq!(field_of(b"VmSize:\t  1234 kB\n", b"VmSize:"), 1234 * 1024);
        assert_eq!(field_of(b"VmRSS:\t5 kB\n", b"VmSize:"), 0);
    }
}
