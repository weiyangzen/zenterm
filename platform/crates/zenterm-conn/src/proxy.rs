//! HTTP `CONNECT` and SOCKS5 (RFC 1928 / RFC 1929) proxy dialers (`V15` §2.2).
use crate::error::ConnError;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use secrecy::{ExposeSecret, SecretString};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Upstream proxy transport for an SSH hop.
#[derive(Clone, Debug)]
pub enum ProxyConfig {
    Http {
        host: String,
        port: u16,
        username: Option<String>,
        password: Option<SecretString>,
    },
    Socks5 {
        host: String,
        port: u16,
        username: Option<String>,
        password: Option<SecretString>,
    },
}

fn validate_endpoint(host: &str, port: u16) -> Result<(), ConnError> {
    if host.is_empty()
        || host.len() > 255
        || host.chars().any(|c| c.is_whitespace() || c.is_control())
        || port == 0
    {
        return Err(ConnError::Proxy("invalid proxy or destination endpoint".into()));
    }
    Ok(())
}

/// Dial `(dst_host, dst_port)` through `proxy` within `timeout`.
pub async fn connect_via_proxy(
    proxy: &ProxyConfig,
    dst_host: &str,
    dst_port: u16,
    timeout: Duration,
) -> Result<TcpStream, ConnError> {
    validate_endpoint(dst_host, dst_port)?;
    tokio::time::timeout(timeout, async {
        match proxy {
            ProxyConfig::Http {
                host,
                port,
                username,
                password,
            } => {
                connect_http(
                    host,
                    *port,
                    username.as_deref(),
                    password.as_ref(),
                    dst_host,
                    dst_port,
                )
                .await
            }
            ProxyConfig::Socks5 {
                host,
                port,
                username,
                password,
            } => {
                connect_socks5(
                    host,
                    *port,
                    username.as_deref(),
                    password.as_ref(),
                    dst_host,
                    dst_port,
                )
                .await
            }
        }
    })
    .await
    .map_err(|_| ConnError::Timeout)?
}

