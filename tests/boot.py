import os
import select
import socket
import subprocess
import sys
import tempfile
import time


def check(vm, monitor):
    log = bytearray()
    deadline = time.monotonic() + 45

    def expect(pattern, command=None):
        if command:
            vm.stdin.write(command + b"\r")
            vm.stdin.flush()
        while pattern not in log:
            if not select.select([vm.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
                raise TimeoutError(pattern)
            data = os.read(vm.stdout.fileno(), 8192)
            if not data:
                raise RuntimeError("VM stopped")
            log.extend(data)
            if b"PANIC" in log or b"user panic" in log:
                raise RuntimeError("panic")
        del log[:log.index(pattern) + len(pattern)]

    try:
        expect(b"MewKernel UEFI")
        expect(b"PMM recycle OK")
        expect(b"IDT int3 OK")
        cpus = sys.argv[sys.argv.index("-smp")+1]
        expect(b"SMP online=" + cpus.encode())
        if int(cpus) > 1:
            expect(b"AP checksum completed")
        expect(b"initramfs CRC32 OK")
        expect(b"FAT32 mounted")
        expect(b"MewShell")
        expect(b"Ring3 preemption + IPC OK")
        expect(b"bin/hello", b"ls")
        expect(b"Welcome to MewOS.", b"cat motd")
        expect(b"Read via VirtIO and FAT32.", b"cat disk/DISK.TXT")
        expect(b"x"*1400+b"end-of-chain", b"cat disk/CHAIN.TXT")
        expect(b"cannot open", b"run motd")
        expect(b"vector=14 error=0x5", b"run bin/fault")
        expect(b"vector=6 ", b"run bin/stress")
        expect(b"128 cycles: frames + heap balanced")
        expect(b"Hello from a MewOS process!", b"run bin/hello")
        expect(b"pid=1 tid=1", b"ps")
        with socket.socket(socket.AF_UNIX) as s:
            s.connect(monitor)
            for key in ["h", "e", "l", "p", "ret"]:
                s.sendall(f"sendkey {key} 20\n".encode())
                time.sleep(0.08)
            expect(b"cat PATH")
        print("PASS: UEFI, SMP, memory, Ring3, IPC, ELF, VFS, VirtIO/FAT32, PS/2")
    except Exception:
        print(log[-1500:].decode(errors="replace"))
        raise


with tempfile.TemporaryDirectory() as tmp:
    monitor = tmp + "/monitor"
    with subprocess.Popen(sys.argv[1:] + ["-monitor", "unix:" + monitor + ",server=on,wait=off"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as vm:
        try:
            check(vm, monitor)
        finally:
            vm.kill()
