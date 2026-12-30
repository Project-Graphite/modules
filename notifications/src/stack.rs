use crate::attention::{Attention, quiet};
use crate::picture::{Look, Painter, Part, Picture, WRITING};
use crate::settings::{Place, Settings, Watched};
use crate::{App, Card, Colours, Event, Tone, queue, screens};
use std::mem::take;
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, CreateFontW, DC_BRUSH,
    DEFAULT_CHARSET, DEFAULT_QUALITY, DeleteObject, GetStockObject, HDC, HFONT, HMONITOR,
    InvalidateRect, MONITOR_DEFAULTTONEAREST, MonitorFromWindow, OUT_DEFAULT_PRECIS, SetBkColor,
    SetDCBrushColor, SetTextColor,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::QueryPerformanceCounter;
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::Controls::EM_SETLIMITTEXT;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

const MOST: usize = 4;
const LASTING: usize = 3;
const GAP: f32 = 8.0;
const SLIDE: f32 = 16.0;
const FADE: f32 = 0.16;
const URGENT: u64 = 10;
const READING: u64 = 6;
const LETTERS_A_SECOND: usize = 20;
const LONGEST_REPLY: usize = 2000;
const IDLE: u32 = 100;
const HOVER: Duration = Duration::from_secs(2);
const RESTING: Duration = Duration::from_secs(5);
const STILL: Duration = Duration::from_millis(600);
const HELD: Duration = Duration::from_millis(500);

const CLASS: PCWSTR = w!("GraphiteNotification");
const SINCE: PCWSTR = w!("GraphiteSince");
const TALL: PCWSTR = w!("GraphiteTall");
const LIFT: PCWSTR = w!("GraphiteLift");
const SCREEN: PCWSTR = w!("GraphiteScreen");
const LASTS: PCWSTR = w!("GraphiteLasts");

impl Card {
    pub(crate) fn acts(&self) -> bool {
        self.opens || self.lasts || !self.buttons.is_empty()
    }

    fn stays(&self, chosen: u64) -> Option<Duration> {
        let letters = self.title.chars().count() + self.text.chars().count();
        let least = if self.urgent {
            URGENT
        } else if self.acts() {
            READING + (letters / LETTERS_A_SECOND) as u64
        } else {
            0
        };
        (!self.lasts).then(|| Duration::from_secs(chosen.max(least)))
    }

