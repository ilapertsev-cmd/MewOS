//! Bounded HTTP/1.0 GET for ASCII text diagnostics, no redirects.
use crate::{call, text, write};
fn pause(start: u64) -> Result<(), &'static [u8]> {
    if call(3, 0, 0).wrapping_sub(start) > 1500 {
        return Err(b"network timeout\n");
    }
    call(12, 0, 0);
    Ok(())
}
pub fn get(url: &[u8]) {
    let result = request(url);
    call(29, 0, 0);
    if let Err(e) = result {
        write(e)
    }
}
fn request(url: &[u8]) -> Result<(), &'static [u8]> {
    let url = url.strip_prefix(b"http://").unwrap_or(url);
    if url.len() > 512 || !url.iter().all(u8::is_ascii_graphic) {
        return Err(b"invalid URL\n");
    }
    let end = url.iter().position(|&b| b == b'/').unwrap_or(url.len());
    let authority = &url[..end];
    let path = if end == url.len() { b"/" } else { &url[end..] };
    let mut parts = authority.split(|&b| b == b':');
    let name = parts.next().unwrap();
    if name.is_empty() || name.len() > 253 {
        return Err(b"invalid host\n");
    }
    let port = match parts.next() {
        None => 80,
        Some(s) => match core::str::from_utf8(s)
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
        {
            Some(p) if p != 0 => p,
            _ => return Err(b"invalid port\n"),
        },
    };
    if parts.next().is_some() {
        return Err(b"invalid host\n");
    }
    let start = call(3, 0, 0);
    let ip = loop {
        match text(24, name) {
            0 => pause(start)?,
            u64::MAX => return Err(b"DNS failed\n"),
            ip => break ip,
        }
    };
    write(b"IPv4 resolved\n");
    if call(26, ip, port as u64) != 0 {
        return Err(b"connect failed\n");
    }
    let mut buf = [0u8; 2048];
    let mut size = 0;
    for data in [
        b"GET " as &[u8],
        path,
        b" HTTP/1.0\r\nHost: ",
        authority,
        b"\r\nConnection: close\r\n\r\n",
    ] {
        buf[size..size + data.len()].copy_from_slice(data);
        size += data.len();
    }
    let mut sent = 0;
    while sent < size {
        match text(27, &buf[sent..size]) {
            0 => pause(start)?,
            u64::MAX => return Err(b"TCP failed\n"),
            n => sent += n as usize,
        }
    }
    let mut received = 0;
    while received < 65536 {
        let n = call(28, buf.as_mut_ptr() as u64, buf.len() as u64);
        if n == u64::MAX {
            return Err(b"receive failed\n");
        }
        if n == u64::MAX - 1 {
            if received == 0 {
                return Err(b"empty response\n");
            }
            write(b"\nHTTP stream ended\n");
            return Ok(());
        }
        if n == 0 {
            pause(start)?;
            continue;
        }
        received += n;
        // Never echo remote escape sequences to the serial terminal.
        for b in &mut buf[..n as usize] {
            if !matches!(*b, b'\n' | b'\r' | b'\t' | 32..=126) {
                *b = b'?'
            }
        }
        write(&buf[..n as usize]);
    }
    Err(b"response limit\n")
}
