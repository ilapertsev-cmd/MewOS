#![no_std]
#![no_main]
extern crate api;
use api::*;
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let mut path = [0; 96];
    loop {
        write(b"\x0cVolumes   /    disk/\n\n");
        call(6, 0, 0);
        write(b"\nType a path to preview, then Enter\n> ");
        let mut n = 0;
        loop {
            match call(2, 0, 0) as u8 {
                0 => {
                    call(12, 0, 0);
                }
                10 | 13 => break,
                8 if n > 0 => {
                    n -= 1;
                    write(b"\x08")
                }
                c @ 32..=126 if n < path.len() => {
                    path[n] = c;
                    n += 1;
                    write(&[c])
                }
                _ => (),
            }
        }
        let fd = text(5, &path[..n]);
        write(b"\x0c");
        write(&path[..n]);
        write(b"\n\n");
        if fd == u64::MAX {
            write(b"Cannot open")
        } else {
            let mut buf = [0; 512];
            for _ in 0..4 {
                let count = read(fd, &mut buf);
                if count == 0 || count == u64::MAX {
                    break;
                }
                if text(1, &buf[..count as usize]) != 0 {
                    write(b"Binary file");
                    break;
                }
            }
            call(14, fd, 0);
        }
        write(b"\n\n[any key] Back");
        while call(2, 0, 0) == 0 {
            call(12, 0, 0);
        }
    }
}
