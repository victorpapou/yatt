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
- Снято: 2026-12-11.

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

### Чекбокс (группа `Checkbox`, 59B7EB84; варианты 16×16, радиус 4)

| Слой (id) | Свойство | Токен | Текущее значение |
|---|---|---|---|
| Active/True (CD6FDD87) | fill `#0091ff` | `Palette.checkboxOn` | 0x0091FF ✓ |
| Active/True | cornerRadius 4 | `Layout.checkboxRadius` | 4 ✓ |
| Active/True / Text 􀆅 U+100185 (группа Checkbox) | глиф 14×14 в (1,1), SF Pro Display, kerning 0, `#fffffff5` | `Typography.checkmarkSize` | 12 — **расхождение**: рамка глифа 14×14 |
| Active/False (BB52AB61) | fill `#121212` | `Palette.checkboxOffBG` | 0x121212 ✓ |
| Active/False | border `#4d4d4d`, 1.5, Inside | `Palette.checkboxOffBorder` + толщина | цвет ✓; толщина 1.5 в токенах нет (в коде 1) — **расхождение** |
| Inactive/False (DC7F33F1) | без fill, border `#4d4d4d`, 1.5, Inside | `Palette.checkboxInactiveBorder` | токен `#262626` — **расхождение**: Sketch `#4d4d4d` |
| все варианты | цвет глифа `#fffffff5` | `Palette.textPrimary` | 0.96 ✓ |
| Handle (523CF640) | 16×16 | — | — |

### Шапка колонки (Stack 4/5/6 → Stack 2, 300×52)

| Слой | Свойство | Токен | Текущее значение |
|---|---|---|---|
| Stack 2 | 300×52 | `Layout.columnHeaderHeight` | 52 ✓ |
| Frame (24,18,16×16) | иконка 16×16 | `columnHeaderPadX`/`columnIconBox` | 24 / 16 ✓ |
| Title Copy (48,16,w×20) | отступ от иконки 8 | `Layout.columnIconGap` | 8 ✓ |
| Title Copy | lh 20, `#ffffff40`, left | `Typography.columnTitle*` / `Palette.textSecondary` | lh ✓, цвет 0.25 ✓; **размер 14 vs 15 (Subheadline из либры)** — расхождение |
| Title (иконка, PUA) | U+100223 / U+100644 / U+1009A7, box 20–22 | `design/tokens.md` §2 | ✓ кодпоинты; `columnIconSize` 14 vs рамка 20–22 — расхождение |
| Stack 4/5/6 | ширина 300, x=0/300/600, «Готово» в фрейме **нет** | `Layout.columnMinWidth` | 300 ✓; колонки в коде тянутся (решение владельца) |

### Задачи «В работе» (Stack 5; ряды Basic (0,8,276×88), Basic (0,100,…), Nested (0,192,276×146))

| Слой | Свойство | Токен | Текущее значение |
|---|---|---|---|
| ряд | ширина 276 (=300−2×12), шаг 92, зазор 4 | `Layout.listPadX`/`rowGap` | 12 ✓ / 4 ✓ |
| Stack 3 (12,8,252×72) | внутренние отступы 12 / 8 | `listInnerPadX`+`rowPadX` / `rowPadY` | 12 ✓ / 6 — **расхождение**: Sketch 8 |
| Leading Container → Checkbox (0,4,16×16) | центр чекбокса = центр первой строки (24/2) | `Layout.checkboxSize` | 16 ✓, выравнивание ✓ |
| Text (24,0,228×72) | отступ текста 8 от чекбокса | `Layout.rowTextGap` | 8 ✓ |
| Text | lh 24 (override), `#fffffff5`, left | `Typography.taskLineHeight`/`Palette.textPrimary` | 20 — **расхождение**: Sketch 24 |
| Text | размер 15 (Subheadline, наследуется) | `Typography.taskSize` | 14 — **расхождение** (отклонение по старому PNG; в Sketch 15) |
| Nested → Stack 6 (0,82,228×48) | подзадача на 10 pt ниже текста родителя | — | токена нет |
| Nested → Text (24,0,204×48) | вложенность: текст на 24 правее | `Layout.nestingStep` | 24 ✓ |
| Nested → Leading Container/Stack 2/Path (7.5,2.5,1×60.5) | линия дерева: x=8 в контейнере (=20 от края ряда, центр чекбокса), 1 px Center, `#262626` | `Palette.treeLine` / `Layout.divider` | цвет ✓; x линии в токенах нет |
| Frame ряда (0,0,276×h) | fill `#1e1e1e`, border `#ffffff1a` 1 Inside (у Nested opacity 0) | `Palette.contentBG`/`windowBorder` | ✓; состояние ряда в коде не рисуется |

