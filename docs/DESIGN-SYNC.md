# DESIGN-SYNC — процедура синхронизации токенов со Sketch

Дизайн живёт в файле Sketch (владелец держит его открытым в Sketch и сам
меняет). После «дизайн обновлён» повторяем процедуру ниже и обновляем
`swift/Sources/YattUI/DesignTokens.swift`. `design/` в репозитории не
трогаем — источник правды файл Sketch.

- Документ: **Experiments**, documentID `2A7F7A94-9DE6-4E58-A04D-4E491A0F507F`.
- Секция: **«Агент кскскс»** (`452E1206-8169-4EB4-BFA7-50E0A9A8FF0C`). В ней
  лежат артборд доски «Windows/Dark/Default + Title + Sidebar/Active Copy 2»
  (`EFAD0FA3-A46F-4CE5-8AF8-66298BF5DFAE`, 1245×915: доска 845×915 + инспектор
  400×915), группа «Check States» (`3C0D457D-…`), группа «Checkbox»
  (`59B7EB84-…`), компонент «Handle» (`523CF640-…`), два Image.
- Снято: 2026-12-11. Применено в коде (часть 2.5): 2026-12-11.

## Подключение MCP

- `opencode mcp list` → `sketch connected`. Конфиг — `opencode.json` в корне
  репо (server `http://localhost://31126/mcp`, remote). URL:
  `http://localhost:31126/mcp`.
- Сервер запускается в самом Sketch: ⌘K → **Start MCP Server** (документ
  должен быть открыт).
- Инструменты: `tools.sketch.get_document_info`, `tools.sketch.run_code`
  (скрипт передаётся **одной строкой**), `tools.sketch.get_design_assets`,
  `tools.sketch.get_screenshot`.
- `run_code` обязан начинаться с `const sketch = require('sketch')` и
  отчётавать через `console.log(JSON.stringify({...}))`; результат приходит
  строкой в кавычках.

## Скрипты синхронизации (запускать без изменений)

Передавать `script` одной строкой (ниже переносы только для читаемости).

**1. Прямые дети секции «Агент кскскс»:**

```js
const sketch = require('sketch');
const doc = sketch.getSelectedDocument();
const secs = sketch.find('[name="Агент кскскс"]', doc);
const sec = secs.find(l => l.isSection) || secs[0];
console.log(JSON.stringify({ ok: true, sectionId: sec && sec.id,
  children: (sec.layers || []).map(l => ({ id: l.id, name: l.name, type: l.type })) }));
```

**2. «Check States» + варианты чекбокса (глубина 4):**

```js
const sketch = require('sketch');
const doc = sketch.getSelectedDocument();
const st = l => { const s = l.style; return { r: s.borderRadius, opacity: s.opacity,
  fills: (s.fills || []).filter(f => f.enabled !== false).map(f => f.color),
  borders: (s.borders || []).filter(b => b.enabled !== false).map(b => ({ c: b.color, t: b.thickness, pos: b.position })) }; };
const tx = l => { const s = l.style; return { str: (l.text || '').slice(0, 50), font: s.fontFamily,
  size: s.fontSize, weight: s.fontWeight, lh: s.lineHeight, kern: s.kerning,
  ls: s.letterSpacing, color: s.textColor, align: s.alignment }; };
const d = (l, depth) => { const o = { n: l.name, t: l.type, f: { x: l.frame.x, y: l.frame.y,
  w: l.frame.width, h: l.frame.height } };
  if (l.type === 'Text') { o.text = tx(l); } else { o.s = st(l); }
  if (depth < 4 && l.layers && l.layers.length) { o.kids = l.layers.map(c => d(c, depth + 1)); } return o; };
const cs = sketch.find('#3C0D457D-3D3B-4145-983A-D91103E0B98F', doc)[0];
const cb = sketch.find('#59B7EB84-1F36-456D-BEA5-7B47707BFBE3', doc)[0];
console.log(JSON.stringify({ ok: true, checkStates: d(cs, 0), checkbox: d(cb, 0) }));
```

**3. Доска (шапки колонок, задачи «В работе», инспектор) — глубина 4:**

