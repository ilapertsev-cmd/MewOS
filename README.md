# MewOS

Самостоятельная экспериментальная ОС для x86_64. MewKernel — монолитное
ядро на Rust `no_std` с небольшим ассемблерным кодом входа в прерывания.
Загрузка через UEFI и Limine. Оболочка и программы — статические ELF64 в Ring 3.

**Этап 1, разработка.** [Проверенные возможности](STATUS.md) ·
[Архитектура и ABI](ARCHITECTURE.md) · [План](ROADMAP.md) · [Изменения](CHANGELOG.md).

## Сборка и запуск

Linux-хост с `rustup`, GNU Make, tar, Git, Python 3, xorriso, QEMU,
OVMF, dosfstools и mtools. На Ubuntu 24.04 после установки rustup:

```sh
sudo apt-get install make git python3 xorriso qemu-system-x86 ovmf dosfstools mtools
rustup toolchain install nightly-2026-12-15 --profile minimal --component rustfmt,clippy --target x86_64-unknown-none
rustup override set nightly-2026-12-15
make test CPUS=2
make run
```

При другом расположении прошивки: `make run OVMF=/path/to/OVMF_CODE.fd`.
Первой сборке нужен доступ к crates.io и GitHub. `make iso` создаёт
`build/mew.iso` без тестового диска. `make run` и `make test` дополнительно
создают `build/disk.img` (64 МиБ, FAT32) и подключают его только для чтения.
Физические устройства сборке не нужны. Выход из QEMU — `Ctrl+C`.

Консоль COM1, ввод ASCII. После `Ring3 preemption + IPC OK`:

```text
help
ls
cat motd
cat disk/DISK.TXT
ps
ticks
run bin/hello
run bin/fault
```

`bin/fault` специально читает страницу ядра. Ожидается сообщение
`vector=14 error=0x5` и возможность продолжать работу в MewShell.
Программы запускаются асинхронно, поэтому их вывод может появиться за приглашением.

## Проверки и публикация

`tests/boot.py` управляет реальной виртуальной машиной через COM1 и монитор
QEMU, завершая тест ошибкой при панике, остановке VM или тайм-ауте.
GitHub Actions запускает матрицу на 1, 2 и 4 vCPU. Для стабильных тегов
`vX.Y.Z` после прохождения матрицы workflow публикует протестированный ISO
и SHA-256. Стабильных релизов пока нет.

Исходники MewOS — [MIT](LICENSE). Limine и зависимости Rust сохраняют
собственные лицензии. Версия Limine зафиксирована коммитом в Makefile,
лицензия загрузчика копируется в корень ISO.
