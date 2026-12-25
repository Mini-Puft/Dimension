//! The window of the start screen: only the picture, clear where the picture is clear.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WAIT_TIMEOUT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW, HBITMAP, HDC,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetKeyState, ReleaseCapture, SetCapture, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, HTCAPTION, HWND_TOP, HWND_TOPMOST, IDC_ARROW,
    IDC_HAND, LoadCursorW, LoadIconW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, RegisterClassW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SendMessageW,
    SetCursor, SetForegroundWindow, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WM_CLOSE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCLBUTTONDOWN, WM_RBUTTONDOWN,
    WM_SETCURSOR, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::{ANSWER, CARD, Card, DONE, INSTALLER, Manner, PAGE, PROGRESS, Page, Part, SIZE as WHOLE, Splash, View};

/// Between two looks at what there is to show.
const STEP: Duration = Duration::from_millis(15);
/// It is seen at least this long, or it would only flash.
const SEEN: Duration = Duration::from_millis(1200);
const FADE: Duration = Duration::from_millis(180);
/// When it has heard nothing new for this long, something is wrong with the program, and it goes.
const PATIENCE: Duration = Duration::from_secs(20);

/// What came in for the window.
#[derive(Debug, Clone, Copy)]
enum News {
    Move(i32, i32),
    Down(i32, i32),
    Up(i32, i32),
    Key(u16),
    Close,
    Done,
    Progress(usize),
    Page(usize, isize),
}

thread_local! {
    static NEWS: RefCell<Vec<News>> = const { RefCell::new(Vec::new()) };
    static ANSWERED: Cell<isize> = const { Cell::new(0) };
    /// The pointer is over something to press.
    static HAND: Cell<bool> = const { Cell::new(false) };
}

/// Without this Windows would show the picture enlarged and blurred. It speaks for the whole program, which says the same
/// of itself when its own window opens.
pub fn know_the_screen() {
    // SAFETY: takes a constant. It fails when the program has said so before, which is as good.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// A cloaked window does everything a window does, but it is not on the screen.
pub fn cloak(window: isize, on: bool) {
    let on = i32::from(on);
    // SAFETY: the value is a local of the size given. A window that is gone by now is no fault.
    unsafe { DwmSetWindowAttribute(std::ptr::with_exposed_provenance_mut(window as usize), DWMWA_CLOAK as u32, (&raw const on).cast(), size_of::<i32>() as u32) };
}

/// A window that was cloaked can have lost its place in front. Windows itself refuses this when the person has gone on to
/// work in another program.
pub fn to_front(window: isize) {
    // SAFETY: takes any number for a window.
    unsafe { SetForegroundWindow(std::ptr::with_exposed_provenance_mut(window as usize)) };
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (x, y) = (i32::from(l as i16), i32::from((l >> 16) as i16));
    let news = match message {
        WM_MOUSEMOVE => News::Move(x, y),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => News::Down(x, y),
        WM_LBUTTONUP => News::Up(x, y),
        WM_KEYDOWN => News::Key(w as u16),
        WM_CLOSE => News::Close,
        DONE => News::Done,
        PROGRESS => News::Progress(w),
        PAGE => News::Page(w, l),
        ANSWER => return ANSWERED.take(),
        WM_SETCURSOR if HAND.get() => {
            // SAFETY: loads a cursor every Windows has.
            unsafe { SetCursor(LoadCursorW(null_mut(), IDC_HAND)) };
            return 1;
        }
        // SAFETY: hands on what Windows handed to this function.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    };
    NEWS.with_borrow_mut(|all| all.push(news));
    0
}

/// The middle of the free part of the screen the pointer is on, how large that part is, and the pixels for each point.
fn screen() -> ([i32; 2], [i32; 2], f32) {
    let mut at = POINT { x: 0, y: 0 };
    let empty = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, rcMonitor: empty, rcWork: empty, dwFlags: 0 };
    let (mut across, mut down) = (96, 96);
    // SAFETY: each call writes to the local it is given, which has the type and the size the call asks for.
    unsafe {
        GetCursorPos(&mut at);
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut about);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
    }
    let free = about.rcWork;
    ([(free.left + free.right) / 2, (free.top + free.bottom) / 2], [free.right - free.left, free.bottom - free.top], across.max(96) as f32 / 96.0)
}