```js
const sketch = require('sketch');
const doc = sketch.getSelectedDocument();
const ab = sketch.find('#EFAD0FA3-A46F-4CE5-8AF8-66298BF5DFAE', doc)[0];
// те же st/tx/d, что в скрипте 2
const out = {};
out.headers = sketch.find('[name="Title Copy"]', ab).map(t =>
  ({ header: d(t.parent, 0), col: t.parent.parent.name }));
const rp = sketch.find('[name="Right Pane"]', ab)[0];
const col5 = sketch.find('[name="Stack 5"]', rp)[0];            // колонка «В работе»
out.rowsInProgress = sketch.find('Group', col5).filter(g =>
  ['Basic', 'Basic Copy', 'Nested'].includes(g.name)).map(g => d(g, 0));
const lp = sketch.find('[name="Left Pane"]', ab)[0];
const insp = sketch.find('[name="Stack 5"]', lp)[0];            // инспектор
out.inspector = insp ? d(insp, 0) : null;
console.log(JSON.stringify({ ok: true, data: out }));
```

**4. Плейсхолдер, кодпоинты глифов, фреймы колонок:**

```js
const sketch = require('sketch');
const doc = sketch.getSelectedDocument();
const ab = sketch.find('#EFAD0FA3-A46F-4CE5-8AF8-66298BF5DFAE', doc)[0];
const texts = sketch.find('Text', ab);
const cp = s => (s || '').split('').map(c => c.codePointAt(0).toString(16).toUpperCase());
console.log(JSON.stringify({ ok: true, data: {
  placeholder: texts.filter(t => (t.text || '').indexOf('Type') === 0).map(t =>
    ({ str: t.text, lh: t.style.lineHeight, color: t.style.textColor })),
  glyphs: texts.filter(t => (t.text || '').length >= 1 && t.text.codePointAt(0) > 0xFFFF)
    .map(t => ({ cps: cp(t.text), w: t.frame.width, h: t.frame.height, parent: t.parent.name })),
  boardColumns: sketch.find('[name="Stack"]',
    sketch.find('[name="Right Pane"]', ab)[0])[0].layers.map(l =>
    ({ n: l.name, w: l.frame.width, x: l.frame.x }))
} }));
```

**Радиус чекбокса** (JS-прокси не отдаёт `borderRadius`, читаем `corners`):

```js
const master = sketch.find('#BB52AB61-6D1E-4D70-B24B-C72F15ADDABB', doc)[0];
console.log(JSON.stringify(master.style.corners)); // { radii: [4], ... }
```

Размер шрифта через API не читается (на слое `size: null` — наследуется из
shared text style библиотеки «Apple iOS 27 UI Kit»). Определяем по имени
стиля: `08 Subheadline` = 15 pt, `06 Body` = 17 pt и т. д.; lineHeight
слоя читается напрямую.

## Таблица соответствия: слой Sketch → токен

Координаты — pt, внутри указанного родителя. Путь — внутри артборда доски
(EFAD0FA3) либо группы Checkbox (59B7EB84). «✓» = совпадает.

Состояние на 2026-12-11 (часть 2.5): **все расхождения применены**, колонка
«Токен → значение» отражает код после правок.

### Чекбокс (группа `Checkbox`, 59B7EB84; варианты 16×16, радиус 4)

| Слой (id) | Свойство | Токен → значение в коде |
|---|---|---|
| Active/True (CD6FDD87) | fill `#0091ff` | `Palette.checkboxOn` = 0x0091FF ✓ |
| Active/True | cornerRadius 4 | `Layout.checkboxRadius` = 4 ✓ |
| Active/True / глиф 􀆅 U+100185 (7596990F) | 14×14 в (1,1), SF Pro Display, kerning 0, `#fffffff5` | `Typography.checkmarkSize` = 14 (point size в Sketch не читается — наследуется; при 14 pt чернила ≈14.5×14.3; позиционирование — центр поля (1,1,14×14)) |
| Active/False (BB52AB61) | fill `#121212` | `Palette.checkboxOffBG` = 0x121212 ✓ |
| Active/False | border `#4d4d4d`, 1.5, Inside | `Palette.checkboxOffBorder` + `Layout.checkboxBorderWidth` = 1.5 ✓ |
| Inactive/False (DC7F33F1) | без fill, border `#4d4d4d`, 1.5, Inside | `Palette.checkboxInactiveBorder` = 0x4D4D4D ✓ + `checkboxBorderWidth` 1.5 ✓ |
| все варианты | цвет глифа `#fffffff5` | `Palette.textPrimary` = 0.96 ✓ |
| Handle (523CF640) | 16×16 | — |

