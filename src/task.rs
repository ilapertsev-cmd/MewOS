use crate::{arch, console::Console, space::Space, vfs};
use alloc::{collections::VecDeque, sync::Arc};
use core::{
    arch::{asm, global_asm},
    fmt::Write,
    sync::atomic::Ordering,
};
use spin::Mutex;
use x86_64::instructions::port::Port;
global_asm!(include_str!("trap.S"));

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Frame {
    high: [u64; 9],
    di: u64,
    si: u64,
    dx: u64,
    cx: u64,
    bx: u64,
    ax: u64,
    vector: u64,
    error: u64,
    ip: u64,
    cs: u64,
    flags: u64,
    sp: u64,
    ss: u64,
}
struct Process {
    pid: u64,
    argument: alloc::string::String,
    desktop: bool,
    console: Console,
    windows: alloc::collections::BTreeMap<u64, Console>,
    cpu: usize,
    space: Space,
    stacks: u16,
    files: [Option<vfs::Handle>; 8],
    client: crate::net::Client,
}
struct Thread {
    tid: u64,
    p: Arc<Mutex<Process>>,
    f: Frame,
    inbox: VecDeque<u64>,
    slot: u16,
    waiting_for: Option<u64>,
}
struct Scheduler {
    next: u64,
    next_cpu: usize,
    running: [u64; 8],
    q: VecDeque<Thread>,
}
static S: Mutex<Scheduler> = Mutex::new(Scheduler {
    next: 1,
    next_cpu: 0,
    running: [0; 8],
    q: VecDeque::new(),
});
impl Scheduler {
    fn spawn(&mut self, name: &str) -> Option<u64> {
        self.launch(name, Console::default())
    }
    fn launch(&mut self, name: &str, console: Console) -> Option<u64> {
        let (name, arg) = name.split_once(' ').unwrap_or((name, ""));
        if name == "bin/desktop"
            && (console.0.is_some() || self.q.iter().any(|t| t.p.lock().desktop))
        {
            return None;
        }
        if arg.len() > 255 {
            return None;
        }
        let (space, ip) = Space::load(&vfs::get(name)?)?;
        let cpu = self.next_cpu;
        self.next_cpu = (cpu + 1) % arch::count();
        self.thread(
            Arc::new(Mutex::new(Process {
                pid: self.next,
                argument: arg.into(),
                desktop: name == "bin/desktop",
                console,
                windows: Default::default(),
                cpu,
                space,
                stacks: 0,
                files: core::array::from_fn(|_| None),
                client: crate::net::Client::default(),
            })),
            ip,
        )
    }
    fn thread(&mut self, p: Arc<Mutex<Process>>, ip: u64) -> Option<u64> {
        if self.q.len() >= 32 {
            return None;
        }
        let mut proc = p.lock();
        let n = proc.stacks.trailing_ones();
        if n >= 16 {
            return None;
        }
        let sp = proc.space.stack(ip, n.into())?;
        proc.stacks |= 1 << n;
        drop(proc);
        let tid = self.next;
        self.next += 1;
        let f = Frame {
            ip,
            di: self.q.front().map_or(0, |t| t.tid),
            cs: 0x23,
            ss: 0x1b,
            flags: 0x202,
            sp,
            ..Frame::default()
        };
        self.q.push_back(Thread {
            tid,
            p,
            f,
            inbox: VecDeque::new(),
            slot: 1 << n,
            waiting_for: None,
        });
        Some(tid)
    }
    // Wait only on a live thread. Reject cycles before blocking.
    fn wait(&mut self, tid: u64) -> bool {
        let mut next = tid;
        loop {
            if next == self.q[0].tid {
                return false;
            }
            let Some(t) = self.q.iter().find(|t| t.tid == next) else {
                return false;
            };
            match t.waiting_for {
                Some(id) => next = id,
                None => break,
            }
        }
        self.q[0].waiting_for = Some(tid);
        true
    }
    fn syscall(&mut self, f: &Frame) -> Option<u64> {
        let t = self.q.front()?;
        match f.ax {
            1 | 4 | 5 | 20 | 36 => {
                let mut p = t.p.lock();
                let s = core::str::from_utf8(p.space.bytes(f.di, f.si)?).ok()?;
                match f.ax {
                    1 => p.console.clone().write_str(s).ok()?,
                    4 => {
                        let name = alloc::string::String::from(s);
                        let console = p.console.clone();
                        drop(p);
                        return self.launch(&name, console);
                    }
                    36 => {
                        if !p.desktop || p.windows.len() >= 8 {
                            return None;
                        }
                        let name = alloc::string::String::from(s);
                        drop(p);
                        let tty = Console::private();
                        let id = self.launch(&name, tty.clone())?;
                        self.q[0].p.lock().windows.insert(id, tty);
                        return Some(id);
                    }
                    _ => {
                        let fd = p.files.iter().position(Option::is_none)?;
                        let handle = if f.ax == 20 {
                            vfs::Handle::create(s)?
                        } else {
                            vfs::Handle::open(s)?
                        };
                        p.files[fd] = Some(handle);
                        return Some(fd as u64);
                    }
                }
            }
            2 => unsafe {
                if let Some(tty) = &t.p.lock().console.0 {
                    return Some(tty.lock().input.pop_front().unwrap_or(0) as u64);
                }
                if Port::<u8>::new(0x3fd).read() & 1 != 0 {
                    return Some(Port::<u8>::new(0x3f8).read() as u64);
                }
                if self.q.iter().any(|t| t.p.lock().desktop) {
                    return Some(0);
                }
                return Some(crate::keyboard::pop() as u64);
            },
            3 => return Some(arch::TICKS.load(Ordering::Relaxed)),
            6 => vfs::list(&mut t.p.lock().console),
            7 => {
                let mut out = t.p.lock().console.clone();
                for task in &self.q {
                    let p = task.p.lock();
                    writeln!(out, "pid={} tid={} cpu={}", p.pid, task.tid, p.cpu).ok()?;
                }
            }
            8 => return self.thread(t.p.clone(), f.di),
            9 => {
                if f.si == u64::MAX {
                    return None;
                }
                let target = self.q.iter_mut().find(|t| t.tid == f.di)?;
                if target.inbox.len() >= 16 {
                    return None;
                }
                target.inbox.push_back(f.si);
            }
            10 => return self.q.front_mut()?.inbox.pop_front(),
            11 => return Some(t.tid),
            13 => {
                let mut p = t.p.lock();
                let Process { space, files, .. } = &mut *p;
                return files
                    .get_mut(f.di as usize)?
                    .as_mut()?
                    .read(space, f.si, f.dx as usize);
            }
            14 => {
                t.p.lock().files.get_mut(f.di as usize)?.take()?;
            }
            16 => return Some(crate::mem::usage(f.di != 0)),
            17 => return t.p.lock().space.allocate(f.di),
            18 => t.p.lock().space.free(f.di)?,
            23 => return Some(arch::cpu() as u64),
            32 => crate::net::status(&mut t.p.lock().console),
            37..=39 => {
                let mut p = t.p.lock();
                if f.ax == 39 {
                    p.windows.remove(&f.di)?.0?.lock().closed = true;
                } else {
                    let tty = p.windows.get(&f.di)?;
                    if f.ax == 37 {
                        return tty.snapshot(&p.space, f.si);
                    }
                    let mut keys = tty.0.as_ref()?.lock();
                    if keys.input.len() >= 128 {
                        return None;
                    }
                    keys.input.push_back(f.si as u8);
                }
            }
            33 | 34 => {
                let p = t.p.lock();
                if !p.desktop {
                    return None;
                }
                if f.ax == 34 {
                    return crate::display::input();
                }
                crate::display::present(&p.space, f.di, f.si as usize, f.dx as usize)?;
            }
            31 => {
                let mut buf = [0u8; 512];
                let bytes = buf.get_mut(..f.si as usize)?;
                crate::virtio::random(bytes)?;
                t.p.lock().space.copy_out(f.di, bytes)?;
            }
            25 => {
                let start = u64::try_from(crate::DATE.response()?.timestamp).ok()?;
                return start.checked_add(arch::TICKS.load(Ordering::Relaxed) / 100);
            }
            30 => {
                let p = t.p.lock();
                let arg = p.argument.as_bytes();
                if arg.len() as u64 > f.si {
                    return None;
                }
                p.space.copy_out(f.di, arg)?;
                return Some(arg.len() as u64);
            }
            24 => {
                let mut p = t.p.lock();
                let Process { space, client, .. } = &mut *p;
                let name = core::str::from_utf8(space.bytes(f.di, f.si)?).ok()?;
                return client.resolve(name);
            }
            26 => t.p.lock().client.connect(f.di, f.si)?,
            27 => {
                let p = t.p.lock();
                return p.client.send(p.space.bytes(f.di, f.si)?);
            }
            28 => {
                let p = t.p.lock();
                return p.client.recv(&p.space, f.di, f.si);
            }
            29 => t.p.lock().client = crate::net::Client::default(),
            21 => {
                let mut p = t.p.lock();
                let Process { space, files, .. } = &mut *p;
                let bytes = space.bytes(f.si, f.dx.min(512))?;
                return files.get_mut(f.di as usize)?.as_mut()?.write(bytes);
            }
            22 => {
                return t
                    .p
                    .lock()
                    .files
                    .get_mut(f.di as usize)?
                    .as_mut()?
                    .seek(f.si as usize)
            }
            _ => return None,
        }
        Some(0)
    }
    fn select(&mut self, cpu: usize) -> Option<Frame> {
        let t = self
            .q
            .iter()
            .find(|t| t.waiting_for.is_none() && t.p.lock().cpu == cpu)?;
        self.running[cpu] = t.tid;
        let root = t.p.lock().space.root;
        unsafe { asm!("mov cr3, {}",in(reg)root,options(nostack)) }
        Some(t.f)
    }
}
static BOOT_ROOT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
fn idle(cpu: usize) -> Frame {
    loop {
        unsafe { asm!("sti", "hlt", "cli", options(nostack)) }
        if BOOT_ROOT.load(Ordering::Acquire) != 0 {
            if let Some(frame) = S.lock().select(cpu) {
                return frame;
            }
        }
    }
}
pub fn secondary() -> ! {
    let f = idle(arch::cpu());
    unsafe { asm!("mov rsp, {}","jmp restore",in(reg)&f,options(noreturn)) }
}
#[no_mangle]
extern "C" fn dispatch(f: &mut Frame) -> *mut Frame {
    if f.cs & 3 == 0 {
        if f.vector == 32 {
            arch::timer();
            return f;
        }
        panic!(
            "kernel exception={} error={:#x} rip={:#x} cr2={:?}",
            f.vector,
            f.error,
            f.ip,
            x86_64::registers::control::Cr2::read()
        )
    }
    let mut s = S.lock();
    let cpu = arch::cpu();
    let current = s.running[cpu];
    let index = s.q.iter().position(|t| t.tid == current).unwrap();
    s.q.rotate_left(index);
    let fault = f.vector < 32;
    let group = fault || (f.vector == 128 && f.ax == 19) || s.q[0].p.lock().console.shutdown();
    let exit = group || (f.vector == 128 && f.ax == 0);
    if fault {
        log!(
            "fault tid={} vector={} error={:#x} rip={:#x} cr2={:?}",
            s.q[0].tid,
            f.vector,
            f.error,
            f.ip,
            x86_64::registers::control::Cr2::read()
        );
    }
    if f.vector == 32 {
        arch::timer()
    } else if !exit && f.ax == 15 {
        if !s.wait(f.di) {
            f.ax = u64::MAX;
            return f;
        }
        f.ax = 0;
    } else if !exit && f.ax != 12 {
        f.ax = s.syscall(f).unwrap_or(u64::MAX);
        return f;
    } else if !exit
        && !s
            .q
            .iter()
            .skip(1)
            .any(|t| t.waiting_for.is_none() && t.p.lock().cpu == cpu)
    {
        drop(s);
        // Idle in kernel mode. A nested tick acknowledges the LAPIC only.
        unsafe { asm!("sti", "hlt", "cli", options(nostack)) }
        return f;
    }
    s.q[0].f = *f;
    let old = if exit {
        let old = s.q.pop_front().unwrap();
        {
            let mut p = old.p.lock();
            p.stacks &= !old.slot;
            if group || p.stacks == 0 {
                for window in p.windows.values() {
                    if let Some(c) = &window.0 {
                        c.lock().closed = true
                    }
                }
            }
        }
        if group {
            // Hold old.p until activate() has switched away from the dying CR3.
            s.q.retain(|t| !Arc::ptr_eq(&t.p, &old.p));
        }
        for i in 0..s.q.len() {
            if s.q[i]
                .waiting_for
                .is_some_and(|id| !s.q.iter().any(|t| t.tid == id))
            {
                let t = &mut s.q[i];
                t.f.ax = if fault { 128 + f.vector } else { 0 };
                t.waiting_for = None;
            }
        }
        if s.q.is_empty() {
            s.spawn("bin/mewsh").expect("restart shell");
        }
        Some(old)
    } else {
        s.q.rotate_left(1);
        None
    };
    if let Some(next) = s.select(cpu) {
        *f = next;
        drop(old);
    } else {
        s.running[cpu] = 0;
        unsafe { asm!("mov cr3, {}",in(reg)BOOT_ROOT.load(Ordering::Acquire),options(nostack)) }
        drop(old);
        drop(s);
        *f = idle(cpu);
    }
    f
}
pub fn start() -> ! {
    let mut s = S.lock();
    s.spawn("bin/mewsh").expect("shell ELF");
    s.spawn("bin/probe").expect("probe ELF");
    if crate::display::auto_start() {
        s.spawn("bin/desktop").expect("desktop ELF");
    }
    BOOT_ROOT.store(
        x86_64::registers::control::Cr3::read()
            .0
            .start_address()
            .as_u64(),
        Ordering::Release,
    );
    let f = s.select(0).unwrap();
    log!("enter Ring 3");
    drop(s);
    unsafe { asm!("mov rsp, {}","jmp restore",in(reg)&f,options(noreturn)) }
}
