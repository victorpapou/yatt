# Yatt — текущее состояние проекта

Файл для новых сессий: читай этот файл и `AGENTS.md`, не перепроверяй проект
заново. Обновляй его в конце каждой задачи. История решений с цитатами
владельца — `docs/technical-spec.md`; продуктовые правила — `AGENTS.md`;
`HANDOFF.md` — архив, не инструкция (см. «Расхождения» внизу).

Обновлено: 2026-12-11 (часть 2.5 `5fc92bf` + уточнение глифов шапки 15/22
`72948c4` + часть 3 — системные цвета).

## Архитектура

- **Swift/AppKit рисует весь UI** и обрабатывает ввод. GPUI не используется
  вообще — ни для рендера, ни для состояния (`docs/technical-spec.md`,
  решение 2026-12-08).
- **Rust хранит данные и делает все изменения структуры.** Модель —
  `gpui_kit_block_editor::Document` из `vendor/gpui-kit-block-editor`
  (вендор не трогать без согласования; пока патчей нет). Один `Document` на
  колонку. `Document` не Send/Sync — всё на главном потоке.
- **Граница — UniFFI** (`crates/yatt-ffi`): только значения (команды, строки
  снапшота, ошибки). Поток: `dispatch(Command)` → Rust меняет/сохраняет →
  `CoreListener.columns_changed(columns, version, origin)` → Swift
  перечитывает `snapshot()` и перерисовывает. Swift своей модели задач не
  имеет, только кэш снапшотов (`BoardStore`).
- **Undo один, в Rust.** У `NSTextView` `allowsUndo = false`; ⌘Z/⌘⇧Z шлют
  `Undo`/`Redo`. Одно действие пользователя = одна группа истории
  (`begin_history_group`/`end_history_group`, `stop_capturing`).
- **Хранение:** `~/Library/Application Support/<app-id>/columns/<column>.ydoc`
  = `encode_state()`; загрузка только `apply_update` (не JSON/Markdown);
  дебаунс 300 мс + `flush` при выходе; запись атомарная (tmp + rename).
  Настройки — `settings.json` рядом (`auto_move_done`, по умолчанию true).
- `Board` (Rust) живёт в thread-local, открывается `Core::open` на главном
  потоке; `Core` сам `Send + Sync`, состояния не держит.
- `forbid(unsafe_code)` в обоих крейтах.
- Старое GPUI-приложение (`crates/yatt-app`, `crates/yatt-macos`) — legacy,
  удаление ждёт подтверждения владельца.

## Карта файлов

Rust:
- `crates/yatt-core/src/lib.rs` — вся логика данных: `Board`, `Docs`,
  `Command`, `TaskRow`, `Settings`, batch, `MoveRecord` (перенос между
  колонками одним undo-шагом), сохранение. Юнит-тесты в конце файла.
- `crates/yatt-ffi/src/lib.rs` — UniFFI-граница: `ColumnId`, `TaskRow`,
  `Command`, `Settings`, `CoreError`, `CoreListener`, `Core`
  (+ smoke-тест `ffi_roundtrip`).

Swift (`swift/`, SwiftPM):
- `Sources/YattFFIBindings/` — сгенерированные биндинги (не править руками,
  перегенерация — см. README) + `YattFFI.xcframework` (статическая библиотека).
- `Sources/YattUI/DesignTokens.swift` — все цвета/размеры/шрифты (токены);
  hex-литералы вне него запрещены.
- `Sources/YattUI/EditTranslator.swift` — чистая функция: правки текста
  колонки → `Command`-ы (Enter/Backspace/Tab/⌘⏎/вставка/выделение).
  Покрыта тестами `swift/Tests/YattUITests/EditTranslatorTests.swift`.
- `Sources/YattUI/ColumnId+UI.swift` — заголовки/иконки колонок.
- `Sources/YattUI/GlassButton.swift`, `GlassCapsule.swift` — нативные
  Liquid Glass капсулы (`NSGlassEffectView`, fallback `NSVisualEffectView`),
  глифы PUA-текстом / SF Symbols.
- `Sources/YattUI/DesignText.swift` — лейбл с точным lineHeight из токенов.
- `Sources/YattApp/main.swift` — вход; режим `--snapshot [path.png]`
  (оффскрин-рендер доски, по умолчанию `snapshots/board.png`).
- `Sources/YattApp/AppDelegate.swift` — открывает `Core`, флаш-дебаунс, меню.
- `Sources/YattApp/MainWindowFactory.swift` — окно как
  `NSSplitViewController`: main item + `NSSplitViewItem(inspector:)`;
  ширина панели через `NSSplitView Subview Frames yatt.main.split` seed.
