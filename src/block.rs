//! PCI configuration mechanism 1, legacy virtio-blk, one in-flight request.
use crate::mem::{contiguous, direct, page};
use core::sync::atomic::{fence, Ordering::*};
use x86_64::instructions::port::Port;

pub struct Disk {
    base: u16,
    queue: u64,
    buf: u64,
    size: u16,
    idx: u16,
    used: u64,
    pub capacity: u64,
    pub writable: bool,
    failed: bool,
}
#[repr(C)]
struct Desc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}
/// # Safety
/// Requires exclusive access to PCI configuration ports on the BSP.
unsafe fn config(id: u32, off: u32) -> u32 {
    Port::new(0xcf8).write(0x80000000 | id | off);
    Port::new(0xcfc).read()
}
impl Disk {
    pub fn probe() -> Option<Self> {
        unsafe {
            for dev in 0..256 {
                let id = dev << 8;
                if config(id, 0) != 0x1001_1af4 {
                    continue;
                }
                let bar = config(id, 16);
                if bar & 1 == 0 || bar > 0xffdf {
                    return None;
                }
                let base = (bar & !3) as u16;
                let cmd = config(id, 4) as u16;
                Port::new(0xcfc).write(cmd | 5);
                let mut status = Port::<u8>::new(base + 18);
                status.write(0);
                if status.read() != 0 {
                    return None;
                }
                status.write(1);
                status.write(3);
                let features = Port::<u32>::new(base).read();
                // Require FLUSH for writable media. Respect VIRTIO_BLK_F_RO.
                Port::new(base + 4).write(features & ((1 << 5) | (1 << 9)));
                Port::new(base + 14).write(0u16);
                let size = Port::<u16>::new(base + 12).read();
                if !(3..=1024).contains(&size) {
                    return None;
                }
                let n = size as u64;
                let offset = (18 * n + 6).next_multiple_of(4096);
                let count = (offset + 8 * n + 6).div_ceil(4096);
                let queue = contiguous(count)?;
                let buf = page()?;
                (direct(queue) as *mut u8).write_bytes(0, (4096 * count) as usize);
                let used = direct(queue) + offset;
                let desc = direct(queue) as *mut Desc;
                desc.write(Desc {
                    addr: buf,
                    len: 16,
                    flags: 1,
                    next: 1,
                });
                desc.add(1).write(Desc {
                    addr: buf + 16,
                    len: 512,
                    flags: 3,
                    next: 2,
                });
                desc.add(2).write(Desc {
                    addr: buf + 528,
                    len: 1,
                    flags: 2,
                    next: 0,
                });
                // Suppress interrupts. All avail ring slots already point at descriptor 0.
                ((direct(queue) + 16 * n) as *mut u16).write_volatile(1);
                fence(SeqCst);
                Port::new(base + 8).write(u32::try_from(queue >> 12).ok()?);
                status.write(7);
                let capacity = Port::<u32>::new(base + 20).read() as u64
                    | (Port::<u32>::new(base + 24).read() as u64) << 32;
                log!(
                    "PCI 00:{:02x}.{} VirtIO Block sectors={}",
                    dev >> 3,
                    dev & 7,
                    capacity
                );
                return Some(Self {
                    base,
                    queue,
                    buf,
                    size,
                    idx: 0,
                    used,
                    capacity,
                    writable: features & (1 << 5) == 0 && features & (1 << 9) != 0,
                    failed: false,
                });
            }
            None
        }
    }
    pub fn read(&mut self, lba: u64) -> Option<[u8; 512]> {
        self.request(lba, 0, None)
    }
    pub fn write(&mut self, lba: u64, data: &[u8; 512]) -> Option<()> {
        self.request(lba, 1, Some(data)).map(|_| ())
    }
    pub fn flush(&mut self) -> Option<()> {
        self.request(0, 4, None).map(|_| ())
    }
    fn request(&mut self, lba: u64, kind: u32, data: Option<&[u8; 512]>) -> Option<[u8; 512]> {
        unsafe {
            if self.failed || lba >= self.capacity || (kind != 0 && !self.writable) {
                return None;
            }
            let b = direct(self.buf) as *mut u8;
            let desc = direct(self.queue) as *mut Desc;
            (*desc).next = if kind == 4 { 2 } else { 1 };
            (*desc.add(1)).flags = if kind == 0 { 3 } else { 1 };
            b.cast::<u32>().write_volatile(kind);
            if let Some(bytes) = data {
                b.add(16).cast::<[u8; 512]>().write_volatile(*bytes);
            }
            b.add(8).cast::<u64>().write_volatile(lba);
            b.add(528).write_volatile(255);
            self.idx = self.idx.wrapping_add(1);
            fence(Release);
            ((direct(self.queue) + 16 * self.size as u64 + 2) as *mut u16).write_volatile(self.idx);
            fence(SeqCst);
            Port::new(self.base + 16).write(0u16);
            for _ in 0..2_000_000 {
                if ((self.used + 2) as *const u16).read_volatile() == self.idx {
                    fence(Acquire);
                    if b.add(528).read_volatile() != 0 {
                        self.writable = false;
                        return None;
                    }
                    return Some(b.add(16).cast::<[u8; 512]>().read_volatile());
                }
                core::hint::spin_loop()
            }
            self.failed = true;
            None
        }
    }
}