    fn spoken(&self, app: &str) -> HSTRING {
        [app, self.title.trim(), self.text.trim()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(". ")
            .into()
    }
}

struct Free {
    any: usize,
    lasting: usize,
    quiet: bool,
}

fn next(said: &mut Vec<Card>, mut free: Free, here: impl Fn(&Card) -> bool) -> Vec<Card> {
    if free.quiet {
        said.retain(|card| card.tone != Tone::Done);
    }
    let mut taken = Vec::new();
    said.retain(|card| {
        let has_place = card.urgent || !free.quiet && here(card);
        let fits = !free.quiet && free.any > 0 && (!card.lasts || free.lasting > 0);
        if !has_place && fits {
            free.any -= 1;
            free.lasting -= usize::from(card.lasts);
        }
        let now = has_place || fits;
        if now {
            taken.push(card.clone());
        }
        !now
    });
    taken
}

#[derive(Clone, Debug, PartialEq)]
struct Neighbour {
    window: HWND,
    since: isize,
    tall: isize,
    lift: isize,
    screen: isize,
    lasts: bool,
}

fn neighbours() -> Vec<Neighbour> {
    let mut last = None;
    std::iter::from_fn(|| {
        last = unsafe { FindWindowExW(None, last, CLASS, None) }.ok();
        last
    })
    .take(MOST * 8)
    .filter_map(|window| {
        let kept = |name| unsafe { GetPropW(window, name) }.0 as isize;
        Some(Neighbour {
            window,
            since: Some(kept(SINCE)).filter(|since| *since != 0)?,
            tall: kept(TALL),
            lift: kept(LIFT),
            screen: kept(SCREEN),
            lasts: kept(LASTS) != 0,
        })
    })
    .collect()
}

fn lift(all: &[Neighbour], screen: isize, since: isize, gap: isize, frozen: bool) -> isize {
    let nearer = all
        .iter()
        .filter(|one| one.screen == screen && one.since < since);
    if frozen {
        nearer
            .map(|one| one.lift + one.tall + gap)
            .max()
            .unwrap_or(0)
    } else {
        nearer.map(|one| one.tall + gap).sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    work: RECT,
    place: Place,
    across: i32,
    down: i32,
}

impl Spot {
    fn of(settings: &Settings, work: RECT, scale: f32) -> Self {
        Self {
            work,
            place: settings.place,
            across: (settings.across * scale).round() as i32,
            down: (settings.down * scale).round() as i32,
        }
    }

    fn at(self, size: SIZE, lift: i32) -> POINT {
        let RECT {
            left,
            top,
            right,
            bottom,
        } = self.work;
        let (across, down) = (self.across, self.down);
        POINT {
            x: match self.place {
                Place::TopStart | Place::BottomStart => left + across,
                Place::Top | Place::Bottom => (left + right - size.cx) / 2 + across,
                Place::TopEnd | Place::BottomEnd => right - across - size.cx,
            }
            .min(right - size.cx)
            .max(left),
            y: if self.place.above() {
                top + down + lift
            } else {
                bottom - down - size.cy - lift
            }
            .min(bottom - size.cy)
            .max(top),
        }
    }

    fn slid(self, by: f32) -> (i32, i32) {
        let by = by.round() as i32;
        match self.place {
            Place::TopStart | Place::BottomStart => (-by, 0),
            Place::TopEnd | Place::BottomEnd => (by, 0),
            Place::Top => (0, -by),
            Place::Bottom => (0, by),
        }
    }
}

fn left_at(work: RECT, at: POINT, size: SIZE) -> (Place, i32, i32) {
    let middle = at.x + size.cx / 2;
    let place = Place::nearest(
        at.y + size.cy / 2 < (work.top + work.bottom) / 2,
        (middle - work.left) as f32 / (work.right - work.left) as f32,
    );
    (
        place,
        match place {
            Place::TopStart | Place::BottomStart => (at.x - work.left).max(0),
            Place::Top | Place::Bottom => at.x - (work.left + work.right - size.cx) / 2,
            Place::TopEnd | Place::BottomEnd => (work.right - at.x - size.cx).max(0),
        },
        if place.above() {
            at.y - work.top
        } else {
            work.bottom - at.y - size.cy
        }
        .max(0),
    )
}

struct Reply {
    button: usize,
    edit: HWND,
    font: HFONT,
    back: HWND,
    focused: bool,
}

impl Reply {
    fn open(button: usize, card: HWND, scale: f32) -> Result<Self> {
        unsafe {
            let back = GetForegroundWindow();
            let edit = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("EDIT"),
                None,
                WS_POPUP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                0,
                0,
                Some(card),
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?;
            let font = CreateFontW(
                -(WRITING * scale).round() as i32,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                DEFAULT_QUALITY,
                0,
                w!("Segoe UI"),
            );
            SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), None);
            SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(LONGEST_REPLY)), None);
            Ok(Self {
                button,
                edit,
                font,
                back,
                focused: false,
            })
        }
    }

    fn focus(&self) {
        unsafe {
            let _ = ShowWindow(self.edit, SW_SHOW);
            let _ = SetForegroundWindow(self.edit);
            let _ = SetFocus(Some(self.edit));
        }
    }

    fn text(&self) -> String {
        let mut text = [0; LONGEST_REPLY + 1];
        let long = unsafe { GetWindowTextW(self.edit, &mut text) };
        String::from_utf16_lossy(&text[..long as usize])
            .trim()
            .to_owned()
    }

    fn sit(&self, at: POINT, field: RECT, scale: f32) {
        let (aside, line) = ((10.0 * scale) as i32, (20.0 * scale) as i32);
        let _ = unsafe {
            SetWindowPos(
                self.edit,
                None,
                at.x + field.left + aside,
                at.y + (field.top + field.bottom - line) / 2,
                field.right - field.left - aside * 2,
                line,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        unsafe {
            if GetForegroundWindow() == self.edit {
                let _ = SetForegroundWindow(self.back);
            }
            let _ = DestroyWindow(self.edit);
            let _ = DeleteObject(self.font.into());
        }
    }
}

struct Shown {
    reply: Option<Reply>,
    window: HWND,
    card: Card,
    picture: Picture,
    monitor: HMONITOR,
    scale: f32,
    since: isize,
    until: Option<Instant>,
    leaving: bool,
    seen: f32,
    goal: Option<f32>,
    lift: f32,
    at: POINT,
    still: Instant,
    grab: Option<(POINT, Option<Part>)>,
    dragged: bool,
    pointed: Option<Part>,
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.reply = None;
        for name in [SINCE, TALL, LIFT, SCREEN, LASTS] {
            let _ = unsafe { RemovePropW(self.window, name) };
        }
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

impl Shown {
    fn keep(&self, name: PCWSTR, value: isize) {
        let _ = unsafe { SetPropW(self.window, name, Some(HANDLE(value as *mut _))) };
    }

    fn leave(&mut self) {
        if !take(&mut self.leaving) {
            let _ = unsafe { RemovePropW(self.window, SINCE) };
            self.reply = None;
        }
        self.leaving = true;
    }

    fn present(&mut self, spot: Spot) {
        let seen = 1.0 - (1.0 - self.seen).powi(3);
        if !self.dragged {
            let (aside, down) = spot.slid((1.0 - seen) * SLIDE * self.scale);
            self.at = spot.at(self.picture.size, self.lift.round() as i32);
            self.at.x += aside;
            self.at.y += down;
        }
        unsafe {
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&self.at),
                Some(&self.picture.size),
                Some(self.picture.canvas),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: (seen * 255.0) as u8,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                }),
                ULW_ALPHA,
            );
            let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
        }
        if let (Some(reply), Some(field)) = (&self.reply, self.picture.area(Part::Field)) {
            reply.sit(self.at, field, self.scale);
        }
    }
}

pub struct Stack<'a> {
    app: &'a App,
    painter: Painter,
    attention: Attention,
    watched: Watched,
    colours: Colours,
    cards: Vec<Shown>,
    before: Instant,
    pointer: (POINT, Instant),
}

