#![no_std]
#![no_main]
extern crate api;
use api::*;
use core::fmt::Write;
struct Output;
impl Write for Output {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        write(s.as_bytes());
        Ok(())
    }
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    loop {
        let tick = call(3, 0, 0);
        let _ = writeln!(
            Output,
            "\x0cAllocated RAM   {} KiB\nKernel heap     {} KiB\nUptime          {} s\n\nThreads",
            call(16, 0, 0) * 4,
            call(16, 1, 0) / 1024,
            tick / 100
        );
        call(7, 0, 0);
        while call(3, 0, 0) - tick < 100 {
            if call(2, 0, 0) == 113 {
                exit()
            }
            call(12, 0, 0);
        }
    }
}
