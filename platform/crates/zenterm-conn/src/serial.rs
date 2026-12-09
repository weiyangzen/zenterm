//! Pure-Rust RS-232 / USB-TTL Serial Port adapter (`V15` §3.1, `DEC-14`).
use crate::error::ConnError;
use serde::{Deserialize, Serialize};
use serial2::{CharSize, FlowControl, Parity, SerialPort, StopBits};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Serial parity setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SerialParity {
    #[default]
    None,
    Odd,
    Even,
}

/// Serial flow control setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SerialFlow {
    #[default]
    None,
    Hardware,
    Software,
}

/// Complete serial connection settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerialConfig {
    pub port: String,
    pub baud: u32,
    pub data_bits: u8,
    pub parity: SerialParity,
    pub stop_bits: u8,
    pub flow_control: SerialFlow,
    pub dtr: Option<bool>,
    pub rts: Option<bool>,
    pub local_echo: bool,
}

impl SerialConfig {
    pub fn new(port: impl Into<String>, baud: u32) -> Self {
        Self {
            port: port.into(),
            baud,
            data_bits: 8,
            parity: SerialParity::None,
            stop_bits: 1,
            flow_control: SerialFlow::None,
            dtr: None,
            rts: None,
            local_echo: false,
        }
    }

    pub fn validate(&self) -> Result<(), ConnError> {
        if self.port.is_empty()
            || self.port.starts_with('-')
            || self.port.contains("..")
            || self.port.chars().any(char::is_control)
        {
            return Err(ConnError::InvalidTarget("invalid serial port path".into()));
        }
        if self.baud == 0 {
            return Err(ConnError::InvalidTarget("serial baud rate must be > 0".into()));
        }
        if !(5..=8).contains(&self.data_bits) {
            return Err(ConnError::InvalidTarget("serial data_bits must be 5..=8".into()));
        }
        if self.stop_bits != 1 && self.stop_bits != 2 {
            return Err(ConnError::InvalidTarget("serial stop_bits must be 1 or 2".into()));
        }
        Ok(())
    }
}

/// Discover available serial ports on the local machine.
pub fn list_serial_ports() -> Result<Vec<PathBuf>, ConnError> {
    SerialPort::available_ports().map_err(ConnError::Io)
}

/// Open, configured serial port offering concurrent blocking `Read` and `Write` handles.
pub struct SerialConnection {
    port: Arc<SerialPort>,
    config: SerialConfig,
}

impl std::fmt::Debug for SerialConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SerialConnection")
            .field("port", &self.config.port)
            .field("baud", &self.config.baud)
            .finish()
    }
}

impl SerialConnection {
    /// Open and configure a serial device (works on physical USB-TTL devices and Unix PTYs).
    pub fn open(config: SerialConfig) -> Result<Self, ConnError> {
        config.validate()?;
        let char_size =
            CharSize::try_from(config.data_bits).map_err(|e| ConnError::InvalidTarget(e.to_string()))?;
        let stop_bits =
            StopBits::try_from(config.stop_bits).map_err(|e| ConnError::InvalidTarget(e.to_string()))?;
        let parity = match config.parity {
            SerialParity::None => Parity::None,
            SerialParity::Odd => Parity::Odd,
            SerialParity::Even => Parity::Even,
        };
        let flow = match config.flow_control {
            SerialFlow::None => FlowControl::None,
            SerialFlow::Hardware => FlowControl::RtsCts,
            SerialFlow::Software => FlowControl::XonXoff,
        };
        let baud = config.baud;
        let mut port = SerialPort::open(&config.port, move |mut s: serial2::Settings| {
            s.set_raw();
            s.set_baud_rate(baud)?;
            s.set_char_size(char_size);
            s.set_parity(parity);
            s.set_stop_bits(stop_bits);
            s.set_flow_control(flow);
            Ok(s)
        })?;
        // Finite read timeout so readers can observe shutdown cleanly.
        let _ = port.set_read_timeout(Duration::from_millis(250));
        if let Some(dtr) = config.dtr {
            let _ = port.set_dtr(dtr);
        }
        if let Some(rts) = config.rts {
            let _ = port.set_rts(rts);
        }
        Ok(Self {
            port: Arc::new(port),
            config,
        })
    }

    pub fn config(&self) -> &SerialConfig {
        &self.config
    }

    pub fn set_dtr(&self, level: bool) -> Result<(), ConnError> {
        Ok(self.port.set_dtr(level)?)
    }

    pub fn set_rts(&self, level: bool) -> Result<(), ConnError> {
        Ok(self.port.set_rts(level)?)
    }

    /// Create an independent blocking reader handle sharing the underlying device.
    pub fn reader(&self) -> SerialReader {
        SerialReader {
            port: Arc::clone(&self.port),
        }
    }

    /// Create an independent blocking writer handle sharing the underlying device.
    pub fn writer(&self) -> SerialWriter {
        SerialWriter {
            port: Arc::clone(&self.port),
        }
    }
}

/// Blocking reader backed by an [`Arc<SerialPort>`].
pub struct SerialReader {
    port: Arc<SerialPort>,
}

impl Read for SerialReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.port.read(buf)
    }
}

/// Blocking writer backed by an [`Arc<SerialPort>`].
pub struct SerialWriter {
    port: Arc<SerialPort>,
}

impl Write for SerialWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.port.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.port.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_serial_config() {
        assert!(SerialConfig::new("/dev/ttyUSB0", 115_200).validate().is_ok());
        assert!(SerialConfig::new("../etc/passwd", 115_200).validate().is_err());
        assert!(SerialConfig::new("/dev/ttyUSB0", 0).validate().is_err());
        let mut bad_bits = SerialConfig::new("/dev/ttyUSB0", 9600);
        bad_bits.data_bits = 9;
        assert!(bad_bits.validate().is_err());
    }
}
