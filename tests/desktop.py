import os
import select
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def verify(vm, path):
    log = bytearray()
    def expect(pattern):
        while pattern not in log:
            if not select.select([vm.stdout], [], [], 20)[0]:
                raise TimeoutError(pattern, log[-500:])
            data = os.read(vm.stdout.fileno(), 8192)
            log.extend(data)
            if not data or any(p in log for p in (b"PANIC", b"user panic", b"fault tid=")):
                raise RuntimeError(log[-500:])
        del log[:log.index(pattern) + len(pattern)]

    expect(b"VirtIO GPU 1024x768")
    expect(b"VirtIO Input ready")
    expect(b"Ring3 preemption + IPC OK")
    vm.stdin.write(b"run bin/desktop\r")
    vm.stdin.flush()
    expect(b"MewDesktop ready")
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(path)
        s.settimeout(10)
        def prompt():
            buf = bytearray()
            while not buf.endswith(b"(qemu) "):
                data = s.recv(4096)
                if not data:
                    raise EOFError
                buf.extend(data)
        prompt()
        def hmp(cmd):
            s.sendall(cmd.encode()+b"\n")
            prompt()
        def screenshot(name):
            time.sleep(0.65)
            out = Path("build", name+".ppm")
            out.unlink(missing_ok=True)
            hmp("screendump "+str(out))
            pixels = out.read_bytes().split(b"\n",3)[3]
            assert len(pixels)==1024*768*3
            return pixels
        initial = screenshot("desktop")
        assert initial.count(bytes.fromhex("44e5ca"))>900
        hmp("mouse_move -60 -65")
        time.sleep(0.2)
        hmp("mouse_button 1")
        time.sleep(0.25)
        hmp("mouse_button 0")
        time.sleep(0.25)
        for key in ["p","s","ret"]:
            hmp("sendkey "+key)
            time.sleep(0.15)
        after = screenshot("terminal")
        def region(frame):
            return b"".join(frame[(y*1024+80)*3:(y*1024+580)*3] for y in range(210,390))
        assert region(initial)!=region(after), "terminal did not update"
        hmp("sendkey esc")
        expect(b"Desktop closed")
        vm.stdin.write(b"ps\r")
        vm.stdin.flush()
        expect(b"pid=1 tid=1")
        print("PASS: VirtIO GPU, mouse focus, terminal command, desktop exit")


with tempfile.TemporaryDirectory() as tmp:
    monitor=tmp+"/hmp"
    with subprocess.Popen(sys.argv[1:]+["-monitor","unix:"+monitor+",server=on,wait=off"],
                          stdin=subprocess.PIPE,stdout=subprocess.PIPE) as vm:
        try:
            verify(vm,monitor)
        finally:
            vm.kill()
