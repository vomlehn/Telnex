//! Starting an app, and holding the other end of each of its interfaces.
//!
//! What tcspecial does with an app node, and what a test of an app does: the
//! two want exactly the same thing, which is why it is here rather than in the
//! flight software. A test that started an app its own way would be a test of
//! an arrangement nothing uses.
//!
//! # The other end of each interface
//!
//! Each of the two data interfaces is a socket pair, not a pipe, because each
//! is read *and* written at both ends: the app reads device data and writes
//! gateway data on the one descriptor, so this end writes device data and
//! reads gateway data on its own. The names here are the app's, turned around
//! -- what [`Running::write_device`] writes is what the app reads with
//! `read_device` -- so that both ends of a sentence about an interface use
//! the same words.
//!
//! The error interface is a socket pair too, of which only this end is read.
//!
//! # What it is told on its command line
//!
//! A short, fixed list, built by `tcsprotocol::node::app`: the name of the
//! node it is, and then the argument the configuration states for each stream
//! its kind handles, device before gateway. See [`start`].
//!
//! An interface the app does not support is not opened for it at all: the
//! descriptor is closed in the child between the fork and the exec, so the
//! program starts with nothing there. Not `/dev/null`, which would be a write
//! that silently succeeds and a read that silently ends -- the two outcomes an
//! app node must never have.
//!
//! # Its signals
//!
//! A program is started with no signal blocked. tcspecial blocks SIGINT and
//! SIGTERM in every thread, so that one thread of its own takes them, and a
//! signal mask passes through `fork` and `exec` unchanged: without
//! [`unblocking`], every app inherited the block, and one left behind by a
//! tcspecial that went was a process a plain `kill` could not stop. Every
//! program tcspecial starts is started so, the `process` node's and
//! segsend's too.
//!
//! # Reading does not wait
//!
//! The reading here answers with whatever has arrived and does not wait for
//! more: [`Arrived::Nothing`] is the ordinary answer from a program that has
//! nothing to say. That is what the flight software needs -- a vehicle reads
//! what is ready and goes on with the pass, and one that waited on a program
//! would stop reading its sensors while it waited -- and it is why each end
//! keeps the packet that has half arrived until the rest of it comes.
//!
//! The waiting kind is here as well, for a tool and for a test, which have
//! nothing else to do until the program answers: [`Running::read_gateway`] and
//! its neighbours wait up to [`Running::waits`], and the `_now` forms beside
//! them are what the fabric calls.

use std::io::{self, Read, Write};
use std::path::Path;
use tcsos::interfaces::Stream as UnixStream;
use tcsos::net::Shutdown;
use tcsos::process::{Child, Command, ExitStatus};
use tcsos::time::{Duration, Instant};
use tcsos::wait::{Ready, Source, Waitable, Watch};

use crate::{packet, Interface};

/// How long a waiting read waits before it is a failure, unless something says
/// otherwise.
///
/// Long enough that a program doing real work is not cut off, short enough
/// that a program which has stopped answering is reported while somebody is
/// still watching. It bounds only the waiting reads: what the fabric calls
/// answers at once, with nothing, and waits for nobody.
///
/// A wait that is up part way through a packet is not the end of the
/// interface. What has arrived is kept, and the next read carries on from
/// there -- which is the whole point of each end holding its own part.
pub const WAITS: Duration = Duration::from_secs(5);

/// Which of the two data interfaces an app supports.
///
/// The error interface is not here because every app has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Supports {
    /// Reads device data and writes gateway data, at descriptor 0.
    pub device: bool,
    /// Reads gateway data and writes device data, at descriptor 1.
    pub gateway: bool,
}

impl Supports {
    /// What an `app_device_veh` supports.
    pub const DEVICE: Supports = Supports {
        device: true,
        gateway: false,
    };
    /// What an `app_gateway_veh` supports, and the device-side pair with it.
    ///
    /// An `app_dev` and an `app_all_dev` are run with this interface too: a
    /// device's readings are what it writes, and this is the interface device
    /// data is written on. What tells the three apart is what each does with
    /// it, which is the app's end of the arrangement and not this one's -- see
    /// [`crate::app`].
    pub const GATEWAY: Supports = Supports {
        device: false,
        gateway: true,
    };
    /// And an `app_all_veh`.
    pub const ALL: Supports = Supports {
        device: true,
        gateway: true,
    };
}

/// One end of an interface, and the packet that has half arrived on it.
///
/// Non-blocking underneath, always, because the flight software reads what is
/// ready and goes on with the pass: a vehicle that waited on a program with
/// nothing to say would stop reading its sensors while it waited. Which is
/// what this structure is for -- a socket read when nothing is there answers
/// with nothing, and a socket read in the middle of a packet answers with the
/// part that came, so the part has to be kept until the rest of it arrives.
///
/// A packet in two reads was going to happen anyway: a program that writes a
/// length and then its bytes has written twice, and a reader that threw the
/// first away would lose the datum and then blame the program for not sending
/// one. `tcspecial::node::vehicle::compute::process` keeps a partial line for
/// the same reason.
#[derive(Debug)]
struct End {
    socket: UnixStream,
    /// How long the packet being read is, once its length has arrived.
    want: Option<usize>,
    /// What has arrived of whichever of the two is being read: the length, or
    /// the bytes after it.
    ///
    /// Kept between packets, cleared rather than given away by
    /// [`End::read_now_into`], so that it grows to the longest packet the
    /// program writes and is not made again.
    got: Vec<u8>,
    /// What a packet is framed in before it is written: kept, as `got` is.
    framed: Vec<u8>,
}

