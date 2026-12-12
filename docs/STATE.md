# Yatt — текущее состояние проекта

Файл для новых сессий: читай этот файл и `AGENTS.md`, не перепроверяй проект
заново. Обновляй его в конце каждой задачи. История решений с цитатами
владельца — `docs/technical-spec.md`; продуктовые правила — `AGENTS.md`;
`HANDOFF.md` — архив, не инструкция (см. «Расхождения» внизу).

Обновлено: 2026-12-12 — фаза 4d (раунд исправлений по ручной проверке
владельца, коммиты `f82aaf3`…`196ee74`+): плейсхолдер наверх, undo по всему
приложению, режимы таймера, заливка off-чекбоксов, глифы шапки на тон
светлее, двойной клик — выделение слова, поповер длительностей из v1
вместо NSMenu. Детали — «Принятые решения» ниже.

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
- `Sources/YattApp/CheckboxView.swift`, `DesignLabel.swift` — чекбокс по
  токенам §4, лейбл. Аватар — `GlassButton` (`BoardView.loadAvatarImage`),
  отдельного `AvatarDiscView` больше нет.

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

- **Фаза 4d (2026-12-12, раунд исправлений по ручной проверке):**
  - Плейсхолдер «Type new task» — первая строка «Бэклога», а не последняя;
    задача, напечатанная в нём, появляется сразу под ним, наверху колонки
    (`Create{after:nil}` теперь prepend) (`f82aaf3`).
  - Undo/Redo — во всём приложении из единого стека Rust: новые пункты
    «Правка» с таргетом на AppDelegate (маршрут без таргета перехватил бы
    `NSWindow`), валидация по новым `Core.canUndo/canRedo` (`0d5722b`).
  - Режимы таймера: 🍅 = pomodoro, ▶ = секундомер; пока pomodoro идёт, его
    кнопка — отмена (stop), пауза — у ▶ (`04e4bda`).
  - Заливка off-чекбоксов как в Sketch (`#121212` / белый), плейсхолдерный —
    без заливки; разрешённое владельцем исключение из «системных цветов» —
    динамический `checkboxOffFill` (`52c1026`), см. AGENTS §6.10.
  - Глифы кнопок шапки на тон светлее (решение владельца 2026-12-12:
    «на тон светлее»): play/search/stop — `headerGlyph` = `labelColor`
    (было `secondaryLabelColor`), шеврон 🍅 — `headerGlyphMuted` =
    `secondaryLabelColor` (было `tertiaryLabelColor`). Инспектор (sidebar/
    close в `InspectorPane`) не тронут — там остался `glyphPrimary60`.
  - Двойной клик по тексту задачи — нативное выделение слова; инспектор
    открывается только по ⌘-клику (`196ee74`).
  - Дропдаун шеврона 🍅 — точный перенос поповера v1 (GlassMenu +
    DurationPicker с барабанами) вместо NSMenu (решение владельца
    2026-12-12: «источник правды — код v1»). См. ниже.
  - Раунд правок по второй ручной проверке (вечер 2026-12-12, 4 коммита
    `6685c55`…`c481cb3`; два саб-агента упали — DeepSeek лимит, HTTP 405 —
    задачи доделаны в основной сессии):
    - Заливка off-чекбоксов: #121212 темнее фона, белый невидим на светлой
      → `#333333` / `#E6E6E6` (выбор делегирован агенту, AGENTS §6.10,
      `6685c55`).
    - Поиск — точный перенос searchglass.rs (стекло 36→220 на пружине
      SEARCH 661/46.3, лупа 16→13 той же пружиной, клик вне, Esc) и
      он же фильтр доски: подстрока без регистра по заголовку, совпадение
      верхнеуровневой задачи тащит поддерево (семантика v1 `Filter::matches`;
      notes в v2 нет — фильтр только по заголовку). Swift-слой
      (`BoardStore.setFilter`, `TaskFilter.visible`), Rust не тронут,
      полнотекстовая либа не нужна — substring и есть семантика v1
      (`9bc71c1`).
    - Аватарка убрана из шапки целиком (владелец: «пока что можно вообще
      убрать аватарку», поинт фильтра отменён); поиск встал на её место.
    - Поповер закрывается как нативный transient: resign active, чужое окно
      берёт key, host закрылся/свернулся; двойной close — no-op (v1 держал
      только hidesOnDeactivate, оставляя монитор и флаг) (`deb0b04`).
    - Горизонтальный скролл — овершут (elasticity .allowed); разделитель
      после последней колонки убран (`c481cb3`).
