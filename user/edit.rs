#![no_std]
#![no_main]
extern crate api;
use api::*;
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let path = b"disk/NOTE.TXT";
    let mut b = [0; 2048];
    let mut n = 0;
    let fd = text(5, path);
    if fd != u64::MAX {
        loop {
            let mut chunk = [0; 512];
            let count = read(fd, &mut chunk) as usize;
            if count == 0 {
                break;
            }
            if count > b.len() - n {
                write(b"File exceeds 2048 bytes or read failed");
                exit()
            }
            b[n..n + count].copy_from_slice(&chunk[..count]);
            n += count;
        }
        call(14, fd, 0);
    }
    let mut state = b"Tab: save" as &[u8];
    loop {
        write(b"\x0cdisk/NOTE.TXT    ");
        write(state);
        write(b"\n\n");
        write(&b[..n]);
        let c = loop {
            let k = call(2, 0, 0);
            if k != 0 {
                break k as u8;
            }
            call(12, 0, 0);
        };
        state = b"Modified   Tab: save";
        match c {
            8 if n != 0 => n -= 1,
            9 => {
                let fd = text(20, path);
                state = if fd != u64::MAX && write_all(fd, &b[..n]) {
                    b"Saved"
                } else {
                    b"Cannot save"
                };
                if fd != u64::MAX {
                    call(14, fd, 0);
                }
            }
            10 | 32..=126 if n < b.len() => {
                b[n] = c;
                n += 1
            }
            _ => (),
        }
    }
}
