//! WattLedger App: окно WebView2 поверх ui/index.html.
//!
//! Главный процесс: окно + трей (Открыть WattLedger / Виджет / Выход).
//! Виджет (--widget): прозрачное окно 330x240 без рамок, поверх, вне таскбара,
//! грузит ui/index.html?mode=widget. Закрытие виджета НЕ завершает главный процесс.
//! Перед стартом окна проверяется 127.0.0.1:8765; если службы нет — запускается
//! соседний wattledger-service.exe (без окна), ожидание порта до 5 секунд.

// GUI-приложение: без консольного окна (иначе при запуске появляется чёрное окно).
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::env;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::TrayIconBuilder;
use wry::WebViewBuilder;

#[cfg(windows)]
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, POINT, RECT, SetLastError,
};
#[cfg(windows)]
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::MapWindowPoints;
#[cfg(windows)]
use windows_sys::Win32::System::Threading::CreateMutexW;

#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, FindWindowExW, FindWindowW, GetParent, GetSystemMetrics,
    GetWindowLongW, GetWindowRect, GetWindowTextW, IsWindowVisible, SendMessageTimeoutW,
    SetForegroundWindow, SetParent, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE,
    GWL_STYLE, HWND_DESKTOP, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SMTO_NORMAL,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SWP_NOSIZE, SWP_SHOWWINDOW,
    SW_RESTORE, SW_SHOW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_DLGFRAME, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME,
};

/// Журнал IPC: пишет тело сообщений в %TEMP%\wattledger_<tag>_ipc.log для диагностики.
fn log_ipc(tag: &str, body: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!("wattledger_{}_ipc.log", tag));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{}", body);
    }
}

/// Диагностический журнал жизненного цикла: %TEMP%\wattledger_<tag>.log
/// с миллисекундной меткой времени. Пишутся все ключевые события:
/// запуск, мьютекс, ShowWindow/SetWindowPos/SetParent/SetWindowLongW,
/// события окна и все приходящие команды.
fn wlog(tag: &str, msg: &str) {
    use std::io::Write;
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("wattledger_{}.log", tag));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{} ms] {}", ms, msg);
    }
}

/// Разобрать команду из HTTP-запроса вида `GET /c?m=<cmd> ...`.
fn parse_cmd(req: &str) -> Option<Cmd> {
    let q = req.split("m=").nth(1)?;
    let m: String = q.chars().take_while(|c| *c != ' ' && *c != '&').collect();
    let m = m.trim().to_string();
    if m.contains("hide-widget") || m.contains("close_widget") {
        Some(Cmd::HideWidget)
    } else if m.contains("unpin-widget") {
        // ВАЖНО: проверка до pin-widget, т.к. "unpin-widget" содержит
        // подстроку "pin-widget"
        Some(Cmd::UnpinWidget)
    } else if m.contains("pin-widget") {
        Some(Cmd::PinWidget)
    } else if m.contains("show-main") {
        Some(Cmd::ShowMain)
    } else if m.contains("show_widget") {
        Some(Cmd::ShowWidget)
    } else if m.contains("hide-main") {
        Some(Cmd::HideMain)
    } else if m.contains("min-main") {
        Some(Cmd::MinMain)
    } else if m.contains("max-main") {
        Some(Cmd::MaxMain)
    } else if m.contains("exit") {
        Some(Cmd::Exit)
    } else {
        None
    }
}

/// Локальный слушатель команд от JS (Image-маячок на 127.0.0.1). Этот канал не
/// зависит от host-объектов WebView2 (`window.ipc`/`chrome.webview`), которые в
/// некоторых средах недоступны, поэтому кнопки работают гарантированно.
fn start_cmd_server(tag: &'static str, port: u16, proxy: tao::event_loop::EventLoopProxy<Cmd>) {
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(_) => return,
        };
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(s) => s,
                Err(_) => continue,
            };
            let mut buf = [0u8; 2048];
            let n = match stream.read(&mut buf) {
                Ok(n) => n,
                Err(_) => continue,
            };
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            // read-only запрос состояния видимости виджета: JS-поллинг синхронизирует
            // CSS-класс widget-hidden с реальным Win32-состоянием окна. Командой не является.
            if req.contains("m=state") {
                let vis = widget_hwnd() != 0 && widget_visible();
                let body = if vis { "vis" } else { "hid" };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
                continue;
            }
            let cmd = parse_cmd(&req);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
            );
            let _ = stream.flush();
            if let Some(c) = cmd {
                log_ipc(tag, &req);
                let _ = proxy.send_event(c);
            }
        }
    });
}

/// Отправить команду выхода cmd-серверу виджета (порт 47655). Виджет обрабатывает
/// `m=exit` так же, как главный процесс: сохраняет позицию окна и выходит из
/// event loop. Если виджет не запущен — тихо ничего не делаем.
fn notify_widget_exit() {
    let addr: SocketAddr = "127.0.0.1:47655".parse().unwrap();
    match TcpStream::connect(addr) {
        Ok(mut s) => {
            let _ = s.set_write_timeout(Some(Duration::from_millis(300)));
            let req = "GET /c?m=exit HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
            let _ = s.write_all(req.as_bytes());
            let _ = s.flush();
            wlog("main", "команда выхода отправлена виджету (47655)");
        }
        Err(_) => wlog("main", "виджет не слушает 47655 — уведомлять некого"),
    }
}

// ------------------------------------------------- Win32: рамка / прилипание / один экземпляр

