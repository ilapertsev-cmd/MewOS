LIMINE := ee5d29cd0a8034612dcd1df3f00052480db785c5
.DEFAULT_GOAL := iso
OVMF ?= $(firstword $(wildcard /usr/share/OVMF/OVMF_CODE.fd /usr/share/OVMF/OVMF_CODE_4M.fd))
CPUS ?= 2
.PHONY: iso run test
PROGRAMS := mewsh probe hello fault reply stress crash iotest count fetch monitor edit files desktop browser
build/root/bin/desktop: apps/desktop/Cargo.toml apps/desktop/Cargo.lock apps/desktop/src/main.rs $(wildcard libmew/*.rs)
	mkdir -p build/root/bin
	RUSTFLAGS='-C relocation-model=static' cargo build --locked --release --manifest-path apps/desktop/Cargo.toml --target-dir target/desktop
	cp target/desktop/x86_64-unknown-none/release/desktop $@
FETCH_FLAGS := -C relocation-model=static --cfg getrandom_backend="custom" --cfg curve25519_dalek_backend="serial" $(foreach lib,aes sha2 chacha20 poly1305 polyval,--cfg $(lib)_backend="soft")
build/html5gum/Cargo.toml: tools/html5gum.py
	python3 $<
build/root/bin/fetch build/root/bin/browser &: apps/fetch/Cargo.toml apps/fetch/Cargo.lock $(wildcard apps/fetch/src/*.rs apps/fetch/src/bin/*.rs libmew/*.rs) build/html5gum/Cargo.toml
	mkdir -p build/root/bin
	RUSTFLAGS='$(FETCH_FLAGS)' cargo build --locked --release --manifest-path apps/fetch/Cargo.toml --target-dir target/https
	cp target/https/x86_64-unknown-none/release/fetch target/https/x86_64-unknown-none/release/browser build/root/bin/
RUST = rustc --edition 2021 --target x86_64-unknown-none -C opt-level=s -C relocation-model=static
build/libmew.rlib build/libmew.a &: $(wildcard libmew/*.rs)
	mkdir -p build
	$(RUST) --crate-name mew --crate-type rlib,staticlib --out-dir build libmew/lib.rs
build/root/bin/count: user/count.c libmew/mew.h build/libmew.a
	mkdir -p build/root/bin
	clang --target=x86_64-none-elf -ffreestanding -fno-stack-protector -mno-red-zone -mgeneral-regs-only -Os -Ilibmew -c $< -o build/count.o
	ld.lld -static --gc-sections -s -o $@ build/count.o build/libmew.a
build/root/bin/%: user/%.rs build/libmew.rlib
	mkdir -p build/root/bin
	$(RUST) -C strip=symbols --extern api=build/libmew.rlib -o $@ $<
iso: $(addprefix build/root/bin/,$(PROGRAMS))
	cargo build --release --locked
	mkdir -p build/iso/EFI/BOOT
	cp motd build/root/
	tar --format=ustar -cf build/iso/init.tar -C build/root motd $(addprefix bin/,$(PROGRAMS))
	test -d build/limine || git clone -b v9.x-binary --depth 1 https://github.com/limine-bootloader/limine.git build/limine
	git -C build/limine cat-file -e $(LIMINE) || git -C build/limine fetch --depth 1 origin $(LIMINE)
	git -C build/limine checkout -q $(LIMINE)
	cp build/limine/BOOTX64.EFI build/iso/EFI/BOOT/
	cp build/html5gum/LICENSE build/iso/LICENSE-html5gum
	cp build/limine/limine-uefi-cd.bin build/limine/LICENSE limine.conf target/x86_64-unknown-none/release/mewkernel build/iso/
	python3 tools/notices.py
	python3 -c 'import zlib;print("    module_cmdline: %08x"%zlib.crc32(open("build/iso/init.tar","rb").read()))' >> build/iso/limine.conf
	xorriso -as mkisofs -quiet -e limine-uefi-cd.bin -no-emul-boot -isohybrid-gpt-basdat -o build/mew.new.iso build/iso
	mv build/mew.new.iso build/mew.iso

build/disk.img: disk.txt Makefile
	mkdir -p build
	rm -f build/disk.tmp
	truncate -s 64M build/disk.tmp
	mkfs.fat -F 32 build/disk.tmp
	mcopy -i build/disk.tmp disk.txt ::DISK.TXT
	python3 -c 'print("x"*1400+"end-of-chain")' > build/chain.txt
	mcopy -i build/disk.tmp build/chain.txt ::CHAIN.TXT
	mv build/disk.tmp $@

MACHINE ?= pc
DISK_MODE = readonly=on
QEMU = qemu-system-x86_64 -machine $(MACHINE) -cpu max -m 256M -smp $(CPUS) -display none -serial stdio -no-reboot -drive if=pflash,format=raw,readonly=on,file=$(OVMF) -cdrom build/mew.iso -drive file=build/disk.img,format=raw,$(DISK_MODE),id=disk,if=none -device virtio-blk-pci,drive=disk,disable-modern=on -netdev user,id=lan -device virtio-net-pci,netdev=lan,disable-modern=on
QEMU += -object rng-random,id=entropy,filename=/dev/urandom -device virtio-rng-pci,rng=entropy,disable-modern=on
QEMU += $(VIDEO)
GPU = -vga none -device virtio-vga -device virtio-mouse-pci
.PHONY: desktop test-gui
desktop: DISK_MODE=snapshot=on
desktop: VIDEO=$(GPU)
desktop: iso build/disk.img
	$(subst -display none,-display gtk,$(QEMU)) -monitor none
test-gui: VIDEO=$(GPU)
test-gui: iso build/disk.img
	python3 tests/desktop.py $(QEMU)
run: DISK_MODE = snapshot=on
run: iso build/disk.img
	$(QEMU) -monitor none
test: iso build/disk.img
	python3 tests/boot.py $(QEMU)