/// What came off an interface into a caller's buffer: see
/// [`End::read_now_into`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadInto {
    /// A whole packet of this many bytes, now at the front of the buffer.
    Packet(usize),
    /// A whole packet of this many bytes, more than the buffer holds: taken
    /// off the interface, and not copied, part of a packet not being a
    /// smaller packet.
    TooLong(usize),
    /// Nothing yet.
    Nothing,
    /// The interface has ended.
    Ended,
}

/// How far a read has got: see [`End::fill`].
enum Filled {
    /// A whole packet is in `got`.
    Packet,
    Nothing,
    Ended,
}

/// What came off an interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrived {
    /// A whole packet, which may be of no bytes at all.
    Packet(Vec<u8>),
    /// Nothing yet. The ordinary answer from a program that has nothing to
    /// say, and not a failure.
    Nothing,
    /// The interface has ended: the program has finished with it, or has
    /// stopped.
    Ended,
}

impl End {
    /// Makes this end of an interface, read and written without waiting.
    ///
    /// # Arguments
    ///
    /// * `socket` - This end's half of the interface's socket pair.
    ///
    /// # Returns
    ///
    /// The end, with nothing read or written yet.
    ///
    /// # Errors
    ///
    /// Whatever making the socket non-blocking fails with.
    fn of(socket: UnixStream) -> io::Result<End> {
        socket.set_nonblocking(true)?;
        Ok(End {
            socket,
            want: None,
            got: Vec::new(),
            framed: Vec::new(),
        })
    }

    /// Reads whatever has arrived: a whole packet, nothing yet, or the end.
    ///
    /// Reads at most one packet, so a program that has written three leaves
    /// two for the next two calls. Which is what the fabric wants: one datum
    /// per delivery, and the next one when it comes round again.
    ///
    /// # Returns
    ///
    /// The packet, handed over, or that nothing whole has arrived yet, or
    /// that the interface has ended.
    ///
    /// # Errors
    ///
    /// `UnexpectedEof` if the interface ended part way through a packet, or
    /// whatever reading the socket fails with.
    fn read_now(&mut self) -> io::Result<Arrived> {
        Ok(match self.fill()? {
            // Given away, which is what a caller wanting the packet as a
            // `Vec` asks for: a tool, a test. The fabric reads with
            // `read_now_into` instead, which keeps the buffer.
            Filled::Packet => Arrived::Packet(std::mem::take(&mut self.got)),
            Filled::Nothing => Arrived::Nothing,
            Filled::Ended => Arrived::Ended,
        })
    }

    /// Reads as [`End::read_now`] does, the packet copied to the front of
    /// `out` rather than handed over, so that reading one allocates nothing
    /// once `got` has grown to the longest packet the program writes.
    ///
    /// # Arguments
    ///
    /// * `out` - Where the packet is copied, from its start.
    ///
    /// # Returns
    ///
    /// The packet's length, or its length when it is longer than `out` (it
    /// is then dropped), or that nothing whole has arrived yet, or that the
    /// interface has ended.
    ///
    /// # Errors
    ///
    /// `UnexpectedEof` if the interface ended part way through a packet, or
    /// whatever reading the socket fails with.
    fn read_now_into(&mut self, out: &mut [u8]) -> io::Result<ReadInto> {
        Ok(match self.fill()? {
            Filled::Packet => {
                let len = self.got.len();
                let into = match out.get_mut(..len) {
                    Some(room) => {
                        room.copy_from_slice(&self.got);
                        ReadInto::Packet(len)
                    }
                    None => ReadInto::TooLong(len),
                };
                self.got.clear();
                into
            }
            Filled::Nothing => ReadInto::Nothing,
            Filled::Ended => ReadInto::Ended,
        })
    }

