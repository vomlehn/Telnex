//! The TCP endpoint: a stream, listened for or connected to.
//!
//! The one kind of endpoint where the link itself says who is at the far end:
//! a stream has to be accepted before anything passes either way. A stream
//! device therefore listens and the handler connects to it, which is also
//! the only kind of endpoint that can be refused -- and refusal is ordinary
//! rather than a fault, so it is waited out here.
//!
//! See [`crate::endpoint`] for the traits.

use std::io::{self, Read, Write};
use tcsos::net::{TcpListener, TcpStream};
use tcsos::thread;
use tcsos::time::Instant;
use tcsos::wait::{Ready, Source, Waitable};

use log::info;
use tcsprotocol::{NetworkConfig, TcsError, TcsResult};

use crate::config::constants::{
    ENDPOINT_CONNECT_BUDGET, ENDPOINT_DELAY_INIT, ENDPOINT_DELAY_MAX,
};
use crate::endpoint::bind_failed;
use crate::endpoint::{
    far_end_closed, wait_for_fds, EndpointReadable, EndpointWaitable,
    EndpointWritable, WaitResult,
};

/// TCP endpoint for stream communication
pub struct TcpEndpoint {
    stream: Option<TcpStream>,
    listener: Option<TcpListener>,
    _is_server: bool,
}

impl TcpEndpoint {
    /// Listens on the configured address and port, for a stream to be
    /// accepted later with [`Self::accept`].
    ///
    /// # Arguments
    ///
    /// * `what`   - The handler's name, for the error if the bind fails.
    /// * `config` - The network configuration: the address and port to
    ///              listen on.
    ///
    /// # Returns
    ///
    /// The endpoint, with a non-blocking listener and no stream yet.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` if the address cannot be bound, saying so plainly
    /// when something else holds it; `TcsError::Io` if the listener cannot
    /// be made non-blocking.
    pub fn new_server(what: &str, config: &NetworkConfig) -> TcsResult<Self> {
        let addr = format!("{}:{}", config.address, config.port);
        let listener = TcpListener::bind(&addr).map_err(|e| {
            bind_failed(&format!("{what} TCP endpoint"), &addr, e)
        })?;
        listener.set_nonblocking(true)?;

        Ok(Self {
            stream: None,
            listener: Some(listener),
            _is_server: true,
        })
    }

    /// Makes a second endpoint on the same listener or stream.
    ///
    /// See [`super::udp::UdpEndpoint::try_clone`]: one bind, two handles.
    ///
    /// # Returns
    ///
    /// The new endpoint, sharing whichever of the listener and the stream
    /// this one has.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` if a socket cannot be duplicated.
    pub fn try_clone(&self) -> TcsResult<Self> {
        Ok(Self {
            stream: match &self.stream {
                Some(stream) => Some(stream.try_clone()?),
                None => None,
            },
            listener: match &self.listener {
                Some(listener) => Some(listener.try_clone()?),
                None => None,
            },
            _is_server: self._is_server,
        })
    }

    /// Connects as a client, once, without retrying.
    ///
    /// # Arguments
    ///
    /// * `what`   - The handler's name, for the error.
    /// * `config` - The network configuration: the address and port to
    ///              connect to.
    ///
    /// # Returns
    ///
    /// The endpoint, with a non-blocking connected stream.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` if the connection cannot be made; `TcsError::Io`
    /// if the stream cannot be made non-blocking.
    pub fn new_client(what: &str, config: &NetworkConfig) -> TcsResult<Self> {
        let addr = format!("{}:{}", config.address, config.port);
        let stream = TcpStream::connect(&addr).map_err(|e| {
            TcsError::Config(format!("{what}: cannot reach {addr}: {e}"))
        })?;
        stream.set_nonblocking(true)?;

        Ok(Self {
            stream: Some(stream),
            listener: None,
            _is_server: false,
        })
    }

