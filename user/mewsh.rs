#![no_std]
#![no_main]
extern crate api;
use api::*;
fn cat(name: &[u8]) -> u64 {
    let fd = text(5, name);
    if fd == u64::MAX {
        return fd;
    }
    let mut b = [0; 512];
    let result = loop {
        let count = read(fd, &mut b);
        if count == 0 || count == u64::MAX {
            break count;
        }
        if text(1, &b[..count as usize]) == u64::MAX {
            break u64::MAX;
        }
    };
    call(14, fd, 0);
    result
}
fn command(line: &[u8]) {
    let result = match line {
        b"" => return,
        b"help" => return write(
            b"help ls cat PATH write PATH TEXT echo TEXT run PATH ps ticks net get HOST[:PORT]/path\n",
        ),
        _ if line.starts_with(b"get ") => return http::get(&line[4..]),
        _ if line.starts_with(b"write ") => {
            let Some(i) = line[6..].iter().position(|&b| b == b' ') else {
                return write(b"write PATH TEXT\n");
            };
            let fd = text(20, &line[6..6 + i]);
            if fd == u64::MAX {
                return write(b"create refused\n");
            }
            let ok = write_all(fd, &line[7 + i..]) && write_all(fd, b"\n");
            call(14, fd, 0);
            return write(if ok { b"saved\n" } else { b"write failed\n" });
        }
        b"ls" => call(6, 0, 0),
        b"net" => call(32, 0, 0),
        b"ps" => call(7, 0, 0),
        b"ticks" => {
            let mut n = call(3, 0, 0);
            let mut b = [b'\n'; 21];
            let mut i = 20;
            loop {
                i -= 1;
                b[i] = 48 + (n % 10) as u8;
                n /= 10;
                if n == 0 {
                    break;
                }
            }
            return write(&b[i..]);
        }
        _ if line.starts_with(b"cat ") => cat(&line[4..]),
        _ if line.starts_with(b"run ") => {
            let id=text(4,&line[4..]);
            if line.starts_with(b"run bin/browser") && id!=u64::MAX{call(15,id,0);}
            id
        },
        _ if line.starts_with(b"echo ") => {
            write(&line[5..]);
            return write(b"\n");
        }
        _ => return write(b"unknown command\n"),
    };
    if result == u64::MAX {
        write(b"cannot open\n")
    }
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    write(b"MewShell\nmew> ");
    let mut buf = [0; 128];
    let mut n = 0;
    loop {
        let c = call(2, 0, 0) as u8;
        match c {
            0 => {
                call(12, 0, 0);
            }
            8 | 127 if n > 0 => {
                n -= 1;
                write(b"\x08 \x08")
            }
            10 | 13 => {
                write(b"\n");
                command(&buf[..n]);
                n = 0;
                write(b"mew> ")
            }
            32..=126 if n < buf.len() => {
                buf[n] = c;
                n += 1;
                write(&[c])
            }
            _ => (),
        }
    }
}
