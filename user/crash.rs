#![no_std]
#![no_main]
extern crate api;
use api::*;
extern "C" fn fail() -> ! {
    unsafe { core::arch::asm!("ud2", options(noreturn)) }
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    assert_ne!(text(5, b"motd"), u64::MAX);
    assert_ne!(call(17, 65536, 0), u64::MAX);
    let worker = call(8, fail as *const () as u64, 0);
    call(15, worker, 0);
    write(b"user panic: sibling survived\n");
    exit()
}
