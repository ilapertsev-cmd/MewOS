use crate::{mem::direct, MP};
use alloc::{boxed::Box, vec};
use core::sync::atomic::{AtomicU64, Ordering::*};
use x86_64::{
    instructions::{
        port::Port,
        segmentation::{Segment, CS, SS},
        tables::load_tss,
    },
    structures::{
        gdt::{Descriptor, GlobalDescriptorTable},
        idt::{InterruptDescriptorTable, InterruptStackFrame},
        tss::TaskStateSegment,
    },
    VirtAddr,
};
static LAPIC: AtomicU64 = AtomicU64::new(0);
static ONLINE: AtomicU64 = AtomicU64::new(1);
static QUANTUM: AtomicU64 = AtomicU64::new(0);
pub fn cpu() -> usize {
    let id = unsafe { ((LAPIC.load(Relaxed) + 0x20) as *const u32).read_volatile() } >> 24;
    let mp = MP.response().unwrap();
    if id == mp.bsp_lapic_id {
        return 0;
    }
    1 + mp
        .cpus()
        .iter()
        .filter(|c| c.lapic_id != mp.bsp_lapic_id)
        .position(|c| c.lapic_id == id)
        .unwrap()
}
pub fn count() -> usize {
    ONLINE.load(Acquire) as usize
}
pub static TICKS: AtomicU64 = AtomicU64::new(0);

