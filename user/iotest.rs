#![no_std]
#![no_main]
extern crate api;
use api::*;
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let path = b"disk/TEST.TXT";
    let fd = text(20, path);
    if fd == u64::MAX {
        write(b"disk is not writable\n");
        exit()
    }
    let data = [b'a'; 1537];
    assert!(write_all(fd, &data));
    assert_eq!(call(22, fd, 510), 510);
    assert!(write_all(fd, b"test"));
    assert_eq!(call(22, fd, 510), 510);
    let mut b = [0; 2];
    assert_eq!(read(fd, &mut b), 2);
    assert_eq!(&b, b"te");
    assert_eq!(read(fd, &mut b), 2);
    assert_eq!(&b, b"st");
    assert_eq!(call(14, fd, 0), 0);
    let ro = text(5, path);
    assert!(!write_all(ro, b"overwrite"));
    assert_eq!(call(14, ro, 0), 0);
    write(b"FAT32 write + seek OK\n");
    exit()
}
