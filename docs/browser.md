# MewBrowser: экспериментальный текстовый клиент

Путь данных: VirtIO Net → `smoltcp` → TCP API MewKernel → `apps/fetch/src/runtime.rs`
→ `html5gum` → текстовая страница ELF `bin/browser` → консоль или MewDesktop.
Вызовы хостового браузера отсутствуют. QEMU user networking обеспечивает NAT.

`https://` и URL без схемы используют TLS 1.3, `rustls` с провайдером
`rustls-rustcrypto` и встроенными корнями Mozilla (`webpki-roots`).
Проверяются цепочка, срок и имя. Источники времени и случайных байтов —
время загрузчика плюс тики и VirtIO RNG. Приватный ключ тестового сервера
создаётся в временном каталоге теста; его сертификат не добавляется
в доверенные. Обновление корней требует пересборки. При ошибке HTTPS
нет автоматического переключения на HTTP. `http://` разрешается явно.

Управление: адрес + Enter, номер ссылки, `:history`, `:back`, `:forward`,
`:up`, `:down`, `:star`, `:stars`, `:new`, `:tab`, `:close`, `:quit`.
Лимиты: до четырёх вкладок, 16 адресов на вкладку, 32 ссылки,
256 строк, HTTP/1.0 GET, ответ до 64 КиБ. Вывод ASCII. Поддержка
относительных ссылок частичная. Нет HTTP-декодирования сжатия, перенаправлений,
полноценного DOM, CSS, JS, форм, картинок и загрузки файлов.
Не используйте эту сборку для важных учётных записей.

## Выбор движка

- [NetSurf](https://github.com/netsurf-browser/netsurf/blob/master/docs/implementing-new-frontend.md)
  — кандидат для следующего этапа. Сначала собрать `monkey` и пройти
  интеграционные тесты, затем писать графический frontend. Нужны расширение
  libc, функции времени, файловые и сетевые API, библиотеки NetSurf,
  [libcurl, libpng и др.](https://github.com/netsurf-browser/netsurf/blob/master/docs/building-Framebuffer.md).
  При порте учитывать GPL и лицензии зависимостей отдельно от MIT ядра.
- [Ladybird/LibWeb](https://github.com/LadybirdBrowser/ladybird/blob/master/Documentation/Porting.md)
  требует C++ runtime, адаптации AK, LibCore, LibIPC и WebView. У MewOS
  ещё нет соответствующего POSIX-слоя. [Servo](https://book.servo.org/building/building.html)
  также требует отдельного порта платформы и `std`.
- Текущий выбор — портировать HTML-токенизатор, а не весь браузерный
  движок. `tools/html5gum.py` проверяет SHA-256 исходного crate 0.9.2,
  заменяет импорты std на core/alloc и исключает файловый IoReader.
  MIT-лицензия копируется в ISO. Разметка строк и навигация собственные.
