use crate::{block::Disk, fat::Fat};
use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use spin::Once;
static DISK: spin::Mutex<Option<Fat>> = spin::Mutex::new(None);
pub struct Handle {
    node: Node,
    pos: usize,
}
enum Node {
    Archive(&'static [u8]),
    Disk(u64, usize),
}
impl Handle {
    pub fn open(path: &str) -> Option<Self> {
        let node = if path.starts_with("disk/") {
            let &(c, size) = DISK.lock().as_ref()?.files.get(path)?;
            Node::Disk(c, size)
        } else {
            Node::Archive(ROOT.get()?.get(path)?)
        };
        Some(Self { node, pos: 0 })
    }
    pub fn read(&mut self, space: &crate::space::Space, addr: u64, n: usize) -> Option<u64> {
        let mut buf = [0u8; 512];
        let n = n.min(512);
        let data = match self.node {
            Node::Archive(b) => &b[self.pos..(self.pos + n).min(b.len())],
            Node::Disk(c, size) => {
                if self.pos >= size || n == 0 {
                    return Some(0);
                }
                let sector = DISK.lock().as_mut()?.sector(c, self.pos / 512)?;
                let off = self.pos % 512;
                let count = n.min(512 - off).min(size - self.pos);
                buf[..count].copy_from_slice(&sector[off..off + count]);
                &buf[..count]
            }
        };
        space.copy_out(addr, data)?;
        self.pos += data.len();
        Some(data.len() as u64)
    }
}
static ROOT: Once<BTreeMap<&'static str, &'static [u8]>> = Once::new();
pub fn init() {
    let archive = crate::MODULES.response().unwrap().modules()[0];
    let mut b = archive.data();
    crate::arch::verify_archive(
        b,
        u32::from_str_radix(archive.cmdline(), 16).expect("CRC32 parameter"),
    );
    let mut files = BTreeMap::new();
    while b.len() >= 512 && b[0] != 0 {
        assert_eq!(&b[257..262], b"ustar");
        let field = |r: core::ops::Range<usize>| {
            core::str::from_utf8(&b[r])
                .unwrap()
                .trim_end_matches(['\0', ' '])
        };
        let name = field(0..100);
        let size = usize::from_str_radix(field(124..136), 8).unwrap();
        let checksum = usize::from_str_radix(field(148..156), 8).unwrap();
        assert_eq!(
            checksum,
            b[..512]
                .iter()
                .enumerate()
                .map(|(i, &x)| if (148..156).contains(&i) {
                    32
                } else {
                    x as usize
                })
                .sum::<usize>()
        );
        if b[156] == b'0' {
            files.insert(name, &b[512..512 + size]);
        }
        b = &b[512 + size.next_multiple_of(512)..];
    }
    log!("initramfs: {} files", files.len());
    ROOT.call_once(|| files);
    if let Some(fs) = Disk::probe().and_then(Fat::mount) {
        log!("FAT32 mounted: {} files", fs.files.len());
        *DISK.lock() = Some(fs);
    }
}
pub fn get(name: &str) -> Option<Cow<'static, [u8]>> {
    if name.starts_with("disk/") {
        return Some(Cow::Owned(DISK.lock().as_mut()?.read(name)?));
    }
    Some(Cow::Borrowed(ROOT.get()?.get(name)?))
}
pub fn list() {
    for name in ROOT.get().unwrap().keys() {
        log!("{}", name)
    }
    if let Some(fs) = DISK.lock().as_ref() {
        for name in fs.files.keys() {
            log!("{}", name)
        }
    }
}