### Шапка колонки (Stack 4/5/6 → Stack 2, 300×52)

| Слой | Свойство | Токен → значение в коде |
|---|---|---|
| Stack 2 | 300×52 | `Layout.columnHeaderHeight` = 52 ✓ |
| Frame (24,18,16×16) | иконка 16×16 | `columnHeaderPadX` 24 / `columnIconBox` 16 ✓ |
| Title Copy (48,16,w×20) | отступ от иконки 8 | `Layout.columnIconGap` = 8 ✓ |
| Title Copy (F4499DA3) | lh 20, `#ffffff40`, left, 15 pt | `columnTitleLineHeight` 20 / `textSecondary` 0.25 / `columnTitleSize` **15** ✓ |
| Title (глифы 5E3A2AAF, 7DD3DFDB, 6E28BB56; текстовый слой box 16×16) | U+100223 / U+100644 / U+1009A7; **fontSize 15, lineHeight 22** (значения владельца от 2026-12-11 — через API fontSize не читается); глиф по центру box | `columnIconSize` = **15** / `columnIconLineHeight` = **22** ✓ |
| Stack 4/5/6 | ширина 300, x=0/300/600, «Готово» в фрейме **нет** | `columnMinWidth` 300 ✓; колонки в коде тянутся (решение владельца); иконка «Готово» — DESIGN-TODO |

### Задачи «В работе» (Stack 5; Scroll View (0,52) → Stack 2 (12,0); ряды y=8/100/192)

| Слой | Свойство | Токен → значение в коде |
|---|---|---|
| Scroll View / Stack 2 | первый ряд на y=8 | `Layout.listPadY` = **8** ✓ (было 12) |
| ряд | ширина 276 (=300−2×12), зазор 4 | `listPadX` 12 ✓ / `rowGap` 4 ✓ |
| Stack 3 (12,8,252×72) | внутренние отступы 12 / 8 | `listInnerPadX`+`rowPadX` 12 ✓ / `rowPadY` **8** ✓ |
| Leading Container → Checkbox (0,4,16×16) | центр чекбокса = центр первой строки | `checkboxSize` 16 ✓; в коде центр строки 24 pt ✓ |
| Text (24,0,228×72) | отступ текста 8 от чекбокса | `Layout.rowTextGap` = 8 ✓ |
| Text (07134F0B) | 15 pt, lh 24, `#fffffff5` | `taskSize` **15** / `taskLineHeight` **24** ✓; вертикаль — глиф центрирован в строке (`CenteredTextLayoutFragment`) |
| Nested → Stack 6 (0,82,228×48) | подзадача на 10 pt ниже текста родителя | `Layout.subtaskGap` = **10** ✓ |
| Nested → Text (24,0,204×48) | вложенность: текст на 24 правее | `Layout.nestingStep` = 24 ✓ |
| Nested → Leading Container/Stack 2/Path (AB20B530, 7.5,2.5,1×60.5) | линия дерева: центр x=20 от края ряда, 1 px Center, `#262626` | `Layout.treeLineXFromRow` = **20** ✓ / `treeLineWidth` = **1** ✓ / `Palette.treeLine` ✓ |
| Frame ряда (0,0,276×h) | fill `#1e1e1e`, border `#ffffff1a` 1 Inside (у Nested opacity 0) | `Palette.contentBG`/`windowBorder` ✓; фон ряда в коде не рисуется (ряды — сплошной текст) |
| интервал между карточками | 8+4+8 = 20 (padY + gap + padY) | `Layout.rowSpacing` = 20 ✓ (paragraphSpacing) |

### Плейсхолдер (Stack 4 «Бэклог»; ряд Basic 6C325A2F (0,8,276×40) = 8+24+8)