- Дропдаун шеврона 🍅 — поповер v1 (фаза 4d, п.7, решение владельца
  2026-12-12: «источник правды — код v1»; NSMenu из фазы 4c удалён):
  - `Motion.swift` — движок анимации v1 (`animation/law.rs`, `clock.rs`,
    `value.rs`, `tuning.rs`) один в один: пружины (полушаги Эйлера 1/2000),
    `Directional` (MENU up 632/40.2, down 987/62.8, split 0.5), `SLIGHT`
    423/37 для барабанов, таймер 120 Гц в common modes, Reduce Motion →
    мгновенный прыжок.
  - `GlassMenu.swift` — оболочка v1 (`glassmenu.rs`, путь `custom`):
    borderless NSPanel (NonactivatingPanel, canBecomeKey, без системной
    тени, уровень popUpMenu, child window .above — level выставляется
    после addChildWindow: AppKit сбрасывает level ребёнку), NSGlassEffectView
    round 18 + reduced shadow radius, MARGIN 30 / GAP 6 / CLOSED_SCALE 0.35,
    пружина scale+opacity от верх-центра (pivot), закрытие по Esc (keyCode
    53) и клику вне стекла/анкера через локальный монитор событий.
  - `DurationPicker.swift` — содержимое v1 (`roller.rs`): два барабана
    «РАБОТА» 05…120 и «ПЕРЕРЫВ» 05…60 шаг 5 (ROW_H 38, R 64.6, шевроны
    ±77.6), рисование на цилиндре (alpha = cos², flatten = cos), rubber
    band RUB 1.2, drag 1:1 с мёртвой зоной 4 pt, флинг v·0.22, скролл со
    snap-дебаунсом 0.12 с, стрелки ↑↓ (шаг) и ←→ (соседний барабан),
    свечение плашки при фокусе, hover опросом курсора 20 Гц (tracking
    areas в borderless-панели молчат), подписи гаснут под барабаном,
    строка «Настройки помидора…». Результат барабана — пара
    (работа, перерыв) в `setTimerSettings`.
  - Квирк v1 сохранён: барабаны берут значения при создании и не
    синхронизируются обратно из окна настроек (v1 читает
    `durations.current()` один раз в `DurationPicker::new`).
  - В v1 меню были пресеты 25/5… и пункты «длинный перерыв»/«после каждой
    N-й» (добавка v2 4c) — пикер v1 их не содержит: длинные перерывы
    настраиваются в «Настройки помидора…», как в v1.
  - Мёртвый код v1 не перенесён: `begin_edit` (ввод цифр с клавиатуры в
    барабан) в v1 недостижим — нет ни одной точки входа.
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
  `treeLineXFromRow` 20 / `treeLineWidth` 1, интервалы: между всеми
  строками единый зазор 12 (владелец 2026-12-12, после пробы 8;
  в Sketch между карточками 20 = padY+gap+padY — отклонение по решению
  владельца). Вертикаль текста — по формуле Sketch
  (центр строки) через свой `NSTextLayoutFragment` (см. ниже).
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
- Дизайн: `design/` не редактируется, снапшоты в `snapshots/`. ВСЕ иконки
  — нативные SF Symbols через `NSImage(systemSymbolName:)` (владелец
  2026-12-12, раунд 5: PUA-кодпоинты удалены — «кодпоинты зависят от
  установленного шрифта»); веса: шапки/search — regular (из shared-стилей
  Sketch), шеврон помодоро — semibold, галочка чекбокса — medium
  (задал владелец — слои без shared-стиля); 🍅 в pomodoro — единственный
  emoji (`ea94131`, `3fcb8b8`).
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
- **Спайк 2d — производительность (`--stress`):** харнесс
  `swift/Sources/YattApp/StressBenchmark.swift` (`2a78285`). Сидинг: 500
  строк на колонку (50 групп по 5 задач, у каждой 5-й поддерево до 3
  уровней), треть заголовков длинные (2–3 строки переноса); данные во
  временной папке (`--stress --seed` один раз, дальше запуск на
  персистентных `.ydoc`). Каждый сценарий — 20 повторов, печать
  `STRESS_METRIC {json}` (медиана и максимум, мс). **Методика набора
  текста:** измерять только на настоящем окне с редактором как first
  responder (синтетический `keyDown` через CGEvent). `insertText` на
  оффскрин-редакторе вне окна — артефакт ×40: AppKit завершает editing
  после каждой вставки, что мгновенно флашит `Rename`-дебаунс и вызывает
  полный dispatch + перестройку доски; на настоящем окне этого нет.
  Диагностика (2026-12-12): структурные действия выше порога 16 мс —
  причина `refreshHeight()` (`ensureLayout(for: documentRange)`) + полная
  замена текста колонки (`setAttributedString`) + `reloadAll` на все
  4 колонки после каждой команды; план исправлений подтверждён владельцем
  (шаги C/D/B/A/E, каждый — отдельный коммит). **Выполнено (2026-12-12),
  все цели достигнуты.** Итоговые медианы, мс (старт → C `4c520a8` →
  D `71228ce` → B `4905604` → E `b9bcb69` → A `8328552`):

  | Метрика | старт | C | D | B | E | A | цель |
  |---|---|---|---|---|---|---|---|
  | enter_mid_task | 118.6 | 83 | 59.5 | 59.5 | 21.0 | 22.6 | ≤33 (макс) |
  | backspace_merge | 121.9 | 91.9 | 67.4 | 67.4 | 26.5 | 28.4 | ≤33 (макс) |
  | checkbox_toggle_auto_move | 147.9 | 84.9 | 33.3 | 33.3 | 20.3 | 22.9 | ≤33 (макс) |
  | cmd_z_undo_move | 137.8 | 82.4 | 30.4 | 30.4 | 18.3 | 21.3 | ≤33 (макс) |
  | type_character | — | — | 2.5 | 2.5 | 1.6 | 1.3 | — |
  | launch_to_first_frame | 648 | 644 | 644 | 318 | 234 | 266 | ≤300 ✓ |
  | comp_split_dispatch (dispatch+apply) | — | — | — | 50.7 | 15.5 | 16.7 | — |

  **Честный итог:** цель по максимуму (≤33 мс) и launch (≤300 мс)
  выполнены; цель по медиане (≤16 мс) для структурных действий НЕ
  выполнена — превышена на 5–12 мс на стресс-данных 4×500 (enter 22.6,
  backspace 28.4, toggle 22.9, undo 21.3). Принято владельцем (2026-12-12)
  как известный долг; сейчас не чинить.

  Шаги: **C** — валидация батча без копий документов (`reloadAll` → только
  затронутые колонки); **D** — `Enter`/`Backspace` одним `Batch`
  (create+rename / rename+delete); **B** — `refreshHeight` без полной
  разметки (высота из `documentHeightEstimate()`, кэш страйдов
  `strideCache`, `recordStrides()` из `draw`; живые скриншоты
  `snapshots/stress-live-30/60/90.png` — деревья/чекбоксы/переносы
  корректны); **E** — `batch_columns()` в Rust: валидация батча только по
  затронутым документам (dispatch 51→15.5 мс; xcframework пересобран из
  release); **A** — `ColumnTextDiff`: точечные правки текста колонки по id
  секций (LCS + слияние смежных правок; префиксные суммы позиций —
  квадратичный `rowRange` виден в sample-профиле; fallback на полную
  замену; тесты `ColumnTextDiffTests`, 10, случайная серия 300 переходов).
  Хвост: `comp_split_dispatch` 16.7 мс (поштучно 8.9 — накладные расходы
  батча приемлемы); drift 363 px в `scrollCheck` на 60% — расследовано
  2026-12-12 (блок «Скролл-стабильность» ниже).
  `swift test` 53 passed, `cargo test --workspace` ok, clippy чисто.

  **Скролл-стабильность (2026-12-12, поправка владельца №2):** расширенный
  `scrollCheck` меряет viewport-позицию якорной строки (строка над
  редактируемой; порог — один ряд: высота фрагмента + `rowSpacing`) при
  четырёх действиях на 60% скролла стресс-колонки: `enter_split` сдвиг 27.1
  при слоте 48 (оценочная высота абзаца уточняется при разметке —
  допустимо), `backspace_merge`/`checkbox_toggle`/`cmd_z_undo_move` — 0/0/12.
  Все `pass`. Причина исторического прыжка 363 px — до шага A любое
  изменение заменяло весь `NSAttributedString` (`setAttributedString`),
  что сбрасывало разметку TextKit 2: на момент `scrollRangeToVisible`
  высоты выше курсора были оценочными, реальная разметка после отрисовки
  сдвигала контент. Точечные правки (шаг A) сохраняют разметку нетронутых
  строк — прыжка нет; контрольный прогон с форсированной полной заменой
  (`YATT_FULL_REBUILD=1`) воспроизводит скачок клипа 387.6 px против 15.4
  у точечного пути. Пиксельное сравнение рендера: точечные правки и полная
  перестройка дают одинаковый контент (после выравнивания константного
  смещения viewport'а — 0 px для backspace/toggle/undo, 1082 px
  субпиксельного антиалиасинга для enter; офскрин-съёмка после точечных
  правок требует двух draw-проходов TextKit 2 — артефакт съёмки, на экране
  не проявляется). Попутно подтверждено ядром: undo переноса
  пересоздаёт секции с новыми `SectionId` (TaskId сохраняется) — сценарии
  ⌘Z в тестах берут id из свежего снапшота, как реальный `performUndo`.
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
- **Часть 3, правки после демо (2026-12-11):** смена темы перекрашивает окно
  и доску (резолв слоёв через `performAsCurrentDrawingAppearance` в новом
  `effectiveAppearance`); токены чекбоксов сверены с живым Sketch
  (Active/False `#121212` + рамка `#4D4D4D`; Inactive/False — рамка
  `#4D4D4D`; Active/True — одна заливка `#0091FF` без highlight-слоя);
  владелец выбрал системный маппинг «ближе к макету»: заливка unchecked —
  `windowBackgroundColor`, рамки — `tertiaryLabelColor`, checked —
  `controlAccentColor`; иконки тулбара — нативные SF Symbols
  (`NSImage(systemSymbolName:)`, regular weight) с чернилами 16.5×16.5
  (search), 14.6×16.4 (play), 20×15.5 (sidebar), 13.6×13.6 (close);
  шапки колонок собраны одним шаблоном (`ColumnPresentation`: id, title,
  symbol, placeholder), иконки — нативные SF Symbols (`NSImageView`,
  point 15, regular — вес из имени shared-стиля «08 Subheadline/1
  Default») в контейнере 16×16, картинка центрируется и слот не клипует;
  заголовок
  поднят на ту же центральную линию (`columnTitleInkLift` 2.5; «Готово» —
  `checkmark.circle` U+100062), ячейка заголовка без внутренней padding,
  поэтому зазор «иконка→заголовок» визуально равен «чекбокс→текст» (9 pt
  по чернилам в обоих случаях); число колонок — `ColumnId.all.count`;
  единый межстрочный зазор 12 между всеми строками (владелец 2026-12-12:
  сначала 8, после демо «давай 12 везде да» — отклонение от Sketch-20,
  `rowSpacing` = 12, `subtaskGap` удалён); линия
  дерева — opaque-композит `separatorColor` поверх `contentBG`; корень панели прозрачный — материал
  инспектора рисует системный split item. Проверено снапшотами обеих тем,
  `swift test` 43, `cargo test` 543+25+2+1.
