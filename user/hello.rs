#![no_std]
#![no_main]
extern crate api;
#[no_mangle]
pub extern "C" fn _start() -> ! {
    api::write(b"Hello from a MewOS process!\n");
    api::exit()
}
