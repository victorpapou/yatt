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
| Active/True (CD6FDD87) | fill `#0091ff`, отдельного highlight-слоя в живом Sketch больше нет | `Palette.checkboxOn` = `controlAccentColor` (dark `#007AFF`, Δ8) — решение владельца 2026-12-11: системный акцент |
| Active/True | cornerRadius 4 | `Layout.checkboxRadius` = 4 ✓ |
| Active/True / глиф 􀆅 U+100185 (7596990F) | 14×14 в (1,1), SF Pro Display, kerning 0, `#fffffff5` | раунд 5: нативный SF Symbol `checkmark` (`NSImage` / отрисовка в контексте строки), point size **11**, weight **medium** (вес задал владелец 2026-12-12 — слой в Sketch без shared-стиля, fontWeight не читается). Чернила 9.5×9.4 — против PUA-рендера 9.5×9.5 и Sketch 10×9.5 в допуске 1 px @2x; размер `checkmarkSymbolSize` заменил `checkmarkSize` 12.5 |
| Active/False (BB52AB61) | fill `#121212` | `Palette.checkboxOffBG` = `windowBackgroundColor` (dark `#1E1E1E`, Δ12) — вторая правка владельца 2026-12-11 («системные, ближе к макету»): `systemFill` (`#343434`, Δ34) отклонён; у плейсхолдера «Type new task» заливки нет |
| Active/False | border `#4d4d4d`, 1.5, Inside | `Palette.checkboxOffBorder` = `tertiaryLabelColor` + `Layout.checkboxBorderWidth` = 1.5 ✓ |
| Inactive/False (DC7F33F1) | без fill, border `#4d4d4d`, 1.5, Inside (в `tokens.md` было `#262626`; живой Sketch 2026-12-11 — `#4D4D4D`) | `Palette.checkboxInactiveBorder` = `tertiaryLabelColor` + `checkboxBorderWidth` 1.5 ✓ |
| все варианты | цвет глифа `#fffffff5` | `Palette.checkmark` = `alternateSelectedControlTextColor` (белый) |
| Handle (523CF640) | 16×16 | — |

### Шапка колонки (Stack 4/5/6 → Stack 2, 300×52)

| Слой | Свойство | Токен → значение в коде |
|---|---|---|
| Stack 2 | 300×52 | `Layout.columnHeaderHeight` = 52 ✓ |
| Frame (24,18,16×16) | иконка 16×16 | `columnHeaderPadX` 24 / `columnIconBox` 16 ✓ |
| Title Copy (48,16,w×20) | отступ от иконки 8 | `Layout.columnIconGap` = 8 ✓ |
| Title Copy (F4499DA3) | lh 20 в Sketch, но владелец 2026-12-11: **lh 24, как у текста заметки** (лейблы стояли ниже); ink лейбла совпадает по Y с ink иконки | `columnTitleLineHeight` **24** (box в шапке 52: y = 14) / `columnTitleInkLift` **2.5** — AppKit сажает ink ниже центра строки; `textSecondary` 0.25 / `columnTitleSize` **15** ✓ |
| Title (глифы 5E3A2AAF, 7DD3DFDB, 6E28BB56; текстовый слой box 16×16) | нативные SF Symbols `tray` / `hammer` / `eyes` (`NSImage(systemSymbolName:)` в `NSImageView`, `contentTintColor` = `textSecondary`), point size **15**, weight **regular** — из имени shared-стиля слоёв «08 Subheadline/1 Default» (вариант Default = Regular; fontWeight/fontSize через Sketch API не читаются — null). Раунд 5: владелец велел перевести ВСЕ иконки на SF Symbols («кодпоинты зависят от установленного шрифта»); контейнер **16×16**, картинка центрируется, слот не клипует | `columnIconSymbolSize` = **15** / `columnIconBox` = **16** ✓ |
| Stack 4/5/6 | ширина 300, x=0/300/600, «Готово» в фрейме **нет** | `columnMinWidth` 300 ✓; колонки в коде тянутся (решение владельца); «Готово» — временный глиф `checkmark.circle` U+100062 (владелец 2026-12-11) |
| все иконки шапки (нет в Sketch для «Готово») | одна шапка-шаблон: `ColumnPresentation` (symbol + title + placeholder rule); все иконки — SF Symbols одного веса в контейнере 16×16, картинка центрируется на слоте и может выступать за него (слот не клипует), шапка — **неflipped** `NSView` (y снизу) | `NSImageView` по центру слота (ink-центр 101.75–102.25 pt @2x, центр слота 101.75); «Готово» — `checkmark.circle`; title — `columnTitleInkLift` 2.5 на ту же центральную линию |