- **Фаза 3a — перенос между колонками и идентичность по TaskId (2026-12-12):**
  ядро: `Move` через `commit_move` сохраняет поддерево (рекурсивный `spec_of`)
  и TaskId, один undo/redo; новые тесты `move_across_carries_subtree_and_undos_as_one_step`
  (поддерево, свежие SectionId у родителя и подзадачи после undo) и
  `move_across_keeps_order_of_multiple_rows`. Swift: правило владельца
  (TaskId для всего долгоживущего) — `pendingRename`/`lastLocalTaskID`
  хранят TaskId, `SectionId` резолвится по свежему снапшоту прямо перед
  диспетчем; `currentFocus` возвращает `(taskId, offset)`; `strideCache`
  ключи `taskId:depth`; атрибут параграфа `yattSectionId` → `yattTaskId`;
  `performUndo`: приоритет — строка, которую undo вернул (по TaskId), затем
  курсор в выжившей задаче с сохранением смещения, затем позиционная
  эвристика. `Decision.allowLocal` отдаёт taskId (публичное API YattUI
  изменено). `main.swift` → `@main YattMain.swift` (не для порядка — чтобы
  тест-таргет мог `@testable import YattApp`, XCTest обязателен по AGENTS §8).
  Тесты: `MoveUndoFocusTests` (2: перенос+⌘Z возвращает фокус/курсор в ту же
  задачу по TaskId и свежий SectionId; undo rename/indent сохраняет курсор
  с тем же смещением), `EditTranslatorTests` +5: Shift+↓/↑ выделения
  (join+delete), ⌘A+⌫ удаляет все задачи одним `Delete` (было: первая
  задача выживала с заголовком — исправлено в `translate`), один undo.
  `swift test` 60 passed, `cargo test` 543+27+2+1, clippy чисто.