pub fn run(app: &App) {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    match Stack::new(app) {
        Ok(mut stack) => while stack.turn() {},
        Err(error) => {
            *queue() = Default::default();
            failed(app, &error);
        }
    }
    unsafe { CoUninitialize() };
}

fn failed(app: &App, error: &windows::core::Error) {
    (app.heard)(Event::Failed {
        why: error.message(),
    });
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == WM_CTLCOLOREDIT {
            let canvas = HDC(wparam.0 as *mut _);
            let colour = |hex: u32| COLORREF(hex.swap_bytes() >> 8);
            let colours = Colours::chosen();
            SetTextColor(canvas, colour(colours.ink));
            SetBkColor(canvas, colour(colours.field));
            SetDCBrushColor(canvas, colour(colours.field));
            return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

impl<'a> Stack<'a> {
    pub fn new(app: &'a App) -> Result<Self> {
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
        }
        let mut watched = Watched::default();
        watched.look();
        Ok(Self {
            app,
            painter: Painter::new()?,
            attention: Attention::new(),
            watched,
            colours: Colours::chosen(),
            cards: Vec::new(),
            before: Instant::now(),
            pointer: (POINT::default(), Instant::now()),
        })
    }

    fn turn(&mut self) -> bool {
        if self.attention.nobody_looks() {
            let hidden = self
                .cards
                .drain(..)
                .filter(|shown| !shown.leaving)
                .map(|shown| shown.card.clone())
                .collect::<Vec<_>>();
            queue().said.splice(0..0, hidden);
            while self.attention.nobody_looks() {
                thread::sleep(HELD);
            }
        }
        let (said, gone) = {
            let mut queue = queue();
            if queue.said.is_empty() && self.cards.is_empty() {
                queue.gone.clear();
                queue.showing = false;
                return false;
            }
            let gone = take(&mut queue.gone);
            let said = if queue.said.is_empty() {
                Vec::new()
            } else {
                self.next(&mut queue.said, &gone)
            };
            (said, gone)
        };
        self.wear(Colours::chosen());
        self.advance(said, &gone);
        if self.cards.is_empty() {
            thread::sleep(HELD);
            return true;
        }
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if !self.typed(&message) {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                self.touched(message.hwnd, message.message, message.pt);
            }
        }
        unsafe {
            if self.step() {
                let _ = DwmFlush();
            } else {
                MsgWaitForMultipleObjects(None, false, IDLE, QS_ALLINPUT);
            }
        }
        true
    }

    fn next(&self, said: &mut Vec<Card>, gone: &[String]) -> Vec<Card> {
        let all = neighbours();
        let free = Free {
            any: MOST.saturating_sub(all.len()),
            lasting: LASTING.saturating_sub(all.iter().filter(|one| one.lasts).count()),
            quiet: quiet(self.watched.settings.games),
        };
        next(said, free, |card| {
            self.cards
                .iter()
                .any(|shown| !gone.contains(&card.tag) && shown.is(card))
        })
    }

    fn advance(&mut self, said: Vec<Card>, gone: &[String]) {
        let before = self.watched.settings.screen.clone();
        let changed = self.watched.look();
        let screen = &self.watched.settings.screen;
        let moves = changed && (!screen.is_empty() || *screen != before);
        for shown in &mut self.cards {
            if !shown.card.tag.is_empty() && gone.contains(&shown.card.tag) {
                shown.leave();
            }
            if moves && !shown.leaving {
                shown.monitor = screens::chosen(screen);
                shown.keep(SCREEN, shown.monitor.0 as isize);
            }
        }
        for card in said {
            if let Err(error) = self.add(card) {
                failed(self.app, &error);
            }
        }
    }

    fn add(&mut self, card: Card) -> Result<()> {
        let until = card
            .stays(self.watched.settings.seconds)
            .map(|stays| Instant::now() + stays);
        let spoken = card.spoken(&self.app.name);
        if let Some(index) = self.cards.iter().position(|shown| shown.is(&card)) {
            let shown = &mut self.cards[index];
            shown.until = until;
            if shown.card == card {
                return Ok(());
            }
            shown.still = Instant::now();
            shown.grab = None;
            shown.card = card;
            if let Some(reply) = &mut shown.reply {
                match shown.card.buttons.iter().position(|button| button.replies) {
                    Some(button) => reply.button = button,
                    None => shown.reply = None,
                }
            }
            shown.keep(LASTS, shown.card.lasts.into());
            let _ = unsafe { SetWindowTextW(shown.window, &spoken) };
            return self.repaint(index);
        }
        let monitor = screens::chosen(&self.watched.settings.screen);
        let scale = screens::room(monitor).map_or(1.0, |(_, scale)| scale) * screens::text_size();
        let picture = self.painter.paint(
            &self.app.name,
            &card,
            &Look {
                colours: self.colours,
                scale,
                pointed: None,
                replying: None,
            },
        )?;
        let mut since = 0;
        let window = unsafe {
            QueryPerformanceCounter(&mut since)?;
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                &spoken,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        };
        let shown = Shown {
            reply: None,
            window,
            card,
            picture,
            monitor,
            scale,
            since: since as isize,
            until,
            leaving: false,
            seen: 0.0,
            goal: None,
            lift: 0.0,
            at: POINT::default(),
            still: Instant::now(),
            grab: None,
            dragged: false,
            pointed: None,
        };
        shown.keep(TALL, shown.picture.size.cy as isize);
        shown.keep(SCREEN, monitor.0 as isize);
        shown.keep(LASTS, shown.card.lasts.into());
        shown.keep(SINCE, shown.since);
        unsafe { NotifyWinEvent(EVENT_SYSTEM_ALERT, window, OBJID_WINDOW.0, 0) };
        self.cards.push(shown);
        Ok(())
    }

    fn wear(&mut self, colours: Colours) {
        if self.colours == colours {
            return;
        }
        self.colours = colours;
        for index in 0..self.cards.len() {
            if let Err(error) = self.repaint(index) {
                failed(self.app, &error);
            }
            if let Some(reply) = &self.cards[index].reply {
                let _ = unsafe { InvalidateRect(Some(reply.edit), None, true) };
            }
        }
    }

    fn repaint(&mut self, index: usize) -> Result<()> {
        let shown = &mut self.cards[index];
        shown.picture = self.painter.paint(
            &self.app.name,
            &shown.card,
            &Look {
                colours: self.colours,
                scale: shown.scale,
                pointed: shown.pointed,
                replying: shown.reply.as_ref().map(|reply| reply.button),
            },
        )?;
        shown.keep(TALL, shown.picture.size.cy as isize);
        if let Some((work, scale)) = screens::room(shown.monitor) {
            shown.present(Spot::of(&self.watched.settings, work, scale));
        }
        Ok(())
    }

    fn pointed_at(&mut self, now: Instant) -> Option<(HWND, POINT)> {
        let mut at = POINT::default();
        unsafe { GetCursorPos(&mut at) }.ok()?;
        if at != self.pointer.0 {
            self.pointer = (at, now);
        }
        (now - self.pointer.1 < RESTING).then(|| (unsafe { WindowFromPoint(at) }, at))
    }

    fn step(&mut self) -> bool {
        let now = Instant::now();
        let passed = (now - std::mem::replace(&mut self.before, now)).as_secs_f32();
        let pointed = self.pointed_at(now);
        let all = neighbours();
        let frozen = pointed.is_some_and(|(window, _)| all.iter().any(|one| one.window == window));
        let (animated, size) = (animated(), screens::text_size());
        let mut moving = false;
        for index in 0..self.cards.len() {
            let shown = &mut self.cards[index];
            let Some((work, scale)) = screens::room(shown.monitor) else {
                shown.monitor = screens::chosen(&self.watched.settings.screen);
                shown.keep(SCREEN, shown.monitor.0 as isize);
                moving = true;
                continue;
            };
            let over = pointed.filter(|(window, _)| *window == shown.window);
            let part = over.and_then(|(_, at)| {
                shown.picture.part_at(POINT {
                    x: at.x - shown.at.x,
                    y: at.y - shown.at.y,
                })
            });
            if (shown.pointed, shown.scale) != (part, scale * size) {
                (shown.pointed, shown.scale) = (part, scale * size);
                if let Err(error) = self.repaint(index) {
                    failed(self.app, &error);
                }
            }
            let shown = &mut self.cards[index];
            shown.mind_reply(now);
            if over.is_some() || shown.grab.is_some() || shown.reply.is_some() {
                shown.until = shown.until.map(|until| until.max(now + HOVER));
            }
            if shown.until.is_some_and(|until| now >= until) {
                shown.leave();
            }
            let goal = match shown.goal {
                Some(goal) if frozen || shown.leaving => goal,
                _ => {
                    let gap = (GAP * scale).round() as isize;
                    lift(&all, shown.monitor.0 as isize, shown.since, gap, frozen) as f32
                }
            };
            if shown.goal.replace(goal) != Some(goal) {
                shown.keep(LIFT, goal as isize);
                if shown.seen == 0.0 {
                    shown.lift = goal;
                }
            }
            let seen = if shown.leaving { 0.0 } else { 1.0 };
            let (was, lifted) = (shown.seen, shown.lift);
            if animated {
                let more = passed.min(0.03) / FADE;
                shown.seen += (seen - shown.seen).clamp(-more, more);
                shown.lift += (goal - shown.lift) * (more * 3.0).min(1.0);
                if (goal - shown.lift).abs() < 0.5 {
                    shown.lift = goal;
                }
            } else {
                (shown.seen, shown.lift) = (seen, goal);
            }
            if shown.lift != lifted {
                shown.still = now;
            }
            let spot = Spot::of(&self.watched.settings, work, scale);
            let settled = spot.at(shown.picture.size, shown.lift.round() as i32);
            if (shown.seen, shown.lift) != (was, lifted)
                || !shown.leaving && !shown.dragged && shown.at != settled
            {
                shown.present(spot);
                moving = true;
            }
        }
        self.cards
            .retain(|shown| !shown.leaving || shown.seen > 0.0);
        moving
    }

    fn typed(&mut self, message: &MSG) -> bool {
        if message.message != WM_KEYDOWN {
            return false;
        }
        let Some(index) = self.cards.iter().position(|shown| {
            shown
                .reply
                .as_ref()
                .is_some_and(|reply| reply.edit == message.hwnd)
        }) else {
            return false;
        };
        let key = message.wParam.0 as u16;
        if key == VK_RETURN.0 {
            self.send(index);
        } else if key == VK_ESCAPE.0 {
            self.cards[index].reply = None;
            let _ = self.repaint(index);
        }
        key == VK_RETURN.0 || key == VK_ESCAPE.0
    }

    fn touched(&mut self, window: HWND, message: u32, pt: POINT) {
        let Some(index) = self
            .cards
            .iter()
            .position(|shown| shown.window == window && !shown.leaving)
        else {
            return;
        };
        let shown = &mut self.cards[index];
        let away = |from: POINT| POINT {
            x: pt.x - from.x,
            y: pt.y - from.y,
        };
        match message {
            WM_LBUTTONDOWN => {
                let part = shown.picture.part_at(away(shown.at));
                if part.is_none() || part == Some(Part::Close) || shown.still.elapsed() >= STILL {
                    shown.grab = Some((away(shown.at), part));
                    unsafe { SetCapture(shown.window) };
                }
            }
            WM_MOUSEMOVE => {
                if let Some(at) = shown.grab.map(|(grab, _)| away(grab))
                    && (shown.dragged
                        || (at.x - shown.at.x).abs().max((at.y - shown.at.y).abs()) as f32
                            > 4.0 * shown.scale)
                {
                    shown.dragged = true;
                    shown.at = at;
                    if let Some((work, scale)) = screens::room(shown.monitor) {
                        shown.present(Spot::of(&self.watched.settings, work, scale));
                    }
                }
            }
            WM_LBUTTONUP => {
                let _ = unsafe { ReleaseCapture() };
                let Some((_, part)) = shown.grab.take() else {
                    return;
                };
                if shown.dragged {
                    if let Err(error) = self.settle(index) {
                        (self.app.heard)(Event::Failed {
                            why: error.to_string(),
                        });
                    }
                } else if shown.picture.part_at(away(shown.at)) == part {
                    self.press(index, part);
                }
            }
            _ => {}
        }
    }

    fn press(&mut self, index: usize, part: Option<Part>) {
        let shown = &mut self.cards[index];
        let tag = shown.card.tag.clone();
        let event = match part {
            None if shown.card.opens => Event::Opened { tag },
            None if shown.card.lasts => return,
            None | Some(Part::Close) => Event::Closed { tag },
            Some(Part::Field) => {
                if let Some(reply) = &shown.reply {
                    reply.focus();
                }
                return;
            }
            Some(Part::Choice(choice)) => {
                let Some(reply) = &shown.reply else { return };
                Event::Pressed {
                    tag,
                    button: shown.card.buttons[reply.button].id.clone(),
                    reply: shown.card.choices[choice].clone(),
                }
            }
            Some(Part::Button(button)) if shown.card.buttons[button].replies => {
                if shown.reply.is_some() {
                    return self.send(index);
                }
                match Reply::open(button, shown.window, shown.scale) {
                    Ok(reply) => {
                        shown.reply = Some(reply);
                        let _ = self.repaint(index);
                        if let Some(reply) = &self.cards[index].reply {
                            reply.focus();
                        }
                    }
                    Err(error) => failed(self.app, &error),
                }
                return;
            }
            Some(Part::Button(button)) => Event::Pressed {
                tag,
                button: shown.card.buttons[button].id.clone(),
                reply: String::new(),
            },
        };
        shown.leave();
        (self.app.heard)(event);
    }

    fn send(&mut self, index: usize) {
        let shown = &mut self.cards[index];
        let Some(reply) = &shown.reply else { return };
        let said = reply.text();
        if said.is_empty() {
            return reply.focus();
        }
        let event = Event::Pressed {
            tag: shown.card.tag.clone(),
            button: shown.card.buttons[reply.button].id.clone(),
            reply: said,
        };
        shown.leave();
        (self.app.heard)(event);
    }

    fn settle(&mut self, index: usize) -> std::io::Result<()> {
        let nearest = neighbours()
            .iter()
            .map(|one| one.since)
            .min()
            .unwrap_or_default();
        let shown = &mut self.cards[index];
        shown.dragged = false;
        let monitor = unsafe { MonitorFromWindow(shown.window, MONITOR_DEFAULTTONEAREST) };
        let Some((work, scale)) = screens::room(monitor) else {
            return Ok(());
        };
        let (place, across, down) = left_at(work, shown.at, shown.picture.size);
        let screen = (monitor != shown.monitor)
            .then(|| screens::id(monitor))
            .flatten();
        if nearest != shown.since {
            shown.since = nearest - 1;
            shown.keep(SINCE, shown.since);
        }
        shown.monitor = monitor;
        shown.keep(SCREEN, monitor.0 as isize);
        shown.lift = 0.0;
        shown.goal = Some(0.0);
        shown.keep(LIFT, 0);
        for (other, shown) in self.cards.iter_mut().enumerate() {
            if other != index {
                shown.monitor = monitor;
                shown.goal = None;
                shown.keep(SCREEN, monitor.0 as isize);
            }
        }
        Settings::change(|settings| {
            settings.place = place;
            settings.across = across as f32 / scale;
            settings.down = down as f32 / scale;
            if let Some(screen) = screen {
                settings.screen = screen;
            }
        })?;
        self.watched.look();
        (self.app.heard)(Event::Moved);
        Ok(())
    }
}