### Задачи «В работе» (Stack 5; Scroll View (0,52) → Stack 2 (12,0); ряды y=8/100/192)

| Слой | Свойство | Токен → значение в коде |
|---|---|---|
| Scroll View / Stack 2 | первый ряд на y=8 | `Layout.listPadY` = **8** ✓ (было 12) |
| ряд | ширина 276 (=300−2×12), зазор 4 | `listPadX` 12 ✓ / `rowGap` 4 ✓ |
| Stack 3 (12,8,252×72) | внутренние отступы 12 / 8 | `listInnerPadX`+`rowPadX` 12 ✓ / `rowPadY` **8** ✓ |
| Leading Container → Checkbox (0,4,16×16) | центр чекбокса = центр первой строки | `checkboxSize` 16 ✓; в коде центр строки 24 pt ✓ |
| Text (24,0,228×72) | отступ текста 8 от чекбокса | `Layout.rowTextGap` = 8 ✓ |
| Text (07134F0B) | 15 pt, lh 24, `#fffffff5` | `taskSize` **15** / `taskLineHeight` **24** ✓; вертикаль — глиф центрирован в строке (`CenteredTextLayoutFragment`) |
| Nested → Stack 6 (0,82,228×48) | в Sketch подзадача на 10 pt ниже текста родителя; владелец 2026-12-11 (раунд 3): между sub-айтемами меньше, но Tab сдвигает айтем только по горизонтали | `Layout.subtaskGap` = **10** — это зазор **после подзадачи**; зазор после верхнеуровневой строки остаётся `rowSpacing` 20, поэтому при вложении верхняя граница айтема не двигается |
| Nested → Text (24,0,204×48) | вложенность: текст на 24 правее | `Layout.nestingStep` = 24 ✓ |
| Nested → Leading Container/Stack 2/Path (AB20B530, 7.5,2.5,1×60.5) | линия дерева: центр x=20 от края ряда, 1 px Center, `#262626` | `Layout.treeLineXFromRow` = **20** ✓ / `treeLineWidth` = **1** ✓ / `Palette.treeLine` = `separatorColor`, но рисуется через `opaqueTreeLine(over:)` — композит поверх `contentBG` (dark `#393939`) |
| Frame ряда (0,0,276×h) | fill `#1e1e1e`, border `#ffffff1a` 1 Inside (у Nested opacity 0) | `Palette.contentBG`/`windowBorder` ✓; фон ряда в коде не рисуется (ряды — сплошной текст) |
| интервал между карточками | 8+4+8 = 20 (padY + gap + padY) между верхнеуровневыми; 10 — после подзадачи | `Layout.rowSpacing` = 20 / `Layout.subtaskGap` = 10 (paragraphSpacing по глубине самой строки) |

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
| checkboxOffBG | `#121212` | `windowBackgroundColor` — решение владельца 2026-12-11 «системные, ближе к макету» (Δ12; `systemFill` `#343434` отклонён, Δ34); у плейсхолдера «Type new task» заливки нет | `#1E1E1E` | 12 |
| dragCardBG | `#1E1E1E` | `controlBackgroundColor` | `#1E1E1E` | 0 |
| windowBorder | `#FFFFFF` @ 20 % | **токен удалён** — рамку окна рисует система | — | — |
| paneBorder | `#FFFFFF` @ 10 % | `separatorColor` | `#2E2E2E` | 4 |
| divider | `#FFFFFF` @ 5 % | `separatorColor` | `#393939` | 16 |
| dividerStrong | `#FFFFFF` @ 10 % | `separatorColor` | `#393939` | 5 |
| dragCardBorder | `#FFFFFF` @ 10 % | `separatorColor` | `#393939` | 5 |
| treeLine | `#262626` | `separatorColor`, композит поверх `contentBG` через `Palette.opaqueTreeLine(over:)` (opaque) | `#393939` | 19 |
| textPrimary | `#FFFFFF` @ 96 % | `labelColor` | `#DDDDDD` | 25 |
| textTitle | `#FFFFFF` | `labelColor` | `#DBDBDB` | 36 |
| textSecondary | `#FFFFFF` @ 25 % | `tertiaryLabelColor` | `#565656` | 0 |
| textPlaceholder | `#8A8A8A` | `placeholderTextColor` | `#949494` | 10 |
| handle | `#4D4D4D` | `tertiaryLabelColor` | `#565656` | 9 |
| checkboxOn | `#0091FF` | `controlAccentColor` | `#007AFF` | 8 |
| галочка чекбокса | `#FFFFFF` @ 96 % | `alternateSelectedControlTextColor` | `#FFFFFF` | 4 |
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
- Панель инспектора больше не заливается своим цветом: материал рисует
  системный `NSSplitViewItem(inspectorWithViewController:)`. Проверено
  пробой SwiftUI `.inspector` на том же фоне: dark `#1C1C1C` поверх
  `#1E1E1E`, light `#FBFBFB`.

