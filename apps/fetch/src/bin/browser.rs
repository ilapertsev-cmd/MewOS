#![no_std]
#![no_main]
extern crate alloc;
#[path = "../runtime.rs"]
mod runtime;
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use api::{call, write};
use html5gum::{Token, Tokenizer};

const WIDTH: usize = 66;
#[derive(Default)]
struct Page {
    lines: Vec<String>,
    links: Vec<String>,
    top: usize,
}
fn resolve(url: &str, link: &str) -> Option<String> {
    if link.is_empty() || link.len() > 512 || !link.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    if link.starts_with("https://") || link.starts_with("http://") {
        return Some(link.into());
    }
    if link.contains(':') || link.starts_with('#') {
        return None;
    }
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split('/').next()?;
    let dir = rest.rsplit_once('/').map_or(host, |(left, _)| left);
    let s = if link.starts_with("//") {
        format!("{scheme}:{link}")
    } else if link.starts_with('/') {
        format!("{scheme}://{host}{link}")
    } else {
        format!("{scheme}://{dir}/{link}")
    };
    (s.len() <= 512).then_some(s)
}
impl Page {
    fn line(&mut self) {
        if self.lines.last().is_none_or(|s| !s.is_empty()) {
            self.lines.push(String::new())
        }
    }
    fn words(&mut self, src: &[u8]) {
        for word in src
            .split(|c| c.is_ascii_whitespace())
            .filter(|w| !w.is_empty())
        {
            if self.lines.len() >= 256 {
                return;
            }
            if self
                .lines
                .last()
                .is_none_or(|l| l.len() + word.len() + 1 > WIDTH)
            {
                self.line()
            }
            for block in word.chunks(WIDTH) {
                if self.lines.len() >= 256 {
                    return;
                }
                if self.lines.last().is_some_and(|l| l.len() == WIDTH) {
                    self.line()
                }
                let l = self.lines.last_mut().unwrap();
                if !l.is_empty() {
                    l.push(' ')
                }
                for &c in block {
                    l.push(if c.is_ascii_graphic() { c as char } else { '?' })
                }
            }
        }
    }
    fn load(url: &str) -> Result<Self, &'static str> {
        let bytes = runtime::fetch(url, false)?;
        let i = bytes
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("Malformed HTTP")?;
        let head = core::str::from_utf8(&bytes[..i]).map_err(|_| "Bad headers")?;
        let code = head
            .split_ascii_whitespace()
            .nth(1)
            .ok_or("No HTTP status")?;
        let mut page = Self::default();
        page.words(format!("HTTP {code}").as_bytes());
        page.line();
        let mut hidden: Option<Vec<u8>> = None;
        for token in Tokenizer::new(&bytes[i + 4..]).flatten() {
            if page.lines.len() >= 256 {
                break;
            }
            match token {
                Token::StartTag(t) if hidden.is_none() => {
                    let name = t.name.as_slice();
                    if matches!(name, b"script" | b"style" | b"template") {
                        hidden = Some(t.name.0);
                    } else if matches!(
                        name,
                        b"p" | b"h1"
                            | b"h2"
                            | b"h3"
                            | b"li"
                            | b"br"
                            | b"div"
                            | b"article"
                            | b"tr"
                            | b"title"
                            | b"body"
                    ) {
                        page.line();
                    } else if name == b"a" && page.links.len() < 32 {
                        if let Some((_, href)) =
                            t.attributes.iter().find(|(k, _)| k.as_slice() == b"href")
                        {
                            if let Some(link) = core::str::from_utf8(&href.value)
                                .ok()
                                .and_then(|s| resolve(url, s))
                            {
                                page.links.push(link);
                                page.words(format!("[{}]", page.links.len()).as_bytes())
                            }
                        }
                    }
                }
                Token::EndTag(t) if hidden.as_deref() == Some(t.name.as_slice()) => hidden = None,
                Token::String(s) if hidden.is_none() => page.words(&s.value),
                _ => (),
            }
        }
        Ok(page)
    }
}
#[derive(Default)]
struct Tab {
    history: Vec<String>,
    index: usize,
    page: Page,
}
impl Tab {
    fn url(&self) -> &str {
        self.history.get(self.index).map_or("", String::as_str)
    }
    fn navigate(&mut self, addr: &str) {
        if addr.is_empty() || addr.len() > 512 {
            return;
        }
        let url = if addr.contains("://") {
            String::from(addr)
        } else {
            format!("https://{addr}")
        };
        self.history.truncate(self.index + 1);
        if self.history.len() == 16 {
            self.history.remove(0);
        }
        self.history.push(url);
        self.index = self.history.len() - 1;
        self.reload();
    }
    fn reload(&mut self) {
        write(b"\x0cMewBrowser  /  Loading...\n");
        self.page = Page::load(self.url()).unwrap_or_else(|e| Page {
            lines: vec![format!("Network error: {e}")],
            ..Default::default()
        });
    }
}
fn input() -> String {
    let mut line = String::new();
    loop {
        match call(2, 0, 0) as u8 {
            0 => {
                call(12, 0, 0);
            }
            10 | 13 => return line,
            8 | 127 if !line.is_empty() => {
                line.pop();
                write(b"\x08")
            }
            c @ 32..=126 if line.len() < 200 => {
                line.push(c as char);
                write(&[c])
            }
            _ => (),
        }
    }
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let first = runtime::init();
    let mut tabs = vec![Tab::default()];
    let mut selected = 0;
    let mut bookmarks: Vec<String> = Vec::new();
    if !first.is_empty() {
        tabs[0].navigate(&first)
    }
    loop {
        let total = tabs.len();
        let t = &mut tabs[selected];
        write(
            format!(
                "\x0cMewBrowser Experimental   Tab {}/{}\n{}\n\n",
                selected + 1,
                total,
                t.url()
            )
            .as_bytes(),
        );
        for l in t.page.lines.iter().skip(t.page.top).take(16) {
            write(l.as_bytes());
            write(b"\n");
        }
        write(b"\nURL or link number | :back :forward :up :down :history\n:new :tab :close :star :stars :quit\nAddress > ");
        let line = input();
        match line.as_str() {
            ":quit" => api::exit(),
            ":new" if total < 4 => {
                tabs.push(Tab::default());
                selected = total
            }
            ":tab" => selected = (selected + 1) % total,
            ":close" if total > 1 => {
                tabs.remove(selected);
                selected = selected.min(total - 2)
            }
            ":up" => t.page.top = t.page.top.saturating_sub(14),
            ":down" => t.page.top = (t.page.top + 14).min(t.page.lines.len().saturating_sub(1)),
            ":back" if t.index > 0 => {
                t.index -= 1;
                t.reload()
            }
            ":forward" if t.index + 1 < t.history.len() => {
                t.index += 1;
                t.reload()
            }
            ":star" if bookmarks.len() < 16 && !t.url().is_empty() => {
                bookmarks.push(t.url().to_string())
            }
            ":stars" | ":history" => {
                let entries = if line == ":stars" {
                    &bookmarks
                } else {
                    &t.history
                };
                let lines = entries
                    .iter()
                    .enumerate()
                    .map(|(i, s)| format!("[{}] {s}", i + 1))
                    .collect();
                t.page = Page {
                    lines,
                    links: entries.clone(),
                    top: 0,
                };
            }
            s if s.starts_with(':') => (),
            s => {
                if let Ok(id) = s.parse::<usize>() {
                    if let Some(link) = id.checked_sub(1).and_then(|i| t.page.links.get(i)).cloned()
                    {
                        t.navigate(&link)
                    }
                } else {
                    t.navigate(s)
                }
            }
        }
    }
}