/// Путь файла состояния «прилипание» виджета (сохраняется между запусками).
#[cfg(windows)]
fn pin_state_path() -> PathBuf {
    let dir = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(dir).join("WattLedger").join("widget_pin.txt")
}
#[cfg(windows)]
fn read_pinned() -> bool {
    std::fs::read_to_string(pin_state_path())
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
}
#[cfg(windows)]
fn write_pinned(p: bool) {
    if let Some(parent) = pin_state_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(pin_state_path(), if p { "1" } else { "0" });
}
#[cfg(not(windows))]
fn read_pinned() -> bool {
    false
}

/// Путь файла позиции виджета: %APPDATA%\WattLedger\widget_pos.json
#[cfg(windows)]
fn widget_pos_path() -> PathBuf {
    let dir = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(dir).join("WattLedger").join("widget_pos.json")
}

/// Каталог user data для WebView2: %LOCALAPPDATA%\WattLedger\WebView2.
/// По умолчанию WebView2 runtime создаёт его рядом с exe (в Program Files),
/// куда обычный пользователь писать не может — создание WebView2 падало с
/// 0x80070005 «Отказано в доступе» / E_UNEXPECTED. Явно задаём запись в
/// профиль пользователя (см. WebContext в режиме виджета и главного окна).
fn webview_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("WattLedger").join("WebView2");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Сохранить позицию/размер виджета (экранные координаты) в widget_pos.json.
#[cfg(windows)]
fn save_widget_pos(hwnd: isize) {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
        return;
    }
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    let json = format!("{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}", r.left, r.top, w, h);
    if let Some(parent) = widget_pos_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(widget_pos_path(), json);
    wlog("widget", &format!("pos: сохранено x={} y={} w={} h={}", r.left, r.top, w, h));
}

/// Прочитать позицию виджета из widget_pos.json.
/// Валидирует точку по виртуальному экрану: если сохранённое место
/// «уехало» за пределы (другой монитор/разрешение) — None, будет дефолт.
#[cfg(windows)]
fn load_widget_pos() -> Option<(i32, i32)> {
    let txt = std::fs::read_to_string(widget_pos_path()).ok()?;
    // Простой разбор {"x":N,"y":N,...} без внешних зависимостей.
    let get = |key: &str| -> Option<i32> {
        let start = txt.find(key)? + key.len();
        let rest = &txt[start..];
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '-')?;
        rest[..end].parse().ok()
    };
    let x = get("\"x\":")?;
    let y = get("\"y\":")?;
    let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
    // Левый-верхний угол должен быть в пределах виртуального экрана (допуск 100 px).
    if x < vx - 100 || y < vy - 100 || x > vx + vw - 60 || y > vy + vh - 60 {
        wlog(
            "widget",
            &format!("pos: сохранённая точка ({},{}) вне виртуального экрана — дефолт", x, y),
        );
        return None;
    }
    Some((x, y))
}

/// Дефолтная позиция: правый нижний угол основного экрана с отступами.
#[cfg(windows)]
fn default_widget_pos() -> (i32, i32) {
    let cx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let cy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    (cx - 330 - 24, cy - 240 - 90)
}

/// Видимо ли окно виджета сейчас (0 = нет). Для read-only запроса m=state.
#[cfg(windows)]
fn widget_visible() -> bool {
    let h = widget_hwnd();
    h != 0 && unsafe { IsWindowVisible(h) != 0 }
}
#[cfg(not(windows))]
fn widget_visible() -> bool {
    false
}

/// Хэндл мьютекса удерживается до конца процесса (не CloseHandle).
#[cfg(windows)]
static WIDGET_MUTEX: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Мьютекс одиночного экземпляра виджета. Возвращает Some(handle), если
/// экземпляр захвачен этим процессом (можно запускать окно), и None, если
/// мьютекс уже занят другим процессом виджета.
#[cfg(windows)]
fn acquire_widget_mutex() -> Option<isize> {
    unsafe {
        SetLastError(0);
        let name = wide("Local\\WattLedgerWidgetMutex");
        let h = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if h == 0 {
            // CreateMutexW не сработал — не блокируем запуск, но логируем
            wlog(
                "widget",
                &format!("CreateMutexW вернул 0, last_error={}", GetLastError()),
            );
            return Some(0);
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            wlog("widget", "мьютекс уже существует (ERROR_ALREADY_EXISTS)");
            return None;
        }
        // хэндл сохраняем в static и держим до конца процесса
        WIDGET_MUTEX.store(h, std::sync::atomic::Ordering::Relaxed);
        wlog("widget", &format!("мьютекс захвачен, handle={}", h));
        Some(h)
    }
}
#[cfg(not(windows))]
fn acquire_widget_mutex() -> Option<isize> {
    Some(0)
}