### Правки владельца после демо (2026-12-11)

**Раунд 1**

1. **Смена темы.** Окно не перекрашивалось при переключении: слой-фоны
   резолвились в устаревшем `NSAppearance.current`. Теперь `BoardView`
   переразрешает свой фон и фон окна через `performAsCurrentDrawingAppearance`
   в новом `effectiveAppearance` и инвалидирует поддерево.
   Проверено live-сменой через временный `--debug-theme`
   (снято: было `#1E1E1E` → стало `#FFFFFF`; флаги удалены).
2. **Заливка чекбоксов.** Первая правка (теперь заменена):
   `checkboxOffBG` = `systemFill`. Владелец затем выбрал «системные, ближе
   к макету» → `windowBackgroundColor` (см. таблицу выше); заливки нет
   только у чекбокса-плейсхолдера «Type new task».
3. **Фон за инспектором.** Сначала корень панели заливался `contentBG`
   (системное стекло давало светлую плашку). Затем владелец: «у сайдбара
   должен быть материал .inspector» — заливка убрана, виден системный
   материал инспектора (см. таблицу и раздел «Реактивность темы»).
4. **Иконка «Готово».** В Sketch четвёртой иконки нет; временно —
   `checkmark.circle` 15 pt в слоте 16×16 (владелец: «поставь пока чекбокс
   в кружке»). С раунда 3 это тот же текстовый PUA-глиф U+100062, что и у
   остальных колонок (см. п. 10).

**Раунд 2**

5. **Токены чекбоксов из живого Sketch.** Active/False — филл `#121212`
   (→ `windowBackgroundColor`), рамка `#4D4D4D` 1.5 Inside (→
   `tertiaryLabelColor`); Inactive/False — без филла, рамка теперь тоже
   `#4D4D4D` (в `tokens.md` было `#262626`); Active/True — одна заливка
   `#0091FF` (→ `controlAccentColor`), отдельного 5 % highlight-слоя больше
   нет, глиф `#FFFFFFF5` (→ `alternateSelectedControlTextColor`).
