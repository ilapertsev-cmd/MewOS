#![no_std]
pub mod http;
mod posix;
pub fn call(mut n: u64, a: u64, b: u64) -> u64 {
    unsafe { core::arch::asm!("int 0x80",inout("rax")n,in("rdi")a,in("rsi")b) }
    n
}
pub fn text(op: u64, b: &[u8]) -> u64 {
    call(op, b.as_ptr() as u64, b.len() as u64)
}
pub fn write(b: &[u8]) {
    text(1, b);
}
pub fn read(fd: u64, b: &mut [u8]) -> u64 {
    let mut n = 13u64;
    unsafe {
        core::arch::asm!("int 0x80",inout("rax")n,in("rdi")fd,in("rsi")b.as_mut_ptr(),in("rdx")b.len())
    }
    n
}
pub fn write_all(fd: u64, mut b: &[u8]) -> bool {
    while !b.is_empty() {
        let mut n = 21u64;
        unsafe {
            core::arch::asm!("int 0x80",inout("rax")n,in("rdi")fd,in("rsi")b.as_ptr(),in("rdx")b.len())
        }
        if n == 0 || n > b.len() as u64 {
            return false;
        }
        b = &b[n as usize..];
    }
    true
}
pub fn exit() -> ! {
    call(0, 0, 0);
    loop {
        core::hint::spin_loop()
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    write(b"user panic\n");
    exit()
}
