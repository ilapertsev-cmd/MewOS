//! Segment zero, PCIe ECAM if advertised, otherwise PCI mechanism 1.
//! Only used during BSP initialization, before handing devices to drivers.
use crate::mem::direct;
use alloc::vec::Vec;
use spin::Once;
use x86_64::instructions::port::Port;

#[derive(Clone, Copy)]
pub struct Device {
    pub bus: u8,
    pub devfn: u8,
    pub id: u32,
    ecam: Option<u64>,
}
static DEVICES: Once<Vec<Device>> = Once::new();
impl Device {
    fn address(self, offset: u16) -> u32 {
        0x80000000 | ((self.bus as u32) << 16) | ((self.devfn as u32) << 8) | offset as u32
    }
    fn read(self, offset: u16) -> u32 {
        unsafe {
            if let Some(base) = self.ecam {
                return ((base + offset as u64) as *const u32).read_volatile();
            }
            Port::new(0xcf8).write(self.address(offset));
            Port::new(0xcfc).read()
        }
    }
    pub fn enable_io(self) -> Option<u16> {
        let bar = self.read(16);
        if bar & 1 == 0 || !(5..=0xffdf).contains(&bar) {
            return None;
        }
        let cmd = self.read(4) as u16 | 5;
        unsafe {
            if let Some(base) = self.ecam {
                ((base + 4) as *mut u16).write_volatile(cmd)
            } else {
                Port::new(0xcf8).write(self.address(4));
                Port::new(0xcfc).write(cmd)
            }
        }
        Some((bar & !3) as u16)
    }
}
pub fn scan(ecam: Option<(u64, u8)>) {
    let mut buses = [false; 256];
    buses[0] = true;
    let mut all = Vec::new();
    for bus in 0..=255u8 {
        if !buses[bus as usize] {
            continue;
        }
        for devfn in 0..=255u8 {
            let mut dev = Device {
                bus,
                devfn,
                id: 0,
                ecam: ecam
                    .filter(|(_, end)| bus <= *end)
                    .map(|(base, _)| direct(base + ((bus as u64) << 20) + ((devfn as u64) << 12))),
            };
            dev.id = dev.read(0);
            if dev.id & 0xffff == 0xffff {
                continue;
            }
            if dev.read(8) >> 16 == 0x0604 {
                let secondary = ((dev.read(24) >> 8) & 255) as usize;
                buses[secondary] = true;
            }
            all.push(dev);
        }
    }
    log!(
        "PCI {} devices={}",
        if ecam.is_some() { "ECAM" } else { "CF8" },
        all.len()
    );
    DEVICES.call_once(|| all);
}
pub fn devices() -> impl Iterator<Item = Device> {
    DEVICES.get().unwrap().iter().copied()
}
use virtio_drivers::transport::pci::bus::{ConfigurationAccess, DeviceFunction};
impl ConfigurationAccess for Device {
    fn read_word(&self, dev: DeviceFunction, offset: u8) -> u32 {
        assert_eq!(
            (dev.bus, dev.device * 8 + dev.function),
            (self.bus, self.devfn)
        );
        self.read(offset.into())
    }
    fn write_word(&mut self, dev: DeviceFunction, offset: u8, value: u32) {
        assert_eq!(
            (dev.bus, dev.device * 8 + dev.function),
            (self.bus, self.devfn)
        );
        unsafe {
            if let Some(base) = self.ecam {
                ((base + offset as u64) as *mut u32).write_volatile(value)
            } else {
                Port::new(0xcf8).write(self.address(offset.into()));
                Port::new(0xcfc).write(value);
            }
        }
    }
    /// # Safety
    /// Only read-only PCI fields may be accessed through the clone.
    unsafe fn unsafe_clone(&self) -> Self {
        *self
    }
}