6. **Нативные размеры иконок тулбара.** Замерены нативный тулбар Reminders
   (те же 36 pt glass-капсулы: лупа 16 × 16.5 pt, sidebar 19.5 × 15,
   плюс/смарт-лист 13.5–19 pt), System Settings (навигационный шеврон
   8 × 14) и NSToolbar-проба (play 14.5 × 16.5). С раунда 4 иконки тулбара —
   те же SF Symbols, но нативные картинки (`NSImage(systemSymbolName:)`,
   regular weight) по центру капсулы: point size 17 → лупа 16.5 × 16.5,
   20 → play 14.6 × 16.4, 17 → sidebar 20 × 15.5, 17.5 → xmark 13.6 × 13.6.
   Раньше те же чернила набирались растянутым PUA-текстом, и штрих выходил
   жирнее нативного (владелец, раунд 4). Шеврон помодоро оставлен PUA 8 pt:
   его чернила 6.5 × 3.7 совпадают с нативным меню-шевроном (~7 × 4).
7. **«Готово» в шапке.** Первый вариант (глиф `checkmark.circle` картинкой)
   требовал собственного сдвига и расходился с остальными по весу. Теперь все
   четыре иконки — один текстовый путь: 15 pt PUA-глиф, lh 22, слот 16×16;
   общий `columnIconInkLift` = 2 поднимает ink в центр слота (203.5 px @2x).
   Ни тексты, ни ширина не двигались.
8. **Линия дерева подзадач.** `separatorColor` полупрозрачный; вертикали
   соседних подзадач совпадают и наслаивались. Теперь
   `Palette.opaqueTreeLine(over:)` один раз композитит его поверх
   `contentBG` (dark `#393939`, light `#E6E6E6`) — линия непрозрачная.
9. **Материал инспектора.** AppKit не имеет публичного
   `NSVisualEffectView.Material.inspector`; системный
   `NSSplitViewItem(inspectorWithViewController:)` сам рисует материал, если
   вью-контроллер не заливает фон. Корень панели — прозрачный `NSView`;
   проверено против SwiftUI `.inspector` (dark `#1C1C1C` поверх `#1E1E1E`,
   light `#FBFBFB`). Макетный `#121212` непрозрачный — расхождение
   зафиксировано (материал выбран владельцем).
10. **Шаблон колонки и центрирование иконок.** Владелец: стилизация колонок
    должна быть одинаковой и генерироваться циклом, а символ в 16×16 — одной
    толщины и по центру. Введён `ColumnPresentation` (id, title, glyph,
    showsPlaceholder) — единственное, чем колонки различаются стилистически;
    `ColumnView` строит шапку из него без веток `if column == …`, а
    `BoardView`/`EditTranslator` берут из него правило плейсхолдера. Число
    колонок теперь `ColumnId.all.count` (токен `Layout.columnCount` удалён) —
    новая колонка добавляется строкой в таблицу, не правкой раскладки.

**Раунд 3**

11. **Контейнер иконки 16×16.** Владелец: «у нас ведь чекбокс 16 pt — сделай
    16×16 размер контейнера иконки колонки». Иконка живёт в отдельном
    `NSView` 16×16 в слоте (24, 18); текстовый глиф внутри сохраняет
    дизайнерскую строку 22 pt и перекрывает контейнер, поэтому не
    обрезается (контейнер не клипует подвью). Замер ink — 101.5–101.75 pt
    @2x, центр контейнера 101.75.
12. **Лейбл по центру иконки.** Владелец: «лейбл колонки сдвинут ниже
    центра, центрируй его с иконкой по Y». AppKit сажает ink строки ниже
    центра, поэтому заголовок поднят на `columnTitleInkLift` = 2.5:
    cap-центр 101.75 pt @2x = центр ink иконки; горизонталь не менялась.
13. **Меньше расстояние между sub-айтемами.** Владелец: «между sub-айтемами
    меньше расстояния; проверка — сделать айтем саб-айтемом, потом
    саб-саб-айтемом: он должен сдвинуться только по горизонтали». Зазор
    после строки принадлежит самой строке: depth > 0 → `subtaskGap`,
    depth 0 → `rowSpacing` 20 (раньше зазор зависел от следующей строки).
    С раунда 4 `subtaskGap` = 8 и правило расширено (п. 17). Вложенность
    двигает x на 24 pt на уровень.

