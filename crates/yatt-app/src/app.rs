//! The macOS app: GPUI application, AppKit window, menus.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{App, AppContext, Application, KeyBinding, Menu, MenuItem, OsAction, actions};
use yatt_engine::Engine;
use yatt_macos::{MainThreadMarker, MainWindow, UiEvent};
use yatt_store::{Store, StoreError};

use crate::demo;
use crate::workspace::Workspace;

actions!(
    yatt,
    [
        Quit, NewTask, Undo, Redo, StartPause, Stopwatch, Stop, Skip, Minimal, Cut, Copy, Paste,
        SelectAll, Find, OpenSettings
    ]
);

fn data_path() -> PathBuf {
    if let Some(p) = std::env::var_os("YATT_DB") {
        return PathBuf::from(p);
    }
    // The demo moves, renames and rewrites cards: never on the real board.
    if let Some(dir) = std::env::var_os("YATT_DEMO") {
        return PathBuf::from(dir).join("demo.sqlite");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Application Support/yatt/yatt.sqlite")
}

/// Takes the single-instance lock next to the database. A second copy writing to
/// the same board would double every task's time, so it must not start. The lock
/// is released by the system when the process ends, however it ends.
fn lock_instance(db: &std::path::Path) -> anyhow::Result<std::fs::File> {
    use std::fs::{File, TryLockError};
    if let Some(dir) = db.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(db.with_extension("lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => anyhow::bail!(
            "yatt уже запущен. Две копии, пишущие в одну базу, удвоили бы время задач. \
             Найдите открытую копию в Dock или в строке меню."
        ),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Everything that can stop the app before its window exists. A bundled .app has
/// no terminal, so the reason goes into an alert instead of stderr.
fn open_board() -> anyhow::Result<(std::fs::File, Engine)> {
    let path = data_path();
    let lock = lock_instance(&path)?;
    let store = open_store(&path)?;
    let mut engine = Engine::load(store)?;
    engine.on_phase_finished = Some(Box::new(|phase, next| {
        use yatt_core::Phase;
        use yatt_platform::Notifier;
        let (title, body) = match (phase, next) {
            (Phase::Work, Phase::LongBreak) => ("Помидор готов", "Пора на длинный перерыв"),
            (Phase::Work, _) => ("Помидор готов", "Пора на перерыв"),
            (_, Phase::Work) => ("Перерыв закончился", "Пора работать"),
            _ => ("Фаза закончилась", "Следующая фаза готова"),
        };
        yatt_macos::MacNotifier.notify(title, body);
    }));
    Ok((lock, engine))
}

/// Opens the store, and when the database turns out to be from a newer build,
/// offers to set it aside (renamed to a timestamped backup, never deleted) and
/// start fresh.
fn open_store(path: &std::path::Path) -> anyhow::Result<Store> {
    match Store::open(path) {
        Ok(store) => Ok(store),
        Err(StoreError::DatabaseTooNew {
            db_version,
            app_version,
        }) => {
            eprintln!(
                "yatt: refusing database at version {db_version}, this build knows {app_version}"
            );
            let text = format!(
                "Эта база данных создана более новой версией yatt \
                 (версия базы {db_version}, эта сборка знает {app_version}).\n\n\
                 Обновите приложение. Если обновиться нельзя, можно сбросить \
                 локальные данные: старая база будет переименована в резервную \
                 копию рядом, а не удалена."
            );
            let reset = MainThreadMarker::new()
                .map(|mtm| {
                    yatt_macos::confirm(
                        mtm,
                        "База данных от новой версии",
                        &text,
                        "Сбросить локальные данные",
                        "Закрыть",
                    )
                })
                .unwrap_or(false);
            if !reset {
                anyhow::bail!(
                    "база данных создана более новой версией yatt \
                     (db {db_version} > app {app_version}); обновите приложение"
                );
            }
            let moved = yatt_store::move_database_aside(path)?;
            eprintln!("yatt: moved newer database aside: {moved:?}");
            Store::open(path).map_err(Into::into)
        }
        Err(e) => Err(e.into()),
    }
}

pub fn run() -> anyhow::Result<()> {
    let (_lock, engine) = match open_board() {
        Ok(opened) => opened,
        Err(e) => {
            if let Some(mtm) = MainThreadMarker::new() {
                yatt_macos::alert(mtm, "yatt не может открыть доску", &format!("{e:#}"));
            }
            return Err(e);
        }
    };

    // The window, once it exists, for the Dock icon to bring back.
    let shown: Rc<std::cell::RefCell<Option<Rc<MainWindow>>>> = Rc::default();
    let app = Application::new();
    {
        let shown = shown.clone();
        app.on_reopen(move |cx| {
            if let Some(window) = shown.borrow().as_ref() {
                window.show();
            }
            cx.activate(true);
        });
    }
    app.run(move |cx: &mut App| {
        let mtm = MainThreadMarker::new().expect("GPUI runs the app on the main thread");
        let workspace = cx.new(|_| Workspace::new(engine));

        let (tx, mut rx) = mpsc::unbounded::<UiEvent>();
        let sink: yatt_macos::Sink = Rc::new(move |event| {
            let _ = tx.unbounded_send(event);
        });
        let window = Rc::new(MainWindow::new(mtm, sink.clone()));
        window.render(&workspace.read(cx).snapshot());
        *shown.borrow_mut() = Some(window.clone());

        // UI events -> engine.
        let ws = workspace.clone();
        cx.spawn(async move |cx| {
            while let Some(event) = rx.next().await {
                let keep_going = ws
                    .update(cx, |ws, cx| {
                        let keep = ws.handle(event);
                        cx.notify();
                        keep
                    })
                    .unwrap_or(false);
                report_problems(&ws, cx, mtm);
                if !keep_going {
                    let _ = cx.update(|cx| cx.quit());
                    break;
                }
            }
        })
        .detach();

        // State -> window.
        {
            let window = window.clone();
            cx.observe(&workspace, move |ws, cx| {
                window.render(&ws.read(cx).snapshot())
            })
            .detach();
        }

        // The clock: the timer is computed from timestamps, so the interval only sets smoothness.
        let ws = workspace.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let alive = ws.update(cx, |ws, cx| {
                    if ws.tick() {
                        cx.notify();
                    }
                });
                report_problems(&ws, cx, mtm);
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        install_menus(cx, &window, &sink);
        if let Ok(dir) = std::env::var("YATT_DEMO") {
            demo::start(cx, dir, workspace.clone(), window.clone(), sink.clone());
        }
        // Development aid: `YATT_OPEN_FIRST=1` opens the first card a moment
        // after launch (to look at the pane live).
        if std::env::var_os("YATT_OPEN_FIRST").is_some() {
            let (sink, ws, window) = (sink.clone(), workspace.clone(), window.clone());
            cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                let id = ws.read_with(cx, |ws, _| {
                    ws.snapshot().columns.iter().find_map(|c| c.cards.first().map(|c| c.id))
                });
                if let Ok(Some(id)) = id {
                    sink(yatt_macos::UiEvent::OpenTask(id));
                }
                if std::env::var_os("YATT_TBDBG").is_some() {
                    cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                    window.debug_platters();
                }
            })
            .detach();
        }
        // Development aid: `YATT_MULTI=1` opens three cards the ways the
        // board does (double click, click) and logs the note windows.
        if std::env::var_os("YATT_MULTI").is_some() {
            let (window, ws) = (window.clone(), workspace.clone());
            cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                let wait = |ms| cx.background_executor().timer(std::time::Duration::from_millis(ms));
                wait(2000).await;
                let ids = ws.read_with(cx, |ws, _| {
                    ws.snapshot().columns.iter().flat_map(|c| c.cards.iter().map(|c| c.id)).take(3).collect::<Vec<_>>()
                }).unwrap_or_default();
                if ids.len() < 3 { eprintln!("multi: too few cards"); return; }
                window.debug_send(yatt_macos::UiEvent::OpenInWindow(ids[0]));
                wait(1200).await;
                eprintln!("multi 1: {}", window.debug_windows());
                window.debug_send(yatt_macos::UiEvent::OpenTask(ids[1]));
                window.debug_send(yatt_macos::UiEvent::OpenInWindow(ids[1]));
                wait(1200).await;
                eprintln!("multi 2: {}", window.debug_windows());
                window.debug_send(yatt_macos::UiEvent::OpenInWindow(ids[2]));
                wait(1200).await;
                eprintln!("multi 3: {}", window.debug_windows());
            })
            .detach();
        }
        // Development aid: `YATT_WIN_THEN_PANE=1` opens the first card in a
        // window, shuts it, opens it in the pane and logs the pane's state.
        if std::env::var_os("YATT_WIN_THEN_PANE").is_some() {
            let (window, sink, ws) = (window.clone(), sink.clone(), workspace.clone());
            cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                let wait = |ms| cx.background_executor().timer(std::time::Duration::from_millis(ms));
                wait(2000).await;
                let id = ws.read_with(cx, |ws, _| {
                    ws.snapshot().columns.iter().find_map(|c| c.cards.first().map(|c| c.id))
                });
                let Ok(Some(id)) = id else { return };
                sink(yatt_macos::UiEvent::OpenTask(id));
                wait(1500).await;
                window.debug_look();
                wait(1500).await;
                eprintln!("wtp window: {}", window.debug_pane());
                window.debug_close_task();
                wait(1500).await;
                eprintln!("wtp closed: {}", window.debug_pane());
                sink(yatt_macos::UiEvent::OpenTask(id));
                wait(1500).await;
                eprintln!("wtp pane: {}", window.debug_pane());
                window.debug_look();
                wait(1500).await;
                sink(yatt_macos::UiEvent::OpenTask(id));
                wait(1500).await;
                eprintln!("wtp reopen-while-window: {}", window.debug_pane());
            })
            .detach();
        }
        // Development aid: `YATT_LIVE_CYCLE=ms` opens the first card and
        // shuts it again every `ms` milliseconds in a live window (to film
        // the pane's slide, with `YATT_SLOW` for slow motion).
        if let Some(ms) = std::env::var("YATT_LIVE_CYCLE").ok().and_then(|v| v.parse::<u64>().ok()) {
            let (window, sink, ws) = (window.clone(), sink.clone(), workspace.clone());
            cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                cx.background_executor().timer(std::time::Duration::from_millis(3000)).await;
                let id = ws.read_with(cx, |ws, _| {
                    ws.snapshot().columns.iter().find_map(|c| c.cards.first().map(|c| c.id))
                });
                let mut open = true;
                loop {
                    if open {
                        if let Ok(Some(id)) = id {
                            sink(yatt_macos::UiEvent::OpenTask(id));
                        }
                    } else {
                        window.debug_close_task();
                    }
                    eprintln!("live cycle {} {:.3}", if open { "open" } else { "close" }, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0));
                    open = !open;
                    cx.background_executor().timer(std::time::Duration::from_millis(ms)).await;
                }
            })
            .detach();
        }
        // Development aid: `YATT_SHOT=<file.png>` saves the real window (the real
        // database, or the one in `YATT_DB`) after a moment and quits.
        if let Ok(path) = std::env::var("YATT_SHOT") {
            let (window, sink, ws) = (window.clone(), sink.clone(), workspace.clone());
            cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(2000))
                    .await;
                if let Some((w, h)) = std::env::var("YATT_SHOT_SIZE").ok().and_then(|v| {
                    let (w, h) = v.split_once('x')?;
                    Some((w.parse().ok()?, h.parse().ok()?))
                }) {
                    window.demo_set_size(w, h);
                }
                if std::env::var_os("YATT_SHOT_SCROLL").is_some() {
                    window.demo_scroll_to(0, 86.0);
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1000))
                    .await;
                eprintln!("shot: {path}: {}", window.capture_png(&path));
                if std::env::var_os("YATT_SHOT_TASK").is_some() {
                    let id = ws.read_with(cx, |ws, _| {
                        ws.snapshot()
                            .columns
                            .iter()
                            .find_map(|c| c.cards.first().map(|c| c.id))
                    });
                    if let Ok(Some(id)) = id {
                        sink(yatt_macos::UiEvent::OpenTask(id));
                    }
                    // `YATT_SHOT_FIRST`: the first opening, frame by frame.
                    if std::env::var_os("YATT_SHOT_FIRST").is_some() {
                        for k in 0..24 {
                            cx.background_executor().timer(std::time::Duration::from_millis(12)).await;
                            window.capture_png(&format!("{path}.o{k:04}.png"));
                        }
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(1200))
                        .await;
                    eprintln!(
                        "shot: task: {}",
                        window.capture_task_window_png(&format!("{path}.task.png"))
                    );
                    eprintln!("shot: main: {}", window.capture_png(&format!("{path}.main.png")));
                }
                // `YATT_SHOT_CYCLE=n`: closes and opens the task n times,
                // saving the window every 25 ms and logging the toolbar.
                if let Some(n) = std::env::var("YATT_SHOT_CYCLE").ok().and_then(|v| v.parse::<usize>().ok()) {
                    let id = ws.read_with(cx, |ws, _| {
                        ws.snapshot().columns.iter().find_map(|c| c.cards.first().map(|c| c.id))
                    });
                    let mut f = 0;
                    for c in 0..n {
                        for open in [false, true] {
                            if open {
                                if let Ok(Some(id)) = id {
                                    sink(yatt_macos::UiEvent::OpenTask(id));
                                }
                            } else {
                                window.debug_close_task();
                            }
                            for _ in 0..40 {
                                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
                                if std::env::var_os("YATT_NOCAP").is_none() {
                                    window.capture_png(&format!("{path}.f{f:04}.png"));
                                }
                                eprintln!("cycle {c} {} f{f:04}: {}", if open { "open" } else { "close" }, window.debug_toolbar());
                                f += 1;
                            }
                        }
                    }
                }
                if std::env::var_os("YATT_SHOT_TREE").is_some() {
                    eprintln!("TREE\n{}", window.debug_tree());
                }
                if let Some(n) = std::env::var("YATT_SHOT_DRAG").ok().and_then(|v| v.parse::<usize>().ok()) {
                    window.debug_drag(&path, n);
                    cx.background_executor().timer(std::time::Duration::from_millis(3500)).await;
                    eprintln!("drag after: {}", window.debug_toolbar());
                    window.capture_png(&format!("{path}.after.png"));
                }
                if std::env::var_os("YATT_SHOT_SETTINGS").is_some() {
                    window.show_settings();
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(800))
                        .await;
                    eprintln!(
                        "shot: settings: {}",
                        window.capture_settings_png(&format!("{path}.settings.png"))
                    );
                }
                sink(yatt_macos::UiEvent::Quit);
            })
            .detach();
        }
        // The observer and the menu actions hold the window for the rest of the run.
        cx.activate(true);
    });
    Ok(())
}