    /// Reads until a whole packet is in `got`, or there is nothing more to
    /// read now, or the interface has ended.
    ///
    /// # Returns
    ///
    /// Which of the three it was. Part of a packet read is kept, with `want`,
    /// for the next call.
    ///
    /// # Errors
    ///
    /// `UnexpectedEof` if the interface ended part way through a packet, or
    /// whatever reading the socket fails with.
    fn fill(&mut self) -> io::Result<Filled> {
        loop {
            let wanted = match self.want {
                None => packet::LENGTH,
                Some(length) => length,
            };

            while self.got.len() < wanted {
                let mut byte = [0u8; 4096];
                let room = (wanted - self.got.len()).min(byte.len());
                match self.socket.read(&mut byte[..room]) {
                    Ok(0) => {
                        // The far end has gone: its stream was shut down, or
                        // every copy of its socket closed. A program that
                        // only closes it is not gone while a program forked
                        // meanwhile holds a copy, until its exec closes it,
                        // so its end can come a round of the fabric later,
                        // as nothing first; nothing here waits for it.
                        //
                        // Part of a packet left behind
                        // is a program that died between writing a length and
                        // writing its bytes, which is not an end: half a datum
                        // is not a datum, and passing it on would pass on
                        // something nobody wrote.
                        return if self.got.is_empty() && self.want.is_none() {
                            Ok(Filled::Ended)
                        } else {
                            Err(io::Error::new(
                                io::ErrorKind::UnexpectedEof,
                                format!(
                                    "the interface ended {} bytes into a \
                                     packet",
                                    self.got.len()
                                ),
                            ))
                        };
                    }
                    Ok(some) => self.got.extend_from_slice(&byte[..some]),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        return Ok(Filled::Nothing)
                    }
                    // What a signal leaves behind: nothing has been lost, so
                    // the read is made again.
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                        continue
                    }
                    Err(e) => return Err(e),
                }
            }

