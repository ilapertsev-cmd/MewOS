#![no_std]
#![no_main]
extern crate api;
#[no_mangle]
pub extern "C" fn _start() -> ! {
    // A present supervisor page must still be inaccessible to CPL 3.
    unsafe { core::arch::asm!("mov rax, [rax]",inout("rax") 0xffff_ffff_8000_0000u64=>_) }
    api::write(b"isolation failure\n");
    api::exit()
}