fn stack() -> VirtAddr {
    let s = vec![0u128; 4096].leak();
    VirtAddr::new(s.as_ptr_range().end as u64)
}
fn tables() {
    let t = Box::leak(Box::new(TaskStateSegment::new()));
    t.privilege_stack_table[0] = stack();
    t.interrupt_stack_table[0] = stack();
    let g = Box::leak(Box::new(GlobalDescriptorTable::new()));
    let code = g.append(Descriptor::kernel_code_segment());
    let data = g.append(Descriptor::kernel_data_segment());
    g.append(Descriptor::user_data_segment());
    g.append(Descriptor::user_code_segment());
    let ts = g.append(Descriptor::tss_segment(t));
    g.load();
    unsafe {
        CS::set_reg(code);
        SS::set_reg(data);
        load_tss(ts)
    }
    let idt = Box::leak(Box::new(InterruptDescriptorTable::new()));
    idt.breakpoint.set_handler_fn(breakpoint);
    macro_rules! gate {
        ($field:ident,$label:ident) => {{
            extern "C" {
                fn $label();
            }
            unsafe {
                idt.$field
                    .set_handler_addr(VirtAddr::new($label as *const () as u64));
            }
        }};
    }
    gate!(divide_error, fault0);
    gate!(debug, fault1);
    gate!(overflow, fault4);
    gate!(bound_range_exceeded, fault5);
    gate!(invalid_opcode, fault6);
    gate!(device_not_available, fault7);
    gate!(invalid_tss, fault10);
    gate!(segment_not_present, fault11);
    gate!(stack_segment_fault, fault12);
    gate!(general_protection_fault, fault13);
    gate!(page_fault, fault14);
    gate!(x87_floating_point, fault16);
    gate!(alignment_check, fault17);
    gate!(simd_floating_point, fault19);
    gate!(cp_protection_exception, fault21);
    unsafe {
        idt.double_fault.set_handler_fn(df).set_stack_index(0);
    }
    extern "C" {
        fn tick_gate();
        fn call_gate();
    }
    unsafe {
        idt[32].set_handler_addr(VirtAddr::new(tick_gate as *const () as u64));
        idt[128]
            .set_handler_addr(VirtAddr::new(call_gate as *const () as u64))
            .set_privilege_level(x86_64::PrivilegeLevel::Ring3);
    }
    idt[33].set_handler_fn(keyboard);
    idt[64].set_handler_fn(work_ipi);
    idt[255].set_handler_fn(spurious);
    idt.load();
}
extern "x86-interrupt" fn breakpoint(_: InterruptStackFrame) {
    log!("IDT int3 OK")
}
extern "x86-interrupt" fn df(f: InterruptStackFrame, e: u64) -> ! {
    panic!("DF {e:x} {f:?}")
}
extern "x86-interrupt" fn spurious(_: InterruptStackFrame) {}
// One boot-time job. Only the BSP publishes data, and only one AP claims it.
static JOB: spin::Mutex<Option<&'static [u8]>> = spin::Mutex::new(None);
static RESULT: AtomicU64 = AtomicU64::new(0);
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ ((crc & 1).wrapping_neg() & 0xedb88320)
        }
    }
    !crc
}
extern "x86-interrupt" fn work_ipi(_: InterruptStackFrame) {
    lapic(0xb0, 0);
    let job = JOB.lock().take();
    if let Some(b) = job {
        RESULT.store((1 << 32) | crc32(b) as u64, Release)
    }
}
pub fn verify_archive(b: &'static [u8], expected: u32) {
    let actual = if ONLINE.load(Acquire) > 1 {
        *JOB.lock() = Some(b);
        lapic(0x300, 0xc0040); // fixed IPI to all excluding self
        wait_for(|| RESULT.load(Acquire) != 0, "archive IPI");
        log!("AP checksum completed");
        RESULT.load(Acquire) as u32
    } else {
        crc32(b)
    };
    assert_eq!(actual, expected, "initramfs CRC32");
    log!("initramfs CRC32 OK");
}
fn lapic(reg: u64, val: u32) {
    unsafe { ((LAPIC.load(Relaxed) + reg) as *mut u32).write_volatile(val) }
}
pub fn timer() {
    if cpu() == 0 {
        crate::net::poll(TICKS.fetch_add(1, Relaxed) + 1);
    }
    lapic(0xb0, 0)
}
extern "x86-interrupt" fn keyboard(_: InterruptStackFrame) {
    let code = unsafe { Port::<u8>::new(0x60).read() };
    crate::keyboard::push(code);
    lapic(0xb0, 0)
}
/// # Safety
/// Limine enters once per AP with a private stack and interrupts disabled.
unsafe extern "C" fn secondary(_: &limine::mp::MpInfo) -> ! {
    tables();
    lapic(0xf0, 0x1ff);
    ONLINE.fetch_add(1, Release);
    arm_timer();
    crate::task::secondary()
}
fn wait_for(condition: impl Fn() -> bool, name: &str) {
    for _ in 0..50_000_000 {
        if condition() {
            return;
        }
        core::hint::spin_loop();
    }
    panic!("timeout: {name}")
}
// PIT channel 2, one-shot reference interval of approximately 10 ms.
fn calibrate() -> u32 {
    unsafe {
        let mut speaker = Port::<u8>::new(0x61);
        let old = speaker.read();
        speaker.write(old & !3);
        Port::new(0x43).write(0xb0u8);
        let mut pit = Port::<u8>::new(0x42);
        pit.write(11932u16 as u8);
        pit.write((11932u16 >> 8) as u8);
        lapic(0x3e0, 3);
        lapic(0x320, 1 << 16 | 32);
        lapic(0x380, u32::MAX);
        speaker.write((old & !2) | 1);
        for _ in 0..2_000_000 {
            if speaker.read() & 32 != 0 {
                let elapsed =
                    u32::MAX - ((LAPIC.load(Relaxed) + 0x390) as *const u32).read_volatile();
                speaker.write(old);
                assert!(elapsed > 0);
                return elapsed;
            }
        }
        panic!("PIT calibration timeout")
    }
}
pub fn init() {
    tables();
    x86_64::instructions::interrupts::int3();
    let a = crate::acpi::read();
    LAPIC.store(direct(a.lapic), Relaxed);
    let mp = MP.response().unwrap();
    unsafe {
        Port::new(0x21).write(255u8);
        Port::new(0xa1).write(255u8);
        lapic(0xf0, 0x1ff);
        let io = direct(a.io) as *mut u32;
        let write = |r: u32, v: u32| {
            io.write_volatile(r);
            io.add(4).write_volatile(v)
        };
        let idx = 0x10 + 2 * (a.key - a.base);
        write(idx + 1, mp.bsp_lapic_id << 24);
        write(
            idx,
            33 | if a.flags & 3 == 3 { 1 << 13 } else { 0 }
                | if a.flags & 12 == 12 { 1 << 15 } else { 0 },
        );
    }
    let quantum = calibrate();
    log!("LAPIC calibrated: {} counts/10ms", quantum);
    QUANTUM.store(quantum.into(), Release);
    assert!(mp.cpus().len() <= 8, "maximum 8 CPUs");
    for cpu in mp.cpus() {
        if cpu.lapic_id != mp.bsp_lapic_id {
            cpu.bootstrap(secondary, 0)
        }
    }
    wait_for(|| count() == mp.cpus().len(), "AP startup");
    log!("SMP online={}", ONLINE.load(Acquire));
    arm_timer();
}
fn arm_timer() {
    lapic(0x3e0, 3);
    lapic(0x320, 0x20020);
    lapic(0x380, QUANTUM.load(Acquire) as u32);
    unsafe {
        x86_64::registers::model_specific::Efer::update(|f| {
            f.insert(x86_64::registers::model_specific::EferFlags::NO_EXECUTE_ENABLE)
        })
    }
    use x86_64::registers::control::{Cr0, Cr0Flags, Cr4, Cr4Flags};
    unsafe {
        Cr0::update(|f| f.insert(Cr0Flags::WRITE_PROTECT | Cr0Flags::TASK_SWITCHED));
        Cr4::update(|f| f.remove(Cr4Flags::FSGSBASE));
    }
}