- Дальше: фаза 3b (нативное меню «Задача»: пункты переноса между колонками —
  после подтверждения владельца), 4 (правая панель), 5 (drag&drop).
- **Правило идентичности (владелец, 2026-12-12):** `SectionId` меняется при
  undo переноса и переносе между колонками, `TaskId` сохраняется. Всё
  долгоживущее в Swift ссылается на задачу только через `TaskId` (фокус и
  курсор после команды, выделение задач, выбранная задача для инспектора и
  pomodoro); `SectionId` — только внутри одной команды после свежего
  снапшота (см. AGENTS.md §2).
- **Дополнение к 3a, поправки владельца (2026-12-12):**
  1. Выделение — нативное поведение `NSTextView` вместо описанного в задаче:
     ⌘A выделяет всю колонку, Shift+↑/↓ расширяют выделение как обычный
     текст. Решение владельца принято; правило «отклонения от задачи —
     отдельным пунктом отчёта» зафиксировано.
  2. Перенос подзадачи между колонками переносит её задачу верхнего уровня
     со всем поддеревом — нормализация в **Rust** в `Command::Move`
     (`root_task_id`, дедуп по корню с сохранением порядка; единая точка для
     меню, шорткатов и будущего drag&drop). Цепочка предков секции содержит
     промежуточные контейнеры списков (не `ListItem`) — предок ищем проходом
     по всей цепочке. Тесты: `move_of_subtask_moves_its_top_level_task`,
     `move_with_parent_and_its_subtask_moves_each_root_once`.