/// A bitmap Windows can show, with the memory its pixels lie in.
struct Sheet {
    context: HDC,
    bitmap: HBITMAP,
    pixels: *mut u8,
    size: [i32; 2],
}

impl Sheet {
    fn new(size: [i32; 2]) -> Option<Sheet> {
        // Counted from the top, four bytes for each pixel.
        let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size[0], biHeight: -size[1], biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..Default::default() };
        let about = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let mut pixels = null_mut();
        // SAFETY: `about` describes the bitmap and outlives the call; the handles are given back in `drop`.
        unsafe {
            let context = CreateCompatibleDC(null_mut());
            let bitmap = CreateDIBSection(context, &about, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() || pixels.is_null() {
                DeleteDC(context);
                return None;
            }
            SelectObject(context, bitmap);
            Some(Sheet { context, bitmap, pixels: pixels.cast(), size })
        }
    }

    /// Windows wants blue first; the picture has red first.
    fn copy(&mut self, picture: &Pixmap) {
        // SAFETY: the bitmap was made with four bytes for each pixel of this size, and lives as long as `self`.
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.pixels, self.size[0] as usize * self.size[1] as usize * 4) };
        for (to, from) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(picture.data().as_chunks::<4>().0) {
            *to = [from[2], from[1], from[0], from[3]];
        }
    }

    fn put(&self, window: HWND, at: Option<[i32; 2]>, solid: f32) {
        // (without a place it stays where it is, as it may have been moved)
        let at = at.map(|[x, y]| POINT { x, y });
        let place = at.as_ref().map_or(null(), std::ptr::from_ref);
        let (size, from) = (SIZE { cx: self.size[0], cy: self.size[1] }, POINT { x: 0, y: 0 });
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (solid.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        // SAFETY: all pointers are to locals that outlive the call; the context holds the bitmap.
        unsafe { UpdateLayeredWindow(window, null_mut(), place, &size, self.context, &from, 0, &blend, ULW_ALPHA) };
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: made in `new`, given back once.
        unsafe {
            DeleteDC(self.context);
            DeleteObject(self.bitmap);
        }
    }
}

/// The installer: a program that is still at work, or not.
struct Owner {
    number: u32,
    handle: HANDLE,
}

impl Owner {
    fn new(number: u32) -> Owner {
        // SAFETY: takes any number; the handle is given back in `drop`.
        Owner { number, handle: unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, number) } }
    }

    fn at_work(&self) -> bool {
        // SAFETY: the handle is held by `self`, and this does not wait.
        !self.handle.is_null() && unsafe { WaitForSingleObject(self.handle, 0) } == WAIT_TIMEOUT
    }

    /// A question of the installer that stands in front of everything else: the start screen must not cover it.
    fn question(&self) -> Option<HWND> {
        let mut asks = 0;
        // SAFETY: takes any number for a window, and writes to the local it is given.
        let front = unsafe {
            let front = GetForegroundWindow();
            GetWindowThreadProcessId(front, &mut asks);
            front
        };
        (asks == self.number).then_some(front)
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: opened in `new`, given back once.
        unsafe { CloseHandle(self.handle) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// A window that asks takes the keyboard and has its place in the taskbar; one that only shows something has neither.
fn create(class: &str, asks: bool) -> HWND {
    let (name, title) = (wide(class), wide("Dimension"));
    // SAFETY: the names end in 0 and outlive the calls; `answer` has the form Windows asks for. That the class exists
    // already is no fault. The icon is the first one of the program, when it has one.
    unsafe {
        let program = GetModuleHandleW(null());
        let icon = LoadIconW(program, std::ptr::without_provenance(1));
        let kind = WNDCLASSW { lpfnWndProc: Some(answer), hInstance: program, lpszClassName: name.as_ptr(), hCursor: LoadCursorW(null_mut(), IDC_ARROW), hIcon: icon, ..Default::default() };
        RegisterClassW(&kind);
        let how = if asks { WS_EX_LAYERED | WS_EX_APPWINDOW } else { WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST };
        CreateWindowExW(how, name.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), program, null())
    }
}

/// Lets Windows deliver what there is for this thread, then waits for more or for the next step.
fn listen() {
    let mut message = MSG::default();
    // SAFETY: `message` is a local of the type the calls write.
    unsafe {
        while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&message);
        }
        MsgWaitForMultipleObjects(0, null(), 0, STEP.as_millis() as u32, QS_ALLINPUT);
    }
}

