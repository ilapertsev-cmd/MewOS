#![no_std]
#![no_main]
extern crate api;
use api::*;
use core::sync::atomic::{AtomicU64, Ordering::*};
static PARENT: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicU64 = AtomicU64::new(0);
extern "C" fn worker() -> ! {
    assert_eq!(call(9, PARENT.load(Acquire), 42), 0);
    DONE.store(1, Release);
    exit()
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    assert_eq!(call(1, 0xffff_ffff_8000_0000, 8), u64::MAX);
    let fd = text(5, b"motd");
    let mut b = [0; 7];
    assert_eq!(read(fd, &mut b), 7);
    assert_eq!(&b, b"Welcome");
    assert_eq!(read(fd, &mut b), 7);
    assert_eq!(&b, b" to Mew");
    assert_eq!(call(14, fd, 0), 0);
    assert_eq!(read(fd, &mut b), u64::MAX);
    PARENT.store(call(11, 0, 0), Release);
    assert_ne!(call(8, worker as *const () as u64, 0), u64::MAX);
    while DONE.load(Acquire) == 0 {
        core::hint::spin_loop()
    }
    assert_eq!(call(10, 0, 0), 42);
    assert_ne!(text(4, b"bin/reply"), u64::MAX);
    loop {
        let msg = call(10, 0, 0);
        if msg != u64::MAX {
            assert_eq!(msg, 1234);
            break;
        }
        call(12, 0, 0);
    }
    for _ in 0..24 {
        let child = call(8, worker as *const () as u64, 0);
        assert_ne!(child, u64::MAX);
        // A worker can already have exited by the time wait is invoked.
        call(15, child, 0);
        assert_eq!(call(10, 0, 0), 42);
    }
    let cpu = call(23, 0, 0);
    write(if cpu == 1 {
        b"Ring3 preemption + IPC OK cpu=1\n"
    } else {
        assert_eq!(cpu, 0);
        b"Ring3 preemption + IPC OK cpu=0\n"
    });
    exit()
}