- **Фаза 3b — нативное меню «Задача» (2026-12-12):** меню в строке меню
  (`TaskMenu.makeTaskItems`, целевой nil → responder chain → сфокусированный
  редактор колонки): «Отметить выполненной» ⌘⏎, «Сдвинуть вправо» ⇥,
  «Сдвинуть влево» ⇧⇥, «Переместить в» с подменю четырёх колонок,
  «Переместить в соседнюю колонку» ⌘⌥←/⌘⌥→ (два пункта, tag 0/1),
  «Удалить» ⌘⌫, разделитель, флажок «Переносить выполненные в „Готово“»
  (target — AppDelegate, валидация синхронизирует галочку с
  `settings.json`). Те же пункты в контекстном меню правого клика
  (`ColumnTextView.menu(for:)`, target — сам редактор). Валидация:
  `validateMenuItem` — пункт активен, только когда редактор первый
  responder и выделение касается задачи; «Переместить в» в текущую колонку
  и ⌘⌥← из Бэклога / ⌘⌥→ из «Готово» выключены. После переноса фокус и
  прокрутка уходят в целевую колонку на перенесённую задачу по TaskId
  (`BoardView.focusTask`/`columnContaining`, координация через responder
  chain `boardView`); ⌘Z возвращает задачу и фокус — новый приоритет в
  `performUndo`: если фокусная задача после undo исчезла из колонки, фокус
  следует за ней (по TaskId) в колонку, где она теперь. «Удалить» с пустым
  выделением удаляет задачу под курсором целиком, с выделением — как ⌫.
  `EditTranslator`: `touchedTaskIds` (публичное правило касания),
  `moveTasks` (один `Move` на все затронутые задачи, expectedText
  исключает корень затронутой подзадачи). Тесты: `TaskMenuTests` (4:
  перенос через пункт меню → фокус в целевой колонке → ⌘Z возвращает
  задачу и фокус; валидация по колонке/краям/фокусу; пункты на
  плейсхолдере выключены; «Удалить» под курсором), `EditTranslatorTests`
  +3 moveTasks. Общая фикстура `SharedBoardFixture` (Core в FFI — один на
  процесс). `swift test` 67 passed, `cargo test -p yatt-core` 29 passed,
  clippy чисто.
- Дальше: **фаза 4 — pomodoro и учёт времени** (решение владельца 2026-12-12:
  новый порядок — 4 pomodoro, 5 правая панель, 6 drag&drop, затем картинки
  во вложениях задач «Basic Copy», детали позже). Шаг 1 — разбор v1
  (таймер, учёт времени, настройки, строка меню, звук), разбор и план —
  владельцу, стоп до подтверждения.