| Слой | Свойство | Токен → значение в коде |
|---|---|---|
| Text «Type new task» (7C85A125, 24,0,228×24) | **без многоточия**, 15 pt, lh 24, `#8a8a8aff` | `Strings.placeholder` ✓ / `placeholderSize` **15** ✓ / `placeholderLineHeight` **24** ✓ / `Palette.textPlaceholder` = 0x8A8A8A ✓ |
| (решение владельца: плейсхолдер только в «Бэклоге» — перекрывает макет) | | в силе |

### Инспектор (Left Pane, 400×915; Stack 5 (24,100,366×92))

| Слой | Свойство | Токен → значение в коде |
|---|---|---|
| Stack 2 «Подзадачи» (0,0,366×54) | 54 | `Layout.paneSectionHeight` = 54 ✓ |
| Title Copy (0,16,79×22) | lh 22, `#ffffff40` | `Typography.detailSection*` = 15/22 ✓, цвет ✓ |
| Stack (87,25.5,279×3) → Path (0,2,279×1) | пунктир `#ffffff1a`, 1, Center, x=87, ширина 279 | `paneSectionDividerX`/`Width` = ✓ / ✓ |
| Stack 2 подзадача (3,70,360×22) | x=3, высота 22 | `paneSubtaskIndent`/`RowHeight` = 3 ✓ / 22 ✓ |
| Text (24,0,336×22) | lh 22, `#fffffff5` | `Typography.detailTask*` = 15/22 ✓ |
| Stack (0,0,16×20) → Checkbox (0,2,16×16) | чекбокс по центру строки | ✓ |
| Frame (−8,−7,376×36) fill `#ffffff0d`, opacity 0 | hover/подсветка ряда — в макете выключена | не реализовано; состояния hover в макете нет (`DESIGN-TODO`) |
| Left Pane | 400×915, x=845 | `Layout.paneWidth` = 400 ✓; перетаскивание 350…600 (решение владельца 2026-12-11) |

## Решения владельца от 2026-12-11 (проверка «Sketch ↔ ТЗ»)

- **Цвета — только семантические системные macOS** (AGENTS.md §6 п.10):
  `NSColor.labelColor`, `secondaryLabelColor`, `tertiaryLabelColor`,
  `quaternaryLabelColor`, `placeholderTextColor`, `separatorColor`,
  `windowBackgroundColor`, `controlBackgroundColor`,
  `underPageBackgroundColor`, `controlAccentColor`,
  `selectedContentBackgroundColor`, `systemFill`-семейство и т.д. Светлая и
  тёмная тема — из системы, свои светлые значения не придумывать. Hex из
  Sketch — только для выбора подходящего системного цвета, в коде hex не
  используется. Своих цветов (`NSColor(name:dynamicProvider:)`, hex) нет,
  пока владелец явно не разрешит их для конкретного токена.

## Часть 3: системные цвета — ПРИМЕНЕНО (решения владельца от 2026-12-11)

Системные цвета измерены в `darkAqua` (SDK macOS, resolved в sRGB);
полупрозрачные скомпозированы поверх реального фона токена. «Δavg» —
средняя разница каналов 0…255 к hex из Sketch. В коде hex нет совсем:
`Palette` — только семантические `NSColor` (AGENTS.md §6 п.10).