impl Shown {
    fn is(&self, card: &Card) -> bool {
        !self.leaving
            && if card.tag.is_empty() {
                self.card == *card
            } else {
                self.card.tag == card.tag
            }
    }

    fn mind_reply(&mut self, now: Instant) {
        if let Some(reply) = &mut self.reply
            && !self.leaving
        {
            if unsafe { GetForegroundWindow() } == reply.edit {
                reply.focused = true;
            } else if reply.focused && reply.text().is_empty() {
                self.reply = None;
                self.scale = 0.0;
                self.until = self.until.map(|_| now + HOVER);
            }
        }
    }
}

fn animated() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    on.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;
    use std::sync::{Arc, Mutex, MutexGuard};
    use windows::Win32::Foundation::GENERIC_ALL;
    use windows::Win32::Graphics::Gdi::GetPixel;
    use windows::Win32::System::StationsAndDesktops::{
        CreateDesktopW, DESKTOP_CONTROL_FLAGS, SetThreadDesktop,
    };

    const WORK: RECT = RECT {
        left: 1920,
        top: 40,
        right: 3840,
        bottom: 1080,
    };
    const SMALL: SIZE = SIZE { cx: 300, cy: 60 };

    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn hidden_desktop() -> MutexGuard<'static, ()> {
        let turn = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(|broken| broken.into_inner());
        unsafe {
            let desktop = CreateDesktopW(
                w!("graphite-notifications-test"),
                None,
                None,
                DESKTOP_CONTROL_FLAGS(0),
                GENERIC_ALL.0,
                None,
            )
            .unwrap();
            SetThreadDesktop(desktop).unwrap();
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
        }
        Settings::default().save().unwrap();
        turn
    }

    fn app(name: &str) -> (App, Arc<Mutex<Vec<Event>>>) {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hears = heard.clone();
        let app = App {
            name: name.to_owned(),
            heard: Box::new(move |event| hears.lock().unwrap().push(event)),
        };
        (app, heard)
    }

    fn card(tag: &str, buttons: &[&str]) -> Card {
        Card {
            tag: tag.to_owned(),
            title: format!("Card {tag}"),
            lasts: true,
            buttons: buttons
                .iter()
                .map(|label| Button {
                    id: label.to_lowercase(),
                    label: (*label).to_owned(),
                    replies: *label == "Reply",
                })
                .collect(),
            choices: vec!["On my way".to_owned()],
            ..Card::default()
        }
    }

    fn rest(stacks: &mut [&mut Stack]) {
        let moving = |stacks: &mut [&mut Stack]| {
            stacks
                .iter_mut()
                .map(|stack| stack.step())
                .fold(false, std::ops::BitOr::bitor)
        };
        for _ in 0..400 {
            if !moving(stacks) && !moving(stacks) {
                return;
            }
            thread::sleep(Duration::from_millis(3));
        }
        panic!("the cards never came to rest");
    }

    fn place(shown: &Shown) -> RECT {
        let mut place = RECT::default();
        unsafe { GetWindowRect(shown.window, &mut place) }.unwrap();
        place
    }

    fn click(stack: &mut Stack, index: usize, part: Option<Part>) {
        let shown = &mut stack.cards[index];
        shown.still = Instant::now() - STILL;
        let within = part.map_or(
            RECT {
                left: 4,
                top: shown.picture.size.cy - 8,
                right: 8,
                bottom: shown.picture.size.cy - 4,
            },
            |part| shown.picture.area(part).unwrap(),
        );
        let at = POINT {
            x: shown.at.x + (within.left + within.right) / 2,
            y: shown.at.y + (within.top + within.bottom) / 2,
        };
        let window = shown.window;
        stack.touched(window, WM_LBUTTONDOWN, at);
        stack.touched(window, WM_LBUTTONUP, at);
    }

    #[test]
    fn every_place_stays_inside_its_own_screen_and_stacks_away_from_the_edge() {
        for (place, first, second) in [
            (Place::TopStart, (1936, 56), (1936, 124)),
            (Place::Top, (2746, 56), (2746, 124)),
            (Place::TopEnd, (3524, 56), (3524, 124)),
            (Place::BottomStart, (1936, 1004), (1936, 936)),
            (Place::Bottom, (2746, 1004), (2746, 936)),
            (Place::BottomEnd, (3524, 1004), (3524, 936)),
        ] {
            let spot = Spot {
                work: WORK,
                place,
                across: 16,
                down: 16,
            };
            let at = |lift| {
                let POINT { x, y } = spot.at(SMALL, lift);
                (x, y)
            };
            assert_eq!((at(0), at(68)), (first, second), "{place:?}");
            assert!((40..=1020).contains(&at(5000).1), "{place:?}");
        }
    }

    #[test]
    fn a_card_stays_where_it_was_dropped_and_never_leaves_the_screen() {
        for (x, y) in [
            (1920, 40),
            (2100, 700),
            (2700, 300),
            (2800, 1020),
            (3540, 45),
        ] {
            let (place, across, down) = left_at(WORK, POINT { x, y }, SMALL);
            let spot = Spot {
                work: WORK,
                place,
                across,
                down,
            };
            assert_eq!(spot.at(SMALL, 0), POINT { x, y }, "{place:?}");
        }
        assert_eq!(
            left_at(WORK, POINT { x: 3700, y: 1060 }, SMALL),
            (Place::BottomEnd, 0, 0)
        );
    }

    #[test]
    fn what_is_held_is_shown_later_and_answers_to_a_tap_are_dropped() {
        let said = |tone, title: &str| Card {
            tone,
            title: title.to_owned(),
            ..Card::default()
        };
        let example = Card {
            urgent: true,
            ..said(Tone::News, "Here")
        };
        let free = |any, quiet| Free {
            any,
            lasting: 1,
            quiet,
        };
        let mut waiting = vec![
            said(Tone::Done, "Saved"),
            said(Tone::News, "Alarm"),
            example.clone(),
            said(Tone::Problem, "Failed"),
        ];
        assert_eq!(next(&mut waiting, free(4, true), |_| false), [example]);
        let (alarm, failed) = (said(Tone::News, "Alarm"), said(Tone::Problem, "Failed"));
        assert_eq!(waiting, [alarm.clone(), failed.clone()]);
        assert_eq!(next(&mut waiting, free(1, false), |_| false), [alarm]);
        assert_eq!(waiting, [failed]);
    }

    #[test]
    fn cards_that_wait_for_an_answer_leave_room_for_the_others() {
        let mut waiting = vec![
            card("one", &[]),
            card("two", &[]),
            Card {
                lasts: false,
                ..card("brief", &[])
            },
        ];
        let free = Free {
            any: 2,
            lasting: 1,
            quiet: false,
        };
        let shown = next(&mut waiting, free, |_| false);
        assert_eq!([&*shown[0].tag, &*shown[1].tag], ["one", "brief"]);
        let full = Free {
            any: 0,
            lasting: 0,
            quiet: false,
        };
        assert_eq!(next(&mut waiting, full, |card| card.tag == "two").len(), 1);
    }

    #[test]
    fn a_short_result_stays_as_long_as_chosen_and_one_to_press_stays_long_enough_to_read() {
        let brief = Card {
            title: "Saved".to_owned(),
            ..Card::default()
        };
        assert_eq!(brief.stays(2), Some(Duration::from_secs(2)));
        let opens = Card {
            opens: true,
            text: "x".repeat(95),
            ..brief
        };
        assert_eq!(opens.stays(2), Some(Duration::from_secs(11)));
        assert_eq!(opens.stays(15), Some(Duration::from_secs(15)));
        assert_eq!(card("asks", &["Allow"]).stays(2), None);
    }

    #[test]
    fn cards_of_two_apps_share_one_stack_and_close_the_gap_one_leaves() {
        let _turn = hidden_desktop();
        let ((lattice, _), (duet, _)) = (app("Lattice"), app("Duet"));
        let mut lattice = Stack::new(&lattice).unwrap();
        let mut duet = Stack::new(&duet).unwrap();
        lattice.advance(vec![card("a", &["Allow", "Deny"])], &[]);
        duet.advance(vec![card("b", &["Reply"])], &[]);
        lattice.advance(vec![card("c", &[])], &[]);
        rest(&mut [&mut lattice, &mut duet]);
        let (a, b, c) = (
            place(&lattice.cards[0]),
            place(&duet.cards[0]),
            place(&lattice.cards[1]),
        );
        assert!(b.bottom < a.top && c.bottom < b.top, "{a:?} {b:?} {c:?}");
        assert!(a.right == b.right && b.right == c.right);
        lattice.advance(Vec::new(), &["a".to_owned()]);
        rest(&mut [&mut lattice, &mut duet]);
        assert_eq!(lattice.cards.len(), 1);
        assert_eq!(place(&duet.cards[0]).bottom, a.bottom);
        assert_eq!(
            place(&lattice.cards[0]).bottom - place(&duet.cards[0]).top,
            c.bottom - b.top
        );
    }

    #[test]
    fn a_dragged_card_is_where_all_of_them_go_and_the_place_is_kept() {
        let _turn = hidden_desktop();
        let ((slate, heard), (duet, _)) = (app("Slate"), app("Duet"));
        let mut slate = Stack::new(&slate).unwrap();
        let mut duet = Stack::new(&duet).unwrap();
        duet.advance(vec![card("first", &[])], &[]);
        slate.advance(vec![card("second", &[])], &[]);
        rest(&mut [&mut slate, &mut duet]);
        let (window, from) = (slate.cards[0].window, slate.cards[0].at);
        let near = |by: i32| POINT {
            x: from.x + 9 + by,
            y: from.y + slate_low(&slate.cards[0]) + by,
        };
        let (start, little, far) = (near(0), near(2), near(-200));
        slate.touched(window, WM_LBUTTONDOWN, start);
        slate.touched(window, WM_MOUSEMOVE, little);
        assert_eq!(slate.cards[0].at, from);
        slate.touched(window, WM_MOUSEMOVE, far);
        slate.touched(window, WM_LBUTTONUP, far);
        let dropped = place(&slate.cards[0]);
        assert_eq!((dropped.left, dropped.top), (from.x - 200, from.y - 200));
        duet.advance(Vec::new(), &[]);
        rest(&mut [&mut slate, &mut duet]);
        assert_eq!(place(&slate.cards[0]), dropped);
        let followed = place(&duet.cards[0]);
        assert!(followed.bottom < dropped.top && followed.right == dropped.right);
        assert_eq!(*heard.lock().unwrap(), [Event::Moved]);
        assert_ne!(Settings::load(), Settings::default());
    }

    fn slate_low(shown: &Shown) -> i32 {
        shown.picture.size.cy - 6
    }

    #[test]
    fn a_press_says_which_card_and_button_and_a_new_card_is_not_pressed_by_accident() {
        let _turn = hidden_desktop();
        let (app, heard) = app("Beacon");
        let mut stack = Stack::new(&app).unwrap();
        stack.advance(vec![card("7", &["Allow", "Deny"])], &[]);
        rest(&mut [&mut stack]);
        let shown = &mut stack.cards[0];
        shown.still = Instant::now();
        let (window, area) = (shown.window, shown.picture.area(Part::Button(0)).unwrap());
        let at = POINT {
            x: shown.at.x + area.left + 4,
            y: shown.at.y + area.top + 4,
        };
        stack.touched(window, WM_LBUTTONDOWN, at);
        stack.touched(window, WM_LBUTTONUP, at);
        click(&mut stack, 0, None);
        assert!(heard.lock().unwrap().is_empty() && !stack.cards[0].leaving);
        click(&mut stack, 0, Some(Part::Button(1)));
        assert!(stack.cards[0].leaving);
        click(&mut stack, 0, Some(Part::Button(0)));
        let pressed = |tag: &str, button: &str, reply: &str| Event::Pressed {
            tag: tag.to_owned(),
            button: button.to_owned(),
            reply: reply.to_owned(),
        };
        assert_eq!(*heard.lock().unwrap(), [pressed("7", "deny", "")]);
        stack.advance(vec![card("8", &[])], &[]);
        rest(&mut [&mut stack]);
        click(&mut stack, 0, Some(Part::Close));
        assert_eq!(
            heard.lock().unwrap()[1..],
            [Event::Closed {
                tag: "8".to_owned()
            }]
        );
    }

    #[test]
    fn a_card_that_shows_changes_with_the_theme_and_keeps_its_place() {
        let _turn = hidden_desktop();
        let (app, _) = app("Lattice");
        let mut stack = Stack::new(&app).unwrap();
        stack.add(card("1", &["Allow"])).unwrap();
        rest(&mut [&mut stack]);
        let look = |stack: &Stack| {
            let picture = &stack.cards[0].picture;
            let inside = unsafe { GetPixel(picture.canvas, picture.size.cx / 2, 4).0 };
            (inside, place(&stack.cards[0]))
        };
        let (dark, stood) = look(&stack);
        for (surface, inside) in [(0xf4f1ea, 0xeaf1f4), (Colours::default().surface, dark)] {
            stack.wear(Colours {
                surface,
                ..Colours::default()
            });
            assert_eq!(look(&stack), (inside, stood));
        }
    }

    #[test]
    fn a_reply_is_typed_on_the_card_and_survives_a_newer_message() {
        let _turn = hidden_desktop();
        let (app, heard) = app("Duet");
        let mut stack = Stack::new(&app).unwrap();
        stack.advance(vec![card("sms", &["Reply", "Mark as read"])], &[]);
        rest(&mut [&mut stack]);
        click(&mut stack, 0, Some(Part::Button(0)));
        let typed = |stack: &Stack, text: &str| {
            let edit = stack.cards[0].reply.as_ref().unwrap().edit;
            unsafe { SetWindowTextW(edit, &HSTRING::from(text)) }.unwrap();
            edit
        };
        let edit = typed(&stack, "  ");
        let enter = MSG {
            hwnd: edit,
            message: WM_KEYDOWN,
            wParam: WPARAM(VK_RETURN.0 as usize),
            ..Default::default()
        };
        assert!(stack.typed(&enter) && heard.lock().unwrap().is_empty());
        typed(&stack, "See you at eight 😀");
        let newer = Card {
            text: "Are you coming?".to_owned(),
            ..card("sms", &["Mark as read", "Reply"])
        };
        stack.advance(vec![newer], &[]);
        assert_eq!(stack.cards.len(), 1);
        let (sits, field) = (
            stack.cards[0].at,
            stack.cards[0].picture.area(Part::Field).unwrap(),
        );
        let mut place = RECT::default();
        unsafe { GetWindowRect(edit, &mut place) }.unwrap();
        assert!(place.left > sits.x + field.left && place.right < sits.x + field.right);
        assert!(place.top >= sits.y + field.top && place.bottom <= sits.y + field.bottom);
        assert!(stack.typed(&enter));
        stack.cards.clear();
        stack.advance(vec![card("sms", &["Reply"])], &[]);
        rest(&mut [&mut stack]);
        click(&mut stack, 0, Some(Part::Button(0)));
        click(&mut stack, 0, Some(Part::Choice(0)));
        let sent = |reply: &str| Event::Pressed {
            tag: "sms".to_owned(),
            button: "reply".to_owned(),
            reply: reply.to_owned(),
        };
        assert_eq!(
            *heard.lock().unwrap(),
            [sent("See you at eight 😀"), sent("On my way")]
        );
    }
}
