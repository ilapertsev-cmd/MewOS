#![no_std]
#![no_main]
extern crate api;
use api::*;
fn spawn_wait(name: &[u8]) {
    let id = text(4, name);
    assert_ne!(id, u64::MAX);
    call(15, id, 0);
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    spawn_wait(b"bin/reply");
    assert_eq!(call(10, 0, 0), 1234);
    let frames = call(16, 0, 0);
    let heap = call(16, 1, 0);
    for i in 0..128 {
        let p = call(17, 8193, 0);
        assert_ne!(p, u64::MAX);
        unsafe {
            let last = (p + 8192) as *mut u8;
            assert_eq!(last.read_volatile(), 0);
            last.write_volatile(55);
        }
        assert_eq!(call(18, p + 1, 0), u64::MAX);
        assert_eq!(call(18, p, 0), 0);
        assert_eq!(call(18, p, 0), u64::MAX);
        assert_eq!(call(1, p, 1), u64::MAX);
        if i % 16 == 0 {
            spawn_wait(b"bin/crash")
        } else {
            spawn_wait(b"bin/reply");
            assert_eq!(call(10, 0, 0), 1234);
        }
        assert_eq!(call(16, 0, 0), frames);
    }
    assert_eq!(call(16, 1, 0), heap);
    write(b"128 cycles: frames + heap balanced\n");
    exit()
}
