#![no_std]
#![no_main]
extern crate api;
use api::{call, text, write};
use noto_sans_mono_bitmap::{get_raster, FontWeight, RasterHeight};
const W: usize = 1024;
const H: usize = 768;
const TEAL: u32 = 0x44e5ca;
const NAMES: [&[u8]; 5] = [b"Terminal", b"Files", b"Monitor", b"Edit", b"Browser"];
const BINS: [&[u8]; 5] = [
    b"bin/mewsh",
    b"bin/files",
    b"bin/monitor",
    b"bin/edit",
    b"bin/browser",
];
struct Canvas([u32; W * H]);
static mut SURFACE: Canvas = Canvas([0; W * H]);
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let m = 0xff00ff;
    ((((a & m) * (256 - t) + (b & m) * t) >> 8) & m)
        | ((((a & 0xff00) * (256 - t) + (b & 0xff00) * t) >> 8) & 0xff00)
}
impl Canvas {
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: u32) {
        if x >= W {
            return;
        }
        for row in y..(y + h).min(H) {
            self.0[row * W + x..row * W + (x + w).min(W)].fill(c)
        }
    }
    fn panel(&mut self, x: usize, y: usize, w: usize, h: usize, c: u32) {
        for i in 0..h {
            let r = match i.min(h - i - 1) {
                0 => 7,
                1 => 5,
                2 => 3,
                3 | 4 => 2,
                5..=7 => 1,
                _ => 0,
            };
            self.rect(x + r, y + i, w - r * 2, 1, c);
        }
    }
    fn label(&mut self, x: usize, y: usize, s: &[u8], c: u32, bold: bool) {
        for (i, &ch) in s.iter().enumerate() {
            let font = if bold {
                FontWeight::Bold
            } else {
                FontWeight::Regular
            };
            let Some(r) = get_raster(ch as char, font, RasterHeight::Size16) else {
                continue;
            };
            let left = x + i * 9;
            if left + r.width() > W || y + r.height() > H {
                break;
            }
            for (dy, line) in r.rows().enumerate() {
                for (dx, &alpha) in line.iter().enumerate() {
                    let p = &mut self.0[(y + dy) * W + left + dx];
                    *p = mix(*p, c, alpha as u32);
                }
            }
        }
    }
    fn wallpaper(&mut self, light: bool) {
        let (bg, edge) = if light {
            (0xdce9ef, 0x82c9ca)
        } else {
            (0x0b1323, 0x194263)
        };
        for y in 0..H {
            let band = mix(bg, edge, (y / 5) as u32);
            self.0[y * W..y * W + W].fill(band);
            for (k, color) in [
                (0, 0x187c83),
                (115, 0x166071),
                (194, 0x14435e),
                (290, 0x10273e),
            ] {
                let left = 1170 + k - (y * 13 / 10);
                if left < W {
                    self.rect(
                        left,
                        y,
                        W - left,
                        1,
                        if light {
                            mix(color, 0xffffff, 161)
                        } else {
                            color
                        },
                    );
                }
            }
        }
    }
    fn logo(&mut self) {
        for i in 0..18 {
            self.rect(20, 12 + i, 4, 1, TEAL);
            self.rect(42, 12 + i, 4, 1, TEAL);
            if i < 12 {
                self.rect(20 + i, 12 + i, 4, 1, TEAL);
                self.rect(42 - i, 12 + i, 4, 1, TEAL);
            }
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Window {
    app: usize,
    id: u64,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    desk: usize,
}
impl Window {
    fn draw(&self, c: &mut Canvas, active: bool, light: bool) {
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        let fg = if light { 0x173148 } else { 0xd6e8f4 };
        c.panel(x + 4, y + 7, w, h, 0x0a1422);
        c.panel(x, y, w, h, if active { TEAL } else { 0x42546c });
        c.panel(
            x + 1,
            y + 1,
            w - 2,
            h - 2,
            if light { 0xf6fafc } else { 0x101c2c },
        );
        c.panel(
            x + 1,
            y + 1,
            w - 2,
            36,
            if light { 0xd6e6ef } else { 0x1d2c40 },
        );
        c.label(x + 17, y + 11, NAMES[self.app], fg, true);
        c.label(x + w - 28, y + 10, b"x", fg, true);
        c.rect(x + w - 16, y + h - 8, 8, 2, 0x7295a9);
        let mut buf = [0; 4096];
        let n = call(37, self.id, buf.as_mut_ptr() as u64) as usize;
        if n > buf.len() {
            return;
        }
        let cols = (w - 32) / 9;
        let rows = (h - 62) / 18;
        let mut lines = [0usize; 4097];
        let (mut line, mut col) = (0, 0);
        for (i, &b) in buf[..n].iter().enumerate() {
            col += 1;
            if b == 10 || col == cols {
                line += 1;
                lines[line] = i + 1;
                col = 0
            }
        }
        let first = (line + 1).saturating_sub(rows);
        for j in first..=line {
            let end = if j == line { n } else { lines[j + 1] };
            let s = &buf[lines[j]..end];
            c.label(
                x + 16,
                y + 48 + 18 * (j - first),
                s.strip_suffix(b"\n").unwrap_or(s),
                fg,
                false,
            );
        }
        if active && matches!(self.app, 0 | 1 | 3) {
            c.rect(x + 16 + 9 * col, y + 49 + (line - first) * 18, 2, 14, TEAL)
        }
    }
}
struct Desktop {
    windows: [Window; 8],
    n: usize,
    desk: usize,
    light: bool,
    drag: Option<(usize, usize, bool)>,
}
impl Desktop {
    fn open(&mut self, app: usize) {
        if self.n >= 8 {
            return;
        }
        let id = text(36, BINS[app]);
        if id == u64::MAX {
            return;
        }
        let (x, y, w, h) = match app {
            0 => (78, 112, 550, 340),
            2 => (635, 218, 338, 365),
            4 => (157, 80, 710, 550),
            _ => (150 + self.n * 32, 85 + self.n * 25, 430, 440),
        };
        self.windows[self.n] = Window {
            app,
            id,
            x,
            y,
            w,
            h,
            desk: self.desk,
        };
        self.n += 1;
    }
    fn active(&self) -> Option<usize> {
        self.windows[..self.n]
            .iter()
            .rposition(|w| w.desk == self.desk)
    }
    fn click(&mut self, x: usize, y: usize) {
        if y < 42 {
            if x > 888 {
                self.light = !self.light
            } else if (152..244).contains(&x) {
                self.desk = usize::from(x >= 198)
            }
            return;
        }
        if (700..750).contains(&y) && (225..800).contains(&x) {
            self.open((x - 225) / 115);
            return;
        }
        let Some(i) = self.windows[..self.n].iter().rposition(|w| {
            w.desk == self.desk && (w.x..w.x + w.w).contains(&x) && (w.y..w.y + w.h).contains(&y)
        }) else {
            return;
        };
        let w = self.windows[i];
        self.windows[i..self.n].rotate_left(1);
        if y < w.y + 36 && x > w.x + w.w - 42 {
            call(39, w.id, 0);
            self.n -= 1;
        } else if y < w.y + 36 {
            self.drag = Some((x - w.x, y - w.y, false))
        } else if x > w.x + w.w - 24 && y > w.y + w.h - 24 {
            self.drag = Some((w.x, w.y, true))
        }
    }
    fn draw(&self, c: &mut Canvas, x: usize, y: usize) {
        c.wallpaper(self.light);
        c.rect(0, 0, W, 42, 0x0d1828);
        c.logo();
        c.label(60, 13, b"MewOS", 0xf4faff, true);
        for i in 0..2 {
            let left = 154 + i * 46;
            if i == self.desk {
                c.panel(left, 7, 40, 28, 0x204550)
            }
            c.label(
                left + 12,
                13,
                if i == 0 { b"01" } else { b"02" },
                TEAL,
                true,
            );
        }
        c.label(
            916,
            13,
            if self.light {
                b"Dark mode"
            } else {
                b"Light mode"
            },
            0xccdfed,
            false,
        );
        for (i, w) in self.windows[..self.n].iter().enumerate() {
            if w.desk == self.desk {
                w.draw(c, self.active() == Some(i), self.light)
            }
        }
        c.panel(217, 691, 591, 62, 0x0d1828);
        for (i, name) in NAMES.iter().enumerate() {
            let left = 225 + 115 * i;
            c.panel(left, 700, 110, 44, 0x1d3046);
            c.label(left + 55 - name.len() * 9 / 2, 714, name, 0xeaf5ff, true);
            if self.windows[..self.n]
                .iter()
                .any(|w| w.desk == self.desk && w.app == i)
            {
                c.rect(left + 42, 740, 26, 2, TEAL)
            }
        }
        for dy in 0..18 {
            c.rect(x, y + dy, 1 + dy * 2 / 3, 1, 0x07121e);
            if dy > 2 && dy < 16 {
                c.rect(x + 1, y + dy, dy * 2 / 3 - 1, 1, 0xffffff)
            }
        }
    }
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let mut desktop = Desktop {
        windows: [Window::default(); 8],
        n: 0,
        desk: 0,
        light: false,
        drag: None,
    };
    desktop.open(0);
    desktop.open(2);
    let canvas = unsafe { &mut *core::ptr::addr_of_mut!(SURFACE) };
    let mut prev = u64::MAX;
    let mut last = 0;
    loop {
        let event = call(34, 0, 0);
        if event == u64::MAX {
            write(b"display unavailable\n");
            api::exit()
        }
        let x = (event & 65535) as usize;
        let y = ((event >> 16) & 65535) as usize;
        let key = event >> 40;
        let now = call(3, 0, 0);
        if key == 27 {
            write(b"Desktop closed\n");
            api::exit()
        }
        if key != 0 {
            if let Some(i) = desktop.active() {
                call(38, desktop.windows[i].id, key);
            }
        }
        if event & (1 << 32) == 0 {
            desktop.drag = None
        } else if prev & (1 << 32) == 0 {
            desktop.click(x, y)
        } else if let Some((a, b, resize)) = desktop.drag {
            let w = &mut desktop.windows[desktop.n - 1];
            if resize {
                w.w = x.saturating_sub(a).clamp(250, W - a);
                w.h = y.saturating_sub(b).clamp(140, 687 - b);
            } else {
                w.x = x.saturating_sub(a).min(W - w.w);
                w.y = y.saturating_sub(b).clamp(44, 687 - w.h);
            }
        }
        if event != prev || now.wrapping_sub(last) >= 20 {
            desktop.draw(canvas, x, y);
            let mut result = 33u64;
            unsafe {
                core::arch::asm!("int 0x80",inout("rax")result,in("rdi")canvas.0.as_ptr(),in("rsi")W,in("rdx")H)
            }
            if result != 0 {
                write(b"presentation failed\n");
                api::exit()
            }
            if prev == u64::MAX {
                write(b"MewDesktop ready\n")
            }
            prev = event;
            last = now;
        }
        call(12, 0, 0);
    }
}