async fn connect_http(
    proxy_host: &str,
    proxy_port: u16,
    username: Option<&str>,
    password: Option<&SecretString>,
    dst_host: &str,
    dst_port: u16,
) -> Result<TcpStream, ConnError> {
    validate_endpoint(proxy_host, proxy_port)?;
    let mut stream = TcpStream::connect((proxy_host, proxy_port))
        .await
        .map_err(|e| ConnError::Proxy(format!("http proxy connect failed: {e}")))?;
    let mut req = format!(
        "CONNECT {dst_host}:{dst_port} HTTP/1.1\r\nHost: {dst_host}:{dst_port}\r\nProxy-Connection: Keep-Alive\r\n"
    );
    if let Some(u) = username {
        let pw = password.map(|p| p.expose_secret()).unwrap_or("");
        let token = B64.encode(format!("{u}:{pw}"));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| ConnError::Proxy(format!("http proxy write failed: {e}")))?;

    // Read response header up to `\r\n\r\n`, capped at 8 KiB.
    let mut buf = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while buf.len() < 8192 {
        let n = stream
            .read(&mut byte)
            .await
            .map_err(|e| ConnError::Proxy(format!("http proxy read failed: {e}")))?;
        if n == 0 {
            return Err(ConnError::Proxy(
                "http proxy closed connection before response".into(),
            ));
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let header = String::from_utf8_lossy(&buf);
    let status_line = header.lines().next().unwrap_or("");
    let code = status_line.split_whitespace().nth(1).unwrap_or("");
    if code != "200" {
        return Err(ConnError::Proxy(format!(
            "http proxy rejected CONNECT ({status_line})"
        )));
    }
    Ok(stream)
}

async fn connect_socks5(
    proxy_host: &str,
    proxy_port: u16,
    username: Option<&str>,
    password: Option<&SecretString>,
    dst_host: &str,
    dst_port: u16,
) -> Result<TcpStream, ConnError> {
    validate_endpoint(proxy_host, proxy_port)?;
    if dst_host.len() > 255 {
        return Err(ConnError::Proxy("destination hostname exceeds 255 bytes".into()));
    }
    let mut stream = TcpStream::connect((proxy_host, proxy_port))
        .await
        .map_err(|e| ConnError::Proxy(format!("socks5 connect failed: {e}")))?;

    let has_auth = username.is_some();
    let methods: &[u8] = if has_auth {
        &[0x05, 0x02, 0x00, 0x02]
    } else {
        &[0x05, 0x01, 0x00]
    };
    stream
        .write_all(methods)
        .await
        .map_err(|e| ConnError::Proxy(format!("socks5 greeting failed: {e}")))?;
    let mut reply = [0u8; 2];
    stream
        .read_exact(&mut reply)
        .await
        .map_err(|e| ConnError::Proxy(format!("socks5 greeting reply failed: {e}")))?;
    if reply[0] != 0x05 {
        return Err(ConnError::Proxy("invalid socks5 version".into()));
    }
    match reply[1] {
        0x00 => {}
        0x02 => {
            let u = username.unwrap_or("").as_bytes();
            let p = password.map(|s| s.expose_secret().as_bytes()).unwrap_or(b"");
            if u.len() > 255 || p.len() > 255 {
                return Err(ConnError::Proxy("socks5 credentials too long".into()));
            }
            let mut auth_msg = Vec::with_capacity(3 + u.len() + p.len());
            auth_msg.push(0x01);
            auth_msg.push(u.len() as u8);
            auth_msg.extend_from_slice(u);
            auth_msg.push(p.len() as u8);
            auth_msg.extend_from_slice(p);
            stream
                .write_all(&auth_msg)
                .await
                .map_err(|e| ConnError::Proxy(format!("socks5 auth write failed: {e}")))?;
            let mut auth_rep = [0u8; 2];
            stream
                .read_exact(&mut auth_rep)
                .await
                .map_err(|e| ConnError::Proxy(format!("socks5 auth reply failed: {e}")))?;
            if auth_rep[1] != 0x00 {
                return Err(ConnError::Proxy("socks5 authentication failed".into()));
            }
        }
        0xff => return Err(ConnError::Proxy("socks5 proxy rejected all auth methods".into())),
        other => {
            return Err(ConnError::Proxy(format!(
                "unsupported socks5 auth method {other:#x}"
            )));
        }
    }

    // CONNECT request using domain ATYP (0x03).
    let mut req = Vec::with_capacity(7 + dst_host.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, dst_host.len() as u8]);
    req.extend_from_slice(dst_host.as_bytes());
    req.extend_from_slice(&dst_port.to_be_bytes());
    stream
        .write_all(&req)
        .await
        .map_err(|e| ConnError::Proxy(format!("socks5 connect req failed: {e}")))?;

    let mut head = [0u8; 4];
    stream
        .read_exact(&mut head)
        .await
        .map_err(|e| ConnError::Proxy(format!("socks5 connect reply failed: {e}")))?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(ConnError::Proxy(format!(
            "socks5 CONNECT failed (code {:#x})",
            head[1]
        )));
    }
    // Drain bound address + port.
    let skip = match head[3] {
        0x01 => 4 + 2,
        0x04 => 16 + 2,
        0x03 => {
            let mut l = [0u8; 1];
            stream
                .read_exact(&mut l)
                .await
                .map_err(|e| ConnError::Proxy(e.to_string()))?;
            usize::from(l[0]) + 2
        }
        other => return Err(ConnError::Proxy(format!("unknown socks5 atyp {other:#x}"))),
    };
    let mut drain = vec![0u8; skip];
    stream
        .read_exact(&mut drain)
        .await
        .map_err(|e| ConnError::Proxy(format!("socks5 bound-addr read failed: {e}")))?;
    Ok(stream)
}
