use crate::mem::{direct, page, release};
use alloc::vec::Vec;
use x86_64::registers::control::Cr3;

const MASK: u64 = 0x000f_ffff_ffff_f000;
const NX: u64 = 1 << 63;
pub const STACK: u64 = 0x8000_0000;
const LOW: u64 = 0x10000;
const ANON: u64 = 0x4000_0000;
const STRIDE: u64 = 0x80000;
pub struct Space {
    pub root: u64,
    owned: Vec<u64>,
    regions: [u8; 16],
}
impl Drop for Space {
    fn drop(&mut self) {
        assert_ne!(self.root, Cr3::read().0.start_address().as_u64());
        for &p in &self.owned {
            unsafe { release(p) }
        }
    }
}
fn slot(table: u64, v: u64, level: u32) -> *mut u64 {
    (direct(table) + 8 * ((v >> (12 + level * 9)) & 511)) as *mut u64
}
impl Space {
    // Only the BSP executes userspace; no other CPU can cache this CR3.
    fn remove(&mut self, v: u64) {
        let mut tables = [0; 4];
        tables[3] = self.root;
        unsafe {
            for level in (1..=3).rev() {
                tables[level - 1] = slot(tables[level], v, level as u32).read() & MASK;
            }
            for (level, &table) in tables.iter().enumerate() {
                let entry = slot(table, v, level as u32);
                let frame = entry.replace(0) & MASK;
                x86_64::instructions::tlb::flush(x86_64::VirtAddr::new(v));
                let i = self.owned.iter().position(|&a| a == frame).unwrap();
                self.owned.swap_remove(i);
                release(frame);
                if level == 3 || (0..512).any(|i| (direct(table) as *const u64).add(i).read() != 0)
                {
                    break;
                }
            }
        }
    }
    pub fn allocate(&mut self, len: u64) -> Option<u64> {
        let count = len.div_ceil(4096);
        if !(1..=64).contains(&count) {
            return None;
        }
        let index = self.regions.iter().position(|&n| n == 0)?;
        let addr = ANON + index as u64 * STRIDE;
        for i in 0..count {
            if self.map(addr + i * 4096, NX | 2).is_none() {
                for j in 0..i {
                    self.remove(addr + j * 4096)
                }
                return None;
            }
        }
        self.regions[index] = count as u8;
        Some(addr)
    }
    pub fn free(&mut self, addr: u64) -> Option<()> {
        let offset = addr.checked_sub(ANON)?;
        if !offset.is_multiple_of(STRIDE) {
            return None;
        }
        let n = core::mem::take(self.regions.get_mut((offset / STRIDE) as usize)?);
        if n == 0 {
            return None;
        }
        for i in 0..n {
            self.remove(addr + u64::from(i) * 4096)
        }
        Some(())
    }
    fn frame(&mut self) -> Option<u64> {
        let p = page()?;
        self.owned.push(p);
        Some(p)
    }
    fn map(&mut self, v: u64, flags: u64) -> Option<u64> {
        let mut t = self.root;
        for level in (1..=3).rev() {
            let s = slot(t, v, level);
            unsafe {
                if s.read() == 0 {
                    s.write(self.frame()? | 7)
                }
                t = s.read() & MASK
            }
        }
        let s = slot(t, v, 0);
        if unsafe { s.read() } != 0 {
            return None;
        }
        let p = self.frame()?;
        unsafe { s.write(p | 5 | flags) }
        Some(p)
    }
    fn translate(&self, v: u64, exec: bool) -> Option<u64> {
        if !(LOW..STACK).contains(&v) {
            return None;
        }
        let mut t = self.root;
        for level in (0..=3).rev() {
            let entry = unsafe { slot(t, v, level).read() };
            if entry & 5 != 5 || (exec && entry & NX != 0) {
                return None;
            }
            t = entry & MASK;
        }
        Some(direct(t) + (v & 4095))
    }
    pub fn copy_out(&self, v: u64, data: &[u8]) -> Option<()> {
        if data.is_empty() {
            return Some(());
        }
        self.bytes(v, data.len() as u64)?;
        for addr in [v, v + data.len() as u64 - 1] {
            let mut t = self.root;
            for level in (0..=3).rev() {
                let entry = unsafe { slot(t, addr, level).read() };
                if entry & 2 == 0 {
                    return None;
                }
                t = entry & MASK;
            }
        }
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), v as *mut u8, data.len()) }
        Some(())
    }
    pub fn bytes(&self, v: u64, len: u64) -> Option<&[u8]> {
        if len > 4096 {
            return None;
        }
        self.translate(v, false)?;
        self.translate(v.checked_add(len.saturating_sub(1))?, false)?;
        // Only called by the running task through its active CR3.
        assert_eq!(self.root, Cr3::read().0.start_address().as_u64());
        Some(unsafe { core::slice::from_raw_parts(v as *const u8, len as usize) })
    }
    pub fn stack(&mut self, entry: u64, number: u64) -> Option<u64> {
        self.translate(entry, true)?;
        let top = STACK - number * 0x80000;
        for i in 1..=64 {
            let v = top - 4096 * i;
            if let Some(addr) = self.translate(v, false) {
                // Stack slots are private to the process and zeroed on reuse.
                unsafe { (addr as *mut u8).write_bytes(0, 4096) }
            } else {
                self.map(v, NX | 2)?;
            }
        }
        Some(top - 8)
    }
    pub fn load(b: &[u8]) -> Option<(Self, u64)> {
        let u16at = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize);
        let u64at = |i: usize| Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?));
        if b.get(..7)? != b"\x7fELF\x02\x01\x01"
            || u16at(16)? != 2
            || u16at(18)? != 62
            || u16at(54)? != 56
        {
            return None;
        }
        let entry = u64at(24)?;
        let ph = u64at(32)? as usize;
        let n = u16at(56)?;
        if n > 64 || ph.checked_add(n * 56)? > b.len() {
            return None;
        }
        let root = page()?;
        let mut s = Space {
            root,
            owned: alloc::vec![root],
            regions: [0; 16],
        };
        let old = Cr3::read().0.start_address().as_u64();
        unsafe {
            core::ptr::copy_nonoverlapping(
                (direct(old) + 2048) as *const u8,
                (direct(root) + 2048) as *mut u8,
                2048,
            )
        }
        for i in 0..n {
            let h = ph + i * 56;
            if b[h..h + 4] != [1, 0, 0, 0] {
                continue;
            }
            let f = b[h + 4];
            let off = u64at(h + 8)?;
            let addr = u64at(h + 16)?;
            let size = u64at(h + 32)?;
            let mem = u64at(h + 40)?;
            let end = addr.checked_add(mem)?;
            if size > mem
                || off.checked_add(size)? > b.len() as u64
                || addr < LOW
                || end > 0x40000000
                || mem > 4 << 20
                || f & 3 == 3
            {
                return None;
            }
            let flags = if f & 1 == 0 { NX } else { 0 } | (f as u64 & 2);
            for v in (addr & !4095..end).step_by(4096) {
                if s.owned.len() >= 1024 {
                    return None;
                }
                let p = s.map(v, flags)?;
                let start = v.max(addr);
                let count = (addr + size).min(v + 4096).saturating_sub(start);
                if count != 0 {
                    unsafe {
                        core::ptr::copy_nonoverlapping(
                            b.as_ptr().add((off + (start - addr)) as usize),
                            (direct(p) + (start - v)) as *mut u8,
                            count as usize,
                        )
                    }
                }
            }
        }
        s.translate(entry, true)?;
        Some((s, entry))
    }
}