| Токен | Sketch (тёмн.) | Системный цвет (решение) | Dark | Δavg |
|---|---|---|---|---|
| windowBG | `#121212` | `windowBackgroundColor` | `#1E1E1E` | 12 |
| contentBG | `#1E1E1E` | `controlBackgroundColor` | `#1E1E1E` | 0 |
| checkboxOffBG | `#121212` | `controlBackgroundColor` | `#1E1E1E` | 12 |
| dragCardBG | `#1E1E1E` | `controlBackgroundColor` | `#1E1E1E` | 0 |
| windowBorder | `#FFFFFF` @ 20 % | **токен удалён** — рамку окна рисует система | — | — |
| paneBorder | `#FFFFFF` @ 10 % | `separatorColor` | `#2E2E2E` | 4 |
| divider | `#FFFFFF` @ 5 % | `separatorColor` | `#393939` | 16 |
| dividerStrong | `#FFFFFF` @ 10 % | `separatorColor` | `#393939` | 5 |
| dragCardBorder | `#FFFFFF` @ 10 % | `separatorColor` | `#393939` | 5 |
| treeLine | `#262626` | `separatorColor` | `#393939` | 19 |
| textPrimary | `#FFFFFF` @ 96 % | `labelColor` | `#DDDDDD` | 25 |
| textTitle | `#FFFFFF` | `labelColor` | `#DBDBDB` | 36 |
| textSecondary | `#FFFFFF` @ 25 % | `tertiaryLabelColor` | `#565656` | 0 |
| textPlaceholder | `#8A8A8A` | `placeholderTextColor` | `#949494` | 10 |
| handle | `#4D4D4D` | `tertiaryLabelColor` | `#565656` | 9 |
| checkboxOn | `#0091FF` | `controlAccentColor` | `#007AFF` | 8 |
| галочка чекбокса | `#FFFFFF` @ 96 % | `alternateSelectedControlTextColor` | `#FFFFFF` | 4 |
| checkboxOnHighlight | `#FFFFFF` @ 5 % | `quaternarySystemFill` | — | 2 |
| checkboxOffBorder | `#4D4D4D` | `tertiaryLabelColor` | `#565656` | 9 |
| checkboxInactiveBorder | `#4D4D4D` | `tertiaryLabelColor` | `#565656` | 9 |
| dropPreviewBG | `#FFFFFF` @ 2 % | `quaternarySystemFill` | — | 3 |
| capsuleFill | `#333333` | `systemFill` | `#343434` | 1 |
| glyphPrimary60 | `#FFFFFF` @ 57.6 % | `secondaryLabelColor` | `#9A9A9A` | 6 |
| glyphPrimary30 | `#FFFFFF` @ 28.8 % | `tertiaryLabelColor` | `#565656` | 9 |

Решения владельца по спорным токенам (2026-12-11): «используем системные
везде» — textTitle/textPrimary → `labelColor`; рамки чекбокса →
`tertiaryLabelColor`; фоны → `windowBackgroundColor`/`controlBackgroundColor`;
чекбокс → `controlAccentColor`, галочка → `alternateSelectedControlTextColor`
(в системном чекбоксе она белая); линии/рамки → `separatorColor`;
`windowBorder` удалён.

### Реактивность темы

- Слой-фоны (`CALayer.cgColor`) переразрешаются в
  `viewDidChangeEffectiveAppearance` (`BoardView`, `CheckboxView`; фон окна —
  через `BoardView`, т.к. `NSWindow` не обновляет динамический
  `backgroundColor` сам) и по `NSColor.systemColorsDidChangeNotification`
  (смена акцента) с каскадом `needsDisplay` по поддереву доски.
- Цвета в `draw(_:)` и атрибутах текста — динамические `NSColor`,
  резолвятся на момент отрисовки.

### Наблюдение (артефакт снапшота, не бага UI)

Оффскрин-рендер `cacheDisplay` (`--snapshot`) композитит полупрозрачные
текстовые цвета `NSTextFieldCell` **дважды** (α²: `tertiaryLabelColor`
выглядит как 43.75 % вместо 25 %, `secondaryLabelColor` как 79.75 % вместо
55 %). Проверено скриншотом живого окна (`screencapture -l`): на экране
рендер одиночный, как у системных приложений. Артефакт только в снапшотах
и был раньше (старые RGBA-альфы шли тем же путём). Цвета, рисуемые через
CoreText (текст задач в `NSTextView`), не затронуты.

### Sketch: Color Variables

Созданы 11 свотчей `macOS/<имя>` с тёмными значениями из таблицы
(`labelColor`, `secondaryLabelColor`, `tertiaryLabelColor`,
`placeholderTextColor`, `separatorColor`, `systemFill`,
`quaternarySystemFill`, `windowBackgroundColor`, `controlBackgroundColor`,
`controlAccentColor`, `alternateSelectedControlTextColor`). Слои не
привязаны, документ не сохранён — перепривязку делает владелец.

### Что не проверено снапшотом