- **Правки 3b от владельца (2026-12-12, коммит с ними):** пункты соседнего
  переноса переименованы — «Переместить в предыдущую колонку» ⌘⌥←,
  «Переместить в следующую колонку» ⌘⌥→; флажок «Переносить выполненные в
  „Готово“» только в главном меню «Задача», из контекстного меню убран
  (сепаратор собирается в `AppDelegate`); пункты ⇥/⇧⇥ выключаются при
  `hasMarkedText()` (композиция IME не должна менять структуру) и когда
  first responder — не редактор колонки; тест
  `test_indent_items_disable_on_marked_text_and_non_editor_focus`.
  `swift test` 69 passed.
- **Фаза 4a — pomodoro и учёт времени в Rust (ядро, 2026-12-12):**
  `crates/yatt-core/src/timer.rs` — порт автомата v1 дословно (Mode:
  Pomodoro/Stopwatch, фазы, банлинг, heartbeat с `MAX_GAP_MS = 15_000`,
  tick догоняет просроченные фазы, interrupt для сна); TaskId/SessionId —
  ULID-строки. Эффекты: `SessionStarted/Ended`, `EntryOpened/Closed`,
  `PhaseFinished`. `crates/yatt-core/src/timelog.rs` — журнал времени:
  `timelog.jsonl` (JSONL, одна строка на эффект; битые строки пропускаются;
  open/close записей и сессий; каждая `EntryOpened` — новая запись, закрытие
  заполняет открытую с тем же (task, session)) и агрегаты `TaskTime`
  (total/today/pomodoros по правилу v1: счёт открытых записей до `now`,
  «сегодня» по локальной границе суток через jiff, помидор — завершённый
  work-сессия с ≥ 60 s у задачи). Состояние машины — `timer.json`
  (атомарная запись); при загрузке его settings копируется из
  `settings.json` (источник — settings.json). `Settings` += `working_column`
  (по умолчанию «В работе») и `timer: TimerSettings`; команды:
  `SetWorkingColumn`, `SetTimerSettings` (clamp как в v1: work 1–240 мин,
  breaks 1–120 мин, каждое N 2–12), `TimerStartPause`, `TimerStopwatch`,
  `TimerStop`, `TimerSkip`. Активный набор задачи = только top-level
  задачи рабочей колонки (подзадачи время не получают — решение
  владельца 2026-12-12); синхронизация (`sync_active`) после каждой
  команды доски, undo/redo и смены рабочей колонки; `BoardEvent` получил
  `phase_finished: Option<(Phase, Phase)>` (тайм-эфекты идут событиями с
  пустым `columns`). Тесты: порсун 13 автомат из v1, 6 timelog (roundtrip,
  open-entry до `now`, сегодня, пумодоры, повреждённый журнал, сессия
  close supersedes open), 8 интеграционных на Board (трекинг рабочей
  колонки, move-out закрывает запись и время не растёт, undo возобновляет
  запись, done/delete закрывают запись, смена рабочей колонки,
  system_sleep через конец фазы, heartbeat-голец cut, phase_finished
  событие, clamp SetTimerSettings, перезапуск сохраняет время).
  `swift test` 69 passed, `cargo test -p yatt-core` 57 passed, clippy чисто.
- **Для 4c — App Nap и троттлинг (решение владельца 2026-12-12):** пока
  таймер идёт, держи `ProcessInfo.processInfo.beginActivity(options:
  .userInitiated, reason: "Timer running")` и завершаи активность
  (endActivity) при паузе и стопе — иначе macOS может замедлять
  таймеры приложения в фоне (App Nap). Mac может при этом спокойно
  уходить в сон; настоящий сон определяй по
  `NSWorkspace.willSleepNotification`/`didWakeNotification` и
  `screensDidSleepNotification`, а не только по разрыву между тиками —
  иначе heartbeat ложно примет большой разрыв за сон и поставит
  таймер на паузу. Нужен сценарий: приложение в фоне 5 минут,
  таймер идёт, на паузу не встаёт.
  Зависимости: `jiff` (как в v1) и `serde` (derive для сериализации
  `Timer`/лога); `std::time` не хватает для «сегодня» по локальной
  границе суток.
