use alloc::{collections::VecDeque, sync::Arc};
use core::fmt::{self, Write};
use spin::Mutex;

#[derive(Default)]
pub struct Pty {
    pub input: VecDeque<u8>,
    output: VecDeque<u8>,
    pub closed: bool,
}
#[derive(Clone, Default)]
pub struct Console(pub Option<Arc<Mutex<Pty>>>);
impl Console {
    pub fn private() -> Self {
        Self(Some(Arc::new(Mutex::new(Pty::default()))))
    }
    pub fn shutdown(&self) -> bool {
        self.0.as_ref().is_some_and(|c| c.lock().closed)
    }
    pub fn snapshot(&self, space: &crate::space::Space, addr: u64) -> Option<u64> {
        let mut tty = self.0.as_ref()?.lock();
        let bytes = tty.output.make_contiguous();
        space.copy_out(addr, bytes)?;
        Some(bytes.len() as u64)
    }
}
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let Some(tty) = &self.0 else {
            return crate::Serial.write_str(s);
        };
        let mut tty = tty.lock();
        for b in s.bytes() {
            match b {
                12 => tty.output.clear(),
                8 => {
                    tty.output.pop_back();
                }
                10 | 32..=126 => {
                    if tty.output.len() == 4096 {
                        tty.output.pop_front();
                    }
                    tty.output.push_back(b);
                }
                _ => (),
            }
        }
        Ok(())
    }
}