- `Sources/YattApp/BoardView.swift` — содержимое main item: титлбар-полоса
  (поиск, аватар), заголовок «Мои задачи», четыре колонки в одном
  горизонтальном скролле; фон рисует сам (`content_bg`).
- `Sources/YattApp/ColumnView.swift` — колонка: шапка 52 pt + вертикальный
  скролл с одним `NSTextView` (TextKit 2), один абзац = одна задача;
  `textContainerInset` (16 по x, 16 по y), чекбоксы/линии дерева
  (decoration), плейсхолдер, дебаунс `Rename` 300 мс, `hasMarkedText`;
  `CenteredTextLayoutFragment` — глифы центрируются в строке 24 pt (Sketch),
  TextKit 2 иначе прижимает их к низу.
- `Sources/YattApp/BoardStore.swift` — кэш снапшотов между `Core` и UI.
- `Sources/YattApp/CoreListenerBridge.swift` — мост `CoreListener` → reload.
- `Sources/YattApp/InspectorPane.swift`, `DetailPaneView.swift` — правая
  панель (системный инспектор): титлбар, заголовок задачи, «Подзадачи».
- `Sources/YattApp/CheckboxView.swift`, `AvatarDiscView.swift`,
  `DesignLabel.swift` — чекбокс по токенам §4, стеклянный аватар, лейбл.

Прочее: `design/` — только экспорты владельца, **не редактировать**.
`snapshots/` — git-ignored, снапшоты для сравнения. `docs/sketch/` — дампы
слоёв Sketch (сняты через MCP, см. также `docs/DESIGN-SYNC.md`).

## FFI API (`crates/yatt-ffi/src/lib.rs`)

- `ColumnId { Backlog, InProgress, Review, Done }`.
- `TaskRow { id: String (SectionId), task_id: String (ULID, стабилен между
  колонками), title, done, depth, parent: Option<String> }`.
- `Command`:
  - `Batch { commands: Vec<Command> }` — одно действие, один undo-шаг; при
    ошибке подкоманды эффект подкоманд откатывается, undo-стек не меняется.
    Внутри запрещены `Undo`/`Redo`/`SetAutoMoveDone`/вложенный `Batch`.
  - `Create { column, after: Option<String>, parent: Option<String>, title }`
    — `after: None` = в конец; `parent` = подзадача (якорь `after` — среди
    детей родителя).
  - `Rename { id, title }`, `Toggle { id }`, `Delete { ids }`,
    `Indent { id }`, `Outdent { id }`,
    `Move { ids, to: ColumnId, after }`, `SetAutoMoveDone { enabled }`,
    `Undo`, `Redo`.
- `Settings { auto_move_done: bool }`, `CoreError { NotFound, InvalidMove,
  InvalidCommand, Storage(String) }`.
- `CoreListener { columns_changed(columns, version, origin: Option<u64>) }`
  (`with_foreign`; `origin` = command_id — эхо своей команды).
- `Core`: `open(data_dir, listener) -> Arc<Self>` (один раз на процесс,
  main-thread), `settings()`, `snapshot(column) -> [TaskRow]`,
  `children(id)`, `dispatch(cmd) -> u64` (command_id, события отдаются
  слушателю сразу), `flush()`.

## Принятые решения (с коммитами)

- Четыре колонки `Backlog/InProgress/Review/Done`, по одному `Document` и
  `.ydoc` на колонку (`30aea44`; решение 2026-12-08 в technical-spec).
- `auto_move_done` (по умолчанию true): `Toggle` у задачи верхнего уровня вне
  «Готово» переносит её с поддеревом в **начало** «Готово»; галочка и перенос
  — один undo-шаг (флаг едет внутри `MoveRecord.redo_specs`). Подзадачи
  только отмечаются; снятие галочки в «Готово» оставляет на месте; ручной
  `Move` галочку не меняет. `false` — только флаг (`30aea44`).
- Плейсхолдер «Type new task» (без многоточия; обновлено по Sketch
  2026-12-11) — виртуальная пустая последняя строка
  только в «Бэклоге» (даже когда в колонке есть задачи); ввод в ней создаёт
  новую top-level задачу, Enter/Backspace в ней бездействуют (`0eb1c18`,
  `4ac6fff`; решение владельца 2026-12-08).
- Окно 1280×800, минимум 800×600 (решение владельца; `59fe442`). Фрейм
  Sketch 1440×879 — расхождение зафиксировано в technical-spec.
