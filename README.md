# MewOS

Самостоятельная экспериментальная ОС для x86_64. MewKernel — монолитное
ядро на Rust `no_std` с небольшим ассемблерным кодом входа в прерывания.
Загрузка через UEFI и Limine. Оболочка и программы — статические ELF64 в Ring 3.

**Экспериментальная сборка.** [Проверенные возможности](STATUS.md) ·
[Архитектура и ABI](ARCHITECTURE.md) · [План](ROADMAP.md) · [Изменения](CHANGELOG.md).

![MewBrowser, Terminal и Monitor — захват экрана QEMU](docs/mewbrowser-qemu.png)

Снимок `screendump` при загрузке `https://example.org/` из гостевой ОС.
Приложения выполняются в отдельных адресных пространствах. Браузер выводит
текст HTML и ссылки; CSS, изображения, формы и JavaScript пока отсутствуют.
**Не используйте экспериментальную сборку для входа в важные аккаунты.**

## Сборка и запуск

Linux-хост с `rustup`, GNU Make ≥ 4.3, Python ≥ 3.11. На Ubuntu 24.04:

```sh
sudo apt-get install make git python3 xorriso qemu-system-x86 qemu-system-gui ovmf dosfstools mtools clang lld openssl
rustup toolchain install nightly-2026-12-15 --profile minimal --component rustfmt,clippy --target x86_64-unknown-none
rustup override set nightly-2026-12-15
make test CPUS=2
make desktop
```

При другом расположении прошивки: `make run OVMF=/path/to/OVMF_CODE.fd`.
Первой сборке нужен доступ к crates.io и GitHub. `make iso` создаёт
`build/mew.iso`. `make desktop` включает VirtIO VGA и мышь и запускает
MewDesktop автоматически. `make run` — только последовательная консоль.
Подключается образ `build/disk.img` (64 МиБ, FAT32) с временным слоем
QEMU: изменения исчезают при выходе. Тест записи использует отдельную копию.
Дисковые устройства хоста не подключаются. Выход из QEMU — `Ctrl+C` в терминале.

В MewDesktop нажмите **Browser**, введите `example.org` и нажмите Enter.
Без схемы используется HTTPS. Номер ссылки открывает её, `:back` и
`:forward` переключают страницы, `:up` и `:down` прокручивают текст,
`:new` и `:tab` управляют вкладками. Закладки `:star` / `:stars` хранятся
до закрытия процесса. Подробнее: [MewBrowser](docs/browser.md).

Перетаскивайте окна за заголовок, меняйте размер за правый нижний угол.
Кнопки `01` / `02` переключают пространства, правая верхняя кнопка — тему.
В Edit клавиша Tab сохраняет `disk/NOTE.TXT`. Esc завершает сеанс рабочего стола.

Консоль COM1, ввод ASCII. После `Ring3 preemption + IPC OK`:

```text
help
ls
cat motd
cat disk/DISK.TXT
ps
ticks
run bin/hello
run bin/count
write disk/NOTE.TXT Hello
net
get example.org/
run bin/fetch example.org/
run bin/browser https://example.org/
run bin/fault
```

`bin/fault` специально читает страницу ядра. Ожидается сообщение
`vector=14 error=0x5` и возможность продолжать работу в MewShell.
`run` работает асинхронно, кроме интерактивного `bin/browser` (`:quit`).

## Проверки и публикация

`tests/boot.py` управляет реальной виртуальной машиной через COM1 и монитор
QEMU, завершая тест ошибкой при панике, остановке VM или тайм-ауте.
`make test-gui` проверяет GPU и ввод с помощью монитора QEMU и дампов экрана.
Для сетевых испытаний с реальным DNS, HTTP и HTTPS: `MEW_INTERNET=1 make test`.
Без этого флага сетевые тесты используют локальный HTTP-сервер с одноразовыми
данными и проверяют отказ TLS для самоподписанного сертификата.
GitHub Actions запускает матрицу на 1, 2 и 4 vCPU. Для стабильных тегов
`vX.Y.Z` после прохождения матрицы workflow публикует протестированный ISO
и SHA-256. Стабильных релизов пока нет.

Исходники MewOS — [MIT](LICENSE). Limine и зависимости Rust сохраняют
собственные лицензии. Версия Limine зафиксирована коммитом в Makefile,
лицензия загрузчика копируется в корень ISO.