Другой акцент (графит/розовый) и Increase Contrast программно не
включаются — код покрывает их через `systemColorsDidChangeNotification`
(акцент) и семантические цвета (контраст). Проверить вручную: смена
акцента в Системных настройках перекрашивает чекбоксы без перезапуска;
в light режиме нет белого текста на белом (снапшот `snapshots/board-light.png`
проверен: заголовки, глифы, рамки — контрастные).

- **Колонки:** по ТЗ — тянутся с минимумом 300 (фикс. 300 в Sketch — не брать).
- **Окно:** по ТЗ — 1280 × 800, минимум 800 × 600 («пох, не критично»).
- **Правая панель:** ширина **350…600**; дальше — кастомная панель со
  скруглениями (плашка контента на фоне окна `.inspector`) — отдельная
  задача. AGENTS.md §1 обновлён.
- **Титлбар:** нативный, но иконки внутри кнопок — кастомные (глифы макета)
  в размер нативных; если невозможно — кастомный тулбар. Отдельная задача.

## Порядок синхронизации

1. Проверить `opencode mcp list` → `sketch connected`; в Sketch открыт файл,
   сервер запущен (⌘K → Start MCP Server). Проверить documentID скриптом 0:
   `tools.sketch.get_document_info({})`.
2. Прогнать скрипты 1–4 (по одной строке каждый), сохранить вывод рядом
   (`docs/sketch/sketch-dump-<дата>.json` при необходимости).
3. Сравнить каждое значение с колонкой «Токен → значение» таблицы выше.
4. Обновить `swift/Sources/YattUI/DesignTokens.swift`: значения + ссылка на
   слой Sketch (id + имя) в комментарии. Hex-литералы вне токенов запрещены.
5. Обновить эту таблицу («Токен → значение» и дату снятия).
6. Снапшот: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift
   build --package-path swift && swift/.build/debug/Yatt --snapshot
   snapshots/board.png`; сверка с живым Sketch (при расхождении верить
   Sketch; PNG-экспорт в `design/screens/` может отставать).
7. Отчёт: что изменилось в Sketch, что поменяли в токенах, что осталось как
   было (решения владельца).

## Расхождения от 2026-12-11 — ПРИМЕНЕНЫ (часть 2.5, этот коммит)

1. Текст задачи 15 pt / lh 24 — применено (`taskSize`/`taskLineHeight`).
2. Плейсхолдер «Type new task» без многоточия, lh 24, `#8a8a8a` — применено.
3. Заголовок колонки 15 pt — применено (`columnTitleSize`).
4. `rowPadY` 8 — применено; вместе с ним `listPadY` 12 → 8 (Scroll View →
   Stack 2: первый ряд y=8; нужно для совпадения первой строки).
5. Рамка чекбокса 1.5 Inside, inactive `#4d4d4d` — применено
   (`checkboxBorderWidth`, `checkboxInactiveBorder`).
6. Глиф чекбокса: point size 14, поле (1,1,14×14) — применено
   (`checkmarkSize` = 14).
7. Глифы шапки: fontSize 15 / lineHeight 22 (значения владельца; рамки
   слоёв 20–22 — только позиционирование, по центру box 16×16) — применено
   (`columnIconSize` = 15, `columnIconLineHeight` = 22).
8. Отступ подзадачи +10 — применено (`Layout.subtaskGap`).
9. Линия дерева x=20 от края ряда, 1 px — применено (`treeLineXFromRow`,
   `treeLineWidth`).
10. «Готово» в Sketch нет — 4 колонки остаются (подтверждённое исключение);
    иконка «Готово» — DESIGN-TODO.
11. Колонки: решение владельца — по ТЗ (тянутся, мин. 300).
12. Hover-подсветка ряда инспектора — не реализовано (состояния нет в
    активном виде), DESIGN-TODO.

Наблюдение (не правка): скругление линии дерева в Sketch — Path 2
(334AE31F, 7.5×8) — только дуга, прямой участок до чекбокса подзадачи в
макете не нарисован (вероятно, артефакт); в коде рисуется уголок r=4 + плечо
до 8 pt перед чекбоксом, как в исходной реализации.