- **Фаза 4b — FFI-слой таймера и пересборка биндингов (2026-12-12):**
  `yatt-ffi`: записи `TimerSettings`, `TaskTime` (total/today/pomodoros),
  `TimerState` (mode/phase/is_running/remaining_ms), enum `Mode`, `Phase`
  (все с `PartialEq, Eq`); `Settings` += `working_column` и `timer`;
  `Command` += `SetWorkingColumn`, `SetTimerSettings`, `TimerStartPause`,
  `TimerStopwatch`, `TimerStop`, `TimerSkip`; методы `Core.task_time(task_id)`
  и `Core.timer_snapshot()` (снимок на текущих часах; remaining_ms = план −
  прошло, ≥ 0); `CoreListener` += `phaseFinished(phase:next:)` (доставка
  `BoardEvent.phase_finished` в `drain_events`). Тесты FFI: `ffi_timer_surface`
  (дефолты settings, SetWorkingColumn/SetTimerSettings с clamp, старт
  помидора → phase Work и remaining_ms ≤ план, task_time трекаемой и
  неизвестной задачи, TimerStop, TimerStopwatch). Swift: биндинги
  перегенерированы (uniffi-bindgen, release dylib), xcframework обновлён
  (заголовки + статическая библиотека); `CoreListenerBridge` реализует
  `phaseFinished` (хук `onPhaseFinished`, потребитель — 4c); в
  `EditTranslatorTests.assertBatchSafe` новые команды отнесены к запрещённым
  в Batch. `cargo test` workspace зелёный (yatt-ffi 2), `swift test` 69
  passed, clippy yatt-core/yatt-ffi чисто.
- **Фаза 4c — Swift: таймер, кнопки, строка меню, уведомления, настройки,
  .app (2026-12-12):** FFI расширен (`TimerState` += `planned_ms`,
  `elapsed_ms`, `active_task_ids`; `Core.tickTimer() -> Bool` —
  heartbeat+tick+drain, ошибки → false; `Core.systemSleep()`), биндинги
  перегенерированы. Новые файлы: `TimerEngine.swift` (тик 200 мс как в v1 →
  `tickTimer`; публикация состояния только при смене минуты/фазы/состояния —
  `TimerLookKey`; `beginActivity(.userInitiated)` пока идёт, `endActivity`
  при паузе/стопе; `NSWorkspace` willSleep/screensDidSleep → `systemSleep`,
  didWake → тик), `TimerLook.swift` (v1-правила строк: `minutesLabel`
  «<1 мин»/«N мин»/«H ч MM мин», `formatClock` с округлением вверх,
  `formatDuration`), `StatusBarTimer.swift` (NSStatusItem: пирог-прогресс
  18 pt template-image + «24 мин» — текст добавлен по требованию владельца,
  в v1 был только пирог; в покое тусклый полный пирог; monospacedDigit;
  меню: точное время с секундами — тикает раз в секунду, пока меню открыто,
  задачи рабочей колонки (клик → окно + фокус по TaskId), Открыть yatt /
  Пауза↔Продолжить / Стоп / Пропустить), `DurationsMenu.swift` (шеврон:
  пресеты 25/5, 40/10, 50/15; подменю Работа/Перерыв/Длинный перерыв;
  «Длинный перерыв после каждой» 2…8 — добавлено по требованию владельца,
  в v1 не было; галочки на текущих; «Настройки помидора…»),
  `PomodoroNotifications.swift` (UNUserNotificationCenter; разрешение при
  первом запуске таймера; категории WORK_DONE («Начать перерыв»,
  «Пропустить») и BREAK_DONE («Начать работу»); тексты v1 дословно; звук
  Glass из бандла, при запрете уведомлений — `NSSound(named: "Glass")`),
  `SettingsWindow.swift` (окно «Настройки», NSTabViewController toolbar-стиль,
  таб «Помидор»: попапы «N мин» (списки v1 + текущее, если нестандартное),
  «N-й» 2…8, свитчи «Перерыв стартует сам»/«Работа стартует сама», выбор
  рабочей колонки; изменения через SetTimerSettings/SetWorkingColumn).
  AppDelegate: wiring ▶ (Idle → секундомер, иначе старт/пауза), 🍅
  (старт/пауза) и шеврона (меню, тап по глифам через `GlassButton.onGlyphTap`);
  «Настройки…» ⌘, в меню приложения; статус-меню, уведомления, фокус задачи
  по TaskId из строки меню. `BoardView.updateTimerState`: ▶/⏸ системные
  SF Symbols и тултипы «Секундомер»/«Пауза»/«Продолжить» (v1).
  `make_app.sh`: + копирование `Glass.aiff` в Resources (для
  UNNotificationSound); бандл 4.5 МБ. Тесты: `TimerLookTests` (14: правила
  строк v1, пирог/текст/тусклость, ключ перерисовки игнорирует секунды);
  `swift test` 83 passed, `cargo test` workspace зелёный, clippy
  yatt-core/yatt-ffi чисто. Снапшот `snapshots/phase-4c.png` — idle-шапка
  без отличий от макета; состояния «идёт»/«пауза» в макете отсутствуют
  (DESIGN-TODO). App Nap-пункт 4a реализован в `TimerEngine`.
