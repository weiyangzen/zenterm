//! [`SerialSession`] and [`TelnetSession`] implementing [`TerminalProcess`] (`V15` §3.2).
use crate::PtySize;
use crate::backend::TerminalProcess;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zenterm_conn::{SerialConfig, SerialConnection, TelnetClient};

/// Interactive serial-port terminal process (RS-232 / USB-TTL).
pub struct SerialSession {
    conn: SerialConnection,
    reader: Option<Box<dyn Read + Send>>,
    writer: Option<Box<dyn Write + Send>>,
    closed: Arc<AtomicBool>,
}

impl std::fmt::Debug for SerialSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SerialSession")
            .field("config", self.conn.config())
            .finish()
    }
}

struct StoppableSerialReader {
    inner: zenterm_conn::SerialReader,
    closed: Arc<AtomicBool>,
}

impl Read for StoppableSerialReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.closed.load(Ordering::Acquire) {
                return Ok(0);
            }
            match self.inner.read(buf) {
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == io::ErrorKind::TimedOut => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

impl SerialSession {
    pub fn open(config: SerialConfig) -> io::Result<Self> {
        let conn = SerialConnection::open(config).map_err(|e| io::Error::other(e.to_string()))?;
        let closed = Arc::new(AtomicBool::new(false));
        let reader: Box<dyn Read + Send> = Box::new(StoppableSerialReader {
            inner: conn.reader(),
            closed: Arc::clone(&closed),
        });
        let writer: Box<dyn Write + Send> = Box::new(conn.writer());
        Ok(Self {
            conn,
            reader: Some(reader),
            writer: Some(writer),
            closed,
        })
    }

    pub fn set_dtr(&self, level: bool) -> io::Result<()> {
        self.conn
            .set_dtr(level)
            .map_err(|e| io::Error::other(e.to_string()))
    }

    pub fn set_rts(&self, level: bool) -> io::Result<()> {
        self.conn
            .set_rts(level)
            .map_err(|e| io::Error::other(e.to_string()))
    }
}

impl TerminalProcess for SerialSession {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.reader.take()
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.writer.take()
    }
    fn resize(&self, _size: PtySize) -> io::Result<()> {
        Ok(())
    }
    fn try_wait(&mut self) -> io::Result<Option<i32>> {
        Ok(self.closed.load(Ordering::Acquire).then_some(0))
    }
    fn kill(&mut self) -> io::Result<()> {
        self.closed.store(true, Ordering::Release);
        Ok(())
    }
}

impl Drop for SerialSession {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}

/// Interactive RFC 854 Telnet terminal process (`cleartext = true` unconditionally).
pub struct TelnetSession {
    client: TelnetClient,
    reader: Option<Box<dyn Read + Send>>,
    writer: Option<Box<dyn Write + Send>>,
    closed: Arc<AtomicBool>,
}

impl std::fmt::Debug for TelnetSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TelnetSession")
            .field("client", &self.client)
            .finish()
    }
}

impl TelnetSession {
    pub fn connect(host: &str, port: u16, size: PtySize, timeout: Duration) -> io::Result<Self> {
        let client =
            TelnetClient::connect(host, port, timeout).map_err(|e| io::Error::other(e.to_string()))?;
        let (r, w) = client
            .split(size.cols, size.rows)
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self {
            client,
            reader: Some(Box::new(r)),
            writer: Some(Box::new(w)),
            closed: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn is_cleartext(&self) -> bool {
        self.client.is_cleartext()
    }
}

impl TerminalProcess for TelnetSession {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.reader.take()
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.writer.take()
    }
    fn resize(&self, size: PtySize) -> io::Result<()> {
        self.client
            .resize(size.cols, size.rows)
            .map_err(|e| io::Error::other(e.to_string()))
    }
    fn try_wait(&mut self) -> io::Result<Option<i32>> {
        Ok(self.closed.load(Ordering::Acquire).then_some(0))
    }
    fn kill(&mut self) -> io::Result<()> {
        self.closed.store(true, Ordering::Release);
        self.client.close();
        Ok(())
    }
}

impl Drop for TelnetSession {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        self.client.close();
    }
}