/// The start screen at work.
struct Screen<'a> {
    window: HWND,
    scale: f32,
    view: View,
    answer: Option<&'a PathBuf>,
    /// What the button went down on.
    held: Option<Part>,
    /// Whether standards and project files were kept.
    kept: (bool, bool),
    /// It goes as soon as it can.
    done: bool,
    /// It goes now.
    now: bool,
    opening: bool,
}

impl Screen<'_> {
    fn hear(&mut self, news: News, splash: &Splash) {
        let at = |x: i32, y: i32| self.view.page.at(x as f32 / self.scale, y as f32 / self.scale);
        match news {
            News::Move(x, y) => {
                self.view.hot = at(x, y).filter(|part| self.held.is_none_or(|held| held == *part));
                HAND.set(self.view.hot.is_some());
            }
            News::Down(..) if self.opening => self.now = true,
            News::Down(x, y) => {
                self.held = at(x, y);
                self.view.hot = self.held;
                self.view.pressed = self.held.is_some();
                // SAFETY: the window is that of this thread. Where there is nothing to press, the card can be moved.
                unsafe {
                    if self.held.is_some() {
                        SetCapture(self.window);
                    } else {
                        ReleaseCapture();
                        SendMessageW(self.window, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
                    }
                }
            }
            News::Up(x, y) => {
                let (held, on) = (self.held.take(), at(x, y));
                self.view.pressed = false;
                // SAFETY: gives back what was taken when the button went down.
                unsafe { ReleaseCapture() };
                if let Some(part) = held.filter(|_| held == on) {
                    self.press(part);
                }
            }
            News::Key(key) => self.key(key),
            News::Close if self.opening => self.now = true,
            News::Close => match self.view.page {
                Page::Progress => {}
                Page::Removed { .. } => self.now = true,
                Page::NotConnected { .. } => self.press(Part::Yes),
                _ => self.press(Part::No),
            },
            News::Done => self.done = true,
            News::Progress(sent) => {
                let share = sent.min(1000) as f32 / 1000.0;
                let status = splash.heard().0;
                splash.say(share, if share >= 1.0 && status.starts_with("Installing") { "Opening Dimension" } else { &status });
            }
            News::Page(which, more) => {
                self.turn(match which {
                    1 => Page::Open,
                    3 => Page::Removed { standards: self.kept.0, projects: self.kept.1, link_stays: more & 1 != 0, files_stay: more & 2 != 0 },
                    4 => {
                        let (found, now) = (more as u32 & 0xff, more as u32 >> 8);
                        // The one that is connected is chosen to begin with.
                        Page::Connect { found, chosen: now.isolate_lowest_one(), now }
                    }
                    5 => Page::NotConnected { these: more as u32 },
                    _ => Page::Progress,
                });
                if let Some(told) = dimension_connect::told(more as u32).filter(|_| which == 6) {
                    splash.say(1.0, &told);
                }
                if matches!(self.view.page, Page::Connect { .. }) {
                    // SAFETY: the window is that of this thread.
                    unsafe { SetForegroundWindow(self.window) };
                }
            }
        }
    }

    fn turn(&mut self, page: Page) {
        self.view.page = page;
        self.view.hot = None;
        self.view.focus = None;
        self.held = None;
        HAND.set(false);
    }

    fn key(&mut self, key: u16) {
        let parts: Vec<Part> = self.view.page.parts().into_iter().map(|(part, ..)| part).collect();
        // SAFETY: asks only about a key.
        let back = key == VK_LEFT || (key == VK_TAB && unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0);
        match key {
            VK_TAB | VK_LEFT | VK_RIGHT if !parts.is_empty() => {
                let now = parts.iter().position(|part| Some(*part) == self.view.focus);
                let next = match (now, back) {
                    (None, _) => 0,
                    (Some(n), false) => (n + 1) % parts.len(),
                    (Some(n), true) => (n + parts.len() - 1) % parts.len(),
                };
                self.view.focus = Some(parts[next]);
            }
            VK_RETURN if parts.contains(&Part::Yes) => self.press(self.view.focus.unwrap_or(Part::Yes)),
            VK_SPACE => {
                if let Some(part) = self.view.focus {
                    self.press(part);
                }
            }
            VK_ESCAPE if parts.contains(&Part::No) => self.press(Part::No),
            VK_ESCAPE if parts.contains(&Part::Yes) => self.press(Part::Yes),
            _ => {}
        }
    }

    fn press(&mut self, part: Part) {
        match (part, &mut self.view.page) {
            (Part::Standards, Page::Remove { standards, .. }) => *standards = !*standards,
            (Part::Projects, Page::Remove { projects, .. }) => *projects = !*projects,
            (Part::Change, Page::Install { folder, .. }) => {
                let from = PathBuf::from(&*folder);
                let from = from.ancestors().find(|p| p.is_dir()).map(PathBuf::from).unwrap_or_default();
                // SAFETY: the window is that of this thread; it is out of use while the other one asks.
                unsafe { EnableWindow(self.window, 0) };
                let chosen = rfd::FileDialog::new().set_title("Where should Dimension be installed?").set_directory(from).pick_folder();
                unsafe {
                    EnableWindow(self.window, 1);
                    SetForegroundWindow(self.window);
                }
                if let Some(chosen) = chosen {
                    // The installer clears its folder of the version before, so it gets one of its own.
                    let own = chosen.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Dimension"));
                    *folder = if own { chosen } else { chosen.join("Dimension") }.to_string_lossy().into_owned();
                }
                self.view.hot = None;
            }
            (Part::Choice(bit), Page::Connect { chosen, .. }) => *chosen = bit,
            // Dimension is installed all the same.
            (Part::No, Page::Connect { .. }) => {
                ANSWERED.set(2);
                self.turn(Page::Progress);
            }
            (Part::No, _) => {
                ANSWERED.set(2);
                self.now = true;
            }
            (Part::Yes, Page::Removed { .. }) => self.now = true,
            (Part::Yes, Page::Open) => ANSWERED.set(1),
            (Part::Yes, page) => {
                if let (Page::Install { folder, .. }, Some(file)) = (&*page, self.answer)
                    && std::fs::write(file, format!("\u{feff}{folder}")).is_err()
                {
                    return; // the installer would not know where to
                }
                let mut answer = 1;
                if let Page::Remove { own, standards, projects } = page {
                    self.kept = (own.standards > 0 && *standards, own.projects > 0 && *projects);
                    answer += if *standards { 0 } else { 4 } + if *projects { 0 } else { 8 };
                }
                if let Page::Connect { chosen, .. } = page {
                    answer += (*chosen as isize) << 8;
                }
                ANSWERED.set(answer);
                self.turn(Page::Progress);
            }
            _ => {}
        }
    }
}

