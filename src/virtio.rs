//! Transitional VirtIO Net and RNG. Split queues, no offloads.
use crate::mem::{contiguous, direct};
use core::sync::atomic::{fence, Ordering::*};
use smoltcp::{phy, time::Instant};
use x86_64::instructions::port::Port;

struct Queue {
    port: u16,
    index: u16,
    size: u16,
    ring: u64,
    avail: u64,
    used: u64,
    buffers: u64,
    submitted: u16,
    completed: u16,
    count: u16,
}
#[repr(C)]
struct Desc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}
impl Queue {
    fn new(base: u16, index: u16, count: u16) -> Option<Self> {
        unsafe {
            Port::new(base + 14).write(index);
            let size = Port::<u16>::new(base + 12).read();
            if size < count || size > 1024 || !size.is_power_of_two() {
                return None;
            }
            let n = u64::from(size);
            let offset = (18 * n + 6).next_multiple_of(4096);
            let pages = (offset + 8 * n + 6).div_ceil(4096);
            let pa = contiguous(pages)?;
            let buffers = contiguous(count as u64)?;
            let ring = direct(pa);
            let avail = ring + 16 * n;
            (ring as *mut u8).write_bytes(0, pages as usize * 4096);
            (direct(buffers) as *mut u8).write_bytes(0, count as usize * 4096);
            (avail as *mut u16).write_volatile(1);
            fence(SeqCst);
            Port::new(base + 8).write(u32::try_from(pa >> 12).ok()?);
            Some(Self {
                port: base + 16,
                index,
                size,
                ring,
                avail,
                used: ring + offset,
                buffers,
                submitted: 0,
                completed: 0,
                count,
            })
        }
    }
    fn submit(&mut self, id: u16, len: u32) {
        unsafe {
            let addr = self.buffers + 4096 * u64::from(id);
            (self.ring as *mut Desc)
                .add(id as usize)
                .write_volatile(Desc {
                    addr,
                    len,
                    flags: if self.index == 0 { 2 } else { 0 },
                    next: 0,
                });
            let a = self.avail as *mut u16;
            a.add(2 + (self.submitted % self.size) as usize)
                .write_volatile(id);
            fence(Release);
            self.submitted = self.submitted.wrapping_add(1);
            a.add(1).write_volatile(self.submitted);
            fence(SeqCst);
            Port::new(self.port).write(self.index);
        }
    }
    fn complete(&mut self) -> Option<(u16, usize)> {
        unsafe {
            if self.completed == ((self.used + 2) as *const u16).read_volatile() {
                return None;
            }
            fence(Acquire);
            let used = (self.used + 4 + 8 * u64::from(self.completed % self.size)) as *const u32;
            let id = used.read_volatile();
            let len = used.add(1).read_volatile();
            if id >= u32::from(self.count) {
                return None;
            }
            self.completed = self.completed.wrapping_add(1);
            Some((id as u16, len as usize))
        }
    }
    fn ready(&mut self) -> bool {
        self.completed == self.submitted || self.complete().is_some()
    }
}
static RNG: spin::Mutex<Option<Queue>> = spin::Mutex::new(None);
pub fn init_rng() -> Option<()> {
    let base = crate::pci::devices()
        .find(|d| d.id == 0x1005_1af4)?
        .enable_io()?;
    unsafe {
        let mut status = Port::<u8>::new(base + 18);
        status.write(0);
        if status.read() != 0 {
            return None;
        }
        status.write(1);
        status.write(3);
        Port::new(base + 4).write(0u32);
        *RNG.lock() = Some(Queue::new(base, 0, 1)?);
        status.write(7);
    }
    log!("VirtIO RNG online");
    Some(())
}
pub fn random(out: &mut [u8]) -> Option<()> {
    if out.len() > 4096 {
        return None;
    }
    let mut guard = RNG.lock();
    let q = guard.as_mut()?;
    let mut pos = 0;
    while pos < out.len() {
        if q.submitted != q.completed {
            return None;
        }
        q.submit(0, (out.len() - pos) as u32);
        let (_, n) = (0..2_000_000).find_map(|_| {
            core::hint::spin_loop();
            q.complete()
        })?;
        if n == 0 || n > out.len() - pos {
            return None;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(
                direct(q.buffers) as *const u8,
                out[pos..].as_mut_ptr(),
                n,
            )
        }
        pos += n;
    }
    Some(())
}
pub struct Nic {
    rx: Queue,
    tx: Queue,
    pub mac: [u8; 6],
    pub budget: u8,
}
impl Nic {
    pub fn probe() -> Option<Self> {
        let base = crate::pci::devices()
            .find(|d| d.id == 0x1000_1af4)?
            .enable_io()?;
        unsafe {
            let mut status = Port::<u8>::new(base + 18);
            status.write(0);
            if status.read() != 0 {
                return None;
            }
            status.write(1);
            status.write(3);
            if Port::<u32>::new(base).read() & 32 == 0 {
                return None;
            }
            Port::new(base + 4).write(32u32);
            let mac = core::array::from_fn(|i| Port::new(base + 20 + i as u16).read());
            let mut rx = Queue::new(base, 0, 16)?;
            let tx = Queue::new(base, 1, 1)?;
            status.write(7);
            for id in 0..rx.count {
                rx.submit(id, 4096)
            }
            log!("VirtIO Net MAC={:02x?}", mac);
            Some(Self {
                rx,
                tx,
                mac,
                budget: 0,
            })
        }
    }
}
pub struct Rx(alloc::vec::Vec<u8>);
pub struct Tx<'a>(&'a mut Queue);
impl phy::RxToken for Rx {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}
impl phy::TxToken for Tx<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        assert!(len <= 1514);
        let data = unsafe {
            core::slice::from_raw_parts_mut((direct(self.0.buffers) + 10) as *mut u8, len)
        };
        let result = f(data);
        self.0.submit(0, len as u32 + 10);
        result
    }
}
impl phy::Device for Nic {
    type RxToken<'a> = Rx;
    type TxToken<'a> = Tx<'a>;
    fn capabilities(&self) -> phy::DeviceCapabilities {
        let mut caps = phy::DeviceCapabilities::default();
        caps.medium = phy::Medium::Ethernet;
        caps.max_transmission_unit = 1514;
        caps
    }
    fn receive(&mut self, _: Instant) -> Option<(Rx, Tx<'_>)> {
        if self.budget == 0 || !self.tx.ready() {
            return None;
        }
        let (id, len) = self.rx.complete()?;
        self.budget -= 1;
        let frame = if (24..=1524).contains(&len) {
            let addr = direct(self.rx.buffers + 4096 * u64::from(id)) + 10;
            Some(Rx(unsafe {
                core::slice::from_raw_parts(addr as *const u8, len - 10)
            }
            .to_vec()))
        } else {
            None
        };
        self.rx.submit(id, 4096);
        Some((frame?, Tx(&mut self.tx)))
    }
    fn transmit(&mut self, _: Instant) -> Option<Tx<'_>> {
        self.tx.ready().then_some(Tx(&mut self.tx))
    }
}
