//! Read-only FAT32 superfloppy, short names in the root directory.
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
        if clusters < 65525 || clusters + 2 > len * 128 {
            return None;
        }
        let mut fs = Self {
            disk,
            fat,
            data,
            spc,
            clusters,
            files: BTreeMap::new(),
        };
        let root = fs.chain(u32at(&b, 44), None)?;
        for e in root.as_chunks::<32>().0 {
            if e[0] == 0 {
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
    pub fn sector(&mut self, mut c: u64, index: usize) -> Option<[u8; 512]> {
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
        self.disk
            .read(self.data + (c - 2) * self.spc + index % self.spc)
    }
}