/// Shows the start screen until it is told to go.
pub fn show(splash: &Splash, version: &str, manner: &Manner) {
    let (middle, free, pixels) = screen();
    // On a small screen it is smaller rather than cut off.
    let scale = (0..2).map(|k| free[k] as f32 / WHOLE[k] as f32).fold(pixels, f32::min).max(0.25);
    let Some(card) = Card::new(version, scale) else { return };
    let (class, owner, first, answer) = match manner {
        Manner::Opening => ("DimensionSplash", None, Page::Progress, None),
        Manner::Installer { owner, first, answer } => (INSTALLER, Some(Owner::new(*owner)), first.clone(), answer.as_ref()),
    };
    let asks = first != Page::Progress;
    let view = View::new(first, &splash.heard().0);
    let picture = card.paint(&view);
    let size = [picture.width() as i32, picture.height() as i32];
    let Some(mut sheet) = Sheet::new(size) else { return };
    // The card stands in the middle of the screen, and the part reaches out to the right of it.
    let at = [middle[0] - ((CARD[0] + CARD[2]) / 2.0 * scale) as i32, middle[1] - ((CARD[1] + CARD[3]) / 2.0 * scale) as i32];
    let at = [at[0].min(middle[0] + free[0] / 2 - size[0]).max(middle[0] - free[0] / 2), at[1]];
    let window = create(class, asks);
    if window.is_null() {
        return;
    }
    sheet.copy(&picture);
    sheet.put(window, Some(at), 0.0);
    // SAFETY: the window was made above by this thread. Only one that asks takes the keyboard.
    unsafe {
        let (above, quiet) = if asks { (HWND_TOP, 0) } else { (HWND_TOPMOST, SWP_NOACTIVATE) };
        SetWindowPos(window, above, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | quiet);
        if asks {
            SetForegroundWindow(window);
        }
    }

    let start = Instant::now();
    let mut screen = Screen { window, scale, view, answer, held: None, kept: (false, false), done: false, now: false, opening: owner.is_none() };
    let mut drawn = screen.view.clone();
    let mut last = (start, splash.heard());
    let mut leaving: Option<Instant> = None;
    let mut before = start;
    loop {
        listen();
        for news in NEWS.take() {
            screen.hear(news, splash);
        }
        let now = Instant::now();
        let heard = splash.heard();
        if last.1 != heard {
            last = (now, heard.clone());
        }
        let (status, share, closed) = heard;
        screen.done |= closed;
        let alone = owner.as_ref().map_or(now - last.0 > PATIENCE, |owner| !owner.at_work());
        // It goes with a full bar: the program is there.
        if screen.now || alone || (screen.done && screen.view.share >= 0.99 && now - start >= SEEN) {
            leaving.get_or_insert(now);
        }
        // The bar runs after the progress, so it moves evenly however unevenly the news comes.
        let (goal, shown) = (if screen.done { 1.0 } else { share }, screen.view.share);
        let passed = (now - before).as_secs_f32();
        before = now;
        screen.view.share = if (goal - shown).abs() < 0.002 { goal } else { shown + (goal - shown) * (1.0 - (-passed / 0.12).exp()) };
        screen.view.status = status;
        let changed = screen.view != drawn;
        if changed {
            drawn = screen.view.clone();
            sheet.copy(&card.paint(&drawn));
        }
        if let Some(front) = owner.as_ref().filter(|_| !asks).and_then(Owner::question) {
            // SAFETY: moves the window of this thread behind the other one.
            unsafe { SetWindowPos(window, front, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
        let coming = ((now - start).as_secs_f32() / FADE.as_secs_f32()).min(1.0);
        let going = leaving.map_or(0.0, |since| (now - since).as_secs_f32() / FADE.as_secs_f32());
        if going >= 1.0 && ANSWERED.get() == 0 {
            break;
        }
        // An answer nobody has asked for yet keeps the window, unseen, for as long as the installer is there to ask.
        if alone && going >= 1.0 {
            break;
        }
        if changed || leaving.is_some() || now - start < 2 * FADE {
            sheet.put(window, None, coming * (1.0 - going));
        }
    }
    // SAFETY: made above by this thread, destroyed once.
    unsafe { DestroyWindow(window) };
}