**Раунд 4**

14. **Иконка не обрезается контейнером.** Владелец: «иконка не должна быть
    обрезана контейнером, быть центрирована». 15 pt PUA-глиф шире 16 pt:
    у молотка чернила 18.5 pt, у лупы/глаз 17 pt. Текстовое поле теперь
    получает ширину `fittingSize` (не 16) и центрируется на слоте 16×16;
    слот остаётся ровно 16×16 и ничего не клипует. Полные чернила: слот
    по-прежнему 16×16, перекрытие симметричное (проверено кропом — молоток
    и чекмарк в круге видны целиком).
15. **Толщина символа в шапке — ОТМЕНЕНО.** Замечание владельца «меня
    смущает толщина символа в хедере колонки» было ошибочно понято как
    запрос на замену: иконки колонок перевели на нативные SF Symbols.
    Владелец 2026-12-12: «я не просил там ничего трогать» — откат к
    PUA-глифам (`ColumnPresentation.glyph`, `glyphLabel`, fontSize 15 /
    lineHeight 22, `columnIconInkLift` 2). Толщина осталась текстовая, как
    было одобрено ранее; правка «не обрезается / центрирована» (п. 14) и
    зазор «иконка→заголовок» (п. 16) сохранены. Тулбар не тронут — нативные
    символы там остались (их замена была отдельным принятым решением).
16. **Одинаковый зазор «иконка→заголовок» = «чекбокс→текст».** Владелец:
    расстояние между иконкой заголовка и заголовком должно быть таким же,
    как между чекбоксом и текстом задачи. Лейаут-зазор и там и там 8 pt
    (иконка 24…40 → заголовок от 48; чекбокс 24…40 → текст от 48), но
    `NSTextFieldCell` добавлял заголовку ~2 pt внутренней padding, и
    визуально выходило ~11 pt против ~9 pt. Ячейка заголовка теперь без
    padding (`UnpaddedFieldCell`, лево-выровненный лейбл), чернила
    заголовка начинаются на 49 pt (отступ глифа 1 pt), как в Sketch
    (текстовый слой от 48). Замер по снапшоту: иконка 24…40 → заголовок
    49 = 9 pt; чекбокс 24…40 → текст 48.5 = 9 pt.

17. **Единый зазор 12 между всеми строками.** Владелец: сначала «давай 8
    попробуем. если будет мало - 12» (внутри поддерева), затем
    «между основными тоже нужно делать 8. между всеми», после просмотра
    демо — «давай 12 везде да». Итог: один зазор
    `Layout.rowSpacing` = 12 между всеми соседними строками —
    карточка→карточка, родитель→первая подзадача, подзадача→подзадача;
    ветвление по depth удалено. Отклонение от Sketch (там между карточками
    20 = 8+4+8) по решению владельца, перекрывает макет. Замер по
    снапшоту (по чекбоксам): карточки из 2 строк идут lineTop через
    60 pt = 24+24+12 — зазор ровно 12; однострочные карточки идут через
    36 = 24+12. Внутри задачи перенос — ровно 24. `subtaskGap` удалён.

**Раунд 5**

