use crate::{DIRECT, MAP};
use core::alloc::{GlobalAlloc, Layout};
use core::ptr::NonNull;
use linked_list_allocator::Heap;
use spin::Mutex;

struct KernelHeap(Mutex<Heap>);
unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        self.0
            .lock()
            .allocate_first_fit(l)
            .map_or(core::ptr::null_mut(), NonNull::as_ptr)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        self.0.lock().deallocate(NonNull::new_unchecked(p), l)
    }
}
#[global_allocator]
static HEAP: KernelHeap = KernelHeap(Mutex::new(Heap::empty()));
pub fn direct(pa: u64) -> u64 {
    DIRECT.response().unwrap().offset + pa
}

// Keep the free-list link in the released frame itself.
struct Pool {
    region: usize,
    next: u64,
    free: Option<u64>,
}
static POOL: Mutex<Pool> = Mutex::new(Pool {
    region: 0,
    next: 0,
    free: None,
});
pub fn contiguous(n: u64) -> Option<u64> {
    let mut p = POOL.lock();
    let size = n.checked_mul(4096)?;
    assert!(n > 0);
    if n == 1 {
        if let Some(a) = p.free {
            p.free = unsafe { (direct(a) as *const Option<u64>).read() };
            return Some(a);
        }
    }
    for (i, e) in MAP.response()?.entries().iter().enumerate().skip(p.region) {
        if e.type_ != limine::memmap::MEMMAP_USABLE {
            continue;
        }
        let start = if i == p.region {
            p.next.max(e.base)
        } else {
            e.base
        };
        if start.checked_add(size)? <= e.base + e.length {
            p.region = i;
            p.next = start + size;
            return Some(start);
        }
    }
    None
}
pub fn page() -> Option<u64> {
    let a = contiguous(1)?;
    unsafe { (direct(a) as *mut u8).write_bytes(0, 4096) }
    Some(a)
}
/// # Safety
/// Caller owns an unused frame returned by page(), with no live aliases.
pub unsafe fn release(a: u64) {
    let mut p = POOL.lock();
    (direct(a) as *mut Option<u64>).write(p.free);
    p.free = Some(a);
}
pub fn init() {
    let a = contiguous(512).expect("heap arena");
    unsafe { HEAP.0.lock().init(direct(a) as *mut u8, 2 << 20) }
    let x = page().unwrap();
    unsafe { release(x) }
    assert_eq!(page(), Some(x));
    unsafe { release(x) }
    log!("PMM recycle OK; heap 2 MiB");
}
