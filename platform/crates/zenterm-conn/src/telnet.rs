//! Pure-Rust RFC 854 Telnet client with IAC negotiation (`NAWS`, `TTYPE`, `SGA`, `ECHO`),
//! unconditionally marked `cleartext = true` (`V15` §3.1, `DEC-14`).
use crate::error::ConnError;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

// RFC 854 Telnet command bytes
const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;

// Telnet option codes
const OPT_ECHO: u8 = 1;
const OPT_SGA: u8 = 3;
const OPT_TTYPE: u8 = 24;
const OPT_NAWS: u8 = 31;

/// Pure RFC 854 parser state machine transforming raw wire bytes into clean terminal bytes
/// plus outgoing negotiation replies.
#[derive(Debug, Default)]
pub struct TelnetParser {
    state: ParseState,
    sb_buf: Vec<u8>,
    cols: u16,
    rows: u16,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum ParseState {
    #[default]
    Data,
    Iac,
    Cmd(u8),
    Subneg,
    SubnegIac,
}

impl TelnetParser {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            state: ParseState::Data,
            sb_buf: Vec::new(),
            cols: cols.max(1),
            rows: rows.max(1),
        }
    }

    pub fn set_size(&mut self, cols: u16, rows: u16) {
        self.cols = cols.max(1);
        self.rows = rows.max(1);
    }

    /// Encode a `NAWS` window-size subnegotiation packet (`IAC SB NAWS cols rows IAC SE`).
    pub fn encode_naws(cols: u16, rows: u16) -> Vec<u8> {
        let mut out = vec![IAC, SB, OPT_NAWS];
        for b in cols.to_be_bytes().into_iter().chain(rows.to_be_bytes()) {
            out.push(b);
            if b == IAC {
                out.push(IAC);
            }
        }
        out.extend_from_slice(&[IAC, SE]);
        out
    }

    /// Feed raw network bytes; returns `(terminal_output, negotiation_replies)`.
    pub fn feed(&mut self, input: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let mut data = Vec::with_capacity(input.len());
        let mut reply = Vec::new();
        for &b in input {
            match self.state {
                ParseState::Data => {
                    if b == IAC {
                        self.state = ParseState::Iac;
                    } else {
                        data.push(b);
                    }
                }
                ParseState::Iac => match b {
                    IAC => {
                        data.push(IAC);
                        self.state = ParseState::Data;
                    }
                    WILL | WONT | DO | DONT => {
                        self.state = ParseState::Cmd(b);
                    }
                    SB => {
                        self.sb_buf.clear();
                        self.state = ParseState::Subneg;
                    }
                    _ => {
                        // Single-byte Telnet command (NOP, GA, AYT, etc.)
                        self.state = ParseState::Data;
                    }
                },
                ParseState::Cmd(cmd) => {
                    self.handle_option(cmd, b, &mut reply);
                    self.state = ParseState::Data;
                }
                ParseState::Subneg => {
                    if b == IAC {
                        self.state = ParseState::SubnegIac;
                    } else if self.sb_buf.len() < 1024 {
                        self.sb_buf.push(b);
                    }
                }
                ParseState::SubnegIac => {
                    if b == SE {
                        self.handle_subneg(&mut reply);
                        self.sb_buf.clear();
                        self.state = ParseState::Data;
                    } else if b == IAC {
                        if self.sb_buf.len() < 1024 {
                            self.sb_buf.push(IAC);
                        }
                        self.state = ParseState::Subneg;
                    } else {
                        self.sb_buf.clear();
                        self.state = ParseState::Data;
                    }
                }
            }
        }
        (data, reply)
    }

    fn handle_option(&self, cmd: u8, opt: u8, reply: &mut Vec<u8>) {
        match cmd {
            DO => match opt {
                OPT_NAWS => {
                    reply.extend_from_slice(&[IAC, WILL, OPT_NAWS]);
                    reply.extend_from_slice(&Self::encode_naws(self.cols, self.rows));
                }
                OPT_TTYPE | OPT_SGA => {
                    reply.extend_from_slice(&[IAC, WILL, opt]);
                }
                _ => {
                    reply.extend_from_slice(&[IAC, WONT, opt]);
                }
            },
            WILL => match opt {
                OPT_ECHO | OPT_SGA => {
                    reply.extend_from_slice(&[IAC, DO, opt]);
                }
                _ => {
                    reply.extend_from_slice(&[IAC, DONT, opt]);
                }
            },
            DONT => {
                reply.extend_from_slice(&[IAC, WONT, opt]);
            }
            WONT => {
                reply.extend_from_slice(&[IAC, DONT, opt]);
            }
            _ => {}
        }
    }

    fn handle_subneg(&self, reply: &mut Vec<u8>) {
        // TTYPE SEND (subnegotiation `[24, 1]`) -> IS `xterm-256color` (`[24, 0, ...]`)
        if self.sb_buf.len() >= 2 && self.sb_buf[0] == OPT_TTYPE && self.sb_buf[1] == 1 {
            reply.extend_from_slice(&[IAC, SB, OPT_TTYPE, 0]);
            reply.extend_from_slice(b"xterm-256color");
            reply.extend_from_slice(&[IAC, SE]);
        }
    }
}

