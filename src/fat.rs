//! FAT32 superfloppy, short names in the root directory.
use crate::block::Disk;
use alloc::{collections::BTreeMap, string::String, vec::Vec};
fn u16at(b: &[u8], i: usize) -> u64 {
    u16::from_le_bytes(b[i..i + 2].try_into().unwrap()) as u64
}
fn u32at(b: &[u8], i: usize) -> u64 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64
}
pub struct Fat {
    disk: Disk,
    fat: u64,
    data: u64,
    spc: u64,
    clusters: u64,
    root: u64,
    len: u64,
    copies: u64,
    info: u64,
    free_slot: Option<usize>,
    slots: BTreeMap<String, usize>,
    pub files: BTreeMap<String, (u64, usize)>,
}
impl Fat {
    pub fn mount(mut disk: Disk) -> Option<Self> {
        let b = disk.read(0)?;
        let spc = b[13] as u64;
        let fat = u16at(&b, 14);
        let len = u32at(&b, 36);
        let data = fat + len * b[16] as u64;
        if b[510..] != [85, 170]
            || u16at(&b, 11) != 512
            || !spc.is_power_of_two()
            || fat == 0
            || b[16] == 0
            || u16at(&b, 22) != 0
        {
            return None;
        }
        let clusters = u32at(&b, 32).checked_sub(data)? / spc;
        if clusters < 65525
            || clusters + 2 > len * 128
            || u32at(&b, 32) > disk.capacity
            || clusters >= 0xffffff0
        {
            return None;
        }
        let info = u16at(&b, 48);
        if info == 0 || info >= fat || b[16] != 2 || u16at(&b, 40) & 128 != 0 {
            disk.writable = false;
        }
        let mut fs = Self {
            disk,
            fat,
            data,
            spc,
            clusters,
            root: u32at(&b, 44),
            len,
            copies: b[16] as u64,
            info,
            free_slot: None,
            slots: BTreeMap::new(),
            files: BTreeMap::new(),
        };
        let root = fs.chain(u32at(&b, 44), None)?;
        for (i, e) in root.as_chunks::<32>().0.iter().enumerate() {
            if e[0] == 0 {
                fs.free_slot = Some(i);
                break;
            }
            if e[0] == 0xe5 || e[11] & 0x18 != 0 {
                continue;
            }
            let mut name = String::from("disk/");
            name.push_str(core::str::from_utf8(&e[..8]).ok()?.trim_end());
            let ext = core::str::from_utf8(&e[8..11]).ok()?.trim_end();
            if !ext.is_empty() {
                name.push('.');
                name.push_str(ext);
            }
            if e[11] & 1 == 0 {
                fs.slots.insert(name.clone(), i);
            }
            fs.files.insert(
                name,
                (u16at(e, 20) << 16 | u16at(e, 26), u32at(e, 28) as usize),
            );
            if fs.files.len() >= 256 {
                break;
            }
        }
        Some(fs)
    }
    fn chain(&mut self, mut c: u64, size: Option<usize>) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        if size == Some(0) {
            return Some(out);
        }
        if size.is_some_and(|n| n > 262144) {
            return None;
        }
        while (2..self.clusters + 2).contains(&c) {
            for s in 0..self.spc {
                if out.len() >= 262144 {
                    return None;
                }
                out.extend_from_slice(&self.disk.read(self.data + (c - 2) * self.spc + s)?);
                if let Some(n) = size {
                    if out.len() >= n {
                        out.truncate(n);
                        return Some(out);
                    }
                }
            }
            c = u32at(&self.disk.read(self.fat + c / 128)?, (c % 128 * 4) as usize) & 0xfffffff;
            if c >= 0xffffff8 && size.is_none() {
                return Some(out);
            }
        }
        None
    }
    pub fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let &(c, n) = self.files.get(path)?;
        self.chain(c, Some(n))
    }
    pub fn sector(&mut self, c: u64, index: usize) -> Option<[u8; 512]> {
        let lba = self.location(c, index)?;
        self.disk.read(lba)
    }
    fn location(&mut self, mut c: u64, index: usize) -> Option<u64> {
        if index >= 512 {
            return None;
        }
        let index = index as u64;
        for _ in 0..index / self.spc {
            if !(2..self.clusters + 2).contains(&c) {
                return None;
            }
            c = u32at(&self.disk.read(self.fat + c / 128)?, (c % 128 * 4) as usize) & 0xfffffff;
        }
        if !(2..self.clusters + 2).contains(&c) {
            return None;
        }
        Some(self.data + (c - 2) * self.spc + index % self.spc)
    }
    fn set_link(&mut self, c: u64, next: u64) -> Option<()> {
        if !(2..self.clusters + 2).contains(&c) {
            return None;
        }
        let pos = (c % 128 * 4) as usize;
        for i in 0..self.copies {
            let lba = self.fat + i * self.len + c / 128;
            let mut b = self.disk.read(lba)?;
            let value = (u32at(&b, pos) & 0xf0000000) | next;
            b[pos..pos + 4].copy_from_slice(&(value as u32).to_le_bytes());
            self.disk.write(lba, &b)?;
        }
        Some(())
    }
    fn adjust_free(&mut self, delta: i64, hint: u64) -> Option<()> {
        let mut b = self.disk.read(self.info)?;
        if u32at(&b, 0) != 0x41615252 || u32at(&b, 484) != 0x61417272 {
            return None;
        }
        let n = u32at(&b, 488);
        if n != 0xffffffff {
            let count = u32::try_from(n as i64 + delta).ok()?;
            b[488..492].copy_from_slice(&count.to_le_bytes());
        }
        b[492..496].copy_from_slice(&(hint as u32).to_le_bytes());
        self.disk.write(self.info, &b)
    }
    fn allocate(&mut self) -> Option<u64> {
        let mut c = 2;
        while c < self.clusters + 2 {
            let b = self.disk.read(self.fat + c / 128)?;
            loop {
                if u32at(&b, (c % 128 * 4) as usize) & 0xfffffff == 0 {
                    for i in 0..self.spc {
                        self.disk
                            .write(self.data + (c - 2) * self.spc + i, &[0; 512])?;
                    }
                    self.set_link(c, 0xfffffff)?;
                    self.adjust_free(-1, c)?;
                    return Some(c);
                }
                c += 1;
                if c % 128 == 0 || c >= self.clusters + 2 {
                    break;
                }
            }
        }
        None
    }
    fn publish(
        &mut self,
        path: &str,
        slot: usize,
        first: u64,
        size: usize,
        new: Option<[u8; 11]>,
    ) -> Option<()> {
        let lba = self.location(self.root, slot / 16)?;
        let mut b = self.disk.read(lba)?;
        let off = slot % 16 * 32;
        let e = &mut b[off..off + 32];
        if let Some(name) = new {
            if e[0] != 0 {
                return None;
            }
            e.fill(0);
            e[..11].copy_from_slice(&name);
            e[11] = 0x20;
        }
        e[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
        e[26..28].copy_from_slice(&(first as u16).to_le_bytes());
        e[28..32].copy_from_slice(&(size as u32).to_le_bytes());
        self.disk.write(lba, &b)?;
        self.files.insert(String::from(path), (first, size));
        Some(())
    }
    pub fn create(&mut self, path: &str) -> Option<()> {
        if !self.disk.writable {
            return None;
        }
        let leaf = path.strip_prefix("disk/")?;
        let (stem, ext) = leaf.split_once('.').unwrap_or((leaf, ""));
        if stem.is_empty()
            || stem.len() > 8
            || ext.len() > 3
            || leaf.ends_with('.')
            || !stem
                .bytes()
                .chain(ext.bytes())
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return None;
        }
        if let Some(&(mut c, size)) = self.files.get(path) {
            let slot = *self.slots.get(path)?;
            // Validate the entire old chain before detaching it.
            let mut old = Vec::new();
            if size > 262144 {
                return None;
            }
            for _ in 0..size.div_ceil(self.spc as usize * 512) {
                if !(2..self.clusters + 2).contains(&c) || c == self.root {
                    return None;
                }
                old.push(c);
                c = u32at(&self.disk.read(self.fat + c / 128)?, (c % 128 * 4) as usize) & 0xfffffff;
            }
            if (size > 0 && c < 0xffffff8) || (size == 0 && c != 0) {
                return None;
            }
            self.publish(path, slot, 0, 0, None)?;
            for &cluster in &old {
                self.set_link(cluster, 0)?
            }
            if let Some(&hint) = old.first() {
                self.adjust_free(old.len() as i64, hint)?
            }
        } else {
            let mut raw = [b' '; 11];
            raw[..stem.len()].copy_from_slice(stem.as_bytes());
            raw[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
            let slot = self.free_slot?;
            if self.files.len() >= 256 {
                return None;
            }
            self.publish(path, slot, 0, 0, Some(raw))?;
            self.slots.insert(String::from(path), slot);
            self.free_slot = self.location(self.root, (slot + 1) / 16).map(|_| slot + 1);
        }
        self.disk.flush()
    }
    pub fn write(&mut self, path: &str, pos: usize, src: &[u8]) -> Option<usize> {
        let &(mut first, size) = self.files.get(path)?;
        let slot = *self.slots.get(path)?;
        if !self.disk.writable || pos > size || pos >= 262144 {
            return None;
        }
        let off = pos % 512;
        let n = src.len().min(512 - off);
        if n == 0 {
            return Some(0);
        }
        if pos == size && pos.is_multiple_of(self.spc as usize * 512) {
            let next = self.allocate()?;
            if pos == 0 {
                first = next
            } else {
                let prev = self.location(first, pos / 512 - 1)?;
                self.set_link(2 + (prev - self.data) / self.spc, next)?;
            }
        }
        let lba = self.location(first, pos / 512)?;
        let mut b = self.disk.read(lba)?;
        b[off..off + n].copy_from_slice(&src[..n]);
        self.disk.write(lba, &b)?;
        if pos + n > size {
            self.publish(path, slot, first, pos + n, None)?;
        }
        self.disk.flush()?;
        Some(n)
    }
}