/// Снять рамку/заголовок и убрать окно с панели задач (WS_POPUP + WS_EX_TOOLWINDOW),
/// гасим белую DWM-рамку Win11 (DWMWA_BORDER_COLOR = NONE, corners = DONOTROUND).
/// ВАЖНО: в pinned-режиме (pinned == true) STYLE не трогаем — принудительный
/// WS_POPUP ломает WS_CHILD дочернего окна WorkerW; добавляем лишь
/// WS_EX_NOACTIVATE. DWMNCRP_DISABLED не вызываем — ломает прозрачный WebView2.
#[cfg(windows)]
fn apply_widget_frame(hwnd: isize, pinned: bool) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        if !pinned {
            let strip = (WS_CAPTION
                | WS_THICKFRAME
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_BORDER
                | WS_DLGFRAME) as i32;
            let st = GetWindowLongW(hwnd, GWL_STYLE);
            let want_st = (st & !strip) | (WS_POPUP as i32);
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            // WS_EX_NOACTIVATE только в pinned-режиме, здесь снимаем
            let want_ex =
                (ex & !(WS_EX_APPWINDOW as i32) & !(WS_EX_NOACTIVATE as i32)) | (WS_EX_TOOLWINDOW as i32);
            // перерисовку (FRAMECHANGED) делаем только если стили реально изменились,
            // иначе окно будет мерцать при повторных вызовах
            if st != want_st || ex != want_ex {
                SetWindowLongW(hwnd, GWL_STYLE, want_st);
                SetWindowLongW(hwnd, GWL_EXSTYLE, want_ex);
                SetWindowPos(
                    hwnd,
                    0,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        } else {
            // В pinned-режиме STYLE не трогаем (WS_CHILD WorkerW), но окно не
            // должно перехватывать фокус: добавляем WS_EX_NOACTIVATE.
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let want_ex = ex | (WS_EX_NOACTIVATE as i32);
            if ex != want_ex {
                SetWindowLongW(hwnd, GWL_EXSTYLE, want_ex);
            }
        }
        // Белая рамка Windows 11: цвет рамки DWM = «нет», скругления отключаем
        // (CSS сам рисует скруглённую карточку; DWM-рамка лезла бы поверх).
        // ВАЖНО: DwmSetWindowAttribute(DWMNCRP_DISABLED) НЕ вызываем — он ломает
        // прозрачный WebView2 на Win11.
        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWA_BORDER_COLOR: u32 = 34;
        const DWMWCP_DONOTROUND: u32 = 1;
        const DWMWA_COLOR_NONE: u32 = 0xFFFFFFFE;
        let corner: u32 = DWMWCP_DONOTROUND;
        let border: u32 = DWMWA_COLOR_NONE;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

#[cfg(windows)]
static WORKERW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
unsafe extern "system" fn enum_cb(hwnd: isize, _l: isize) -> i32 {
    let def = FindWindowExW(hwnd, 0, wide("SHELLDLL_DefView").as_ptr(), std::ptr::null());
    if def != 0 {
        let w = FindWindowExW(0, hwnd, wide("WorkerW").as_ptr(), std::ptr::null());
        WORKERW.store(w, std::sync::atomic::Ordering::Relaxed);
    }
    1
}

/// Найти окно рабочего стола (WorkerW), в которое можно «приклеить» виджет.
#[cfg(windows)]
fn find_workerw() -> isize {
    unsafe {
        // 1) сначала ищем уже существующий WorkerW
        EnumWindows(Some(enum_cb), 0);
        let w = WORKERW.load(std::sync::atomic::Ordering::Relaxed);
        if w != 0 {
            return w;
        }
        // 2) не найден — просим Explorer создать WorkerW и ищем снова
        let progman = FindWindowW(wide("Progman").as_ptr(), std::ptr::null());
        if progman != 0 {
            SendMessageTimeoutW(progman, 0x052C, 0xD, 0x1, SMTO_NORMAL, 1000, std::ptr::null_mut());
        }
        EnumWindows(Some(enum_cb), 0);
        WORKERW.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Прилипнуть к рабочему столу, сохранив экранные координаты.
/// - WorkerW найден: окно становится дочерним (WS_CHILD + SetParent(workerw))
///   и живёт на слое рабочего стола/обоев.
/// - Безопасный fallback (WorkerW нет, например Win11 24H2): окно остаётся
///   top-level, TOPMOST снимается (HWND_NOTOPMOST), окно остаётся ВИДИМЫМ над
///   обоями. HWND_BOTTOM для видимого окна НЕ используется НИКОГДА — он кладёт
///   виджет ПОД обои/Progman/WorkerW, и виджет «исчезает».
/// После прилипания, если окно стало невидимым, автоматически откатываемся
/// в floating и логируем это.
#[cfg(windows)]
fn pin_to_desktop(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        // сохраняем текущий экранный прямоугольник
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        wlog(
            "widget",
            &format!(
                "pin: rect=({},{})-({},{})",
                r.left, r.top, r.right, r.bottom
            ),
        );

        let workerw = find_workerw();
        wlog(
            "widget",
            &format!("pin: workerw={}", if workerw != 0 { "найден" } else { "не найден" }),
        );

        if workerw != 0 {
            // экранные координаты → система координат WorkerW
            let mut pts = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
            MapWindowPoints(HWND_DESKTOP, workerw, pts.as_mut_ptr(), 2);
            // стиль: WS_POPUP → WS_CHILD (обязательно для дочернего окна)
            let st = GetWindowLongW(hwnd, GWL_STYLE);
            SetWindowLongW(hwnd, GWL_STYLE, (st & !(WS_POPUP as i32)) | (WS_CHILD as i32));
            // exstyle: убрать APPWINDOW, оставить TOOLWINDOW
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            SetWindowLongW(
                hwnd,
                GWL_EXSTYLE,
                (ex & !(WS_EX_APPWINDOW as i32)) | (WS_EX_TOOLWINDOW as i32),
            );
            SetParent(hwnd, workerw);
            wlog("widget", "pin: WS_CHILD + SetParent(workerw) выполнен");
            SetWindowPos(
                hwnd,
                HWND_TOP,
                pts[0].x,
                pts[0].y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            wlog("widget", "pin: SetWindowPos(HWND_TOP) в координатах WorkerW");
        } else {
            // безопасный fallback: снимаем TOPMOST, окно остаётся top-level
            // и видимым над обоями; перетаскивание блокирует CSS .pinned
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            SetWindowLongW(
                hwnd,
                GWL_EXSTYLE,
                (ex & !(WS_EX_APPWINDOW as i32)) | (WS_EX_TOOLWINDOW as i32),
            );
            ShowWindow(hwnd, SW_SHOW);
            SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                r.left,
                r.top,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            wlog(
                "widget",
                "pin: безопасный fallback — HWND_NOTOPMOST, top-level, видим (без HWND_BOTTOM)",
            );
        }

        // откат: если после прилипания окно невидимо — возвращаемся в floating
        let vis = IsWindowVisible(hwnd);
        if vis == 0 {
            wlog("widget", "pin: IsWindowVisible=0 после pin → откат в floating");
            unpin_from_desktop(hwnd);
        } else {
            wlog("widget", &format!("pin: готово, IsWindowVisible={}", vis));
        }
    }
}

/// Открепить: вернуть на рабочий стол, восстановить координаты и topmost.
/// Если окно было дочерним у WorkerW — координаты переводятся обратно
/// MapWindowPoints(workerw → HWND_DESKTOP) до SetParent(0).
#[cfg(windows)]
fn unpin_from_desktop(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let parent = GetParent(hwnd);
        if parent != 0 {
            // окно висело на WorkerW: переводим экранный rect в координаты
            // рабочего стола до открепления
            let mut pts = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
            MapWindowPoints(parent, HWND_DESKTOP, pts.as_mut_ptr(), 2);
            SetParent(hwnd, 0);
            r.left = pts[0].x;
            r.top = pts[0].y;
            r.right = pts[1].x;
            r.bottom = pts[1].y;
            wlog("widget", "unpin: SetParent(0) + MapWindowPoints(workerw→desktop)");
        }
        // стиль: WS_CHILD → WS_POPUP (окно снова top-level)
        let st = GetWindowLongW(hwnd, GWL_STYLE);
        if st & (WS_CHILD as i32) != 0 {
            SetWindowLongW(hwnd, GWL_STYLE, (st & !(WS_CHILD as i32)) | (WS_POPUP as i32));
            wlog("widget", "unpin: WS_CHILD → WS_POPUP");
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        SetWindowLongW(
            hwnd,
            GWL_EXSTYLE,
            (ex & !(WS_EX_NOACTIVATE as i32) & !(WS_EX_APPWINDOW as i32)) | (WS_EX_TOOLWINDOW as i32),
        );
        // порядок: сначала показать, затем поднять поверх всех
        ShowWindow(hwnd, SW_SHOW);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            r.left,
            r.top,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        wlog("widget", "unpin: ShowWindow(SW_SHOW) + SetWindowPos(HWND_TOPMOST)");
    }
}

/// Заголовки окон. Виджет и главное окно должны отличаться: FindWindowW
/// («WattLedger») поднимает главное окно, а не виджет (виджет всегда поверх).
const TITLE_MAIN: &str = "WattLedger";
const TITLE_WIDGET: &str = "WattLedger Widget";

/// Null-терминированный UTF-16 буфер заголовка для Win32-вызовов.
#[cfg(windows)]
fn wide(title: &str) -> Vec<u16> {
    title.encode_utf16().chain(std::iter::once(0)).collect()
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Команды, приходящие в event loop от JS и меню трея.
enum Cmd {
    ShowWidget,
    ShowMain,
    HideWidget,
    HideMain,
    MinMain,
    MaxMain,
    PinWidget,
    UnpinWidget,
    Exit,
}

/// file:/// URL на ui/index.html; query добавляется для виджета (mode=widget).
/// Сначала ищется каталог рядом с exe (установка); при отсутствии — путь от
/// корня репозитория (dev-сборка в target/debug).
fn ui_url(query: Option<&str>) -> String {
    let mut p = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("ui").join("index.html")))
        .unwrap_or_else(|| PathBuf::from("index.html"));
    if !p.is_file() {
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("ui")
            .join("index.html");
        if dev.is_file() {
            p = dev;
        }
    }
    let p = p.canonicalize().unwrap_or(p);
    // canonicalize добавляет префикс \\?\ — снимается, иначе file:/// невалиден
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s).to_string();
    match query {
        Some(q) => format!("file:///{}?{}", s, q),
        None => format!("file:///{}", s),
    }
}

/// Иконка 32x32 RGBA из assets (для окна).
fn icon() -> Icon {
    let bytes = include_bytes!("../assets/wattledger.rgba");
    Icon::from_rgba(bytes.to_vec(), 32, 32).expect("иконка assets/wattledger.rgba нечитаемая")
}

/// Та же картинка, но тип трея.
fn tray_icon_img() -> tray_icon::Icon {
    let bytes = include_bytes!("../assets/wattledger.rgba");
    tray_icon::Icon::from_rgba(bytes.to_vec(), 32, 32).expect("иконка для трея нечитаемая")
}

fn current_exe() -> PathBuf {
    env::current_exe().expect("не удалось найти путь к своему exe")
}

/// Открыт ли порт службы 127.0.0.1:8765.
fn port_open() -> bool {
    let addr: SocketAddr = ([127, 0, 0, 1], 8765).into();
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// Если службы нет — запускаем соседний wattledger-service.exe без окна и
/// ждём порт до 5 секунд. Если службы рядом нет — молча продолжаем:
/// ui/index.html сам покажет демо-режим и переподключение.
fn ensure_service() {
    if port_open() {
        return;
    }
    let svc = current_exe()
        .parent()
        .map(|d| d.join("wattledger-service.exe"));
    if let Some(svc) = svc {
        if svc.is_file() {
            let _ = Command::new(&svc)
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(5) {
                if port_open() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

/// Поднять главное окно по заголовку (виджет — отдельный процесс).
/// Возвращает true, если окно найдено.
#[cfg(windows)]
fn raise_main_window() -> bool {
    let title = wide(TITLE_MAIN);
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

#[cfg(not(windows))]
fn raise_main_window() -> bool {
    false
}

/// HWND виджета по заголовку (0 если процесс виджета не запущен).
/// Сначала ищем top-level окно (floating). Закреплённый виджет — дочернее
/// окно WorkerW, а FindWindowW их не видит, поэтому добавляется поиск
/// среди дочерних окон WorkerW через EnumChildWindows.
#[cfg(windows)]
fn widget_hwnd() -> isize {
    let title = wide(TITLE_WIDGET);
    unsafe {
        let h = FindWindowW(std::ptr::null(), title.as_ptr());
        if h != 0 {
            return h;
        }
        let ww = find_workerw();
        if ww != 0 {
            CHILD_FOUND.store(0, std::sync::atomic::Ordering::Relaxed);
            EnumChildWindows(ww, Some(child_title_cb), 0);
            let h = CHILD_FOUND.load(std::sync::atomic::Ordering::Relaxed);
            if h != 0 {
                return h;
            }
        }
        0
    }
}

#[cfg(windows)]
static CHILD_FOUND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
unsafe extern "system" fn child_title_cb(hwnd: isize, _l: isize) -> i32 {
    let mut buf = [0u16; 64];
    let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 63);
    if n > 0 {
        let title = String::from_utf16_lossy(&buf[..n as usize]);
        if title == TITLE_WIDGET {
            CHILD_FOUND.store(hwnd, std::sync::atomic::Ordering::Relaxed);
            return 0;
        }
    }
    1
}

/// Показать виджет (пункт меню «Виджет» больше НЕ скрывает его):
/// окно существует и скрыто → ShowWindow(SW_SHOW) + поднять;
/// окно существует и видно → только поднять вперёд (не скрывать!);
/// окна нет → вызывающий код запускает процесс --widget.
/// Скрытие виджета — только кнопкой ✕ на самом виджете.
#[cfg(windows)]
fn show_widget() {
    let hwnd = widget_hwnd();
    if hwnd == 0 {
        wlog("main", "show_widget: окно виджета не найдено");
        return;
    }
    unsafe {
        let was = IsWindowVisible(hwnd);
        wlog("main", &format!("show_widget: hwnd={} IsWindowVisible до={}", hwnd, was));
        if was == 0 {
            // порядок: сначала показать, затем поднять поверх всех
            ShowWindow(hwnd, SW_SHOW);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else {
            SetForegroundWindow(hwnd);
        }
        wlog(
            "main",
            &format!("show_widget: IsWindowVisible после={}", IsWindowVisible(hwnd)),
        );
    }
}
#[cfg(not(windows))]
fn show_widget() {}

// ------------------------------------------------------------------ виджет

fn run_widget() {
    wlog(
        "widget",
        &format!(
            "старт процесса виджета: pid={} args={:?}",
            std::process::id(),
            env::args().collect::<Vec<_>>()
        ),
    );

    // один экземпляр виджета: мьютекс + проверка окна. Если экземпляр уже
    // есть — НЕ выходим молча, а активируем существующее окно и завершаемся.
    #[cfg(windows)]
    {
        let existing = widget_hwnd();
        wlog(
            "widget",
            &format!("проверка окна виджета: hwnd={}", existing),
        );
        match acquire_widget_mutex() {
            None => {
                wlog("widget", "мьютекс занят другим процессом — активирую существующее окно");
                if existing != 0 {
                    unsafe {
                        ShowWindow(existing, SW_SHOW);
                        SetForegroundWindow(existing);
                    }
                }
                return;
            }
            Some(_h) => {
                if existing != 0 {
                    wlog("widget", "окно виджета уже существует — активирую и выхожу");
                    unsafe {
                        ShowWindow(existing, SW_SHOW);
                        SetForegroundWindow(existing);
                    }
                    return;
                }
                wlog("widget", "мьютекс захвачен, окно создаётся");
            }
        }
    }

    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    start_cmd_server("widget", 47655, proxy.clone());
    let window = WindowBuilder::new()
        .with_title(TITLE_WIDGET)
        .with_inner_size(LogicalSize::new(330.0, 240.0))
        .with_decorations(false)
        .with_undecorated_shadow(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_skip_taskbar(true)
        .with_resizable(false)
        .with_visible(false)
        .build(&event_loop)
        .expect("не удалось создать окно виджета");

    // Стили применяем сразу, но окно ЕЩЁ НЕ ПОКАЗЫВАЕМ: показывать можно
    // только после того, как WebView2 создан и URL загружен. Иначе окно
    // мелькает пустым и «исчезает» (WebView2 пересоздаёт композицию).
    #[cfg(windows)]
    {
        apply_widget_frame(window.hwnd(), false);
        // Позиция из widget_pos.json (или дефолт правый-нижний) — ДО показа,
        // чтобы виджет не мелькал в углу экрана и не «прыгал».
        let from_file = load_widget_pos();
        let (px, py) = from_file.unwrap_or_else(default_widget_pos);
        unsafe {
            SetWindowPos(
                window.hwnd(),
                HWND_TOP,
                px,
                py,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        wlog(
            "widget",
            &format!(
                "pos: применено x={} y={} (из файла={})",
                px,
                py,
                from_file.is_some()
            ),
        );
        wlog(
            "widget",
            &format!("apply_widget_frame выполнен, hwnd={}", window.hwnd()),
        );
    }

    // Пин-состояние с прошлой сессии читаем ДО создания WebView2, чтобы передать
    // его в UI через URL (mode=widget&pinned=1): кнопка-пин и рамка отрисованы
    // закреплёнными сразу, без ожидания первого кадра.
    #[cfg(windows)]
    let start_pinned = read_pinned();
    #[cfg(not(windows))]
    let start_pinned = false;

    let proxy2 = proxy;
    // WebView2 user data folder: по умолчанию runtime кладёт его рядом с exe
    // (Program Files\WattLedger\wattledger-app.exe.WebView2) — обычный
    // пользователь туда писать не может, создание WebView2 падает с
    // 0x80070005 / E_UNEXPECTED. Держим данные в %LOCALAPPDATA%.
    let mut web_context = wry::WebContext::new(Some(webview_data_dir()));
    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_transparent(true)
        .with_background_color((0, 0, 0, 0))
        .with_initialization_script(version_init_script())
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            let body = req.body();
            log_ipc("widget", &body);
            if body.contains("close_widget") || body.contains("hide-widget") {
                let _ = proxy2.send_event(Cmd::HideWidget);
            } else if body.contains("show-main") {
                let _ = proxy2.send_event(Cmd::ShowMain);
            } else if body.contains("unpin-widget") {
                // ВАЖНО: до проверки pin-widget, т.к. "unpin-widget" содержит
                // подстроку "pin-widget"
                let _ = proxy2.send_event(Cmd::UnpinWidget);
            } else if body.contains("pin-widget") {
                let _ = proxy2.send_event(Cmd::PinWidget);
            }
        })
        .build(&window)
        .expect("не удалось создать WebView2 виджета");
    let widget_query = if start_pinned {
        "mode=widget&pinned=1"
    } else {
        "mode=widget"
    };
    webview
        .load_url(&ui_url(Some(widget_query)))
        .expect("не удалось загрузить index.html?mode=widget");

    // ПОКАЗ ПОСЛЕ создания WebView2: сначала ShowWindow(SW_SHOW), затем
    // подъём поверх всех окон. Floating по умолчанию.
    #[cfg(windows)]
    {
        window.set_visible(true);
        let hwnd = window.hwnd();
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        wlog(
            "widget",
            &format!(
                "WebView2 готов, окно показано: ShowWindow(SW_SHOW) + HWND_TOPMOST, hwnd={}",
                hwnd
            ),
        );
    }

    let mut main_child: Option<Child> = None;
    let mut pinned = start_pinned;

    // Восстановление закреплённости с прошлой сессии (widget_pin.txt): после
    // перезагрузки Windows виджет должен быть закреплён так же, как до неё.
    // Применяется через тот же безопасный pin_to_desktop, что и команда
    // PinWidget: внутри есть проверка IsWindowVisible и откат в floating,
    // если окно стало невидимым (защита от «моргает и исчезает»).
    #[cfg(windows)]
    if start_pinned {
        save_widget_pos(window.hwnd());
        pin_to_desktop(window.hwnd());
        write_pinned(true);
        wlog("widget", "start: закреплённость восстановлена из widget_pin.txt");
    } else {
        wlog("widget", "start: закреплённость не сохранена — floating");
    }
    let mut last_watch = Instant::now();
    let mut last_moved_log = Instant::now();
    let mut last_pos_save = Instant::now();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Poll;
        // watchdog: раз в полсекунды подтверждать стили и Z-order,
        // чтобы tao/Explorer не «сбрасывали» виджет на панель задач или под окна.
        // Скрытое окно НЕ трогаем: SWP_SHOWWINDOW в watchdog мгновенно вернул бы
        // его обратно и создавал эффект «моргает и исчезает» вместе с SW_HIDE.
        #[cfg(windows)]
        if last_watch.elapsed() > Duration::from_millis(500) {
            last_watch = Instant::now();
            let hwnd = window.hwnd();
            unsafe {
                if IsWindowVisible(hwnd) != 0 {
                    if !pinned {
                        // floating: подтверждать стили и «поверх всех»
                        apply_widget_frame(hwnd, false);
                        SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                    // pinned: НЕ трогаем стили (не ломаем WS_CHILD) и НЕ опускаем
                    // Z-order вниз (HWND_BOTTOM уводил бы окно под обои).
                    // Прилипанное окно остаётся там, где его поставил pin_to_desktop.
                }
            }
        }
        match event {
            Event::UserEvent(cmd) => {
                let name = match &cmd {
                    Cmd::ShowWidget => "ShowWidget",
                    Cmd::ShowMain => "ShowMain",
                    Cmd::HideWidget => "HideWidget",
                    Cmd::HideMain => "HideMain",
                    Cmd::MinMain => "MinMain",
                    Cmd::MaxMain => "MaxMain",
                    Cmd::PinWidget => "PinWidget",
                    Cmd::UnpinWidget => "UnpinWidget",
                    Cmd::Exit => "Exit",
                };
                wlog("widget", &format!("Cmd::{}", name));
                match cmd {
                    Cmd::ShowMain => {
                        if !raise_main_window() {
                            // главного окна нет — запускаем главный процесс один раз
                            let alive = main_child
                                .as_mut()
                                .map(|c| c.try_wait().map(|s| s.is_none()).unwrap_or(false))
                                .unwrap_or(false);
                            if !alive {
                                main_child = Command::new(current_exe()).spawn().ok();
                            }
                        }
                    }
                    // закреплено: прилипание к рабочему столу.
                    // Z-order управляем ТОЛЬКО через Win32 (pin_to_desktop),
                    // tao-овский set_always_on_top НЕ вызываем — он перезаписывает
                    // стили/Z-order и ломает прилипание.
                    Cmd::PinWidget => {
                        #[cfg(windows)]
                        {
                            save_widget_pos(window.hwnd());
                            pin_to_desktop(window.hwnd());
                            write_pinned(true);
                        }
                        pinned = true;
                        wlog("widget", "PinWidget: pinned=true");
                    }
                    // не закреплено: виджет снова поверх всех окон
                    Cmd::UnpinWidget => {
                        #[cfg(windows)]
                        {
                            save_widget_pos(window.hwnd());
                            unpin_from_desktop(window.hwnd());
                            write_pinned(false);
                        }
                        pinned = false;
                        wlog("widget", "UnpinWidget: pinned=false");
                    }
                    Cmd::Exit => {
                        #[cfg(windows)]
                        save_widget_pos(window.hwnd());
                        *control_flow = ControlFlow::Exit;
                    }
                    // скрытие = ShowWindow(SW_HIDE) через tao, процесс живёт;
                    // повторный показ — пунктом «Виджет» в трее
                    Cmd::HideWidget => {
                        #[cfg(windows)]
                        save_widget_pos(window.hwnd());
                        window.set_visible(false);
                        wlog("widget", "HideWidget: окно скрыто (SW_HIDE), процесс жив");
                    }
                    _ => {}
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // крестик виджета НЕ завершает процесс: окно скрывается,
                // повторный показ — пунктом «Виджет» в трее
                wlog("widget", "CloseRequested: скрываю окно вместо выхода");
                #[cfg(windows)]
                save_widget_pos(window.hwnd());
                window.set_visible(false);
            }
            Event::WindowEvent {
                event: WindowEvent::Focused(f),
                ..
            } => {
                wlog("widget", &format!("Focused={}", f));
            }
            Event::WindowEvent {
                event: WindowEvent::Moved(_),
                ..
            } => {
                // Дебаунс записи позиции: не чаще раза в 300 мс во время перетаскивания.
                #[cfg(windows)]
                if last_pos_save.elapsed() > Duration::from_millis(300) {
                    last_pos_save = Instant::now();
                    save_widget_pos(window.hwnd());
                }
                // Moved приходит часто при перетаскивании — логируем не чаще раза в секунду
                if last_moved_log.elapsed() > Duration::from_secs(1) {
                    last_moved_log = Instant::now();
                    wlog("widget", "Moved");
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                wlog("widget", "Resized");
            }
            _ => {}
        }
    });
}

// ------------------------------------------------------------------ главное окно

/// Скрипт, внедряемый во все страницы WebView: версия сборки (CARGO_PKG_VERSION).
/// UI берёт из неё номер версии для заголовков вместо хардкода в разметке.
fn version_init_script() -> String {
    format!("window.__WL_VERSION__ = '{}';", env!("CARGO_PKG_VERSION"))
}

fn run_main(start_hidden: bool) {
    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    start_cmd_server("main", 47654, proxy.clone());

    // трей: Открыть WattLedger / Виджет / Выход
    let menu = Menu::new();
    let mi_open = MenuItem::new("Открыть WattLedger", true, None);
    let mi_widget = MenuItem::new("Виджет", true, None);
    let mi_exit = MenuItem::new("Выход", true, None);
    let sep = PredefinedMenuItem::separator();
    menu
        .append_items(&[&mi_open, &mi_widget, &sep, &mi_exit])
        .expect("меню трея");
    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("WattLedger")
        .with_icon(tray_icon_img())
        .build()
        .expect("не удалось создать иконку в трее");

    let window = WindowBuilder::new()
        .with_title(TITLE_MAIN)
        .with_inner_size(LogicalSize::new(1180.0, 760.0))
        .with_decorations(false)
        .with_window_icon(Some(icon()))
        // --boot (автозапуск при старте Windows из Run-ключа): главное окно
        // сразу свёрнуто в трей и не мелькает на экране; открыть — пунктом
        // «Открыть WattLedger» в меню трея.
        .with_visible(!start_hidden)
        .build(&event_loop)
        .expect("не удалось создать окно WattLedger");

    let proxy2 = proxy.clone();
    // См. комментарий в режиме виджета: user data folder WebView2 держим
    // в %LOCALAPPDATA%, а не рядом с exe в Program Files.
    let mut web_context = wry::WebContext::new(Some(webview_data_dir()));
    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_initialization_script(version_init_script())
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            let body = req.body();
            log_ipc("main", &body);
            if body.contains("show_widget") {
                let _ = proxy2.send_event(Cmd::ShowWidget);
            } else if body.contains("hide-main") {
                let _ = proxy2.send_event(Cmd::HideMain);
            } else if body.contains("min-main") {
                let _ = proxy2.send_event(Cmd::MinMain);
            } else if body.contains("max-main") {
                let _ = proxy2.send_event(Cmd::MaxMain);
            }
        })
        .build(&window)
        .expect("не удалось создать WebView2 (без URL)");
    webview
        .load_url(&ui_url(None))
        .expect("не удалось загрузить index.html");

    // Диагностика: реальное состояние видимости главного окна сразу после
    // создания (проверяет, что --boot действительно стартовал скрытым в трее).
    #[cfg(windows)]
    {
        let hwnd = window.hwnd();
        wlog(
            "main",
            &format!(
                "окно главного процесса: hwnd={} IsWindowVisible={} (start_hidden={})",
                hwnd,
                unsafe { IsWindowVisible(hwnd) },
                start_hidden
            ),
        );
    }

    let mut widget_child: Option<Child> = None;

    // виджет появляется автоматически при запуске программы,
    // если его окно ещё не открыто (один виджет на сессию)
    #[cfg(windows)]
    {
        let h = widget_hwnd();
        wlog(
            "main",
            &format!("старт главного процесса: pid={} widget_hwnd={}", std::process::id(), h),
        );
        if h == 0 {
            wlog("main", "автозапуск виджета при старте");
            widget_child = Command::new(current_exe()).args(["--widget"]).spawn().ok();
        }
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Poll;
        // события меню трея
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == mi_open.id() {
                let _ = proxy.send_event(Cmd::ShowMain);
            } else if ev.id == mi_widget.id() {
                let _ = proxy.send_event(Cmd::ShowWidget);
            } else if ev.id == mi_exit.id() {
                let _ = proxy.send_event(Cmd::Exit);
            }
        }
        match event {
            Event::UserEvent(Cmd::ShowWidget) => {
                // один виджет: если окно есть — показываем/поднимаем его через
                // Win32 (НЕ скрываем!); новый процесс запускаем только если
                // окна вообще нет
                #[cfg(windows)]
                let exists = widget_hwnd() != 0;
                #[cfg(not(windows))]
                let exists = false;
                wlog(
                    "main",
                    &format!("Cmd::ShowWidget: окно виджета существует={}", exists),
                );
                if exists {
                    #[cfg(windows)]
                    show_widget();
                } else {
                    let alive = widget_child
                        .as_mut()
                        .map(|c| c.try_wait().map(|s| s.is_none()).unwrap_or(false))
                        .unwrap_or(false);
                    if !alive {
                        wlog("main", "запускаю процесс --widget");
                        widget_child =
                            Command::new(current_exe()).args(["--widget"]).spawn().ok();
                    } else {
                        wlog("main", "процесс --widget уже жив, окно ещё создаётся");
                    }
                }
            }
            Event::UserEvent(Cmd::ShowMain) => {
                window.set_visible(true);
                window.set_focus();
            }
            Event::UserEvent(Cmd::HideMain) => window.set_visible(false),
            // сворачивание = уход в трей: окно скрывается, значок пропадает
            // с панели задач, программа продолжает работать в фоне
            Event::UserEvent(Cmd::MinMain) => window.set_visible(false),
            Event::UserEvent(Cmd::MaxMain) => {
                let m = window.is_maximized();
                window.set_maximized(!m);
            }
            Event::UserEvent(Cmd::Exit) => {
                // Выход из трея/UI закрывает ВСЁ: виджет — отдельный процесс,
                // сначала уведомляем его командой m=exit (он сохранит позицию
                // и завершится сам), даём небольшую передышку, затем добиваем
                // дочерний процесс, если он ещё жив.
                wlog("main", "Cmd::Exit: закрываю приложение и виджет");
                notify_widget_exit();
                if let Some(mut c) = widget_child.take() {
                    let deadline = Instant::now() + Duration::from_millis(800);
                    while Instant::now() < deadline {
                        match c.try_wait() {
                            Ok(Some(_)) => break, // виджет уже завершился штатно
                            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                            Err(_) => break,
                        }
                    }
                    let _ = c.kill();
                    let _ = c.wait();
                    wlog("main", "дочерний процесс виджета остановлен");
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // крестик главного окна сворачивает программу в трей (фон),
                // а не завершает её; выход — только пунктом меню «Выход»
                window.set_visible(false);
            }
            _ => {}
        }
    });
}

fn main() {
    // Тихие падения без следа: panic-хук пишет причину в лог, иначе процесс
    // исчезал без единой записи (без WER-события и безstderr-перехвата).
    std::panic::set_hook(Box::new(|info| {
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "?".into());
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "без сообщения".into());
        wlog("panic", &format!("PANIC в {}: {}", loc, payload));
    }));
    let args: Vec<String> = env::args().collect();
    let is_widget = args.iter().any(|a| a == "--widget");
    // --boot: запуск при старте Windows (Run-ключ) — главное окно стартует
    // скрытым в трее; виджет восстанавливается закреплённым в своей позиции.
    let start_hidden = args.iter().any(|a| a == "--boot");
    wlog(
        if is_widget { "widget" } else { "main" },
        &format!("main() вход: pid={} args={:?}", std::process::id(), args),
    );
    ensure_service();
    if is_widget {
        wlog("widget", "дошёл до run_widget()");
        run_widget();
        wlog("widget", "run_widget() завершился (event loop вышел)");
    } else {
        wlog("main", "дошёл до run_main()");
        run_main(start_hidden);
        wlog("main", "run_main() завершился");
    }
}