/// Escape literal `0xFF` bytes when writing user input onto a Telnet wire.
pub fn escape_telnet_output(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for &b in input {
        out.push(b);
        if b == IAC {
            out.push(IAC);
        }
    }
    out
}

/// Active Telnet TCP connection (`cleartext = true` unconditionally).
pub struct TelnetClient {
    host: String,
    port: u16,
    stream: TcpStream,
    closed: Arc<AtomicBool>,
}

impl std::fmt::Debug for TelnetClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TelnetClient")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("cleartext", &true)
            .finish()
    }
}

impl TelnetClient {
    /// Security flag: Telnet is unconditionally cleartext (`V15` §1 & §3.1).
    pub const CLEARTEXT: bool = true;

    pub fn is_cleartext(&self) -> bool {
        Self::CLEARTEXT
    }

    pub fn connect(host: &str, port: u16, timeout: Duration) -> Result<Self, ConnError> {
        if host.is_empty()
            || host.starts_with('-')
            || host.chars().any(|c| c.is_whitespace() || c.is_control())
            || port == 0
        {
            return Err(ConnError::InvalidTarget("invalid telnet target".into()));
        }
        let addr = (host, port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| ConnError::InvalidTarget("could not resolve telnet host".into()))?;
        let stream = TcpStream::connect_timeout(&addr, timeout)?;
        let _ = stream.set_nodelay(true);
        Ok(Self {
            host: host.to_owned(),
            port,
            stream,
            closed: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Split into blocking reader (with RFC 854 IAC negotiation) and writer handles.
    pub fn split(&self, cols: u16, rows: u16) -> Result<(TelnetReader, TelnetWriter), ConnError> {
        let r_stream = self.stream.try_clone()?;
        let w_reply = self.stream.try_clone()?;
        let w_stream = self.stream.try_clone()?;
        Ok((
            TelnetReader {
                stream: r_stream,
                reply_stream: w_reply,
                parser: TelnetParser::new(cols, rows),
                pending: Vec::new(),
                pos: 0,
                closed: Arc::clone(&self.closed),
            },
            TelnetWriter {
                stream: w_stream,
                closed: Arc::clone(&self.closed),
            },
        ))
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), ConnError> {
        let mut s = self.stream.try_clone()?;
        s.write_all(&TelnetParser::encode_naws(cols, rows))?;
        Ok(())
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

pub struct TelnetReader {
    stream: TcpStream,
    reply_stream: TcpStream,
    parser: TelnetParser,
    pending: Vec<u8>,
    pos: usize,
    closed: Arc<AtomicBool>,
}

impl Read for TelnetReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.pos >= self.pending.len() {
            if self.closed.load(Ordering::Acquire) {
                return Ok(0);
            }
            let mut raw = [0u8; 4096];
            let n = self.stream.read(&mut raw)?;
            if n == 0 {
                return Ok(0);
            }
            let (clean, reply) = self.parser.feed(&raw[..n]);
            if !reply.is_empty() {
                let _ = self.reply_stream.write_all(&reply);
            }
            if !clean.is_empty() {
                self.pending = clean;
                self.pos = 0;
            }
        }
        let n = buf.len().min(self.pending.len() - self.pos);
        buf[..n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

pub struct TelnetWriter {
    stream: TcpStream,
    closed: Arc<AtomicBool>,
}

impl Write for TelnetWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.closed.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "telnet closed"));
        }
        let escaped = escape_telnet_output(buf);
        self.stream.write_all(&escaped)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiates_naws_ttype_and_strips_iac() {
        let mut p = TelnetParser::new(120, 40);
        let wire = [
            IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE, IAC, SB, OPT_TTYPE, 1, IAC, SE, b'o', b'k', IAC, IAC,
        ];
        let (data, reply) = p.feed(&wire);
        assert_eq!(data, vec![b'o', b'k', IAC]);
        assert!(reply.windows(3).any(|w| w == [IAC, WILL, OPT_NAWS]));
        assert!(reply.windows(14).any(|w| w == b"xterm-256color"));
    }
}
