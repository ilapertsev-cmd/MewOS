#![no_std]
#![no_main]
extern crate api;
#[no_mangle]
pub extern "C" fn _start(parent: u64) -> ! {
    api::call(9, parent, 1234);
    api::exit()
}