/// Tells the user about a failed save. The board is in memory and looks fine, so
/// without this a full disk would only show after the next launch.
fn report_problems(ws: &gpui::Entity<Workspace>, cx: &mut gpui::AsyncApp, mtm: MainThreadMarker) {
    let problem = ws
        .update(cx, |ws, _| ws.engine.take_problem())
        .ok()
        .flatten();
    if let Some(text) = problem {
        yatt_macos::alert(mtm, "yatt не сохранил изменения", &text);
    }
}

fn install_menus(cx: &mut App, window: &Rc<MainWindow>, sink: &yatt_macos::Sink) {
    // Single-key shortcuts (space) live in the window, so they never fire while typing.
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-n", NewTask, None),
        KeyBinding::new("cmd-z", Undo, None),
        KeyBinding::new("cmd-shift-z", Redo, None),
        KeyBinding::new("cmd-.", Stop, None),
        KeyBinding::new("cmd-]", Skip, None),
        KeyBinding::new("cmd-shift-m", Minimal, None),
        KeyBinding::new("cmd-x", Cut, None),
        KeyBinding::new("cmd-c", Copy, None),
        KeyBinding::new("cmd-v", Paste, None),
        KeyBinding::new("cmd-a", SelectAll, None),
        KeyBinding::new("cmd-f", Find, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
    ]);

    {
        // The title and notes being typed are saved first; the quit goes in behind them.
        let (window, sink) = (window.clone(), sink.clone());
        cx.on_action(move |_: &Quit, cx| {
            let sink = sink.clone();
            window.save_edits_then(move || sink(UiEvent::Quit));
            // Should the editor never answer, quit anyway.
            cx.spawn(async |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    }
    {
        let window = window.clone();
        cx.on_action(move |_: &NewTask, _| window.focus_new_task());
    }
    {
        let window = window.clone();
        cx.on_action(move |_: &Find, _| window.focus_search());
    }
    {
        let window = window.clone();
        cx.on_action(move |_: &OpenSettings, _| window.show_settings());
    }
    {
        let window = window.clone();
        cx.on_action(move |_: &Minimal, _| window.toggle_minimal());
    }
    let send = |event: UiEvent| {
        let sink = sink.clone();
        move |_: &dyn std::any::Any| sink(event.clone())
    };
    {
        let (window, sink) = (window.clone(), sink.clone());
        cx.on_action(move |_: &Undo, _| {
            if !window.text_undo(false) {
                sink(UiEvent::Undo);
            }
        });
    }
    {
        let (window, sink) = (window.clone(), sink.clone());
        cx.on_action(move |_: &Redo, _| {
            if !window.text_undo(true) {
                sink(UiEvent::Redo);
            }
        });
    }
    let f = send(UiEvent::StartPause);
    cx.on_action(move |a: &StartPause, _| f(a));
    let f = send(UiEvent::StartStopwatch);
    cx.on_action(move |a: &Stopwatch, _| f(a));
    let f = send(UiEvent::Stop);
    cx.on_action(move |a: &Stop, _| f(a));
    let f = send(UiEvent::Skip);
    cx.on_action(move |a: &Skip, _| f(a));

    cx.set_menus(
        vec![
            Menu {
                name: "yatt".into(),
                items: vec![
                    MenuItem::action("Настройки…", OpenSettings),
                    MenuItem::separator(),
                    MenuItem::action("Выйти из yatt", Quit),
                ],
            },
            Menu {
                name: "Файл".into(),
                items: vec![MenuItem::action("Новая задача", NewTask)],
            },
            Menu {
                name: "Правка".into(),
                items: vec![
                    MenuItem::os_action("Отменить", Undo, OsAction::Undo),
                    MenuItem::os_action("Повторить", Redo, OsAction::Redo),
                    MenuItem::separator(),
                    MenuItem::os_action("Вырезать", Cut, OsAction::Cut),
                    MenuItem::os_action("Скопировать", Copy, OsAction::Copy),
                    MenuItem::os_action("Вставить", Paste, OsAction::Paste),
                    MenuItem::os_action("Выбрать все", SelectAll, OsAction::SelectAll),
                    MenuItem::separator(),
                    MenuItem::action("Найти", Find),
                ],
            },
            Menu {
                name: "Таймер".into(),
                items: vec![
                    MenuItem::action("Старт / пауза (пробел)", StartPause),
                    MenuItem::action("Секундомер", Stopwatch),
                    MenuItem::action("Пропустить фазу", Skip),
                    MenuItem::action("Стоп", Stop),
                ],
            },
        ]
        .into_iter()
        .chain(yatt_macos::model::MINIMAL_MODE.then(|| Menu {
            name: "Вид".into(),
            items: vec![MenuItem::action("Только таймер", Minimal)],
        }))
        .collect(),
    );
}
