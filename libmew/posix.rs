//! Initial C ABI subset. File descriptors 0..2 are reserved for the console.
use crate::{call, text};
use core::ffi::{c_char, c_int, CStr};

#[no_mangle]
unsafe extern "C" fn open(path: *const c_char, flags: c_int) -> c_int {
    if path.is_null() {
        return -1;
    }
    let op = match flags {
        0 => 5,
        0x241 => 20,
        _ => return -1,
    };
    let fd = text(op, CStr::from_ptr(path).to_bytes());
    if fd == u64::MAX {
        -1
    } else {
        fd as c_int + 3
    }
}
#[no_mangle]
extern "C" fn close(fd: c_int) -> c_int {
    if fd < 3 {
        return -1;
    }
    call(14, (fd - 3) as u64, 0) as c_int
}
#[no_mangle]
extern "C" fn lseek(fd: c_int, off: i64, whence: c_int) -> i64 {
    if fd < 3 || whence != 0 || off < 0 {
        return -1;
    }
    call(22, (fd - 3) as u64, off as u64) as i64
}
#[no_mangle]
extern "C" fn read(fd: c_int, buf: *mut u8, len: usize) -> isize {
    if fd < 3 {
        return -1;
    }
    transfer(13, fd, buf as u64, len)
}
#[no_mangle]
extern "C" fn write(fd: c_int, buf: *const u8, len: usize) -> isize {
    if matches!(fd, 1 | 2) {
        let n = len.min(4096);
        if call(1, buf as u64, n as u64) == 0 {
            return n as isize;
        }
        return -1;
    }
    if fd < 3 {
        return -1;
    }
    transfer(21, fd, buf as u64, len)
}
fn transfer(mut op: u64, fd: c_int, addr: u64, len: usize) -> isize {
    unsafe {
        core::arch::asm!("int 0x80",inout("rax")op,in("rdi")(fd-3) as u64,in("rsi")addr,in("rdx")len)
    }
    op as isize
}
#[no_mangle]
extern "C" fn _exit(status: c_int) -> ! {
    call(19, status as u64, 0);
    loop {
        core::hint::spin_loop()
    }
}
