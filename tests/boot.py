import os
import select
import socket
import shutil
import subprocess
import sys
import tempfile
import time
import http.server
import threading
import ssl


class Fixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path=="/start":
            self.send_response(200)
            self.send_header("Content-Type","text/html")
            self.end_headers()
            self.wfile.write(b"<html><head><title>Fixture</title></head><body><h1>First &amp; second</h1><a href='/check'>Follow</a></body></html>")
            return
        if self.path != "/check":
            self.send_error(404)
            return
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"MewNet response: " + proof)


def check(vm, monitor, mode):
    log = bytearray()
    deadline = time.monotonic() + 75

    def expect(pattern, command=None):
        if command:
            vm.stdin.write(command + b"\r")
            vm.stdin.flush()
        while pattern not in log:
            if not select.select([vm.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
                raise TimeoutError(pattern[:80])
            data = os.read(vm.stdout.fileno(), 8192)
            if not data:
                raise RuntimeError("VM stopped")
            log.extend(data)
            if b"PANIC" in log or b"user panic" in log:
                raise RuntimeError("panic")
            if b"fetch: " in log and b"TLS error:" not in log and pattern!=b"verification or protocol failure":
                raise RuntimeError("fetch failed")
        del log[:log.index(pattern) + len(pattern)]

    try:
        expect(b"MewKernel UEFI")
        expect(b"PMM recycle OK")
        expect(b"IDT int3 OK")
        expect(b"PCI ECAM" if "q35" in sys.argv else b"PCI CF8")
        expect(b"LAPIC calibrated")
        cpus = sys.argv[sys.argv.index("-smp")+1]
        expect(b"SMP online=" + cpus.encode())
        if int(cpus) > 1:
            expect(b"AP checksum completed")
        expect(b"initramfs CRC32 OK")
        expect(b"FAT32 mounted")
        expect(b"VirtIO Net MAC")
        expect(b"MewShell")
        expect(b"Ring3 preemption + IPC OK cpu=" + (b"1" if int(cpus)>1 else b"0"))
        if mode=="rw":
            expect(b"FAT32 write + seek OK", b"run bin/iotest")
            expect(b"saved\n", b"write disk/NOTE.TXT long-line")
            expect(b"saved\n", b"write disk/NOTE.TXT durable")
            expect(b"create refused", b"write motd blocked")
            return
        if mode=="reboot":
            expect(b"durable\n",b"cat disk/NOTE.TXT")
            expect(b"a"*510+b"test"+b"a"*1023,b"cat disk/TEST.TXT")
            return
        expect(b"create refused",b"write disk/DISK.TXT blocked")
        expect(b"bin/hello", b"ls")
        expect(b"Welcome to MewOS.", b"cat motd")
        expect(b"Read via VirtIO and FAT32.", b"cat disk/DISK.TXT")
        expect(b"x"*1400+b"end-of-chain", b"cat disk/CHAIN.TXT")
        expect(b"cannot open", b"run motd")
        expect(b"vector=14 error=0x5", b"run bin/fault")
        expect(b"vector=6 ", b"run bin/stress")
        expect(b"128 cycles: frames + heap balanced")
        expect(b"Hello from a MewOS process!", b"run bin/hello")
        expect(b"1413 bytes in CHAIN.TXT", b"run bin/count")
        expect(b"pid=1 tid=1", b"ps")
        expect(b"HTTP/1.0 200", f"get 10.0.2.2:{httpd.server_port}/check".encode())
        expect(b"MewNet response: " + proof)
        expect(b"HTTP stream ended")
        expect(b"MewNet DHCP 10.0.2.15/24",b"net")
        expect(b"TLS error: invalid peer certificate", f"run bin/fetch 10.0.2.2:{tlsd.server_port}/check".encode())
        expect(b"verification or protocol failure")
        print("PASS: self-signed TLS peer rejected")
        expect(b"Fixture",f"run bin/browser http://10.0.2.2:{httpd.server_port}/start".encode())
        expect(b"First & second")
        expect(b"[1] Follow")
        expect(b"Address > ")
        expect(b"MewNet response: "+proof,b"1")
        expect(b"Address > ")
        expect(b"First & second",b":back")
        expect(b"Address > ")
        expect(b"Tab 2/2",b":new")
        expect(b"Address > ")
        expect(b"mew> ",b":quit")
        print("PASS: MewBrowser HTML, entity decoding, hyperlink, back and tabs")
        if os.getenv("MEW_INTERNET"):
            expect(b"IPv4 resolved",b"get example.org/")
            expect(b"HTTP/")
            expect(b"Example Domain")
            expect(b"HTTP stream ended")
            print("PASS: external DNS + HTTP example.org")
            expect(b"TLS 1.3 certificate verified",b"run bin/fetch example.org/")
            expect(b"Example Domain")
            expect(b"HTTPS complete")
            print("PASS: external verified HTTPS example.org")
            expect(b"Example Domain", b"run bin/browser https://example.org/")
            expect(b"Address > ")
            expect(b"mew> ",b":quit")
            print("PASS: MewBrowser external page")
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


def boot(args, tmp, mode):
    monitor = tmp + "/monitor-" + mode
    with subprocess.Popen(args + ["-monitor", "unix:" + monitor + ",server=on,wait=off"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as vm:
        try:
            check(vm, monitor,mode)
        finally:
            vm.kill()


with tempfile.TemporaryDirectory() as tmp:
    args = sys.argv[1:]
    proof = os.urandom(16).hex().encode()
    key,cert=tmp+"/key.pem",tmp+"/cert.pem"
    subprocess.run(["openssl","req","-x509","-newkey","ec","-pkeyopt","ec_paramgen_curve:prime256v1",
                    "-nodes","-keyout",key,"-out",cert,"-days","1","-subj","/CN=test",
                    "-addext","subjectAltName=IP:10.0.2.2","-addext","basicConstraints=CA:FALSE"],
                    check=True,stderr=subprocess.DEVNULL)
    ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(cert,key)
    with http.server.HTTPServer(("127.0.0.1",0), Fixture) as httpd, http.server.HTTPServer(("127.0.0.1",0), Fixture) as tlsd:
        tlsd.socket=ctx.wrap_socket(tlsd.socket,server_side=True)
        threading.Thread(target=tlsd.serve_forever,daemon=True).start()
        threading.Thread(target=httpd.serve_forever,daemon=True).start()
        try:
            boot(args,tmp,"ro")
        finally:
            httpd.shutdown()
            tlsd.shutdown()
    image = tmp + "/fat.img"
    shutil.copyfile("build/disk.img",image)
    index = args.index("file=build/disk.img,format=raw,readonly=on,id=disk,if=none")
    args[index] = f"file={image},format=raw,id=disk,if=none"
    boot(args,tmp,"rw")
    subprocess.run(["fsck.fat","-n",image],check=True)
    assert subprocess.check_output(["mtype","-i",image,"::NOTE.TXT"])==b"durable\n"
    args[index] += ",readonly=on"
    boot(args,tmp,"reboot")
    print("PASS: FAT32 create, seek, truncate, fsck and persistence after reboot")