    /// Connects as a client, retrying while refused.
    ///
    /// See this module's `connect_retrying`. A node may be started before
    /// the device it reaches, and a device that is not listening yet refuses
    /// rather than failing in any way that waiting cannot fix.
    ///
    /// # Arguments
    ///
    /// * `what`   - The handler's name, for the log and the error.
    /// * `config` - The network configuration: the address and port to
    ///              connect to.
    ///
    /// # Returns
    ///
    /// The endpoint, with a non-blocking connected stream.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` if the connection is still refused when
    /// `ENDPOINT_CONNECT_BUDGET` is spent, or fails in any other way;
    /// `TcsError::Io` if the stream cannot be made non-blocking.
    pub fn connect_retrying(
        what: &str,
        config: &NetworkConfig,
    ) -> TcsResult<Self> {
        let addr = format!("{}:{}", config.address, config.port);
        let stream =
            connect_retrying(what, &addr, || TcpStream::connect(&addr))?;
        stream.set_nonblocking(true)?;

        Ok(Self {
            stream: Some(stream),
            listener: None,
            _is_server: false,
        })
    }

    /// Accepts a waiting connection on the listener, if there is one, and
    /// makes it this endpoint's stream.
    ///
    /// # Returns
    ///
    /// Whether a connection was accepted: false if none was waiting or
    /// this endpoint has no listener.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` if the accept fails other than for want of a
    /// connection, or the stream cannot be made non-blocking.
    pub fn accept(&mut self) -> TcsResult<bool> {
        if let Some(ref listener) = self.listener {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(true)?;
                    self.stream = Some(stream);
                    Ok(true)
                }
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                    Ok(false)
                }
                Err(e) => Err(TcsError::Io(e)),
            }
        } else {
            Ok(false)
        }
    }

    pub fn is_connected(&self) -> bool {
        self.stream.is_some()
    }
}

impl EndpointWaitable for TcpEndpoint {
    fn io_source(&self) -> Source {
        if let Some(ref stream) = self.stream {
            stream.source()
        } else if let Some(ref listener) = self.listener {
            listener.source()
        } else {
            Source::NONE
        }
    }

    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointReadable for TcpEndpoint {
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        if let Some(ref mut stream) = self.stream {
            match stream.read(buffer) {
                Ok(0) if !buffer.is_empty() => Err(far_end_closed()),
                Ok(n) => Ok(n),
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => Ok(0),
                Err(e) => Err(TcsError::Io(e)),
            }
        } else {
            Ok(0)
        }
    }
}

impl EndpointWritable for TcpEndpoint {
    fn write(&mut self, data: &[u8]) -> TcsResult<usize> {
        if let Some(ref mut stream) = self.stream {
            match stream.write(data) {
                Ok(n) => Ok(n),
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => Ok(0),
                Err(e) => Err(TcsError::Io(e)),
            }
        } else {
            Ok(0)
        }
    }
}

