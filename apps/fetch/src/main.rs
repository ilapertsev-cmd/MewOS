#![no_std]
#![no_main]
extern crate alloc;
#[no_mangle]
unsafe extern "Rust" fn __getrandom_v03_custom(
    dest: *mut u8,
    len: usize,
) -> core::result::Result<(), getrandom::Error> {
    for pos in (0..len).step_by(512) {
        if call(31, dest.add(pos) as u64, (len - pos).min(512) as u64) != 0 {
            return Err(getrandom::Error::UNSUPPORTED);
        }
    }
    Ok(())
}
use alloc::{format, sync::Arc, vec};
use api::{call, text, write};
use core::{
    alloc::{GlobalAlloc, Layout},
    ptr::NonNull,
    time::Duration,
};
use linked_list_allocator::Heap;
use rustls::{
    client::UnbufferedClientConnection,
    pki_types::{ServerName, UnixTime},
    time_provider::TimeProvider,
    unbuffered::ConnectionState,
    ClientConfig, RootCertStore,
};
use spin::Mutex;

struct Allocator(Mutex<Heap>);
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        self.0
            .lock()
            .allocate_first_fit(l)
            .map_or(core::ptr::null_mut(), NonNull::as_ptr)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        self.0.lock().deallocate(NonNull::new_unchecked(p), l)
    }
}
#[global_allocator]
static HEAP: Allocator = Allocator(Mutex::new(Heap::empty()));
static mut ARENA: [u8; 1024 * 1024] = [0; 1024 * 1024];

#[derive(Debug)]
struct Clock;
impl TimeProvider for Clock {
    fn current_time(&self) -> Option<UnixTime> {
        let secs = call(25, 0, 0);
        if secs == u64::MAX {
            return None;
        }
        Some(UnixTime::since_unix_epoch(Duration::from_secs(secs)))
    }
}
type Result<T> = core::result::Result<T, &'static str>;
fn pause(start: u64) -> Result<()> {
    if call(3, 0, 0).wrapping_sub(start) > 2000 {
        return Err("timeout");
    }
    call(12, 0, 0);
    Ok(())
}
fn send(mut b: &[u8], start: u64) -> Result<()> {
    while !b.is_empty() {
        match text(27, &b[..b.len().min(4096)]) {
            0 => pause(start)?,
            u64::MAX => return Err("TCP send"),
            n => b = &b[n as usize..],
        }
    }
    Ok(())
}
fn fetch(url: &str) -> Result<()> {
    let url = url.strip_prefix("https://").unwrap_or(url);
    if !url.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("URL");
    }
    let (authority, path) = url.split_once('/').unwrap_or((url, ""));
    let (name, port) = authority.split_once(':').unwrap_or((authority, "443"));
    let server = ServerName::try_from(name)
        .map_err(|_| "hostname")?
        .to_owned();
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder_with_details(
        Arc::new(rustls_rustcrypto::provider()),
        Arc::new(Clock),
    )
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|_| "TLS config")?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let mut tls =
        UnbufferedClientConnection::new(Arc::new(config), server).map_err(|_| "TLS init")?;
    let start = call(3, 0, 0);
    let ip = loop {
        match text(24, name.as_bytes()) {
            0 => pause(start)?,
            u64::MAX => return Err("DNS"),
            ip => break ip,
        }
    };
    if call(26, ip, port.parse::<u16>().map_err(|_| "port")? as u64) != 0 {
        return Err("TCP connect");
    }
    let mut input = vec![0; 65536];
    let mut output = vec![0; 32768];
    let (mut n, mut queued) = (0, 0);
    let mut sent = false;
    let mut total = 0;
    loop {
        let status = tls.process_tls_records(&mut input[..n]);
        let mut discard = status.discard;
        let mut more = false;
        match status.state.map_err(|e| {
            write(format!("TLS error: {e}\n").as_bytes());
            "verification or protocol failure"
        })? {
            ConnectionState::EncodeTlsData(mut state) => {
                queued += state.encode(&mut output[queued..]).map_err(|_| "encode")?;
            }
            ConnectionState::TransmitTlsData(state) => {
                send(&output[..queued], start)?;
                queued = 0;
                state.done();
            }
            ConnectionState::WriteTraffic(mut state) if !sent => {
                write(b"TLS 1.3 certificate verified\n");
                let request = format!(
                    "GET /{path} HTTP/1.0\r\nHost: {authority}\r\nConnection: close\r\n\r\n"
                );
                let size = state
                    .encrypt(request.as_bytes(), &mut output)
                    .map_err(|_| "encrypt")?;
                send(&output[..size], start)?;
                sent = true;
            }
            ConnectionState::ReadTraffic(mut traffic) => {
                while let Some(record) = traffic.next_record() {
                    let r = record.map_err(|_| "record")?;
                    discard += r.discard;
                    for chunk in r.payload.chunks(2048) {
                        let mut bytes = chunk.to_vec();
                        for b in &mut bytes {
                            if !matches!(*b, b'\r' | b'\n' | b'\t' | 32..=126) {
                                *b = b'?'
                            }
                        }
                        write(&bytes);
                        total += bytes.len();
                        if total > 65536 {
                            return Err("output limit");
                        }
                    }
                }
            }
            ConnectionState::PeerClosed | ConnectionState::Closed if total > 0 => return Ok(()),
            ConnectionState::WriteTraffic(_) | ConnectionState::BlockedHandshake => more = true,
            _ => return Err("unexpected state"),
        }
        input.copy_within(discard..n, 0);
        n -= discard;
        if more {
            if n == input.len() {
                return Err("record limit");
            }
            loop {
                let got = call(28, input[n..].as_mut_ptr() as u64, (input.len() - n) as u64);
                if got > 4096 {
                    return Err("unexpected EOF");
                }
                if got != 0 {
                    n += got as usize;
                    break;
                }
                pause(start)?;
            }
        }
    }
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    unsafe {
        HEAP.0
            .lock()
            .init(core::ptr::addr_of_mut!(ARENA).cast(), 1024 * 1024)
    }
    let mut arg = [0u8; 256];
    let len = call(30, arg.as_mut_ptr() as u64, 256);
    let url = arg
        .get(..len as usize)
        .and_then(|b| core::str::from_utf8(b).ok())
        .unwrap_or("");
    if url.is_empty() {
        write(b"run bin/fetch HOST[:PORT]/path\n")
    } else if let Err(e) = fetch(url) {
        write(format!("fetch: {e}\n").as_bytes())
    } else {
        write(b"\nHTTPS complete\n")
    }
    api::exit()
}
