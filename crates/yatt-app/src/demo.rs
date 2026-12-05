//! Development aid: `YATT_DEMO=<dir>` plays a short scripted session (new tasks
//! flying in from the capsule, a plain drag, a ⇧/⌘ selection dragged as a train,
//! real mouse drags through the window, a column folded into a stack and fanned,
//! the task modal,
//! timer-only mode) and saves window captures into `<dir>`, so the UI can be
//! checked without clicking through it by hand.

use std::rc::Rc;
use std::time::Duration;

use gpui::{App, AsyncApp, Entity};
use yatt_core::{Status, TaskId};
use yatt_macos::{DemoMouse, DemoPointer, MainWindow, Sink, UiEvent};

use crate::workspace::Workspace;

pub fn start(cx: &mut App, dir: String, ws: Entity<Workspace>, window: Rc<MainWindow>, sink: Sink) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let executor = cx.background_executor().clone();
        let wait = |ms| executor.timer(Duration::from_millis(ms));
        let shot = |name: &str| {
            let path = format!("{dir}/{name}.png");
            eprintln!("demo: capture {path}: {}", window.capture_png(&path));
        };
        let ids = |cx: &mut AsyncApp, col: usize| -> Vec<TaskId> {
            ws.read_with(cx, |ws, _| {
                ws.snapshot().columns[col]
                    .cards
                    .iter()
                    .map(|c| c.id)
                    .collect()
            })
            .unwrap_or_default()
        };
        let centre = |id: TaskId| window.demo_center(id).unwrap_or((0.0, 0.0));
        let ease = |from: (f64, f64), to: (f64, f64), t: f64| {
            let e = t * t * (3.0 - 2.0 * t);
            (from.0 + (to.0 - from.0) * e, from.1 + (to.1 - from.1) * e)
        };
        // Moves the pointer from `from` to `to` over `steps` frames, like a hand would.
        let drag = |from: (f64, f64), to: (f64, f64), steps: u32| {
            let window = window.clone();
            let executor = executor.clone();
            async move {
                for i in 1..=steps {
                    let p = ease(from, to, i as f64 / steps as f64);
                    window.demo_pointer(DemoPointer::Drag(p));
                    executor.timer(Duration::from_millis(16)).await;
                }
            }
        };
        let click = |at: (f64, f64), shift: bool, cmd: bool| {
            window.demo_pointer(DemoPointer::Down { at, shift, cmd });
            window.demo_pointer(DemoPointer::Up(at));
        };

        wait(600).await;
        if std::env::var_os("YATT_DEMO_WINBUG").is_some() {
            // Task in its own window, closed, reopened in the sidebar: the
            // panel's alphas every 50 ms, looking for a stuck fade.
            sink(UiEvent::NewTask { color: None, title: "Окно".into(), status: Status::Backlog });
            wait(600).await;
            let ids = ids(cx, 0);
            sink(UiEvent::OpenInWindow(ids[0]));
            wait(900).await;
            for f in 0..10 {
                let (r, _, _, a) = window.demo_modal_state();
                eprintln!("winbug,window,{f},{:.1},{:.1}x{:.1} alphas={a:?}", r.origin.x, r.size.width, r.size.height);
                wait(50).await;
            }
            sink(UiEvent::ToggleExpand(ids[0]));
            wait(900).await;
            sink(UiEvent::OpenTask(ids[0]));
            for f in 0..30 {
                let (r, _, _, a) = window.demo_modal_state();
                eprintln!("winbug,sidebar,{f},{:.1},{:.1}x{:.1} alphas={a:?}", r.origin.x, r.size.width, r.size.height);
                wait(50).await;
            }
            window.save_edits_then(move || sink(UiEvent::Quit));
            return;
        }
        if std::env::var_os("YATT_DEMO_WINBUG3").is_some() {
            // Fast hands: window closed while the inspector's spring is still
            // sliding, the task reopened at once.
            sink(UiEvent::NewTask { color: None, title: "Скорость".into(), status: Status::Backlog });
            wait(600).await;
            let ids = ids(cx, 0);
            sink(UiEvent::OpenTask(ids[0]));
            wait(150).await;
            sink(UiEvent::OpenInWindow(ids[0]));
            wait(120).await;
            sink(UiEvent::ToggleExpand(ids[0]));
            wait(120).await;
            sink(UiEvent::OpenTask(ids[0]));
            for f in 0..40 {
                let (r, _, _, a) = window.demo_modal_state();
                eprintln!("winbug3,{f},{:.1},{:.1}x{:.1} alphas={a:?}", r.origin.x, r.size.width, r.size.height);
                wait(40).await;
            }
            window.save_edits_then(move || sink(UiEvent::Quit));
            return;
        }
        if std::env::var_os("YATT_DEMO_WINBUG2").is_some() {
            // A in the sidebar, B in a window of its own; B's window closed,
            // B reopened in the sidebar.
            sink(UiEvent::NewTask { color: None, title: "А".into(), status: Status::Backlog });
            sink(UiEvent::NewTask { color: None, title: "Б".into(), status: Status::Backlog });
            wait(600).await;
            let ids = ids(cx, 0);
            sink(UiEvent::OpenTask(ids[0]));
            wait(800).await;
            sink(UiEvent::OpenInWindow(ids[1]));
            wait(800).await;
            sink(UiEvent::CloseWindow(ids[1]));
            wait(600).await;
            sink(UiEvent::OpenTask(ids[1]));
            for f in 0..30 {
                let (r, _, _, a) = window.demo_modal_state();
                eprintln!("winbug2,sidebar,{f},{:.1},{:.1}x{:.1} alphas={a:?}", r.origin.x, r.size.width, r.size.height);
                wait(50).await;
            }
            window.save_edits_then(move || sink(UiEvent::Quit));
            return;
        }
        if std::env::var_os("YATT_DEMO_WINDOWS").is_some() {
            // Three tasks: one in the inspector, two in windows of their own; each
            // window's editor typed into and undone separately.
            for title in ["Первая", "Вторая", "Третья"] {
                sink(UiEvent::NewTask { color: None, title: title.into(), status: Status::Backlog });
                wait(200).await;
            }
            let ids = ids(cx, 0);
            sink(UiEvent::OpenTask(ids[0]));
            wait(900).await;
            sink(UiEvent::OpenInWindow(ids[1]));
            wait(600).await;
            sink(UiEvent::OpenInWindow(ids[2]));
            wait(600).await;
            // Opening one already open focuses it, adds no window.
            sink(UiEvent::OpenInWindow(ids[1]));
            wait(400).await;
            eprintln!("windows: {} open besides the inspector", window.demo_extra_report().len());
            window.demo_extra_type(ids[1], "Вторая", "заметка-второй");
            window.demo_extra_type(ids[2], "Третья", "заметка-третьей");
            wait(300).await;
            for (i, id) in ids.iter().enumerate().skip(1) {
                eprintln!("windows: png {i}: {}", window.demo_extra_png(*id, &format!("{dir}/extra-{i}.png")));
                eprintln!("windows: state {i}: {}", window.demo_extra_state(*id));
            }
            let mut rep = window.demo_extra_report();
            rep.sort_by_key(|(i, _)| ids.iter().position(|x| x == i));
            for (id, text) in &rep {
                eprintln!("windows: editor of {:?}: {text:?}", ids.iter().position(|x| x == id));
            }
            // Undo in the second window's editor leaves the third's alone.
            eprintln!("windows: undo in 2nd: {}", window.demo_extra_undo(ids[1]));
            wait(200).await;
            let mut rep = window.demo_extra_report();
            rep.sort_by_key(|(i, _)| ids.iter().position(|x| x == i));
            for (id, text) in &rep {
                eprintln!("windows: after undo, editor of {:?}: {text:?}", ids.iter().position(|x| x == id));
            }
            sink(UiEvent::CloseWindow(ids[1]));
            wait(400).await;
            eprintln!("windows: {} open after closing one", window.demo_extra_report().len());
            return;
        }
        if std::env::var_os("YATT_DEMO_PALETTE").is_some() {
            for sel in [5usize, 3, 0] {
                eprintln!("demo: palette {sel}: {}", window.demo_palette_png(sel, &format!("{dir}/palette-{sel}.png")));
            }
            return;
        }
        if std::env::var_os("YATT_DEMO_EDGE").is_some() {
            window.demo_dump_toolbar_edge();
            return;
        }
        if std::env::var_os("YATT_DEMO_TIMEEDIT").is_some() {
            eprintln!("demo: time editor png: {}", window.demo_time_editor_png(&format!("{dir}/timeedit.png")));
            return;
        }
        // `YATT_DEMO_CAPGROW=1`: lines typed into the capsule one by one, the
        // capsule sampled every 8 ms for 450 ms after each.
        if std::env::var_os("YATT_DEMO_CAPGROW").is_some() {
            window.demo_capsule_text("");
            for line in 0..6 {
                match line {
                    0..=3 => {
                        if line > 0 {
                            window.demo_capsule_key("", true);
                        }
                        window.demo_capsule_key(&format!("строка {line}"), false);
                    }
                    // A long line that wraps, then several lines pasted at once.
                    4 => window.demo_capsule_type(&"длинное слово ".repeat(20)),
                    _ => window.demo_capsule_type("\nа\nб\nв"),
                }
                for f in 0..56 {
                    eprintln!("capgrow,{line},{f},{}", window.demo_capsule_probe());
                    wait(8).await;
                }
            }
            // Then lines deleted with the backspace key: the capsule shrinks.
            for chunk in 0..8 {
                for _ in 0..12 {
                    window.demo_capsule_key("\u{8}", false);
                }
                for f in 0..56 {
                    eprintln!("capshrink,{chunk},{f},{}", window.demo_capsule_probe());
                    wait(8).await;
                }
            }
            return;
        }
        if std::env::var_os("YATT_DEMO_COMPARE").is_some() {
            // The reference clip's actions, frame by frame at a fixed 1/60 s:
            // each action 50 frames, a layer capture and a CSV line per frame
            // (the lead card's centre, angle and scale).
            for i in 0..6 {
                sink(UiEvent::NewTask {
 color: None,
                    title: format!("Задача {}", i + 1),
                    status: Status::Backlog,
                });
            }
            wait(800).await;
            wait(900).await;
            window.demo_manual();
            let dt = 1.0 / 60.0;
            let backlog = ids(cx, 0);
            let lead = backlog[0];
            let frames = |name: &'static str, lead: TaskId, script: &dyn Fn(usize)| {
                for f in 0..50 {
                    script(f);
                    window.demo_step(dt);
                    window.capture_layers_png(&format!("{dir}/{name}-{f:02}.png"));
                    if f == 0 || f == 49 {
                        let drawn: Vec<usize> = (0..3).map(|c| window.demo_column_opacity(c).1).collect();
                        eprintln!("drawn,{name},{f},{drawn:?}");
                    }
                    if let Some((x, y, r, s)) = window.demo_card_state(lead) {
                        eprintln!("csv,{name},{f},{:.4},{x:.1},{y:.1},{r:.2},{s:.3}", f as f64 * dt);
                    }
                }
            };
            let top = centre(lead);
            frames("fan-open", lead, &|f| {
                // Fingers down over the stack, 7 pt a frame: the fan follows.
                if f < 20 {
                    window.demo_scroll_at(top, 7.0);
                }
            });
            // A new card dropped into the open fan: the old top card (now the
            // second) and a deeper one, as the fan re-lays itself out.
            sink(UiEvent::NewTask {
 color: None,
                title: "Новая".into(),
                status: Status::Backlog,
            });
            wait(300).await;
            let deep = backlog[3];
            frames("fan-insert", lead, &|_| {
                if let Some((x, y, r, s)) = window.demo_card_state(deep) {
                    eprintln!("deep,{x:.1},{y:.1},{r:.2},{s:.3}");
                }
            });
            frames("fan-fold", lead, &|f| {
                if f == 0 {
                    window.demo_scroll_at(top, -60.0);
                }
            });
            for _ in 0..90 {
                window.demo_step(dt);
            }
            // One card: grabbed off-centre (right of the middle, a little high,
            // where the reference's cursor holds it), pulled right over 30
            // frames, then held still.
            let c = centre(lead);
            let from = (c.0 + 70.0, c.1 - 15.0);
            let to = (window.demo_column_x(1), from.1 + 60.0);
            frames("single-drag", lead, &|f| {
                if f == 0 {
                    window.demo_pointer(DemoPointer::Down { at: from, shift: false, cmd: false });
                }
                let t = ((f + 1) as f64 / 30.0).min(1.0);
                window.demo_pointer(DemoPointer::Drag(ease(from, to, t)));
            });
            frames("single-drop", lead, &|f| {
                if f == 0 {
                    window.demo_pointer(DemoPointer::Up(to));
                }
            });
            // A group of four, the same way.
            let group = ids(cx, 0);
            if group.len() >= 4 {
                window.demo_select(&group[..4]);
                let c = centre(group[0]);
                let from = (c.0 + 70.0, c.1 - 15.0);
                let to = (window.demo_column_x(2), from.1 + 40.0);
                frames("group-drag", group[0], &|f| {
                    if f == 0 {
                        window.demo_pointer(DemoPointer::Down { at: from, shift: false, cmd: false });
                    }
                    let t = ((f + 1) as f64 / 30.0).min(1.0);
                    window.demo_pointer(DemoPointer::Drag(ease(from, to, t)));
                });
                frames("group-drop", group[0], &|f| {
                    if f == 0 {
                        window.demo_pointer(DemoPointer::Up(to));
                    }
                });
            }
            eprintln!("demo: finished");
            return;
        }
        if std::env::var_os("YATT_DEMO_SAVE").is_some() {
            // A task renamed and its notes typed, then quit at once, inside the
            // notes' debounce: both must be in the database afterwards.
            sink(UiEvent::NewTask {
 color: None,
                title: "Задача".into(),
                status: Status::Backlog,
            });
            wait(500).await;
            let id = ids(cx, 0)[0];
            sink(UiEvent::ToggleExpand(id));
            wait(1200).await;
            window.demo_type("Переименована", "заметка перед выходом");
            // `YATT_DEMO_SAVE=late`: past the debounce, to check the typing itself.
            let late = std::env::var("YATT_DEMO_SAVE").as_deref() == Ok("late");
            wait(if late { 1000 } else { 30 }).await;
            eprintln!("demo: quitting");
            let sink = sink.clone();
            window.save_edits_then(move || sink(UiEvent::Quit));
            return;
        }
        if std::env::var_os("YATT_DEMO_STICKY").is_some() {
            // A long backlog in two tag groups, scrolled: the group title sticks.
            let n: usize = std::env::var("YATT_DEMO_STICKY")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(14);
            for i in 0..n {
                sink(UiEvent::NewTask {
                    color: None,
                    title: format!("Задача {}", i + 1),
                    status: Status::Backlog,
                });
            }
            wait(600).await;
            let backlog = ids(cx, 0);
            for (i, id) in backlog.iter().enumerate() {
                let tag = if i % 2 == 0 { "motion" } else { "маркетинг" };
                sink(UiEvent::SetTags {
                    id: *id,
                    tags: vec![tag.into()],
                });
            }
            wait(600).await;
            wait(900).await;
            shot("s0-top");
            window.demo_scroll_to(0, 300.0);
            wait(500).await;
            shot("s1-scrolled");
            window.demo_scroll_to(0, 760.0);
            wait(500).await;
            shot("s2-push-before");
            window.demo_scroll_to(0, 800.0);
            wait(500).await;
            shot("s3-push-during");
            window.demo_scroll_to(0, 900.0);
            wait(500).await;
            shot("s4-after");
            window.save_edits_then(move || sink(UiEvent::Quit));
            return;
        }
        if std::env::var_os("YATT_DEMO_TAGS").is_some() {
            // Short, two-line and long titles with one, three and five tags.
            let tags = ["design", "motion", "маркетинг", "код", "срочно"];
            let titles = [
                "Коротко",
                "Название подлиннее, на две строки текста",
                "Очень длинное название задачи, которое точно не поместится в две строки карточки",
            ];
            let mut i = 0;
            for title in titles {
                for n in [1usize, 3, 5] {
                    let notes = tags[..n].iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ");
                    sink(UiEvent::NewTaskNotes {
                        title: title.to_string(),
                        notes,
                        status: [Status::Backlog, Status::InProgress, Status::Review][i % 3],
                        color: Some(if i % 2 == 0 { 8 } else { 5 }),
                    });
                    i += 1;
                    wait(150).await;
                }
            }
            wait(900).await;
            shot("tags");
            window.save_edits_then(move || sink(UiEvent::Quit));
            return;
        }
        if std::env::var_os("YATT_DEMO_ALLCOLORS").is_some() {
            // One task per swatch, in the order the pickers show them, spread over
            // the columns: the cards' tints against the swatches' hues.
            let order = [6u8, 7, 8, 3, 10, 11, 0, 13, 2, 1, 12, 9, 5];
            let statuses = [Status::Backlog, Status::InProgress, Status::Review, Status::Done];
            for (i, hue) in order.iter().enumerate() {
                sink(UiEvent::NewTaskNotes {
                    title: format!("{} · цвет {}", i + 1, hue),
                    notes: String::new(),
                    status: statuses[i % 4],
                    color: Some(*hue),
                });
                wait(120).await;
            }
            wait(900).await;
            shot("allcolors");
            window.save_edits_then(move || sink(UiEvent::Quit));
            return;
        }
        if std::env::var_os("YATT_DEMO_MODAL").is_some() {
            // A card in a fan opened into the panel and closed again, the panel's
            // frame and alphas every frame and a layer capture every other.
            for i in 0..5 {
                sink(UiEvent::NewTask {
 color: None,
                    title: format!("Задача {}", i + 1),
                    status: Status::Backlog,
                });
            }
            wait(500).await;
            let backlog = ids(cx, 0);
            sink(UiEvent::SetNotes(
                backlog[0],
                std::env::var("YATT_DEMO_NOTES").map(|n| n.replace("\\n", "\n")).unwrap_or_else(|_| format!("{}\n\n- [x] Макеты\n- [ ] Сверстать\n- [ ] Проверить на трекпаде", notes(0))),
            ));
            sink(UiEvent::SetTags {
                id: backlog[0],
                tags: vec!["motion".into(), "маркетинг".into()],
            });
            // `YATT_DEMO_MODAL=flat`: from a card in the list, upright, so the
            // corners can be compared pixel by pixel.
            if std::env::var("YATT_DEMO_MODAL").as_deref() != Ok("flat") {
                wait(700).await;
                window.demo_scroll_at(centre(backlog[0]), 60.0);
            }
            wait(900).await;
            let record = |phase: &str, f: usize| {
                let (r, deg, p, [dim, panel, controls, card]) = window.demo_modal_state();
                eprintln!(
                    "modal,{phase},{f},{:.1},{:.1},{:.1},{:.1},{deg:.1},{p:.3},{dim:.2},{panel:.2},{controls:.2},{card:.2}",
                    r.origin.x, r.origin.y, r.size.width, r.size.height
                );
                if f.is_multiple_of(2) {
                    window.capture_layers_png(&format!("{dir}/modal-{phase}-{f:02}.png"));
                }
            };
            if let Some((x, y, r, s)) = window.demo_card_state(backlog[0]) {
                eprintln!("card,before,{x:.1},{y:.1},{r:.1},{s:.3}");
            }
            sink(UiEvent::ToggleExpand(backlog[0]));
            for f in 0..40 {
                record("open", f);
                wait(16).await;
            }
            window.demo_editor_geometry();
            wait(300).await;
            if let Ok(text) = std::env::var("YATT_DEMO_CAPSULE") {
                window.demo_capsule_text(&text.replace("\\n", "\n"));
                wait(500).await;
            }
            if std::env::var_os("YATT_DEMO_SWITCH").is_some() {
                eprintln!("editor: {}", window.demo_editor_self_test());
            }
            // `YATT_DEMO_CLICK=k,k:shift,…`: clicks on checkboxes, as the mouse would.
            if let Ok(clicks) = std::env::var("YATT_DEMO_CLICK") {
                for c in clicks.split(',') {
                    let (k, shift) = match c.split_once(':') {
                        Some((k, _)) => (k, true),
                        None => (c, false),
                    };
                    if let Ok(k) = k.parse::<usize>() {
                        window.demo_click_box(k, shift);
                        wait(300).await;
                    }
                }
                window.debug_print_editor();
            }
            shot("modal-open");
            sink(UiEvent::ToggleExpand(backlog[0]));
            for f in 0..36 {
                // Every frame of the close, for the hand-over at the end.
                window.capture_layers_png(&format!("{dir}/modal-close-{f:02}.png"));
                record("close", f);
                if let Some((x, y, r, s)) = window.demo_card_state(backlog[0]) {
                    eprintln!("card,close,{f},{x:.1},{y:.1},{r:.1},{s:.3}");
                }
                wait(16).await;
            }
            eprintln!("demo: finished");
            return;
        }
        if std::env::var_os("YATT_DEMO_SPAWN").is_some() {
            // Tasks typed into the capsule (↩ and ⌘↩): every few ms from the
            // submit, where the new card's view is. It must stay on the way
            // from the capsule to its slot, never at the board's corner.
            sink(UiEvent::NewTask {
 color: None,
                title: "Старая".into(),
                status: Status::Backlog,
            });
            wait(600).await;
            for (col, in_progress) in [(0, false), (1, true)] {
                let before = ids(cx, col);
                window.demo_new_task("Новая из капсулы", in_progress);
                let mut path = Vec::new();
                for _ in 0..60 {
                    wait(4).await;
                    if let Some(id) = ids(cx, col).into_iter().find(|id| !before.contains(id))
                        && let Some(c) = window.demo_view_center(id)
                    {
                        path.push(c);
                    }
                }
                // A card-sized view left at the origin has its centre here.
                let corner = path
                    .iter()
                    .filter(|(x, y)| (x - 115.0).abs() < 3.0 && (y - 50.5).abs() < 3.0)
                    .count();
                eprintln!(
                    "demo: new card from the capsule, column {col}: {} samples, first {:?}, last {:?}, {}",
                    path.len(),
                    path.first(),
                    path.last(),
                    if corner == 0 { "never at the corner".to_string() } else { format!("{corner} AT THE CORNER (wrong)") }
                );
            }
            // Thirty tasks as fast as they can be typed: the fade stays on top.
            let mut ok = true;
            for k in 0..30 {
                window.demo_new_task(&format!("Быстрая {k}"), k % 2 == 1);
                wait(15).await;
                ok &= window.demo_fade_on_top();
            }
            wait(600).await;
            ok &= window.demo_fade_on_top();
            eprintln!(
                "demo: thirty quick tasks: the bottom fade {}",
                if ok { "stayed on top" } else { "WENT UNDER (wrong)" }
            );
            eprintln!("demo: finished");
            return;
        }
        if std::env::var_os("YATT_DEMO_FLIP").is_some() {
            // Cards made in the dark appearance, then the system turns light (and
            // back): every card must be in the light colours, as if made there.
            window.demo_appearance(true);
            for i in 0..6 {
                sink(UiEvent::NewTask {
 color: None,
                    title: format!("Задача {}", i + 1),
                    status: [Status::Backlog, Status::InProgress][i % 2],
                });
            }
            wait(900).await;
            shot("flip-dark");
            window.demo_appearance(false);
            wait(600).await;
            shot("flip-light");
            window.demo_appearance(true);
            wait(600).await;
            shot("flip-dark-again");
            eprintln!("demo: finished");
            return;
        }
        if std::env::var_os("YATT_DEMO_SCROLL").is_some() {
            // Long columns scrolled under the toolbar: the content must go under
            // it and the scroller must start below it.
            for i in 0..9 {
                sink(UiEvent::NewTask {
 color: None,
                    title: format!("Задача {}", i + 1),
                    status: Status::Backlog,
                });
            }
            wait(500).await;
            wait(1500).await;
            shot("scroll-top");
            window.demo_scroll(0, 260.0);
            wait(700).await;
            shot("scroll-mid");
            eprintln!("demo: finished");
            return;
        }
        if std::env::var_os("YATT_DEMO_SPLIT").is_some() {
            // Long lists in all three columns, scrolled under the toolbar.
            for i in 0..27 {
                sink(UiEvent::NewTask {
 color: None,
                    title: format!("Задача {}", i + 1),
                    status: [Status::Backlog, Status::InProgress, Status::Done][i % 3],
                });
            }
            wait(1500).await;
            shot("split-top");
            for c in 0..3 {
                window.demo_scroll(c, 160.0);
            }
            wait(700).await;
            shot("split-scrolled");
            eprintln!("demo: layer capture {}", window.capture_layers_png(&format!("{dir}/split-layers.png")));
            eprintln!("demo: finished");
            return;
        }
        if std::env::var_os("YATT_DEMO_TOOLBAR").is_some() {
            // Just the window as it opens, for a look at the toolbar.
            for i in 0..4 {
                sink(UiEvent::NewTask {
 color: None,
                    title: format!("Задача {}", i + 1),
                    status: Status::Backlog,
                });
            }
            wait(900).await;
            if std::env::var_os("YATT_DEMO_TOOLBAR_PANE").is_some() {
                let ids = ids(cx, 0);
                if let Some(id) = ids.first() {
                    sink(UiEvent::OpenTask(*id));
                }
                wait(900).await;
            }
            eprintln!("demo: {}", window.debug_toolbar());
            window.demo_dump_toolbar_layout();
            shot("toolbar");
            for (i, (chip, middle)) in window.demo_chips().iter().enumerate() {
                eprintln!(
                    "demo: chip {i}: {:.1}x{:.1} at {:.1},{:.1}, centre {:.1}, column middle {middle:.1}",
                    chip.size.width,
                    chip.size.height,
                    chip.origin.x,
                    chip.origin.y,
                    chip.origin.x + chip.size.width / 2.0
                );
            }
            // The clock stands in the toolbar's middle at any width.
            for w in [900.0, 1200.0, 1600.0] {
                window.demo_resize(w, 700.0);
                wait(400).await;
                let (clock, middle, digit, colon) = window.demo_timer_center();
                eprintln!(
                    "demo: window {w}: clock centre {clock:.1}, window centre {middle:.1} ({}); digit {digit:.1}, colon {colon:.1}",
                    if (clock - middle).abs() <= 1.0 { "centred" } else { "OFF CENTRE (wrong)" }
                );
                shot(&format!("toolbar-{w}"));
            }
            eprintln!(
                "demo: layer capture {}",
                window.capture_layers_png(&format!("{dir}/toolbar-layers.png"))
            );
            eprintln!("demo: finished");
            return;
        }
        if let Ok(n) = std::env::var("YATT_DEMO_PERF") {
            // A big board (`YATT_DEMO_PERF=<cards>`, 100 by default): a long
            // scroll timed step by step, then 20 cards dragged slowly across,
            // timed by YATT_PERF.
            let n: usize = n.parse().unwrap_or(100);
            for i in 0..n {
                sink(UiEvent::NewTask {
 color: None,
                    title: format!("Задача {}", i + 1),
                    status: [Status::Backlog, Status::InProgress, Status::Done][i % 3],
                });
                if i % 50 == 49 {
                    wait(1).await;
                }
            }
            wait(2000).await;
            let mut steps = Vec::new();
            for k in 0..240 {
                let y = 30.0 * (k % 120) as f64;
                let t = std::time::Instant::now();
                window.demo_scroll(0, y);
                wait(8).await;
                steps.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            window.demo_scroll(0, 0.0);
            steps.sort_by(f64::total_cmp);
            let mean = steps.iter().sum::<f64>() / steps.len() as f64;
            eprintln!(
                "perf: scroll of a {n}-card board: step mean {mean:.1} ms, p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms (8 ms asked)",
                steps[steps.len() / 2],
                steps[steps.len() * 95 / 100],
                steps[steps.len() - 1]
            );
            wait(500).await;
            let backlog = ids(cx, 0);
            window.demo_select(&backlog[..20.min(backlog.len())]);
            wait(300).await;
            let from = centre(backlog[0]);
            window.demo_pointer(DemoPointer::Down {
                at: from,
                shift: false,
                cmd: false,
            });
            let mid = (window.demo_column_x(2), 300.0);
            drag(from, mid, 90).await;
            drag(mid, (window.demo_column_x(1), 200.0), 90).await;
            window.demo_pointer(DemoPointer::Up((window.demo_column_x(1), 200.0)));
            wait(1200).await;
            // Fold the board into stacks and scroll the biggest one open.
            wait(1500).await;
            if let Some(&top) = ids(cx, 0).first() {
                window.demo_scroll_at(centre(top), 60.0);
                wait(1200).await;
                shot("perf-fan");
            }
            eprintln!("demo: finished");
            return;
        }
        for title in [
            "Заметки к задаче",
            "Перетаскивание карточек",
            "Таймер в шапке",
            "Сверстать доску",
        ] {
            sink(UiEvent::NewTask {
 color: None,
                title: title.into(),
                status: Status::Backlog,
            });
        }
        wait(400).await;
        window.demo_new_task("Стекло и физика", false);
        wait(140).await;
        shot("1-fly");
        wait(700).await;
        window.demo_new_task("Срочное", true);
        wait(900).await;
        // Every task gets notes and a picture of its own.
        let all: Vec<TaskId> = (0..3).flat_map(|c| ids(cx, c)).collect();
        for (i, id) in all.iter().enumerate() {
            sink(UiEvent::SetNotes(*id, notes(i)));
        }
        wait(200).await;
        shot("2-list");

        // A real single-card drag, every event sent through the window as the
        // system would: the top backlog card into "Готово".
        if let Some(&top) = ids(cx, 0).first() {
            let from = centre(top);
            let to = (window.demo_column_x(2), 120.0);
            window.demo_real_mouse(DemoMouse::Down, from);
            let mut followed = true;
            for i in 1..=20 {
                let p = ease(from, to, i as f64 / 20.0);
                window.demo_real_mouse(DemoMouse::Drag, p);
                wait(16).await;
                if i % 4 == 0 {
                    window.capture_layers_png(&format!("{dir}/motion-ours-{i:02}.png"));
                }
                // The card's view must be under the pointer all the way, not only
                // land at the end.
                if let Some(v) = window.demo_view_center(top) {
                    let off = (v.0 - p.0).hypot(v.1 - p.1);
                    if i > 2 && off > 30.0 {
                        followed = false;
                    }
                }
            }
            eprintln!(
                "demo: real-event drag of one card: the card {} the pointer",
                if followed { "followed" } else { "DID NOT FOLLOW (wrong)" }
            );
            window.demo_real_mouse(DemoMouse::Up, to);
            wait(700).await;
            let landed = ids(cx, 2).contains(&top);
            eprintln!(
                "demo: real-event drag of one card: {}",
                if landed { "landed in Готово" } else { "DID NOT MOVE (wrong)" }
            );
            shot("2b-real-drag");
        }

        // A plain drag: the top backlog card into "В работе", under "Срочное".
        let bx = window.demo_column_x(1);
        if let Some(&top) = ids(cx, 0).first() {
            let from = centre(top);
            window.demo_pointer(DemoPointer::Down {
                at: from,
                shift: false,
                cmd: false,
            });
            let mid = (bx - 60.0, 150.0);
            drag(from, mid, 14).await;
            shot("3-single-drag");
            let end = (bx, 130.0);
            drag(mid, end, 8).await;
            window.demo_pointer(DemoPointer::Up(end));
            wait(600).await;
        }

        // ⌘-click the first backlog card, ⇧-click the third: three selected.
        let backlog = ids(cx, 0);
        if backlog.len() >= 3 {
            click(centre(backlog[0]), false, true);
            click(centre(backlog[2]), true, false);
            wait(300).await;
            shot("4-selection");
            // Drag the selection to "Готово": the others trail as a train.
            let from = centre(backlog[1]);
            let dx = window.demo_column_x(2);
            window.demo_pointer(DemoPointer::Down {
                at: from,
                shift: false,
                cmd: false,
            });
            let mid = (dx - 140.0, 200.0);
            drag(from, mid, 9).await;
            shot("5-train");
            window.capture_layers_png(&format!("{dir}/5b-train-layers.png"));
            let end = (dx, 70.0);
            drag(mid, end, 8).await;
            window.demo_pointer(DemoPointer::Up(end));
            // The cards land one after another.
            wait(40).await;
            shot("6a-landing");
            wait(60).await;
            shot("6b-landing");
            wait(700).await;
            shot("6-dropped");
        }

        // A click on empty board drops the selection.
        click((window.demo_column_x(0), 600.0), false, false);

        // Fold the board into stacks, fan "В работе" with a click, then drag it whole to "Готово".
        wait(600).await;
        shot("8-stack");
        // A big backlog: its fan wraps onto an inner ring instead of overflowing.
        let start = all.len() + 10;
        let mut k = 0;
        while ids(cx, 0).len() < 11 && k < 12 {
            sink(UiEvent::NewTask {
 color: None,
                title: format!("Задача {}", k + 1),
                status: Status::Backlog,
            });
            k += 1;
        }
        wait(300).await;
        for (i, id) in ids(cx, 0).iter().enumerate() {
            sink(UiEvent::SetNotes(*id, notes(start + i)));
        }
        wait(400).await;
        if let Some(&top) = ids(cx, 0).first() {
            window.demo_scroll_at(centre(top), 60.0);
            wait(700).await;
            shot("8c-big-fan");
            window.demo_scroll_at(centre(top), -60.0);
            wait(350).await;
            eprintln!(
                "demo: after scrolling up over the big fan it is {}",
                if false {
                    "OPEN (wrong)"
                } else {
                    "folded"
                }
            );
        }
        // A wide window: every stack must stay on its column's centre line.
        window.demo_resize(1800.0, 900.0);
        wait(500).await;
        for col in 0..3 {
            if let Some(&top) = ids(cx, col).first() {
                let (x, _) = centre(top);
                eprintln!(
                    "demo: column {col} centre {:.1}, stack centre {x:.1}",
                    window.demo_column_x(col)
                );
            }
        }
        shot("8b-stack-wide");
        window.demo_resize(1100.0, 720.0);
        wait(500).await;
        // Lists to stacks and a click on a stack straight away: the slivers must
        // never show over the top card, all the way through the fan opening.
        wait(900).await;
        wait(150).await;
        if let Some(&top) = ids(cx, 1).first() {
            window.demo_scroll_at(centre(top), 60.0);
            let mut at = 0;
            for (ms, name) in [
                (100, "8d-fan-0.1s"),
                (250, "8d-fan-0.25s"),
                (500, "8d-fan-0.5s"),
                (1000, "8d-fan-1s"),
                (2000, "8d-fan-2s"),
            ] {
                wait(ms - at).await;
                at = ms;
                shot(name);
                let (low, drawn) = window.demo_column_opacity(1);
                eprintln!("demo: fan opening at {name}: {drawn} cards drawn, lowest opacity {low:.2}");
            }
            click((window.demo_column_x(0), 640.0), false, false);
            wait(600).await;
        }
        if let Some(&top) = ids(cx, 1).first() {
            let at = centre(top);
            window.demo_scroll_at(at, 60.0);
            wait(150).await;
            let first = ids(cx, 1);
            if let Some(&id) = first.get(1) {
                window.demo_pointer(DemoPointer::Hover(Some(centre(id))));
            }
            wait(450).await;
            shot("9-fan");
            let misfits = window.demo_misfit_parts();
            eprintln!(
                "demo: card parts in an open fan: {}",
                if misfits.is_empty() { "all the card's size".into() } else { misfits.join("; ") }
            );
            window.demo_pointer(DemoPointer::Hover(None));
            // A real drag of one card out of the open fan into "Бэклог".
            if let Some(&one) = ids(cx, 1).get(1) {
                let from = centre(one);
                let to = (window.demo_column_x(0), 200.0);
                window.demo_real_mouse(DemoMouse::Down, from);
                for i in 1..=16 {
                    window.demo_real_mouse(DemoMouse::Drag, ease(from, to, i as f64 / 16.0));
                    wait(16).await;
                    if i == 8 {
                        window.capture_layers_png(&format!("{dir}/9c-out-of-fan.png"));
                        let misfits = window.demo_misfit_parts();
                        eprintln!(
                            "demo: card parts while pulling a card out of a fan: {}",
                            if misfits.is_empty() { "all the card's size".into() } else { misfits.join("; ") }
                        );
                    }
                }
                window.demo_real_mouse(DemoMouse::Up, to);
                wait(700).await;
                eprintln!(
                    "demo: real-event drag of one card out of a fan: {}",
                    if ids(cx, 0).contains(&one) { "landed in Бэклог" } else { "DID NOT MOVE (wrong)" }
                );
            }
            // Scrolling up over it folds the fan.
            window.demo_scroll_at(at, -60.0);
            wait(350).await;
            eprintln!(
                "demo: after scrolling up the fan is {}",
                if false {
                    "OPEN (wrong)"
                } else {
                    "folded"
                }
            );
            shot("9b-fan-folded");
            let at = centre(top);
            window.demo_pointer(DemoPointer::Down {
                at,
                shift: false,
                cmd: false,
            });
            let dx = window.demo_column_x(2);
            let mid = (dx - 60.0, 330.0);
            drag(at, mid, 10).await;
            shot("10-stack-drag");
            let end = (dx, 90.0);
            drag(mid, end, 8).await;
            window.demo_pointer(DemoPointer::Up(end));
            wait(700).await;
            wait(900).await;
        }

        // The task modal and timer-only mode.
        sink(UiEvent::StartPause);
        if let Some(&id) = ids(cx, 2).first() {
            // Three frames on the way open, the panel at rest, three on the way back.
            click(centre(id), false, false);
            for (ms, name) in [(30, "11a-open"), (50, "11b-open"), (70, "11c-open")] {
                wait(ms).await;
                shot(name);
            }
            wait(800).await;
            shot("12-modal");
            window.debug_print_editor();
            sink(UiEvent::ToggleExpand(id));
            for (ms, name) in [(30, "12a-close"), (50, "12b-close"), (70, "12c-close")] {
                wait(ms).await;
                shot(name);
            }
            wait(700).await;
            shot("12d-closed");
        }
        window.toggle_minimal();
        wait(800).await;
        shot("13-minimal");
        window.toggle_minimal();
        wait(800).await;

        // A big group dragged slowly across the board, for YATT_PERF timings.
        let backlog = ids(cx, 0);
        if backlog.len() >= 8 {
            click(centre(backlog[0]), false, true);
            for &id in &backlog[1..8] {
                click(centre(id), false, true);
            }
            wait(300).await;
            let from = centre(backlog[0]);
            window.demo_pointer(DemoPointer::Down {
                at: from,
                shift: false,
                cmd: false,
            });
            let mid = (window.demo_column_x(2), 300.0);
            drag(from, mid, 60).await;
            shot("14-big-group");
            drag(mid, (window.demo_column_x(1), 200.0), 60).await;
            window.demo_pointer(DemoPointer::Up((window.demo_column_x(1), 200.0)));
            wait(900).await;
        }
        eprintln!("demo: finished");
    })
    .detach();
}