- Колонки ≥300 pt; меньше суммы минимумов — один горизонтальный скролл на
  все колонки, вертикальный у каждой свой; правая панель не в скролле
  (`26b82a1`).
- Инспектор: `NSSplitViewItem(inspectorWithViewController:)`, ширина
  350…600 с 2026-12-11 (до этого 320…560; старт 400), перетаскивается,
  сворачивается (кнопка, ⌘⌥I, меню View); ширина/свернутость живут в
  UserDefaults. Это заменяет прежнее «фиксированные 400 pt» из AGENTS.md §1
  (`26b82a1`; см. «Расхождения»).
- Enter: новая задача после текущей, курсор в неё; у задачи с подзадачами —
  первая подзадача (строки после разъезда становятся её первыми подзадачами
  в исходном порядке; `c63989a`, `0eb1c18`).
- Backspace в пустой задаче удаляет её, курсор в предыдущую; стирание через
  границу строк склеивает строки и удаляет промежуточные (`joinDecision`).
- Tab/Shift+Tab: все задачи выделения сверху вниз, неподъёмные пропускаются.
- ⌘⏎: toggle всех задач выделения.
- Enter у задачи с подзадачами в конце создаёт первую подзадачу (create с
  `parent = startRow.id`) — `c63989a`.
- Многострочная вставка = `splitDecision` (`0eb1c18`).
- Мульти-выделение + удаление, `expectedText`-проверка в Debug (`4ac6fff`).
- Phase 2c: колонка — `NSTextView`, текст собирается только из снапшота,
  абзац = задача, `textContainerInset`, decoration (чекбоксы, ручки, линии
  дерева), минимальная высота строки 20 (`892c906`).
- Часть 2.5 (2026-12-11): применены все 12 расхождений Sketch из
  `docs/DESIGN-SYNC.md` — текст 15/24, плейсхолдер «Type new task» (lh 24,
  `#8A8A8A`), заголовки колонок 15, `rowPadY` 8 и `listPadY` 8 (первый ряд
  на y=8), рамка чекбокса 1.5 Inside, inactive `#4D4D4D`, глиф чекбокса 14
  в поле (1,1,14×14), глифы шапки fontSize 15 / lineHeight 22
  (уточнение владельца; сначала ошибочно взяли 21 по рамкам слоёв),
  `subtaskGap` 10,
  `treeLineXFromRow` 20 / `treeLineWidth` 1, интервалы: между карточками 20
  (`rowSpacing` = padY+gap+padY), родитель→подзадача 10. Вертикаль текста —
  по формуле Sketch (центр строки) через свой `NSTextLayoutFragment`.
  Инспектор 350…600 (решение владельца; AGENTS.md §1 обновлён). В
  technical-spec удалено устаревшее «14 pt по PNG», правило: источник правды
  — живой Sketch.
- Решения владельца 2026-12-11 (проверка «Sketch ↔ ТЗ»): колонки — по ТЗ
  (тянутся, мин. 300), окно — по ТЗ; правая панель — 350…600, дальше
  кастомная панель со скруглениями (плашка на фоне `.inspector`) —
  отдельная задача; титлбар — нативный, иконки кнопок кастомные в размер
  нативных, иначе кастомный тулбар (отдельная задача). В AGENTS.md §6
  добавлено правило 9: вёрстка по Sketch, расхождение с ТЗ — стоп и спросить;
  подтверждённые исключения — 4 колонки и решения выше.
- Дизайн: `design/` не редактируется, снапшоты в `snapshots/`, глифы —
  PUA-кодпоинты из `design/tokens.md` §2 системным шрифтом,🍅 в pomodoro —
  единственный emoji (`ea94131`, `3fcb8b8`).
- Отклонения от `tokens.md`: `text_title` #ffffff; traffic lights x=18/41/64,
  ⌀14, центр y=26 (technical-spec, «Отклонения от tokens.md»; «14 pt по PNG»
  удалено 2026-12-11 — источник правды живой Sketch).
- Дизайн-синхронизация: MCP-сервер `sketch` (`opencode.json`, закоммичен —
  только URL сервера, без токенов; запуск сервера в Sketch: ⌘K → Start MCP
  Server), процедура и таблица токенов — `docs/DESIGN-SYNC.md` (появится в
  части 2 текущей задачи).

## Статус фаз

