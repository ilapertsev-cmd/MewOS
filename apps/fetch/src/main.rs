#![no_std]
#![no_main]
extern crate alloc;
mod runtime;
use api::write;
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let url = runtime::init();
    if url.is_empty() {
        write(b"run bin/fetch HOST[:PORT]/path\n")
    } else {
        match runtime::fetch(&url, true) {
            Err(e) => write(alloc::format!("fetch: {e}\n").as_bytes()),
            Ok(mut bytes) => {
                for b in &mut bytes {
                    if !matches!(*b, b'\r' | b'\n' | b'\t' | 32..=126) {
                        *b = b'?'
                    }
                }
                for chunk in bytes.chunks(2048) {
                    write(chunk)
                }
                write(if url.starts_with("http://") {
                    b"\nHTTP complete\n"
                } else {
                    b"\nHTTPS complete\n"
                })
            }
        }
    }
    api::exit()
}