- **Сборка .app (4c §1, 2026-12-12):** `scripts/make_app.sh` — release
  (`-Xlinker -dead_strip`), `dist/Yatt.app` с Info.plist, `strip -x`,
  ad-hoc codesign, вывод размеров; README дополнен. Проверено:
  `--snapshot` работает из бандла.
- **Правки 4c (решение владельца 2026-12-12):** (1) bundle id →
  `com.viktor.yatt` (путь данных — литерал `Yatt` в Application Support,
  от bundle id не зависит, переноса не требуется; разрешения уведомлений
  привязаны к bundle id — спросят заново при первом запуске из нового
  бандла); DESIGN-TODO про bundle id снят. (2) Звук: `Glass.aiff` больше не
  копируется в бандл; уведомления уходят без звука; Glass играет
  приложение через `NSSound(named: "Glass")` в `onPhaseFinished`,
  независимо от разрешения уведомлений. (3) Кнопки «Начать перерыв» /
  «Начать работу»: если нужная фаза уже идёт — ничего; если на паузе или
  не начата — запустить; никогда не ставят на паузу
  (`phaseStartCommand` в `TimerLook.swift`, тесты `testStartButton*`).
  Уточнён тест `timer_tracks_top_level_tasks_of_the_working_column_only`:
  добавлено явное `sub_time == 0` (подзадачи не трекаются — с 4a,
  коммит `59f85ab`). `swift test` 86 passed, `cargo test` зелёный,
  `make_app.sh` пересобирает бандл (4.4 МБ).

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

- `MainWindowFactory.swift:15` — у системного инспектора нет публичного
  материала `.inspector`: `NSSplitViewItem(inspectorWithViewController:)`
  рисует свой материал, если вью-контроллер не заливает фон. Корень панели
  прозрачный (решение владельца 2026-12-11). Макетный непрозрачный `#121212`
  не совпадает с материалом — зафиксировано в DESIGN-SYNC. Собственная
  плашка со скруглениями — отдельная задача (AGENTS §1).
- `BoardView.swift:188` — fullscreen без титлбара: хедер прижимается к краю
  экрана; состояния fullscreen в макете нет.
- `ColumnView.swift:38` — иконка «Готово» в макете отсутствует: с 2026-12-11
  временный глиф `checkmark.circle` U+100062 (15 pt, тот же путь, что у
  остальных колонок); заменить, когда появится глиф в Sketch.
- `DesignTokens.swift:84` — минимальный размер окна в макете не задан
  (используем решение владельца 800×600).
- Инспектор: hover-подсветка ряда (Frame `#ffffff0d` в макете, opacity 0) —
  состояния нет в активном виде, не реализовано (DESIGN-SYNC).
- Скругление линии дерева: в Sketch Path 2 (334AE31F) — только дуга, прямой
  участок до чекбокса не нарисован (похоже на артефакт); в коде уголок r=4 +
  плечо. Если владелец скажет — сузим до дуги.
- `crates/yatt-app` (legacy GPUI) — удалить после подтверждения владельца.
- `pomodoro`-кнопка: глиф-шеврон вместо 🍅 в части состояний (`ea94131`).
- 4c: состояния «идёт»/«пауза» кнопок шапки в макете отсутствуют — системные
  SF Symbols `play.fill`/`pause.fill` и системные тултипы v1
  (`BoardView.updateTimerState`); заменить, когда появятся состояния в Sketch.
- 4c: пирог статус-бара — CUSTOM-VIEW (нет нативного контрола круга-прогресса
  в NSStatusItem), рисуется в template NSImage 18×18.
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
