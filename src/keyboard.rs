use spin::Mutex;
struct Keys {
    data: [u8; 64],
    head: usize,
    len: usize,
    shift: u8,
}
static KEYS: Mutex<Keys> = Mutex::new(Keys {
    data: [0; 64],
    head: 0,
    len: 0,
    shift: 0,
});
pub fn push(code: u8) {
    let mut k = KEYS.lock();
    match code {
        42 => k.shift |= 1,
        54 => k.shift |= 2,
        170 => k.shift &= !1,
        182 => k.shift &= !2,
        _ if code < 58 && k.len < 64 => {
            let map = if k.shift != 0 {
                b"\0\x1b!@#$%^&*()_+\x08\tQWERTYUIOP{}\n\0ASDFGHJKL:\"~\0|ZXCVBNM<>?\0*\0 "
            } else {
                b"\0\x1b1234567890-=\x08\tqwertyuiop[]\n\0asdfghjkl;'`\0\\zxcvbnm,./\0*\0 "
            };
            let b = map[code as usize];
            if b != 0 {
                let tail = (k.head + k.len) % 64;
                k.data[tail] = b;
                k.len += 1
            }
        }
        _ => (),
    }
}
pub fn pop() -> u8 {
    let mut k = KEYS.lock();
    if k.len == 0 {
        return 0;
    }
    let b = k.data[k.head];
    k.head = (k.head + 1) % 64;
    k.len -= 1;
    b
}