/// The `i`-th demo task's notes: a few lines of its own and a picture.
fn notes(i: usize) -> String {
    const TEXTS: [&str; 12] = [
        "## План\n\n- стекло\n- **физика**",
        "Пружины: `k` и `ζ`, пару значений на пробу.",
        "- [ ] шапка\n- [ ] таймер\n- [ ] прогресс",
        "> Бесшовность: тот же элемент, без подмен.",
        "Сетка колонок, отступы 16 pt.",
        "Проверить на трекпаде **двумя пальцами**.",
        "### Вопросы\n\n1. Сколько карточек в стопке?\n2. Куда падает тень?",
        "Ссылки на референсы в `docs/reference`.",
        "Снять видео перетаскивания, *медленно*.",
        "- шрифт 15/20\n- мета 11, трекинг +0.15",
        "Сравнить блюр 4 и 6 pt на светлом фоне.",
        "Созвон в четверг, показать веер.",
    ];
    format!(
        "{}\n\n![Набросок {}]({})",
        TEXTS[i % TEXTS.len()],
        i + 1,
        picture(i)
    )
}

/// A small picture of its own for the `i`-th demo task: a gradient with a few
/// soft shapes, as an SVG data URL that markdown notes can show.
fn picture(i: usize) -> String {
    // Hues a golden angle apart, so no two tasks share colours.
    let a = (i * 137 + 200) % 360;
    let b = (a + 50) % 360;
    let shapes: String = (0..3 + i % 3)
        .map(|k| {
            let (x, y, r) = (
                40 + (k * 97 + i * 53) % 320,
                30 + (k * 61 + i * 29) % 140,
                18 + (k * 13 + i * 7) % 36,
            );
            format!("<circle cx='{x}' cy='{y}' r='{r}' fill='white' fill-opacity='0.35'/>")
        })
        .collect();
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200'>\
         <defs><linearGradient id='g' x2='1' y2='1'>\
         <stop offset='0' stop-color='hsl({a},70%,62%)'/><stop offset='1' stop-color='hsl({b},70%,52%)'/>\
         </linearGradient></defs><rect width='400' height='200' fill='url(#g)'/>{shapes}</svg>"
    );
    let encoded: String = svg
        .bytes()
        .map(|c| match c {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (c as char).to_string(),
            _ => format!("%{c:02X}"),
        })
        .collect();
    format!("data:image/svg+xml,{encoded}")
}
