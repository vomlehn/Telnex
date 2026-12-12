//! What the system says of a thread that the standard library does not.

/// Everything the standard library's `thread` has, which on Linux is the
/// interface: what is below is what it does not have.
pub use std::thread::*;

/// The calling thread's stack, as glibc has it.
///
/// # Returns
///
/// The lowest address it may use, one past its highest, and its size in
/// bytes; `None` where glibc cannot say. A thread's stack excludes the
/// guard below it. The main thread's lowest is as far down as `ulimit -s`
/// lets it grow.
pub fn stack_bounds() -> Option<(usize, usize, usize)> {
    // SAFETY: an attribute object that is initialised by the call that
    // fills it, read only once that call has said it succeeded, and
    // destroyed once read.
    unsafe {
        let mut attr: libc::pthread_attr_t = std::mem::zeroed();
        if libc::pthread_getattr_np(libc::pthread_self(), &mut attr) != 0 {
            return None;
        }
        let mut addr: *mut libc::c_void = std::ptr::null_mut();
        let mut size: libc::size_t = 0;
        let got = libc::pthread_attr_getstack(&attr, &mut addr, &mut size);
        libc::pthread_attr_destroy(&mut attr);
        (got == 0 && !addr.is_null())
            .then(|| (addr as usize, addr as usize + size, size))
    }
}

/// What starting a thread with a stack of `stack` bytes adds to what the
/// process has locked, where it locks everything it maps
/// ([`crate::memory::lock_all`]): its stack, page-rounded as glibc rounds
/// it, and the guard page glibc maps below it; and the alternative stack
/// the standard library maps in the new thread, for a stack overflow's
/// signal, `max(SIGSTKSZ, AT_MINSIGSTKSZ)` page-rounded, with its own guard
/// page; and what the heap may grow by before that alternative stack is
/// mapped, [`HEAP_GROWTH`]. Each guard is counted though nothing can touch
/// it, as the kernel counts what is mapped of a locked region rather than
/// what is in RAM. To count too much refuses a thread that would have
/// fitted; to count too little lets the standard library's own start-up
/// fail in the new thread, which ends the process, so where in doubt this
/// counts too much.
///
/// # Arguments
///
/// * `stack` - The stack the thread is to be given, in bytes.
///
/// # Returns
///
/// The bytes.
pub fn locked_to_start(stack: usize) -> u64 {
    // SAFETY: sysconf and getauxval take a name and return a number, and
    // change nothing.
    let (page, least) = unsafe {
        (
            libc::sysconf(libc::_SC_PAGESIZE),
            libc::getauxval(libc::AT_MINSIGSTKSZ),
        )
    };
    let page = u64::try_from(page).ok().filter(|&p| p > 0).unwrap_or(4096);
    let round = |bytes: u64| bytes.div_ceil(page).saturating_mul(page);
    let signal_stack = (libc::SIGSTKSZ as u64).max(least);
    round(stack as u64)
        .saturating_add(page)
        .saturating_add(round(signal_stack))
        .saturating_add(page)
        .saturating_add(HEAP_GROWTH + page)
}

/// What one small allocation may grow the heap by: glibc's `M_TOP_PAD`,
/// left at its default, `DEFAULT_TOP_PAD` in its malloc.c, which it adds
/// to what it asks the system for whenever the heap's free top is too
/// small. The standard library's start-up in a new thread allocates
/// before it maps the alternative stack -- glibc's cache for the thread
/// and the set of processors `pthread_getattr_np` reads, as it looks for
/// the thread's guard page -- and where the one arena tcspecial keeps
/// ([`crate::memory::one_arena`]) has too little free at its top, the
/// heap grows by this and a page for the allocation itself, all of it
/// locked, before the alternative stack is mapped.
const HEAP_GROWTH: u64 = 128 * 1024;

/// Whether windows must be made on a thread other than the calling one:
/// never, on Linux, where a program makes its windows where it runs.
///
/// # Returns
///
/// `false`.
pub fn windows_elsewhere() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a thread is counted to lock leaves room for the heap to grow
    /// once, by glibc's top pad and a page, beyond its two stacks and their
    /// guards: without it, the start-up's allocations could take the room
    /// the alternative stack was counted in, and the process would end.
    #[test]
    fn a_thread_start_leaves_room_for_the_heap_to_grow() {
        // SAFETY: sysconf takes a name and returns a number.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
        let stack = 64 * 1024;
        // SAFETY: getauxval takes a name and returns a number.
        let least = unsafe { libc::getauxval(libc::AT_MINSIGSTKSZ) };
        let signal_stack =
            (libc::SIGSTKSZ as u64).max(least).div_ceil(page) * page;
        let stacks = stack + page + signal_stack + page;
        assert_eq!(locked_to_start(stack as usize), stacks + 128 * 1024 + page);
    }
}