/// Reaches `addr`, retrying while the connection is refused.
///
/// A refusal means nothing is listening yet, which is the ordinary case when a
/// handler is started before the device it serves: the simulated device is a
/// program someone has to press Start on. So the attempt is repeated, with the
/// delay doubling from [`ENDPOINT_DELAY_INIT`] and never exceeding
/// [`ENDPOINT_DELAY_MAX`], until [`ENDPOINT_CONNECT_BUDGET`] is spent.
///
/// Only a refusal is retried. An address that cannot be resolved, or a network
/// that cannot be reached, will not become right by being asked again, and
/// repeating those would turn a clear fault into a slow one.
///
/// `what` is the handler this is being done for, as the device configuration
/// names it: several handlers wait for several devices at once, and an
/// address on its own leaves the log saying which address was refused without
/// saying whose device is missing.
///
/// # Arguments
///
/// * `what`    - The handler this is being done for, as above.
/// * `addr`    - The address being reached, for the log and the errors.
/// * `attempt` - Makes one attempt to connect, returning what it opened.
///
/// # Returns
///
/// What the first successful attempt opened.
///
/// # Errors
///
/// `TcsError::Config` if the attempts are still refused when
/// [`ENDPOINT_CONNECT_BUDGET`] is spent, or an attempt fails other than by
/// refusal.
pub(crate) fn connect_retrying<T>(
    what: &str,
    addr: &str,
    mut attempt: impl FnMut() -> io::Result<T>,
) -> TcsResult<T> {
    let deadline = Instant::now() + ENDPOINT_CONNECT_BUDGET;
    let mut delay = ENDPOINT_DELAY_INIT;
    let mut refusals = 0u32;

    loop {
        match attempt() {
            Ok(opened) => {
                if refusals > 0 {
                    info!(
                        "{what}: reached {addr} after {refusals} refusal(s): \
                         the far end was not listening yet"
                    );
                }
                return Ok(opened);
            }
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                refusals += 1;
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(TcsError::Config(format!(
                        "{what}: cannot reach {addr}: connection refused for \
                         {:?}. Nothing is listening there -- a simulated \
                         device has to be started before the handler that \
                         reaches it",
                        ENDPOINT_CONNECT_BUDGET
                    )));
                }
                thread::sleep(delay.min(left));
                delay = (delay * 2).min(ENDPOINT_DELAY_MAX);
            }
            Err(e) => {
                return Err(TcsError::Config(format!(
                    "{what}: cannot reach {addr}: {e}"
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refused connection is retried until the far end is listening.
    ///
    /// This is the ordinary case: a handler may be started before the device
    /// it reaches, because the simulated device is a program someone has to
    /// press Start on. The far end here is a socket bound to the port and
    /// not yet listening, which refuses a connection as a closed port does
    /// and keeps the port its own, so that nothing else run beside the test
    /// can take it; it starts listening during the second attempt, so the
    /// first is refused and the second accepted, in that order, with no
    /// thread or pause to arrange it. The port was once let go and bound
    /// again after a pause, and another test took it in between, which
    /// connected at once and failed this one.
    #[test]
    fn a_refused_connection_is_retried_until_it_is_accepted() {
        use socket2::{Domain, Socket, Type};
        use tcsos::net::TcpStream;

        let far = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        let any: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
        far.bind(&any.into()).unwrap();
        let addr = far.local_addr().unwrap().as_socket().expect("an address");

        let mut attempts = 0u32;
        let stream = connect_retrying("imager", &addr.to_string(), || {
            attempts += 1;
            if attempts == 2 {
                far.listen(1)?;
            }
            TcpStream::connect(addr)
        })
        .expect("a refusal should be waited out, not reported");

        assert_eq!(attempts, 2, "the first attempt should have been refused");
        let (accepted, _) = far.accept().expect("the far end accepts");
        assert_eq!(
            accepted.peer_addr().unwrap().as_socket(),
            Some(stream.local_addr().unwrap()),
            "the connection made should be the one the far end accepted"
        );
    }

    /// A far end that never listens is reported, and promptly.
    ///
    /// Promptness matters: StartDH is answered on the command interpreter's
    /// own thread, so a handler that waited longer than the ground's command
    /// timeout would leave the ground with nothing rather than an answer.
    ///
    /// The far end is a socket bound to the port and never listening, held
    /// for the whole test, which refuses every connection as a closed port
    /// does and keeps the port its own. The port was once let go, and a test
    /// run beside this one could take it and listen without accepting, so
    /// that an attempt waited out the kernel's resends of its SYN rather
    /// than being refused, and the test waited about seven seconds.
    #[test]
    fn a_connection_nothing_ever_accepts_is_reported() {
        use socket2::{Domain, Socket, Type};
        use tcsos::time::Instant;
        use tcsprotocol::NetworkProtocol;

        let far = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        let any: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
        far.bind(&any.into()).unwrap();
        let addr = far.local_addr().unwrap().as_socket().expect("an address");

        let config = NetworkConfig {
            protocol: NetworkProtocol::Tcp,
            address: addr.ip().to_string(),
            port: addr.port(),
        };

        let started = Instant::now();
        let message = match TcpEndpoint::connect_retrying("imager", &config) {
            Ok(_) => panic!("nothing is listening, so this must fail"),
            Err(e) => e.to_string(),
        };
        let waited = started.elapsed();

        assert!(
            message.contains("refused") && message.contains("started before"),
            "the error should say what to do about it, but said: {message}"
        );
        // And which handler gave up: several wait for several devices at
        // once, so an address alone does not say whose device is missing.
        assert!(
            message.contains("imager"),
            "the error does not say which handler: {message}"
        );
        assert!(
            waited < ENDPOINT_CONNECT_BUDGET * 2,
            "it should give up near its budget, but waited {waited:?}"
        );
        drop(far);
    }
}