18. **Все иконки — нативные SF Symbols, PUA-кодпоинты удалены.** Владелец:
    «Переведи все иконки с PUA-кодпоинтов на нативные SF Symbols. Это
    нативный способ, кодпоинты зависят от установленного шрифта». Задача
    конкретизировала конфигурацию: `NSImage(systemSymbolName:
    accessibilityDescription:)` в `NSImageView` или `image` у кнопки, вес —
    по текстовому слою в Sketch через MCP, цвет — `contentTintColor`
    системными цветами, позиция — центр слота 16×16, допуск 1 px @2x.

    Веса из Sketch (MCP): у шапок (tray/hammer/eyes) и search shared-стиль
    «08 Subheadline/1 Default» / «03 Title2/1 Default» — вариант Default =
    **regular**. У play.fill, xmark, sidebar, chevron.down, checkmark
    (чекбокс) shared-стиля нет, `fontWeight`/`fontSize` через API = null —
    владелец задал: **шеврон — semibold, галочка — medium** (остальные уже
    native regular, приняты ранее).

    Итог по местам: шапки колонок — `NSImageView`, point 15, regular;
    галочка чекбокса (и в строке текста, и в `CheckboxView`) — `checkmark`,
    point 11, medium (чернила 9.5×9.4 vs PUA 9.5×9.5 и Sketch 10×9.5 —
    в допуске); шеврон помодоро — `chevron.down`, point 8, semibold
    (чернила 7×4.1 vs PUA 6.5×3.7 — в допуске); 🍅 осталась эмодзи.
    Тулбар (search/play/sidebar/xmark) уже был native — не менялся.
    Удалены: `enum Glyph` (все PUA-константы), `glyphLabel`,
    `columnIconSize`/`columnIconLineHeight`/`columnIconInkLift`,
    `checkmarkSize`; `GlassButton.Glyph` получил `weight`.
    Замер по снапшоту (dark): ink шапок центрирован на слоте (cy 101.75–
    102.25 при центре 101.75), hammer/eyes выше PUA на 1 pt (отклонение
    от «тех же чернил», отмечено владельцу в отчёте).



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
6. Глиф чекбокса: point size 14 — заменено 2026-12-11 по правке владельца
   («слишком большая»): `checkmarkSize` = 12.5 (чернила 9.5×9.5 vs макетные
   10×9.5).
7. Глифы шапки: fontSize 15 / lineHeight 22 (значения владельца; рамки
   слоёв 20–22 — только позиционирование, по центру box 16×16) — применено
   (`columnIconSize` = 15, `columnIconLineHeight` = 22).
8. Отступ подзадачи +10 — в Sketch это зазор родитель→подзадача; с раунда 3
   зазор принадлежит самой строке: подзадача (depth > 0) отдаёт 10,
   верхнеуровневая — 20, чтобы Tab сдвигал айтем только по горизонтали
   (`Layout.subtaskGap`).
9. Линия дерева x=20 от края ряда, 1 px — применено (`treeLineXFromRow`,
   `treeLineWidth`); рисуется непрозрачным композитом `separatorColor`
   поверх `contentBG` (`opaqueTreeLine`).
10. «Готово» в Sketch нет — 4 колонки остаются (подтверждённое исключение);
    иконка «Готово» — временный глиф `checkmark.circle` U+100062 (2026-12-11),
    тот же текстовый путь и размер, что у трёх глифов макета.
11. Колонки: решение владельца — по ТЗ (тянутся, мин. 300).
12. Hover-подсветка ряда инспектора — не реализовано (состояния нет в
    активном виде), DESIGN-TODO.
13. Заливка off-чекбокса (фаза 4d, решение владельца 2026-12-12): в Sketch
    у Active/False и Inactive/False заливка есть (`#121212` на тёмном, белая
    на светлом), без заливки — только чекбокс строки-плейсхолдера «Type new
    task». Ни один системный цвет не совпадает в обеих темах → разрешённое
    исключение из правила «только системные цвета» (AGENTS §6.10): токен
    `checkboxOffFill` — `NSColor(name:dynamicProvider:)`, тёмный `#121212`,
    светлый `#FFFFFF`. Применено в `CheckboxView` и отрисовке чекбоксов
    колонок.

Наблюдение (не правка): скругление линии дерева в Sketch — Path 2
(334AE31F, 7.5×8) — только дуга, прямой участок до чекбокса подзадачи в
макете не нарисован (вероятно, артефакт); в коде рисуется уголок r=4 + плечо
до 8 pt перед чекбоксом, как в исходной реализации.
