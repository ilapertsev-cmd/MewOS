#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;
use core::fmt::Write;
use limine::{request::*, BaseRevision, RequestsEndMarker, RequestsStartMarker};
use x86_64::instructions::port::Port;

#[used]
#[link_section = ".requests_start"]
static START: RequestsStartMarker = RequestsStartMarker::new();
#[used]
#[link_section = ".requests_end"]
static END: RequestsEndMarker = RequestsEndMarker::new();
macro_rules! request {
    ($name:ident,$ty:ty,$init:expr) => {
        #[used]
        #[link_section = ".requests"]
        static $name: $ty = $init;
    };
}
request!(REV, BaseRevision, BaseRevision::with_revision(2));
request!(MAP, MemmapRequest, MemmapRequest::new());
request!(DIRECT, HhdmRequest, HhdmRequest::new());
request!(MP, MpRequest, MpRequest::new(0));
request!(RSDP, RsdpRequest, RsdpRequest::new());
request!(MODULES, ModulesRequest, ModulesRequest::new());
request!(DATE, DateAtBootRequest, DateAtBootRequest::new());
request!(FB, FramebufferRequest, FramebufferRequest::new());

struct Serial;
impl Write for Serial {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for b in s.bytes() {
            unsafe {
                while Port::<u8>::new(0x3fd).read() & 32 == 0 {
                    core::hint::spin_loop()
                }
                Port::new(0x3f8).write(b);
            }
        }
        Ok(())
    }
}
macro_rules! log {
 ($($a:tt)*) => { {use core::fmt::Write; let _=writeln!(crate::Serial,$($a)*);} }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    x86_64::instructions::interrupts::disable();
    log!(
        "PANIC {} CR3={:?}",
        info,
        x86_64::registers::control::Cr3::read()
    );
    loop {
        x86_64::instructions::hlt()
    }
}
mod acpi;
mod arch;
mod block;
mod console;
mod display;
mod fat;
mod keyboard;
mod mem;
mod net;
mod pci;
mod space;
mod task;
mod vfs;
mod virtio;
#[no_mangle]
pub extern "C" fn _start() -> ! {
    unsafe {
        for (i, b) in [
            (1, 0u8),
            (3, 128),
            (0, 1),
            (1, 0),
            (3, 3),
            (2, 199),
            (4, 11),
        ] {
            Port::new(0x3f8 + i).write(b)
        }
    }
    assert!(REV.is_supported());
    log!(
        "MewKernel UEFI: {} regions, {} CPUs, HHDM={:#x}",
        MAP.response().unwrap().entries().len(),
        MP.response().unwrap().cpus().len(),
        DIRECT.response().unwrap().offset
    );
    mem::init();
    arch::init();
    vfs::init();
    virtio::init_rng();
    net::init();
    display::init();
    task::start()
}