            match self.want {
                // The length has arrived; the bytes after it may be there too,
                // so round again rather than answering with nothing.
                None => {
                    // Read where it lies, and the buffer cleared for the
                    // bytes after it: nothing made.
                    let said: [u8; packet::LENGTH] = self.got[..packet::LENGTH]
                        .try_into()
                        .expect("four bytes of length");
                    self.got.clear();
                    self.want = Some(u32::from_ne_bytes(said) as usize);
                }
                Some(_) => {
                    self.want = None;
                    return Ok(Filled::Packet);
                }
            }
        }
    }

    /// Reads as [`End::read_now`] does, waiting up to `how_long` for a
    /// packet or the end.
    ///
    /// For a tool and for a test, which have nothing else to do until the
    /// program answers.
    ///
    /// # Arguments
    ///
    /// * `how_long` - How long to wait; `None` waits as long as it takes.
    ///
    /// # Returns
    ///
    /// The packet, or that the interface has ended; never
    /// [`Arrived::Nothing`].
    ///
    /// # Errors
    ///
    /// `TimedOut` if nothing arrived in time, and whatever
    /// [`End::read_now`] or waiting fails with.
    fn read_waiting(
        &mut self,
        how_long: Option<Duration>,
    ) -> io::Result<Arrived> {
        let deadline = how_long.map(|how_long| Instant::now() + how_long);
        loop {
            match self.read_now()? {
                Arrived::Nothing => {}
                answer => return Ok(answer),
            }

            let left = match deadline {
                None => None,
                Some(deadline) => {
                    let left =
                        deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "nothing arrived before the wait was up",
                        ));
                    }
                    Some(left)
                }
            };
            self.ready(Ready::READ, left)?;
        }
    }

    /// Writes a whole packet, waiting for room where there is none.
    ///
    /// A packet written in part would be a length with somebody else's bytes
    /// after it, so this does not answer until all of it has gone. The waiting
    /// is for a program that is not reading: its socket fills, and the only
    /// alternatives to waiting are to lose the datum or to hold it in a queue
    /// of our own, which is a queue with no bound.
    ///
    /// # Arguments
    ///
    /// * `data` - The packet's bytes.
    ///
    /// # Errors
    ///
    /// Whatever [`End::write_framed`] fails with.
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        // Framed in the end's own buffer, taken out while it is written and
        // put back after: it grows to the longest packet written, once.
        let mut whole = std::mem::take(&mut self.framed);
        whole.clear();
        let written = self.write_framed(&mut whole, data);
        self.framed = whole;
        written
    }

    /// Frames a packet into `whole` and writes all of it to the socket,
    /// waiting for room where there is none.
    ///
    /// # Arguments
    ///
    /// * `whole` - The buffer the framed packet is built in, empty to start.
    /// * `data`  - The packet's bytes.
    ///
    /// # Errors
    ///
    /// `InvalidInput` if `data` is too long for a packet, `WriteZero` if the
    /// socket takes none of it, or whatever writing or waiting fails with.
    fn write_framed(
        &mut self,
        whole: &mut Vec<u8>,
        data: &[u8],
    ) -> io::Result<()> {
        packet::write(whole, data)?;

        let mut gone = 0;
        while gone < whole.len() {
            match self.socket.write(&whole[gone..]) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "the interface took none of a packet",
                    ))
                }
                Ok(some) => gone += some,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    self.ready(Ready::WRITE, None)?;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Waits until the socket can be read or written, or `how_long` is up.
    ///
    /// `poll` on the one descriptor, because a non-blocking socket with
    /// nothing on it has to be waited for somehow and a sleeping loop would
    /// answer late by however long it slept.
    ///
    /// # Arguments
    ///
    /// * `for_what` - The `poll` events waited for, `POLLIN` or `POLLOUT`.
    /// * `how_long` - How long to wait, rounded up to a millisecond; `None`
    ///                waits as long as it takes.
    ///
    /// # Errors
    ///
    /// Whatever `poll` fails with, other than being interrupted.
    fn ready(
        &self,
        for_what: Ready,
        how_long: Option<Duration>,
    ) -> io::Result<()> {
        // Rounded up to a millisecond, because the wait counts in those: a
        // wait rounded down to nothing would be a loop that spins.
        let how_long =
            how_long.map(|how_long| how_long.max(Duration::from_millis(1)));
        loop {
            // The socket is `self.socket`'s, open for as long as `self` is
            // borrowed.
            let mut asking = [Watch::new(self.socket.source(), for_what)];
            match tcsos::wait::wait(&mut asking, how_long) {
                Ok(_) => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Say that nothing more will be written.
    fn no_more(&self) -> io::Result<()> {
        self.socket.shutdown(Shutdown::Write)
    }
}

/// An app, running, and this end of its interfaces.
#[derive(Debug)]
pub struct Running {
    child: Child,
    /// This end of the device interface, where it has one: device data is
    /// written here and gateway data read from it.
    device: Option<End>,
    /// And of the gateway interface: gateway data written, device data read.
    gateway: Option<End>,
    /// This end of the error interface, which is only read.
    errors: End,
    /// How long a waiting read waits. See [`WAITS`].
    waits: Option<Duration>,
}

/// Starts `executable` as an app supporting `supports`, run with `arguments`.
///
/// The environment it is given is the one this process has. The arguments are a
/// short, fixed list and are the one thing an app is told other than over its
/// interfaces: the name of the node it is, and then what the configuration says
/// about each stream its kind handles -- device before gateway.
/// `tcsprotocol::node::app::AppParams::arguments` is what builds the list,
/// and the order is fixed by the kind rather than by what a file happened to
/// state, so a program reads argument two without counting.
///
/// The name is first because a program may be several nodes at once: three
/// `app_dev` nodes running one program are three processes which otherwise
/// could not say which of them each is, in a complaint or in anything they
/// write.
///
/// The data itself never comes this way. What arrives on an interface is what
/// the node was given, and a command line that carried readings would be a
/// node whose work was outside both the configuration and the program.
///
/// # Arguments
///
/// * `executable` - The program an app node is.
/// * `arguments`  - Its command line, the node's name first.
/// * `supports`   - Which data interfaces its kind has; descriptors for the
///                  others are closed in it.
///
/// # Returns
///
/// The app, running, and this end of its interfaces.
///
/// # Errors
///
/// A sentence naming the program if a socket pair cannot be made, the
/// program cannot be started, or an end cannot be made ready.
pub fn start(
    executable: &Path,
    arguments: &[String],
    supports: Supports,
) -> Result<Running, String> {
    let named = |what: &str, e: io::Error| {
        format!("{}: {what}: {e}", executable.display())
    };

    let device = supports
        .device
        .then(|| {
            tcsos::interfaces::pair()
                .map_err(|e| named("the device interface", e))
        })
        .transpose()?;
    let gateway = supports
        .gateway
        .then(|| {
            tcsos::interfaces::pair()
                .map_err(|e| named("the gateway interface", e))
        })
        .transpose()?;
    let errors = tcsos::interfaces::pair()
        .map_err(|e| named("the error interface", e))?;

    let mut command = Command::new(executable);
    command.args(arguments);
    // Each of the three is this end's own pair's other end, or nothing where
    // the app does not support it: see tcsos::interfaces::hand_over.
    tcsos::interfaces::hand_over(
        &mut command,
        device.as_ref().map(|(_, theirs)| theirs),
        gateway.as_ref().map(|(_, theirs)| theirs),
        &errors.1,
    )
    .map_err(|e| named("the interfaces could not be handed over", e))?;

    let child = tcsos::process::spawn(&mut command).map_err(|e| {
        format!(
            "{} could not be started: {e}. It is the program an app node is",
            executable.display()
        )
    })?;

    let end = |socket: UnixStream, which: &str| {
        End::of(socket)
            .map_err(|e| named(&format!("{which} would not be made ready"), e))
    };
    Ok(Running {
        child,
        device: device
            .map(|(mine, _)| end(mine, "the device interface"))
            .transpose()?,
        gateway: gateway
            .map(|(mine, _)| end(mine, "the gateway interface"))
            .transpose()?,
        errors: end(errors.0, "the error interface")?,
        waits: Some(WAITS),
    })
}

/// Has a program a command starts begin with no signal blocked, whatever
/// the thread that starts it has blocked: see "Its signals" above. For
/// every program tcspecial starts that it starts with a [`Command`].
///
/// # Arguments
///
/// * `command` - The command, not yet spawned.
pub fn unblocking(command: &mut Command) {
    tcsos::interfaces::unblocking(command);
}

impl Running {
    /// What a wait waits on for something to read from the app: its device
    /// interface and its gateway interface, in that order.
    ///
    /// For a parent that sleeps until the app has written, rather than
    /// asking it over and over with the reads that do not wait. One that is
    /// ready may still hold only part of a packet, which a read keeps until
    /// the rest of it arrives.
    ///
    /// # Returns
    ///
    /// Both, valid while this lives; [`Source::NONE`] for an interface the
    /// app was not started with.
    pub fn sources(&self) -> [Source; 2] {
        [&self.device, &self.gateway].map(|end| {
            end.as_ref().map_or(Source::NONE, |end| end.socket.source())
        })
    }

    /// How long a waiting read waits.
    ///
    /// `None` waits as long as it takes, which is what a caller with a timer
    /// of its own wants. Nothing here bounds what the fabric calls: those
    /// answer at once.
    pub fn waits(&mut self, how_long: Option<Duration>) {
        self.waits = how_long;
    }

    /// Write a packet of device data, which the app reads as device data.
    pub fn write_device(&mut self, data: &[u8]) -> Result<(), String> {
        let end = Self::held(&mut self.device, Interface::Device)?;
        end.write_all(data)
            .map_err(|e| said(Interface::Device, "written", e))
    }

    /// Whatever gateway data has arrived from the app, without waiting.
    ///
    /// What the flight software calls: [`Arrived::Nothing`] is a program with
    /// nothing to say, which is the ordinary answer and not a failure.
    pub fn read_gateway_now(&mut self) -> Result<Arrived, String> {
        let end = Self::held(&mut self.device, Interface::Device)?;
        end.read_now()
            .map_err(|e| said(Interface::Device, "read", e))
    }

    /// The same, into `out`, allocating nothing: what the fabric reads with.
    pub fn read_gateway_now_into(
        &mut self,
        out: &mut [u8],
    ) -> Result<ReadInto, String> {
        let end = Self::held(&mut self.device, Interface::Device)?;
        end.read_now_into(out)
            .map_err(|e| said(Interface::Device, "read", e))
    }

    /// And the same, waiting up to [`Running::waits`] for a packet.
    pub fn read_gateway(&mut self) -> Result<Option<Vec<u8>>, String> {
        let waits = self.waits;
        let end = Self::held(&mut self.device, Interface::Device)?;
        waited(end.read_waiting(waits), Interface::Device)
    }

    /// Write a packet of gateway data, which the app reads as gateway data.
    pub fn write_gateway(&mut self, data: &[u8]) -> Result<(), String> {
        let end = Self::held(&mut self.gateway, Interface::Gateway)?;
        end.write_all(data)
            .map_err(|e| said(Interface::Gateway, "written", e))
    }

    /// Whatever device data has arrived from the app, without waiting.
    pub fn read_device_now(&mut self) -> Result<Arrived, String> {
        let end = Self::held(&mut self.gateway, Interface::Gateway)?;
        end.read_now()
            .map_err(|e| said(Interface::Gateway, "read", e))
    }

    /// The same, into `out`, allocating nothing: what the fabric reads with.
    pub fn read_device_now_into(
        &mut self,
        out: &mut [u8],
    ) -> Result<ReadInto, String> {
        let end = Self::held(&mut self.gateway, Interface::Gateway)?;
        end.read_now_into(out)
            .map_err(|e| said(Interface::Gateway, "read", e))
    }

    /// And the same, waiting up to [`Running::waits`] for a packet.
    pub fn read_device(&mut self) -> Result<Option<Vec<u8>>, String> {
        let waits = self.waits;
        let end = Self::held(&mut self.gateway, Interface::Gateway)?;
        waited(end.read_waiting(waits), Interface::Gateway)
    }

    /// Whatever the app has said went wrong, without waiting.
    pub fn read_complaint_now(&mut self) -> Result<Arrived, String> {
        self.errors
            .read_now()
            .map_err(|e| said(Interface::Errors, "read", e))
    }

    /// And the same, waiting up to [`Running::waits`].
    ///
    /// One message per packet, as text: whatever an app writes there is meant
    /// to be read by a person, and a message that is not text is a message
    /// nobody reads -- so bytes that are not UTF-8 are reported as such rather
    /// than passed on.
    pub fn read_complaint(&mut self) -> Result<Option<String>, String> {
        let waits = self.waits;
        let said = waited(self.errors.read_waiting(waits), Interface::Errors)?;
        said.map(words).transpose()
    }

    /// Says that nothing more will be written to the app.
    ///
    /// Which is how an app is told to finish: its interfaces end, its reads
    /// answer with nothing left, and it stops of its own accord. A parent that
    /// killed it instead would be a parent that lost whatever it had not yet
    /// written.
    ///
    /// # Errors
    ///
    /// A sentence saying so if a data interface would not be shut down.
    pub fn no_more(&mut self) -> Result<(), String> {
        for end in [self.device.as_ref(), self.gateway.as_ref()]
            .into_iter()
            .flatten()
        {
            end.no_more().map_err(|e| {
                format!("an app's interface would not be shut down: {e}")
            })?;
        }
        Ok(())
    }

    /// Wait for the app to stop, and say how it stopped.
    pub fn waited_for(&mut self) -> Result<ExitStatus, String> {
        self.child
            .wait()
            .map_err(|e| format!("an app could not be waited for: {e}"))
    }

    /// Whether it has stopped, without waiting for it to.
    pub fn stopped(&mut self) -> Result<Option<ExitStatus>, String> {
        self.child.try_wait().map_err(|e| {
            format!("an app could not be asked whether it has stopped: {e}")
        })
    }

    /// Stop the app, whatever it is doing.
    ///
    /// For a parent that is giving up on it. [`Running::no_more`] is the way
    /// to end one that is working.
    pub fn stop(&mut self) -> Result<ExitStatus, String> {
        let _ = self.child.kill();
        self.waited_for()
    }

    /// Gives this end of an interface, or a sentence about an app that has
    /// not got one.
    ///
    /// Unreachable through the five node types, each of which offers only
    /// what its kind supports -- see `tcspecial::node` -- and here all the
    /// same, because this end of an interface is held in a structure and a
    /// structure cannot refuse at compile time what a type can.
    ///
    /// # Arguments
    ///
    /// * `end`       - This end of the interface, if the app has it.
    /// * `interface` - Which interface it is, for the sentence.
    ///
    /// # Returns
    ///
    /// This end of the interface.
    ///
    /// # Errors
    ///
    /// A sentence saying the app does not support the interface if `end` is
    /// `None`.
    fn held(
        end: &mut Option<End>,
        interface: Interface,
    ) -> Result<&mut End, String> {
        end.as_mut().ok_or_else(|| {
            format!(
                "this app does not support {}, on which {}: it was started \
                 without it, and descriptor {} is not open in it",
                interface.name(),
                interface.carries(),
                interface.fd()
            )
        })
    }
}

/// Turns a packet that was waited for into what the callers before `Arrived`
/// wanted.
///
/// A wait that was up is an error, and says so: a caller that asked to be
/// told within a time and was not has learned something about the program.
///
/// # Arguments
///
/// * `answer`    - What the wait came to.
/// * `interface` - The interface waited on, for the sentence.
///
/// # Returns
///
/// The packet, or `None` where the interface has ended.
///
/// # Errors
///
/// A sentence naming the interface if nothing arrived or the read failed.
fn waited(
    answer: io::Result<Arrived>,
    interface: Interface,
) -> Result<Option<Vec<u8>>, String> {
    match answer {
        Ok(Arrived::Packet(data)) => Ok(Some(data)),
        Ok(Arrived::Ended) => Ok(None),
        Ok(Arrived::Nothing) => Err(format!(
            "{} said nothing before the wait was up",
            interface.name()
        )),
        Err(e) => Err(said(interface, "read", e)),
    }
}

/// Turns a complaint into the text it is meant to be.
///
/// # Arguments
///
/// * `said` - The complaint's bytes.
///
/// # Returns
///
/// The complaint as text.
///
/// # Errors
///
/// A sentence saying so if the bytes are not UTF-8.
fn words(said: Vec<u8>) -> Result<String, String> {
    String::from_utf8(said).map_err(|e| {
        format!(
            "an app wrote a complaint that is not text: {} bytes of it are not",
            e.as_bytes().len()
        )
    })
}

/// What went wrong with an interface, as a sentence.
fn said(interface: Interface, doing: &str, e: io::Error) -> String {
    format!("{} could not be {doing}: {e}", interface.name())
}

#[cfg(test)]
mod tests {
    /// A program started by [`super::unblocking`] begins with no signal
    /// blocked, though the thread that started it had SIGINT and SIGTERM
    /// blocked, as tcspecial's every thread has; one started without it
    /// inherits the block, which is what this is the fix for.
    #[test]
    fn a_program_starts_with_no_signal_blocked() {
        // The program says which signals it has blocked, as the kernel
        // reports them: SigBlk, in hexadecimal. grep, run directly, rather
        // than a shell, which clears its own mask as it starts and so
        // would say nothing blocked either way.
        let blocked = |unblocked: bool| -> String {
            let mut command = tcsos::process::Command::new("grep");
            command.args(["SigBlk", "/proc/self/status"]);
            if unblocked {
                super::unblocking(&mut command);
            }
            let said = tcsos::process::output(&mut command).expect("sh runs");
            String::from_utf8_lossy(&said.stdout).trim().to_string()
        };
        // Blocked in this thread alone, as tcspecial's signal set is; given
        // back as the test ends, so the thread is as it was.
        let (without, with) = tcsos::signals::with_stops_blocked(|| {
            (blocked(false), blocked(true))
        });
        assert_eq!(without, "SigBlk:\t0000000000004002", "inherited");
        assert_eq!(with, "SigBlk:\t0000000000000000");
    }

    use super::*;

    /// This end of an interface, and the other end to write on.
    fn pair() -> (End, UnixStream) {
        let (mine, theirs) = tcsos::interfaces::pair().expect("a socket pair");
        (End::of(mine).expect("an end"), theirs)
    }

    /// Counting the allocations made on one thread, for
    /// [`a_running_interface_allocates_nothing`]: the process's allocator,
    /// counting while the thread asks it to.
    mod counting {
        use std::alloc::{GlobalAlloc, Layout, System};
        use std::cell::Cell;

        thread_local! {
            static COUNTING: Cell<bool> = const { Cell::new(false) };
            static COUNT: Cell<usize> = const { Cell::new(0) };
        }

        pub struct Counting;

        fn note() {
            if COUNTING.try_with(Cell::get).unwrap_or(false) {
                let _ = COUNT.try_with(|count| count.set(count.get() + 1));
            }
        }

        // SAFETY: GlobalAlloc asks that an allocator not unwind and that it
        // give and take back memory as its layouts say. Every method here
        // hands its arguments unchanged to System, which keeps that contract,
        // and before it only counts: `note` touches two const-initialized
        // thread locals through `try_with`, which neither allocates nor
        // panics, even while the thread is being torn down.
        unsafe impl GlobalAlloc for Counting {
            unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
                note();
                System.alloc(layout)
            }
            unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
                note();
                System.alloc_zeroed(layout)
            }
            unsafe fn realloc(
                &self,
                ptr: *mut u8,
                layout: Layout,
                size: usize,
            ) -> *mut u8 {
                note();
                System.realloc(ptr, layout, size)
            }
            unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
                System.dealloc(ptr, layout)
            }
        }

        #[global_allocator]
        static ALLOCATOR: Counting = Counting;

        /// Counts the allocations this thread makes while doing `work`.
        ///
        /// # Arguments
        ///
        /// * `work` - What is done while counting.
        ///
        /// # Returns
        ///
        /// How many allocations and reallocations it made.
        pub fn allocations_in(work: impl FnOnce()) -> usize {
            COUNT.with(|count| count.set(0));
            COUNTING.with(|on| on.set(true));
            work();
            COUNTING.with(|on| on.set(false));
            COUNT.with(Cell::get)
        }
    }

    /// Once its buffers have grown to the packets it carries, an interface
    /// reads a packet into a caller's buffer and writes one without
    /// allocating: what the fabric does with an app node on every pass.
    #[test]
    fn a_running_interface_allocates_nothing() {
        let (mut end, mut theirs) = pair();
        let mut out = [0u8; 64];
        let mut read_back = [0u8; 64];

        let mut round = |end: &mut End, theirs: &mut UnixStream| {
            packet::write(theirs, b"293.15").expect("the program writes");
            assert_eq!(
                end.read_now_into(&mut out).expect("a read"),
                ReadInto::Packet(6)
            );
            end.write_all(b"1").expect("a packet written");
            let mut whole = [0u8; packet::LENGTH + 1];
            std::io::Read::read_exact(theirs, &mut whole)
                .expect("the program reads");
            read_back[..1].copy_from_slice(&whole[packet::LENGTH..]);
        };

        // Settling: the end's buffers grow to these packets, once.
        for _ in 0..3 {
            round(&mut end, &mut theirs);
        }
        let made = counting::allocations_in(|| {
            for _ in 0..20 {
                round(&mut end, &mut theirs);
            }
        });
        assert_eq!(made, 0, "twenty packets each way allocated {made} times");
        assert_eq!(&read_back[..1], b"1");
    }

    /// Nothing on an interface is nothing, and not a failure.
    ///
    /// The ordinary answer from a program with nothing to say, which the
    /// fabric is given when it reads an app before it has written.
    #[test]
    fn an_interface_with_nothing_on_it_says_nothing() {
        let (mut end, _theirs) = pair();
        assert_eq!(end.read_now().expect("nothing yet"), Arrived::Nothing);
        assert_eq!(end.read_now().expect("still nothing"), Arrived::Nothing);
    }

    /// A packet that arrives in pieces is one packet.
    ///
    /// The whole reason an end keeps what has arrived: a program writes a
    /// length and then its bytes, and a reader that threw away what came
    /// first would lose the datum and then blame the program for not sending
    /// one. Nothing is said until all of it is there.
    #[test]
    fn a_packet_that_arrives_in_pieces_is_one_packet() {
        let (mut end, mut theirs) = pair();

        let mut whole = Vec::new();
        packet::write(&mut whole, b"293.15").expect("a packet");
        assert_eq!(whole.len(), packet::LENGTH + 6);

        // Half a length, then the rest of it with one byte of the data, then
        // what is left: nothing until the last of it.
        for piece in [&whole[..2], &whole[2..packet::LENGTH + 1]] {
            theirs.write_all(piece).expect("a piece of it");
            assert_eq!(
                end.read_now().expect("a piece is not a packet"),
                Arrived::Nothing
            );
        }
        theirs
            .write_all(&whole[packet::LENGTH + 1..])
            .expect("the rest");
        assert_eq!(
            end.read_now().expect("the whole of it"),
            Arrived::Packet(b"293.15".to_vec())
        );
        // And one packet at a time: nothing is left over.
        assert_eq!(end.read_now().expect("nothing more"), Arrived::Nothing);
    }

    /// Several packets at once are read one at a time.
    ///
    /// Which is what the fabric wants: one datum per delivery, and the next
    /// one when it comes round again.
    #[test]
    fn packets_are_read_one_at_a_time() {
        let (mut end, mut theirs) = pair();

        let mut whole = Vec::new();
        for data in [b"one".to_vec(), Vec::new(), b"three".to_vec()] {
            packet::write(&mut whole, &data).expect("a packet");
        }
        theirs.write_all(&whole).expect("all three");

        assert_eq!(
            end.read_now().expect("the first"),
            Arrived::Packet(b"one".to_vec())
        );
        // A packet of no bytes is a packet, and does not read as the end.
        assert_eq!(
            end.read_now().expect("the second"),
            Arrived::Packet(Vec::new())
        );
        assert_eq!(
            end.read_now().expect("the third"),
            Arrived::Packet(b"three".to_vec())
        );
        assert_eq!(end.read_now().expect("no more"), Arrived::Nothing);
    }

    /// How many times each test of a far end going runs, while programs
    /// are started beside it: enough that the moment the race needs comes
    /// round many times, which once was a failure in several hundred.
    const ROUNDS: usize = 20_000;

    /// Runs `round` again and again while another thread starts programs as
    /// tcspecial starts an app's, by fork and exec, and returns once it has
    /// run `ROUNDS` times.
    ///
    /// A far end dropped is gone only once every copy of its socket is
    /// closed, and a program forked meanwhile -- by another test, or by
    /// tcspecial starting another app -- holds a copy from its fork to its
    /// exec, where the socket's close-on-exec flag closes it. A test that
    /// dropped its far end and read the near end in that moment saw nothing
    /// yet: rarely, in a run of every test, and never alone. This makes the
    /// moment come round, so that a test that ends a stream by dropping it
    /// fails every time rather than now and then, and one that ends it by
    /// [`end`] is seen to be right.
    ///
    /// # Arguments
    ///
    /// * `round` - One round of the test.
    fn while_programs_start(mut round: impl FnMut()) {
        let stop =
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let starting = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let mut command = tcsos::process::Command::new("true");
                    super::unblocking(&mut command);
                    let _ = tcsos::process::status(&mut command);
                }
            })
        };
        for _ in 0..ROUNDS {
            round();
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        starting.join().expect("the starting thread");
    }

    /// Ends a far end's stream, as a program that has finished with an
    /// interface ends it, and lets it go.
    ///
    /// By `shutdown` and not by the drop alone. Dropping closes this
    /// descriptor of the socket, and the stream ends only when every
    /// descriptor of it is closed -- a program forked meanwhile holds one
    /// until its exec, so a read in that moment sees nothing yet. `shutdown`
    /// ends the stream at the socket, whatever descriptors of it there are,
    /// so the next read sees the end at once: decided by the call, not by
    /// waiting for it to arrive. See [`while_programs_start`].
    ///
    /// # Arguments
    ///
    /// * `theirs` - The far end.
    fn end(theirs: UnixStream) {
        theirs.shutdown(Shutdown::Write).expect("the stream ended");
        drop(theirs);
    }

    /// An interface whose far end has gone has ended, while programs are
    /// being started beside it.
    #[test]
    fn an_interface_whose_far_end_has_gone_has_ended() {
        while_programs_start(|| {
            let (mut near, theirs) = pair();
            end(theirs);
            assert_eq!(near.read_now().expect("the end"), Arrived::Ended);
        });
    }

    /// But one that goes away mid-packet is a failure, not an end, while
    /// programs are being started beside it.
    ///
    /// Half a datum is not a datum: a program killed between writing a length
    /// and writing its bytes has left something nobody wrote, and passing it
    /// on as a short packet would pass that on.
    #[test]
    fn a_far_end_that_goes_mid_packet_is_a_failure() {
        while_programs_start(|| {
            let (mut near, mut theirs) = pair();
            theirs.write_all(&6u32.to_ne_bytes()).expect("a length");
            theirs.write_all(b"293").expect("half the bytes");
            assert_eq!(near.read_now().expect("not yet"), Arrived::Nothing);

            end(theirs);
            let said = near.read_now().expect_err("a packet cut short");
            assert_eq!(said.kind(), io::ErrorKind::UnexpectedEof);
            assert!(said.to_string().contains("3 bytes into"), "{said}");
        });
    }

    /// A waiting read gives up, and what arrived is still there afterwards.
    #[test]
    fn a_wait_that_is_up_leaves_what_arrived_where_it_was() {
        let (mut end, mut theirs) = pair();
        theirs.write_all(&6u32.to_ne_bytes()).expect("a length");

        let said = end
            .read_waiting(Some(Duration::from_millis(50)))
            .expect_err("a packet that never finishes arriving");
        assert_eq!(said.kind(), io::ErrorKind::TimedOut);

        // The rest of it, and the packet is whole: the wait being up is not
        // the interface being lost.
        theirs.write_all(b"293.15").expect("the rest");
        assert_eq!(
            end.read_waiting(Some(Duration::from_millis(50)))
                .expect("the whole of it"),
            Arrived::Packet(b"293.15".to_vec())
        );
    }
}