### Плейсхолдер (Stack 4 «Бэклог»)

| Слой | Свойство | Токен | Текущее значение |
|---|---|---|---|
| Text «Type new task» (24,0,228×24) | **без многоточия**, lh 24, `#8a8a8aff` | `Strings.placeholder` / `Typography.placeholder*` / `Palette.textPlaceholder` | «Type new task…» — **расхождение**; 20 — **расхождение**; `#4D4D4D` — **расхождение** (`#8A8A8A`) |
| (решение владельца: плейсхолдер только в «Бэклоге» — перекрывает макет) | | | в силе |

### Инспектор (Left Pane, 400×915; Stack 5 (24,100,366×92))

| Слой | Свойство | Токен | Текущее значение |
|---|---|---|---|
| Stack 2 «Подзадачи» (0,0,366×54) | 54 | `Layout.paneSectionHeight` | 54 ✓ |
| Title Copy (0,16,79×22) | lh 22, `#ffffff40` | `Typography.detailSection*` | 15/22 ✓, цвет ✓ |
| Stack (87,25.5,279×3) → Path (0,2,279×1) | пунктир `#ffffff1a`, 1, Center, x=87, ширина 279 | `paneSectionDividerX`/`Width` | ✓ / ✓ |
| Stack 2 подзадача (3,70,360×22) | x=3, высота 22 | `paneSubtaskIndent`/`RowHeight` | 3 ✓ / 22 ✓ |
| Text (24,0,336×22) | lh 22, `#fffffff5` | `Typography.detailTask*` | 15/22 ✓ |
| Stack (0,0,16×20) → Checkbox (0,2,16×16) | чекбокс по центру строки (2+8=10) | — | ✓ (выравнивание по центру строки) |
| Frame (−8,−7,376×36) fill `#ffffff0d`, opacity 0 | hover/подсветка ряда — в макете выключена | — | не реализовано; состояния hover в макете нет (`DESIGN-TODO`) |
| Left Pane | 400×915, x=845 | `Layout.paneWidth` | 400 ✓ (320…560, решение владельца) |

## Порядок синхронизации

1. Проверить `opencode mcp list` → `sketch connected`; в Sketch открыт файл,
   сервер запущен (⌘K → Start MCP Server). Проверить documentID скриптом 0:
   `tools.sketch.get_document_info({})`.
2. Прогнать скрипты 1–4 (по одной строке каждый), сохранить вывод рядом
   (`docs/sketch/sketch-dump-<дата>.json` при необходимости).
3. Сравнить каждое значение с колонкой «Текущее значение» таблицы выше.
4. Обновить `swift/Sources/YattUI/DesignTokens.swift`: значения + ссылка на
   слой Sketch (id + имя) в комментарии. Hex-литералы вне токенов запрещены.
5. Обновить эту таблицу («Текущее значение» и дату снятия).
6. Снапшот: `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift
   build --package-path swift && swift/.build/debug/Yatt --snapshot
   snapshots/board.png`; сравнить с `design/screens/board@2x.png` (помнить:
   экспорт может отставать от файла Sketch — при расхождении верить Sketch).
7. Отчёт: что изменилось в Sketch, что поменяли в токенах, что осталось как
   было (решения владельца).

## Расхождения на 2026-12-11 (не применены, только зафиксированы)

1. Текст задачи: Sketch 15 pt / lh 24 (`#fffffff5`) — в токенах 14/20
   (давешнее отклонение по старому PNG; в актуальном Sketch 15/24).
2. Плейсхолдер: строка **«Type new task» без многоточия**, lh 24,
   цвет `#8a8a8a` — в токенах «Type new task…», lh 20, `#4D4D4D`.
3. Заголовок колонки: размер 15 (Subheadline) — в токенах 14.
4. Ряд: внутренние вертикальные отступы 8 — в токенах `rowPadY` 6.
5. Чекбокс off: толщина рамки 1.5 — в коде 1; inactive-рамка `#4d4d4d` — в
   токенах `checkboxInactiveBorder` `#262626`.
6. Рамка глифа чекбокса 14×14 (шрифт ~14–15) — `checkmarkSize` 12.
7. Рамка глифа иконок шапки 20–22 — `columnIconSize` 14.
8. Подзадача: +10 pt после текста родителя — токена нет.
9. Линия дерева x=20 от края ряда — токена нет.
10. В фрейме только 3 колонки («Готово» отсутствует) — иконка «Готово»
    остаётся `DESIGN-TODO`.
11. Колонки в Sketch фиксированные 300; в коде тянутся с минимумом 300 —
    решение владельца (AGENTS.md §1), не править.
12. Hover-подсветка ряда инспектора (Frame 376×36, `#ffffff0d`) — состояния
    нет в активном виде, в коде не рисуется.
