use crate::{mem::direct, RSDP};
pub struct Apic {
    pub lapic: u64,
    pub io: u64,
    pub base: u32,
    pub key: u32,
    pub flags: u16,
}
fn sum(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, x| a.wrapping_add(*x))
}
fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}
/// # Safety
/// Firmware must supply a mapped, immutable physical SDT address.
unsafe fn table(pa: u64) -> &'static [u8] {
    let p = direct(pa) as *const u8;
    let n = p.add(4).cast::<u32>().read_unaligned() as usize;
    assert!((36..=1 << 20).contains(&n));
    let t = core::slice::from_raw_parts(p, n);
    assert_eq!(sum(t), 0);
    t
}
pub fn read() -> Apic {
    unsafe {
        let p = RSDP.response().unwrap().address.cast::<u8>();
        let r = core::slice::from_raw_parts(p, 20);
        assert_eq!(&r[..8], b"RSD PTR ");
        assert_eq!(sum(r), 0);
        let (addr, w) = if r[15] >= 2 {
            assert_eq!(sum(core::slice::from_raw_parts(p, 36)), 0);
            (p.add(24).cast::<u64>().read_unaligned(), 8)
        } else {
            (word(&r[16..]) as u64, 4)
        };
        let root = table(addr);
        let madt = root[36..]
            .chunks_exact(w)
            .map(|a| {
                let mut b = [0; 8];
                b[..w].copy_from_slice(a);
                table(u64::from_le_bytes(b))
            })
            .find(|t| &t[..4] == b"APIC")
            .expect("MADT");
        let mut a = Apic {
            lapic: word(&madt[36..]) as u64,
            io: 0,
            base: 0,
            key: 1,
            flags: 0,
        };
        let mut t = &madt[44..];
        while !t.is_empty() {
            let len = t[1] as usize;
            assert!(len >= 2);
            let e = &t[..len];
            match e[0] {
                1 if a.io == 0 => {
                    a.io = word(&e[4..]) as u64;
                    a.base = word(&e[8..]);
                }
                2 if e[2] == 0 && e[3] == 1 => {
                    a.key = word(&e[4..]);
                    a.flags = u16::from_le_bytes([e[8], e[9]])
                }
                5 => a.lapic = u64::from_le_bytes(e[4..12].try_into().unwrap()),
                _ => (),
            }
            t = &t[len..];
        }
        assert_ne!(a.io, 0);
        log!(
            "ACPI MADT: LAPIC={:#x} IOAPIC={:#x} keyboard GSI={}",
            a.lapic,
            a.io,
            a.key
        );
        a
    }
}
