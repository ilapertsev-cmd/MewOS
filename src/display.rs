use crate::{mem, space::Space};
use alloc::{
    alloc::{alloc, dealloc},
    vec::Vec,
};
use core::{alloc::Layout, ptr::NonNull};
use spin::Mutex;
use virtio_drivers::{
    device::{gpu::VirtIOGpu, input::VirtIOInput},
    transport::pci::{
        bus::{Command, DeviceFunction, PciRoot},
        PciTransport,
    },
    BufferDirection, Hal,
};
struct Platform;
// Boot-only BAR mapping. This PML4 slot is shared by all later processes.
fn mmio(pa: u64, size: usize) -> NonNull<u8> {
    let start = 0xffff_e000_0000_0000u64;
    assert!(pa != 0 && pa.checked_add(size as u64).unwrap() < 1 << 44);
    unsafe {
        for p in (pa & !4095..pa + size as u64).step_by(4096) {
            let mut table = x86_64::registers::control::Cr3::read()
                .0
                .start_address()
                .as_u64();
            for level in (0..4).rev() {
                let i = ((start + p) >> (12 + level * 9)) & 511;
                let e = (mem::direct(table) + 8 * i) as *mut u64;
                if level == 0 {
                    e.write(p | 0x1b | (1 << 63));
                } else {
                    if e.read() == 0 {
                        e.write(mem::page().unwrap() | 3)
                    }
                    assert_eq!(e.read() & 128, 0);
                    table = e.read() & 0x000f_ffff_ffff_f000;
                }
            }
        }
    }
    NonNull::new((start + pa) as *mut u8).unwrap()
}
// QEMU guest physical DMA. Bounce buffers avoid assuming kernel stacks are contiguous.
unsafe impl Hal for Platform {
    fn dma_alloc(n: usize, _: BufferDirection, iommu: bool) -> (u64, NonNull<u8>) {
        assert!(!iommu);
        let pa = mem::contiguous(n as u64).expect("DMA arena");
        let ptr = NonNull::new(mem::direct(pa) as *mut u8).unwrap();
        unsafe { ptr.as_ptr().write_bytes(0, n * 4096) }
        (pa, ptr)
    }
    unsafe fn dma_dealloc(pa: u64, _: NonNull<u8>, n: usize, _: bool) -> i32 {
        for i in 0..n {
            mem::release(pa + i as u64 * 4096)
        }
        0
    }
    unsafe fn mmio_phys_to_virt(pa: u64, size: usize) -> NonNull<u8> {
        mmio(pa, size)
    }
    unsafe fn share(b: NonNull<[u8]>, dir: BufferDirection, iommu: bool) -> u64 {
        assert!(!iommu);
        let buf = NonNull::new(alloc(Layout::array::<u8>(b.len()).unwrap()))
            .unwrap()
            .as_ptr();
        if dir != BufferDirection::DeviceToDriver {
            buf.copy_from_nonoverlapping(b.cast().as_ptr(), b.len())
        } else {
            buf.write_bytes(0, b.len())
        }
        buf as u64 - mem::direct(0)
    }
    unsafe fn unshare(pa: u64, b: NonNull<[u8]>, dir: BufferDirection, _: bool) {
        let buf = mem::direct(pa) as *mut u8;
        if dir != BufferDirection::DriverToDevice {
            buf.copy_to_nonoverlapping(b.cast().as_ptr(), b.len())
        }
        dealloc(buf, Layout::array::<u8>(b.len()).unwrap())
    }
}
type Gpu = VirtIOGpu<Platform, PciTransport>;
type Input = VirtIOInput<Platform, PciTransport>;
struct Display {
    gpu: Option<Gpu>,
    base: u64,
    pitch: usize,
    width: usize,
    height: usize,
    inputs: Vec<Input>,
    x: i32,
    y: i32,
    pressed: bool,
}
static SCREEN: Mutex<Option<Display>> = Mutex::new(None);
pub fn auto_start() -> bool {
    SCREEN
        .lock()
        .as_ref()
        .is_some_and(|d| d.gpu.is_some() && !d.inputs.is_empty())
}
pub fn init() {
    let Some(fb) = crate::FB
        .response()
        .and_then(|r| r.framebuffers().first().copied())
    else {
        return;
    };
    if fb.bpp != 32 || (fb.red_mask_shift, fb.green_mask_shift, fb.blue_mask_shift) != (16, 8, 0) {
        return;
    }
    let mut d = Display {
        gpu: None,
        base: fb.address() as u64,
        pitch: fb.pitch as usize,
        width: fb.width as usize,
        height: fb.height as usize,
        inputs: Vec::new(),
        x: 512,
        y: 384,
        pressed: false,
    };
    log!("UEFI GOP {}x{}", d.width, d.height);
    for dev in crate::pci::devices().filter(|d| matches!(d.id, 0x1050_1af4 | 0x1052_1af4)) {
        let df = DeviceFunction {
            bus: dev.bus,
            device: dev.devfn >> 3,
            function: dev.devfn & 7,
        };
        let mut root = PciRoot::new(dev);
        let cmd = root.get_status_command(df).1;
        root.set_command(df, cmd | Command::MEMORY_SPACE | Command::BUS_MASTER);
        let Ok(transport) = (unsafe { PciTransport::new::<Platform, _>(&mut root, df) }) else {
            continue;
        };
        if dev.id == 0x1052_1af4 {
            if let Ok(input) = Input::new(transport) {
                d.inputs.push(input);
                log!("VirtIO Input ready")
            }
        } else if let Ok(mut gpu) = Gpu::new(transport) {
            if let Ok(frame) = gpu.change_resolution(1024, 768) {
                d.base = frame.as_mut_ptr() as u64;
                d.width = 1024;
                d.height = 768;
                d.pitch = 4096;
                d.gpu = Some(gpu);
                log!("VirtIO GPU 1024x768");
            }
        }
    }
    *SCREEN.lock() = Some(d);
}
pub fn present(space: &Space, addr: u64, w: usize, h: usize) -> Option<()> {
    let mut screen = SCREEN.lock();
    let d = screen.as_mut()?;
    if w > d.width || h > d.height || w > 1024 || h > 768 {
        return None;
    }
    for row in 0..h {
        let src = space.bytes(addr.checked_add((row * w * 4) as u64)?, (w * 4) as u64)?;
        unsafe {
            (d.base as *mut u8)
                .add(row * d.pitch)
                .copy_from_nonoverlapping(src.as_ptr(), src.len())
        }
    }
    if let Some(gpu) = &mut d.gpu {
        gpu.flush().ok()?
    }
    Some(())
}
pub fn input() -> Option<u64> {
    let mut screen = SCREEN.lock();
    let d = screen.as_mut()?;
    for input in &mut d.inputs {
        for _ in 0..64 {
            let Some(e) = input.pop_pending_event() else {
                break;
            };
            match (e.event_type, e.code) {
                (2, 0) => d.x = d.x.saturating_add(e.value as i32).clamp(0, 1023),
                (2, 1) => d.y = d.y.saturating_add(e.value as i32).clamp(0, 767),
                (1, 272) => d.pressed = e.value != 0,
                (1, 1..=57) => {
                    crate::keyboard::push(e.code as u8 | if e.value == 0 { 128 } else { 0 })
                }
                _ => (),
            }
        }
    }
    Some(
        d.x as u64
            | ((d.y as u64) << 16)
            | ((d.pressed as u64) << 32)
            | ((crate::keyboard::pop() as u64) << 40),
    )
}