- Фаза 0 (спайк) — сделано (`1337ba3`).
- Фаза 1 (статичный каркас) — сделано (`59fe442`, `ea94131`).
- Фаза 1.5 (нативный сплит-вью + системный инспектор) — сделано (`26b82a1`).
- Фаза 2a (Rust-команды, batch, валидация) — `30aea44`.
- Фаза 2b (EditTranslator + XCTest) — `0eb1c18`, follow-up `4ac6fff`.
- Фаза 2c (колонки-редакторы на снапшотах Rust) — `892c906`; хвост 2c
  (геометрия Sketch → токены, baseline, чекбокс/линия дерева, сверка
  позиций) — выполнен в части 2.5 (см. «Принятые решения»).
- **Часть 3 — системные цвета (2026-12-11):** `Palette` — только
  семантические `NSColor` (hex и `RGBA` из кода удалены; правило — AGENTS.md
  §6 п.10, таблица «токен → системный цвет» — DESIGN-SYNC). `windowBorder`
  удалён (рамку окна рисует система); галочка чекбокса —
  `alternateSelectedControlTextColor`; тема следует за системой
  (`AppDelegate` больше не форсирует darkAqua). Слой-фоны и акцент
  переразрешаются в `viewDidChangeEffectiveAppearance` и по
  `NSColor.systemColorsDidChangeNotification`; снапшот умеет
  `--appearance light|dark` (`snapshots/board.png`,
  `snapshots/board-light.png`). Наблюдение: оффскрин-снапшот дважды
  композитит полупрозрачные текстовые цвета `NSTextFieldCell` (на экране —
  одиночный, см. DESIGN-SYNC «Часть 3»).
- Дальше: фаза 3 (операции), 4 (правая панель), 5 (drag&drop).

## Команды

```sh
cargo build
cargo test
cargo clippy -p yatt-core -p yatt-ffi --all-targets

# Swift (Xcode toolchain обязателен — swift test требует XCTest)
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift build --package-path swift
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift test  --package-path swift

# Снапшот и запуск
DEVELOPER_DIR=… swift build --package-path swift
swift/.build/debug/Yatt --snapshot snapshots/board.png
swift/.build/debug/Yatt

# Перегенерация биндингов после изменения FFI (README, полная версия)
cargo build -p yatt-ffi --release --target aarch64-apple-darwin
uniffi-bindgen generate --library target/aarch64-apple-darwin/release/libyatt_ffi.dylib \
  --language swift --out-dir /tmp/yatt-bindings   # дальше — cp по README
```

## Известные проблемы и DESIGN-TODO

- `MainWindowFactory.swift:15` — системное стекло инспектора светлее
  макетного непрозрачного `#121212` (решение владельца: нативный инспектор).
- `BoardView.swift:188` — fullscreen без титлбара: хедер прижимается к краю
  экрана; состояния fullscreen в макете нет.
- `ColumnView.swift:38` и `DesignTokens.swift:204` — иконка «Готово» в
  макете отсутствует: пустой слот 16×16.
- `DesignTokens.swift:84` — минимальный размер окна в макете не задан
  (используем решение владельца 800×600).
- Инспектор: hover-подсветка ряда (Frame `#ffffff0d` в макете, opacity 0) —
  состояния нет в активном виде, не реализовано (DESIGN-SYNC).
- Скругление линии дерева: в Sketch Path 2 (334AE31F) — только дуга, прямой
  участок до чекбокса не нарисован (похоже на артефакт); в коде уголок r=4 +
  плечо. Если владелец скажет — сузим до дуги.
- `crates/yatt-app` (legacy GPUI) — удалить после подтверждения владельца.
- `pomodoro`-кнопка: глиф-шеврон вместо 🍅 в части состояний (`ea94131`).
- Не сделано из фазы 2+ specs: перенос между колонками шорткатами и мышью,
  drag&drop, undo-проверки сквозные, правая панель на данных (фаза 4).

## Расхождения HANDOFF.md ↔ код

- HANDOFF «Где мы сейчас» описывает конец фазы 1 и запрещает начинать фазу 2
  без подтверждения — устарело: подтверждение выдано, фазы 2a–2c выполнены.
- HANDOFF «Правая панель фиксированной ширины 400 pt» — заменено решением
  фазы 1.5 (перетаскивание, сворачивание; `26b82a1`), с 2026-12-11 ширина
  350…600 (решение владельца).
- HANDOFF «убрать emoji» — смягчено: 🍅 разрешён, т.к. есть в макете.
- HANDOFF «snapshot» пишет в `snapshots/` (в git-ignored) — в коде так и
  есть; противоречия нет, просто зафиксировано.
