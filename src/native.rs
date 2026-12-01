use crate::{
    art::{Art, FIRE_START, FLIGHT_START, HELD_FRAME, SLEEP_START, WALK_START},
    desktop, fire, instance, mist,
    motion::{BodyGeometry, Direction, MistCause, Mode, Motion, Point, ReleaseReason, Terrain},
    preferences::{Preferences, Roaming, Size as PetSize, Store},
    resize,
    rest::{self, RestAction},
    run_options::RunOptions,
    surfaces::{Rect, Surface, Window as WindowGeometry, WindowId, visible_tops},
};
use std::{
    collections::VecDeque,
    ffi::c_void,
    mem::size_of,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, Ordering},
    time::Instant,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const TRAY: u32 = WM_APP + 1;
const DOWN: u32 = WM_APP + 2;
const MOVE: u32 = WM_APP + 3;
const UP: u32 = WM_APP + 4;
const CANCEL: u32 = WM_APP + 5;
const TICK: u32 = WM_APP + 6;
const MENU: u32 = WM_APP + 7;
const RESTORE_TRAY: u32 = WM_APP + 8;
const DISPLAY_CHANGED: u32 = WM_APP + 9;
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn os_error(context: &str) -> String {
    format!("{context}: {}", std::io::Error::last_os_error())
}

struct MenuTrace {
    path: PathBuf,
    started: Instant,
    records: VecDeque<String>,
}

impl MenuTrace {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            started: Instant::now(),
            records: VecDeque::new(),
        }
    }

    fn record(&mut self, event: &str, pet: &Pet) {
        if self.records.len() == 128 {
            self.records.pop_front();
        }
        self.records.push_back(format!(
            "{:.3}s {event} size={} frame={} position={:?} feet={:.3} support={} mist={} rest={:?} mode={:?}",
            self.started.elapsed().as_secs_f64(), pet.art.size, pet.frame,
            pet.motion.position, pet.motion.position.y + pet.foot(pet.frame),
            pet.motion.on_window(), pet.motion.can_mist(), pet.motion.rest_action(), pet.motion.mode,
        ));
        // Trial-only, bounded and best-effort: diagnostics must not change
        // input handling or stop the pet if its own log is unwritable.
        let log = self
            .records
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(&self.path, log);
    }
}

// The callback only queues value messages. Native calls may reenter it, but it
// never borrows the mutable pet state owned by the outer message loop.
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let event = match msg {
            WM_LBUTTONDOWN => DOWN,
            WM_MOUSEMOVE => MOVE,
            WM_LBUTTONUP => UP,
            WM_CAPTURECHANGED | WM_CANCELMODE => CANCEL,
            WM_TIMER => TICK,
            WM_CONTEXTMENU => MENU,
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => DISPLAY_CHANGED,
            TRAY if matches!(lp as u32, WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU) => MENU,
            _ if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) => RESTORE_TRAY,
            WM_CLOSE => {
                DestroyWindow(hwnd);
                return 0;
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        };
        let mut point = POINT::default();
        if matches!(event, DOWN | MOVE | UP | MENU) && GetCursorPos(&mut point) == 0 {
            return 0;
        }
        PostMessageW(hwnd, event, point.x as usize, point.y as isize);
        0
    }
}

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut c_void,
    size: i32,
}

impl Canvas {
    fn new(size: i32) -> Result<Self, String> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(os_error("CreateCompatibleDC"));
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size,
                    biHeight: -size,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return Err(os_error("CreateDIBSection"));
            }
            let previous = SelectObject(dc, bitmap);
            if previous.is_null() || previous as isize == -1 {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(os_error("SelectObject"));
            }
            Ok(Self {
                dc,
                bitmap,
                previous,
                pixels,
                size,
            })
        }
    }

    fn draw(&self, hwnd: HWND, pet: &Pet) -> Result<(), String> {
        unsafe {
            let sprite = &pet.art.frames[pet.frame];
            let target =
                std::slice::from_raw_parts_mut(self.pixels.cast::<u8>(), sprite.bgra.len());
            sprite.paint(
                target,
                pet.motion.direction == Direction::Right,
                pet.breathing_scale(),
            );
            mist::fade(target, pet.opacity());
        }
        self.present(hwnd, pet.motion.position)
    }

    fn draw_pixels(&self, hwnd: HWND, pixels: &[u8], position: Point) -> Result<(), String> {
        unsafe {
            let target = std::slice::from_raw_parts_mut(
                self.pixels.cast::<u8>(),
                self.size as usize * self.size as usize * 4,
            );
            target.copy_from_slice(pixels);
        }
        self.present(hwnd, position)
    }

    fn present(&self, hwnd: HWND, position: Point) -> Result<(), String> {
        unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let destination = POINT {
                x: position.x.round() as i32,
                y: position.y.round() as i32,
            };
            let size = SIZE {
                cx: self.size,
                cy: self.size,
            };
            if UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &destination,
                &size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) == 0
            {
                return Err(os_error("UpdateLayeredWindow"));
            }
            Ok(())
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

struct Tray {
    data: NOTIFYICONDATAW,
    menu: HMENU,
    size_menu: HMENU,
}

impl Tray {
    fn new(hwnd: HWND) -> Result<Self, String> {
        let bytes = include_bytes!("../assets/tray-icon.ico");
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        let entry = (0..count)
            .map(|i| 6 + i * 16)
            .min_by_key(|&i| {
                let width = if bytes[i] == 0 { 256 } else { bytes[i] as i32 };
                (width - 32).abs()
            })
            .ok_or("Tray ICO has no images")?;
        let length = u32::from_le_bytes(bytes[entry + 8..entry + 12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(bytes[entry + 12..entry + 16].try_into().unwrap()) as usize;
        let image = bytes
            .get(offset..offset + length)
            .ok_or("Invalid embedded ICO")?;
        unsafe {
            let icon =
                CreateIconFromResourceEx(image.as_ptr(), length as u32, 1, 0x30000, 32, 32, 0);
            if icon.is_null() {
                return Err(os_error("CreateIconFromResourceEx"));
            }
            let menu = CreatePopupMenu();
            if menu.is_null() {
                DestroyIcon(icon);
                return Err(os_error("CreatePopupMenu"));
            }
            let mut data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: TRAY,
                hIcon: icon,
                ..Default::default()
            };
            let tip: Vec<_> = "Dragon Rust — trial\0".encode_utf16().collect();
            data.szTip[..tip.len()].copy_from_slice(&tip);
            let size_menu = CreatePopupMenu();
            if size_menu.is_null() {
                DestroyMenu(menu);
                DestroyIcon(icon);
                return Err(os_error("Create size menu"));
            }
            if AppendMenuW(menu, MF_POPUP, size_menu as usize, w!("Size")) == 0 {
                DestroyMenu(size_menu);
                DestroyMenu(menu);
                DestroyIcon(icon);
                return Err(os_error("Append size menu"));
            }
            let tray = Self {
                data,
                menu,
                size_menu,
            };
            for (id, label) in [
                (10, w!("Small (190)")),
                (11, w!("Medium (260)")),
                (12, w!("Large (320)")),
            ] {
                if AppendMenuW(size_menu, MF_STRING, id, label) == 0 {
                    return Err(os_error("Append size choice"));
                }
            }
            for (id, label) in [(4, w!("Roam / walk")), (5, w!("Stay here"))] {
                if AppendMenuW(menu, MF_STRING, id, label) == 0 {
                    return Err(os_error("Append roaming choice"));
                }
            }
            if AppendMenuW(menu, MF_STRING, 3, w!("Fly / mist jump")) == 0 {
                return Err(os_error("Append mist menu"));
            }
            if AppendMenuW(menu, MF_STRING, 2, w!("Lie down / sleep")) == 0 {
                return Err(os_error("Append sleep menu"));
            }
            if AppendMenuW(menu, MF_STRING, 1, w!("Exit")) == 0 {
                return Err(os_error("AppendMenu"));
            }
            tray.add()?;
            Ok(tray)
        }
    }

    fn add(&self) -> Result<(), String> {
        if unsafe { Shell_NotifyIconW(NIM_ADD, &self.data) } == 0 {
            return Err(os_error("Shell_NotifyIcon"));
        }
        Ok(())
    }

    fn update_commands(
        menu: HMENU,
        size_menu: HMENU,
        pet: &Pet,
        size: PetSize,
    ) -> Result<(), String> {
        unsafe {
            let action = pet.motion.rest_action();
            let size_id = match size {
                PetSize::Small => 10,
                PetSize::Medium => 11,
                PetSize::Large => 12,
            };
            if CheckMenuRadioItem(size_menu, 10, 12, size_id, MF_BYCOMMAND) == 0
                || CheckMenuRadioItem(
                    menu,
                    4,
                    5,
                    if pet.motion.roaming() == Roaming::Roam {
                        4
                    } else {
                        5
                    },
                    MF_BYCOMMAND,
                ) == 0
            {
                return Err(os_error("Update preference checks"));
            }
            for id in 10..=12 {
                EnableMenuItem(
                    size_menu,
                    id,
                    MF_BYCOMMAND
                        | if pet.motion.can_resize() {
                            MF_ENABLED
                        } else {
                            MF_GRAYED
                        },
                );
            }
            EnableMenuItem(
                menu,
                3,
                MF_BYCOMMAND
                    | if pet.motion.can_mist() {
                        MF_ENABLED
                    } else {
                        MF_GRAYED
                    },
            );
            let label = if matches!(action, Some(RestAction::Wake)) {
                w!("Wake up")
            } else {
                w!("Lie down / sleep")
            };
            let flags = MF_BYCOMMAND
                | MF_STRING
                | if action.is_none() {
                    MF_GRAYED
                } else {
                    MF_ENABLED
                };
            if ModifyMenuW(menu, 2, flags, 2, label) == 0 {
                return Err(os_error("Update sleep menu"));
            }
            Ok(())
        }
    }

    fn show_menu(
        &self,
        point: Point,
        pet: &Pet,
        size: PetSize,
        trace: Option<&mut MenuTrace>,
    ) -> Result<u32, String> {
        Self::update_commands(self.menu, self.size_menu, pet, size)?;
        unsafe {
            if let Some(trace) = trace {
                trace.record(
                    &format!(
                        "menu-ready native-mist={:#x} native-sleep={:#x}",
                        GetMenuState(self.menu, 3, MF_BYCOMMAND),
                        GetMenuState(self.menu, 2, MF_BYCOMMAND)
                    ),
                    pet,
                );
            }
            SetForegroundWindow(self.data.hWnd);
            let command = TrackPopupMenu(
                self.menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                point.x as i32,
                point.y as i32,
                0,
                self.data.hWnd,
                null(),
            );
            PostMessageW(self.data.hWnd, WM_NULL, 0, 0);
            Ok(command as u32)
        }
    }

    fn preference_warning(&self, message: &str) {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.data.hWnd,
            uID: self.data.uID,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_WARNING,
            ..Default::default()
        };
        for (target, text) in [
            (&mut data.szInfo[..], message),
            (&mut data.szInfoTitle[..], "Dragon Rust"),
        ] {
            let limit = target.len() - 1;
            for (out, ch) in target.iter_mut().take(limit).zip(text.encode_utf16()) {
                *out = ch;
            }
        }
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data);
            DestroyIcon(self.data.hIcon);
            DestroyMenu(self.menu);
        }
    }
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.0) != 0 {
                DestroyWindow(self.0);
            }
        }
    }
}

struct EffectLayer {
    window: Window,
    canvas: Canvas,
    renderer: fire::Renderer,
    mist_canvas: Canvas,
    mist_renderer: mist::Renderer,
    visible: bool,
}

impl EffectLayer {
    fn resize_buffers(&mut self, pet_size: usize) -> Result<(), String> {
        let renderer = fire::Renderer::new(pet_size)?;
        let canvas = Canvas::new(renderer.side as i32)?;
        let mist_renderer = mist::Renderer::new(pet_size);
        let mist_canvas = Canvas::new(mist_renderer.side as i32)?;
        self.renderer = renderer;
        self.canvas = canvas;
        self.mist_renderer = mist_renderer;
        self.mist_canvas = mist_canvas;
        Ok(())
    }
    fn new(owner: HWND, pet_size: usize) -> Result<Self, String> {
        let renderer = fire::Renderer::new(pet_size)?;
        let canvas = Canvas::new(renderer.side as i32)?;
        let mist_renderer = mist::Renderer::new(pet_size);
        let mist_canvas = Canvas::new(mist_renderer.side as i32)?;
        unsafe {
            // The effect may extend beyond the pet but must never intercept
            // mouse input, even where the flame itself is opaque.
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE,
                w!("DragonRustOverlayV1"),
                w!("Dragon Rust effects"),
                WS_POPUP,
                0,
                0,
                renderer.side as i32,
                renderer.side as i32,
                owner,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if hwnd.is_null() {
                return Err(os_error("Create fire layer"));
            }
            Ok(Self {
                window: Window(hwnd),
                canvas,
                renderer,
                mist_canvas,
                mist_renderer,
                visible: false,
            })
        }
    }

    fn update(&mut self, pet: &Pet) -> Result<(), String> {
        if let Some(frame) = pet.motion.mist_frame() {
            let padding = self.mist_renderer.side as f64 / 2.0;
            let pixels = self.mist_renderer.render(&frame);
            self.mist_canvas.draw_pixels(
                self.window.0,
                pixels,
                Point {
                    x: frame.center.x - padding,
                    y: frame.center.y - padding,
                },
            )?;
            if !self.visible {
                unsafe {
                    ShowWindow(self.window.0, SW_SHOWNOACTIVATE);
                }
                self.visible = true;
            }
            return Ok(());
        }
        let effect = if let Mode::Bedtime { elapsed } = pet.motion.mode {
            fire::sample_bedtime(elapsed)
        } else {
            pet.motion.fire_elapsed().and_then(fire::sample)
        };
        if let Some(frame) = effect {
            let padding = self.renderer.padding as f64;
            let pixels = self
                .renderer
                .render(&frame, pet.foot(pet.frame), pet.motion.direction);
            self.canvas.draw_pixels(
                self.window.0,
                pixels,
                Point {
                    x: pet.motion.position.x - padding,
                    y: pet.motion.position.y - padding,
                },
            )?;
            if !self.visible {
                unsafe {
                    ShowWindow(self.window.0, SW_SHOWNOACTIVATE);
                }
                self.visible = true;
            }
        } else if self.visible {
            unsafe {
                ShowWindow(self.window.0, SW_HIDE);
            }
            self.visible = false;
        }
        Ok(())
    }
}

fn work_area(point: Point) -> Result<RECT, String> {
    unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: point.x as i32,
                y: point.y as i32,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(os_error("GetMonitorInfo"));
        }
        Ok(info.rcWork)
    }
}

struct Pet {
    art: Art,
    motion: Motion,
    frame: usize,
    scale: f64,
    animation_start: Instant,
    last_tick: Instant,
    random: fastrand::Rng,
    surfaces: Vec<Surface>,
    flight_surfaces: Vec<Surface>,
    windows: Vec<WindowGeometry>,
    resize_watch: resize::Watch,
    surfaces_at: Option<Instant>,
}

impl Pet {
    fn set_surfaces(&mut self, windows: Vec<WindowGeometry>, area: Rect) {
        let minimum_top = area.top + self.foot(0) - self.art.frames[0].head();
        self.surfaces = visible_tops(&windows, 0.0)
            .into_iter()
            .filter(|s| s.top >= minimum_top && s.top < area.bottom)
            .collect();
        self.flight_surfaces = visible_tops(&windows, self.art.size as f64);
        self.windows = windows;
        self.surfaces_at = Some(Instant::now());
    }

    fn prepare_menu(&mut self, windows: Vec<WindowGeometry>, area: Rect) {
        self.resize_watch.reset();
        self.set_surfaces(windows, area);
        let before = std::mem::discriminant(&self.motion.mode);
        if matches!(self.motion.mode, Mode::Fire { .. }) {
            self.motion.mode = Mode::Idle { remaining: 3.0 };
        }
        // Menus pause the event loop. Resolve contact before freezing it, or
        // a grounded pet can keep a transient airborne command state forever.
        self.motion.step(
            0.0,
            BodyGeometry {
                width: self.art.size as f64,
                foot: self.foot(self.frame),
            },
            Terrain {
                surfaces: &self.surfaces,
                floor: area.bottom,
                scale: self.scale,
            },
        );
        if before != std::mem::discriminant(&self.motion.mode) {
            self.set_frame(
                if matches!(self.motion.mode, Mode::Descending { .. }) {
                    FLIGHT_START
                } else {
                    0
                },
                true,
            );
            self.animation_start = Instant::now();
        }
    }

    fn new(preferences: Preferences, scale: f64, area: Rect) -> Result<Self, String> {
        let art = Art::load((preferences.size.logical() as f64 * scale).round() as usize)?;
        let position = Point {
            x: (area.left + 40.0 * scale).min((area.right - art.size as f64).max(area.left)),
            y: area.bottom - art.foot(0),
        };
        let mut motion = Motion::new(position);
        if preferences.roaming == Roaming::Stay {
            motion.set_roaming(Roaming::Stay);
        }
        Ok(Self {
            art,
            motion,
            frame: 0,
            scale,
            animation_start: Instant::now(),
            last_tick: Instant::now(),
            random: fastrand::Rng::new(),
            surfaces: Vec::new(),
            flight_surfaces: Vec::new(),
            windows: Vec::new(),
            resize_watch: resize::Watch::default(),
            surfaces_at: None,
        })
    }
    fn resize_art(&mut self, art: Art, area: Rect) -> bool {
        if !self.motion.can_resize() {
            return false;
        }
        let frame = if matches!(self.motion.mode, Mode::Fire { .. } | Mode::Bedtime { .. }) {
            0
        } else {
            self.frame
        };
        let old = BodyGeometry {
            width: self.art.size as f64,
            foot: self.foot(self.frame),
        };
        let new = BodyGeometry {
            width: art.size as f64,
            foot: art.foot(frame),
        };
        let limits = Rect {
            top: area.top - art.frames[frame].head(),
            ..area
        };
        if !self.motion.resize_body(old, new, limits) {
            return false;
        }
        self.art = art;
        self.frame = frame;
        self.resize_watch.reset();
        self.surfaces_at = None;
        self.animation_start = Instant::now();
        true
    }
    fn opacity(&self) -> u8 {
        self.motion.mist_frame().map_or(255, |f| f.opacity)
    }
    fn resize_target(
        &mut self,
        fresh: bool,
        body: BodyGeometry,
        floor: f64,
        now: f64,
    ) -> Option<WindowId> {
        if !self.motion.can_fly_from_floor(body, floor) {
            self.resize_watch.reset();
            return None;
        }
        if fresh {
            self.resize_watch.observe(&self.windows, now, self.scale);
        }
        self.resize_watch.take_due(now)
    }

    fn breathing_scale(&self) -> f64 {
        self.motion.sleep_elapsed().map_or(1.0, |elapsed| {
            let frame = SLEEP_START + 3;
            rest::breathing_scale(
                elapsed,
                self.foot(frame) - self.art.frames[frame].head(),
                self.scale,
            )
        })
    }

    fn foot(&self, frame: usize) -> f64 {
        self.art.foot(frame)
    }

    fn set_frame(&mut self, next: usize, keep_feet: bool) {
        if next != self.frame {
            if keep_feet {
                self.motion.position.y += self.foot(self.frame) - self.foot(next);
            }
            self.frame = next;
        }
    }

    fn release(&mut self, reason: ReleaseReason) -> Result<(), String> {
        if !matches!(self.motion.mode, Mode::Held { .. }) {
            return Ok(());
        }
        self.motion.release(reason);
        self.resize_watch.reset();
        self.animation_start = Instant::now();
        let next = match self.motion.mode {
            Mode::Fire { elapsed } => {
                FIRE_START + fire::sample(elapsed).expect("Active fire timeline").column
            }
            Mode::Waking { elapsed, .. } => rest::waking_frame(elapsed),
            _ => FLIGHT_START,
        };
        self.set_frame(next, true);
        let area = work_area(self.motion.position)?;
        self.motion.position.x = self.motion.position.x.clamp(
            area.left as f64,
            (area.right as f64 - self.art.size as f64).max(area.left as f64),
        );
        self.motion.position.y = self.motion.position.y.max(area.top as f64);
        self.last_tick = Instant::now();
        self.surfaces_at = None;
        Ok(())
    }

    fn advance_motion(&mut self, elapsed: f64, area: Rect, refreshed: bool, clock: f64) {
        self.motion.roam(
            elapsed,
            area.left,
            area.right - self.art.size as f64,
            self.scale,
            &mut self.random,
        );
        let body = BodyGeometry {
            width: self.art.size as f64,
            foot: self.foot(self.frame),
        };
        self.motion.update_flight(body, area, &self.flight_surfaces);
        self.motion.update_mist(body);
        // Resolve lost support before choosing an autonomous grounded action.
        self.motion.step(
            elapsed.min(0.05),
            body,
            Terrain {
                surfaces: &self.surfaces,
                floor: area.bottom,
                scale: self.scale,
            },
        );
        if let Some(target) = self.resize_target(refreshed, body, area.bottom, clock) {
            self.motion
                .request_flight(target, body, area, self.scale, &self.flight_surfaces);
        }
        if !self.resize_watch.has_pending() && self.motion.automatic_mist_due() {
            self.set_frame(0, true);
            self.motion.start_mist(
                BodyGeometry {
                    width: self.art.size as f64,
                    foot: self.foot(0),
                },
                area,
                self.scale,
                self.art.mist_mouth_from_feet(),
                MistCause::Automatic,
            );
        }
        self.motion.position.x = self.motion.position.x.clamp(
            area.left,
            (area.right - self.art.size as f64).max(area.left),
        );
    }

    fn tick(&mut self, hwnd: HWND, clock: f64) -> Result<(), String> {
        let now = Instant::now();
        let elapsed_tick = now.duration_since(self.last_tick).as_secs_f64();
        self.last_tick = now;
        if matches!(self.motion.mode, Mode::Held { .. }) {
            // With capture, button-up may already be queued: polling key state
            // here would cancel a legitimate quick click before it is handled.
            if unsafe { GetCapture() } != hwnd {
                self.release(ReleaseReason::Cancelled)?;
            }
        }
        let previous_mode = std::mem::discriminant(&self.motion.mode);
        if !matches!(self.motion.mode, Mode::Held { .. }) {
            let area = work_area(self.motion.position)?;
            let flight_area = Rect {
                left: area.left as f64,
                top: area.top as f64,
                right: area.right as f64,
                bottom: area.bottom as f64,
            };
            let landing_due = matches!(self.motion.mode, Mode::Flying { elapsed, plan } if elapsed + elapsed_tick >= plan.duration);
            let refreshed = landing_due
                || self.resize_watch.is_due(clock)
                || self
                    .surfaces_at
                    .is_none_or(|at| now.duration_since(at).as_secs_f64() >= 0.1);
            if refreshed {
                self.set_surfaces(desktop::capture(hwnd)?, flight_area);
            }
            self.advance_motion(elapsed_tick, flight_area, refreshed, clock);
        } else {
            self.resize_watch.reset();
        }
        if previous_mode != std::mem::discriminant(&self.motion.mode) {
            self.animation_start = now;
        }
        let elapsed = now.duration_since(self.animation_start).as_secs_f64();
        let next = match self.motion.mode {
            Mode::Held { moved: true, .. } => HELD_FRAME,
            Mode::Held { moved: false, .. } => self.frame,
            Mode::Descending { .. } => FLIGHT_START + (elapsed / 0.13) as usize % 4,
            Mode::Flying { elapsed, .. } => FLIGHT_START + (elapsed / 0.13) as usize % 4,
            Mode::Mist { elapsed, plan, .. } => plan.sample(elapsed).pose,
            Mode::Walking { .. } => WALK_START + (elapsed / 0.16) as usize % 4,
            Mode::Fire { elapsed } => {
                FIRE_START + fire::sample(elapsed).expect("Active fire timeline").column
            }
            Mode::Bedtime { elapsed } => rest::bedtime_frame(elapsed),
            Mode::Sleeping { .. } => SLEEP_START + 3,
            Mode::Waking { elapsed, .. } => rest::waking_frame(elapsed),
            Mode::Idle { .. } => (elapsed / 0.32) as usize % 4,
        };
        self.set_frame(next, true);
        Ok(())
    }
}

pub fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let options = RunOptions::parse(&args)?;
    let Some(_instance) = instance::acquire().map_err(|e| format!("Single instance: {e}"))? else {
        return Ok(());
    };
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let store = Store::beside_executable(&executable);
    let (preferences, load_error) = match store.load() {
        Ok(preferences) => (preferences, None),
        Err(error) => (Preferences::default(), Some(error)),
    };
    let mut selected_size = preferences.size;
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE) == 0 {
            return Err(os_error("SetProcessDpiAwarenessContext"));
        }
        let scale = GetDpiForSystem() as f64 / 96.0;
        let area = work_area(Point::default())?;
        let mut pet = Pet::new(
            preferences,
            scale,
            Rect {
                left: area.left as f64,
                top: area.top as f64,
                right: area.right as f64,
                bottom: area.bottom as f64,
            },
        )?;
        let mut canvas = Canvas::new(pet.art.size as i32)?;
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("DragonRustOverlayV1"),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(os_error("RegisterClass"));
        }
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.lpszClassName,
            w!("Dragon Rust — trial"),
            WS_POPUP,
            0,
            0,
            pet.art.size as i32,
            pet.art.size as i32,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(os_error("CreateWindow"));
        }
        let window = Window(hwnd);
        let mut effects = EffectLayer::new(hwnd, pet.art.size)?;
        let tray = Tray::new(hwnd)?;
        if let Some(error) = load_error {
            let _ = std::fs::write(
                executable.with_file_name("dragon-rust-error.log"),
                format!("Could not load preferences: {error}"),
            );
            tray.preference_warning(
                "Saved choices could not be loaded. Using Small and Roam for this run.",
            );
        }
        canvas.draw(hwnd, &pet)?;
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut timer_ms = 32;
        if SetTimer(hwnd, 1, timer_ms, None) == 0 {
            return Err(os_error("SetTimer"));
        }
        let started = Instant::now();
        let mut menu_trace = options
            .trace
            .then(|| MenuTrace::new(executable.with_file_name("dragon-rust-menu.log")));
        if let Some(trace) = &mut menu_trace {
            trace.record("trial-start", &pet);
        }
        let mut message = MSG::default();
        loop {
            let status = GetMessageW(&mut message, null_mut(), 0, 0);
            if status == -1 {
                return Err(os_error("GetMessage"));
            }
            if status == 0 {
                break;
            }
            let cursor = Point {
                x: message.wParam as isize as f64,
                y: message.lParam as f64,
            };
            let before = (
                pet.frame,
                pet.motion.position,
                pet.motion.direction,
                std::mem::discriminant(&pet.motion.mode),
                pet.breathing_scale(),
                pet.opacity(),
                pet.art.size,
            );
            let trace_event = match message.message {
                DOWN => Some("button-down"),
                UP => Some("button-up"),
                CANCEL => Some("capture-cancel"),
                MENU => Some("menu-request"),
                DISPLAY_CHANGED => Some("display-setting-change"),
                _ => None,
            };
            if let Some(event) = trace_event
                && let Some(trace) = &mut menu_trace
            {
                trace.record(&format!("before-{event} cursor={cursor:?}"), &pet);
            }
            match message.message {
                DOWN => {
                    if matches!(pet.motion.mode, Mode::Mist { .. }) {
                        continue;
                    }
                    pet.resize_watch.reset();
                    pet.motion.grab(cursor);
                    pet.last_tick = Instant::now();
                    SetForegroundWindow(hwnd);
                    SetCapture(hwnd);
                }
                MOVE => {
                    pet.motion.drag(cursor, scale);
                    if matches!(pet.motion.mode, Mode::Held { moved: true, .. }) {
                        pet.set_frame(HELD_FRAME, false);
                    }
                }
                UP => {
                    pet.motion.drag(cursor, scale);
                    pet.release(ReleaseReason::ButtonUp)?;
                    ReleaseCapture();
                }
                CANCEL => {
                    pet.release(ReleaseReason::Cancelled)?;
                }
                TICK => {
                    pet.tick(hwnd, started.elapsed().as_secs_f64())?;
                    if !matches!(pet.motion.mode, Mode::Held { .. }) && GetCapture() == hwnd {
                        ReleaseCapture();
                    }
                    if options
                        .seconds
                        .is_some_and(|seconds| started.elapsed().as_secs() >= seconds)
                    {
                        break;
                    }
                }
                MENU => {
                    pet.resize_watch.reset();
                    pet.release(ReleaseReason::Cancelled)?;
                    ReleaseCapture();
                    pet.motion.notify_interaction();
                    let area = work_area(pet.motion.position)?;
                    pet.prepare_menu(
                        desktop::capture(hwnd)?,
                        Rect {
                            left: area.left as f64,
                            top: area.top as f64,
                            right: area.right as f64,
                            bottom: area.bottom as f64,
                        },
                    );
                    canvas.draw(hwnd, &pet)?;
                    effects.update(&pet)?;
                    let action = pet.motion.rest_action();
                    let command =
                        tray.show_menu(cursor, &pet, selected_size, menu_trace.as_mut())?;
                    if let Some(trace) = &mut menu_trace {
                        trace.record(&format!("menu-return command={command}"), &pet);
                    }
                    match command {
                        1 => {
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                        2 => match action {
                            Some(RestAction::Sleep) => pet.motion.start_bedtime(),
                            Some(RestAction::Wake) => pet.motion.wake(),
                            None => {}
                        },
                        3 => {
                            let area = work_area(pet.motion.position)?;
                            pet.set_frame(0, true);
                            let body = BodyGeometry {
                                width: pet.art.size as f64,
                                foot: pet.foot(0),
                            };
                            pet.motion.start_mist(
                                body,
                                Rect {
                                    left: area.left as f64,
                                    top: area.top as f64,
                                    right: area.right as f64,
                                    bottom: area.bottom as f64,
                                },
                                pet.scale,
                                pet.art.mist_mouth_from_feet(),
                                MistCause::Manual,
                            );
                            pet.animation_start = Instant::now();
                        }
                        4 | 5 => pet.motion.set_roaming(if command == 4 {
                            Roaming::Roam
                        } else {
                            Roaming::Stay
                        }),
                        10..=12 if pet.motion.can_resize() => {
                            let size = match command {
                                10 => PetSize::Small,
                                11 => PetSize::Medium,
                                _ => PetSize::Large,
                            };
                            if size != selected_size {
                                let art = Art::load(
                                    (size.logical() as f64 * pet.scale).round() as usize
                                )?;
                                let replacement_canvas = Canvas::new(art.size as i32)?;
                                effects.resize_buffers(art.size)?;
                                let area = work_area(pet.motion.position)?;
                                if pet.resize_art(
                                    art,
                                    Rect {
                                        left: area.left as f64,
                                        top: area.top as f64,
                                        right: area.right as f64,
                                        bottom: area.bottom as f64,
                                    },
                                ) {
                                    canvas = replacement_canvas;
                                    selected_size = size;
                                }
                            }
                        }
                        _ => {}
                    }
                    if matches!(command, 4 | 5 | 10..=12)
                        && let Err(error) = store.save(Preferences {
                            size: selected_size,
                            roaming: pet.motion.roaming(),
                        })
                    {
                        let _ = std::fs::write(
                            executable.with_file_name("dragon-rust-error.log"),
                            format!("Could not save preferences: {error}"),
                        );
                        tray.preference_warning("Your choice applies for this run, but could not be saved for next time.");
                    }
                    pet.motion.notify_interaction();
                    pet.last_tick = Instant::now();
                    pet.resize_watch.reset();
                }
                RESTORE_TRAY => tray.add()?,
                DISPLAY_CHANGED => {
                    pet.resize_watch.reset();
                    pet.release(ReleaseReason::Cancelled)?;
                    if pet.motion.cancel_flight() {
                        pet.animation_start = Instant::now();
                    }
                    pet.surfaces_at = None;
                    let area = work_area(pet.motion.position)?;
                    pet.motion.position.x = pet.motion.position.x.clamp(
                        area.left as f64,
                        (area.right as f64 - pet.art.size as f64).max(area.left as f64),
                    );
                    pet.motion.position.y = pet.motion.position.y.clamp(
                        area.top as f64,
                        (area.bottom as f64 - pet.foot(pet.frame)).max(area.top as f64),
                    );
                }
                _ => {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            let changed = before
                != (
                    pet.frame,
                    pet.motion.position,
                    pet.motion.direction,
                    std::mem::discriminant(&pet.motion.mode),
                    pet.breathing_scale(),
                    pet.opacity(),
                    pet.art.size,
                );
            if (trace_event.is_some() || before.3 != std::mem::discriminant(&pet.motion.mode))
                && let Some(trace) = &mut menu_trace
            {
                trace.record(
                    &format!("after-{}", trace_event.unwrap_or("state-transition")),
                    &pet,
                );
            }
            if changed {
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                let wanted = if matches!(pet.motion.mode, Mode::Mist { .. }) {
                    style | WS_EX_TRANSPARENT
                } else {
                    style & !WS_EX_TRANSPARENT
                };
                if wanted != style && SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted as isize) == 0 {
                    return Err(os_error("Set pet input transparency"));
                }
                canvas.draw(hwnd, &pet)?;
            }
            if changed || message.message == TICK {
                effects.update(&pet)?;
            }
            let next_timer = if matches!(pet.motion.mode, Mode::Sleeping { .. }) {
                33
            } else if matches!(pet.motion.mode, Mode::Idle { .. }) && !pet.motion.on_window() {
                32
            } else {
                16
            };
            if next_timer != timer_ms {
                if SetTimer(hwnd, 1, next_timer, None) == 0 {
                    return Err(os_error("SetTimer"));
                }
                timer_ms = next_timer;
            }
        }
        KillTimer(hwnd, 1);
        drop(effects);
        drop(tray);
        drop(window);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surfaces::WindowId;

    #[test]
    fn menu_preparation_reconciles_floor_and_real_window_contact_without_advancing_airborne_travel()
    {
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        let mut pet = floor_pet();
        pet.motion.grab(Point::default());
        pet.motion.release(ReleaseReason::Cancelled);
        pet.set_frame(FLIGHT_START, true);
        assert!(!pet.motion.can_mist());
        pet.prepare_menu(vec![], area);
        assert!(pet.motion.can_mist());
        assert_eq!(pet.frame, 0);
        assert_eq!(pet.motion.position.y + pet.foot(0), 800.0);

        pet.motion.position.y -= 100.0;
        pet.motion.grab(Point::default());
        pet.motion.release(ReleaseReason::Cancelled);
        pet.set_frame(FLIGHT_START, true);
        let position = pet.motion.position;
        pet.prepare_menu(vec![], area);
        assert_eq!(
            pet.motion.position, position,
            "Menu preparation must not advance a real fall"
        );
        assert!(!pet.motion.can_mist());
        let window = WindowGeometry {
            id: WindowId(99),
            bounds: Rect {
                left: 0.0,
                top: 700.0,
                right: 1000.0,
                bottom: 780.0,
            },
        };
        pet.prepare_menu(vec![window], area);
        assert!(pet.motion.on_window());
        assert!(pet.motion.can_mist());
        pet.prepare_menu(vec![], area);
        assert!(!pet.motion.on_window());
        assert!(
            !pet.motion.can_mist(),
            "A vanished support must not leave grounded commands enabled"
        );
    }

    #[test]
    fn runtime_starts_automatic_mist_at_each_size_and_restores_grounded_art_and_actions() {
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        for size in [PetSize::Small, PetSize::Medium, PetSize::Large] {
            let mut pet = Pet::new(
                Preferences {
                    size,
                    roaming: Roaming::Roam,
                },
                1.25,
                area,
            )
            .unwrap();
            pet.random = fastrand::Rng::with_seed(1);
            let mut started_at = None;
            for tick in 1..=901 {
                pet.advance_motion(0.1, area, true, tick as f64 * 0.1);
                if matches!(
                    pet.motion.mode,
                    Mode::Mist {
                        cause: MistCause::Automatic,
                        ..
                    }
                ) {
                    started_at = Some(tick as f64 * 0.1);
                    break;
                }
            }
            assert!(
                (45.0..=90.1).contains(&started_at.expect("Runtime never started automatic mist"))
            );
            let mut saw_hidden = false;
            let mut saw_orb = false;
            for tick in 0..140 {
                pet.advance_motion(0.05, area, true, 100.0 + tick as f64 * 0.05);
                if let Some(frame) = pet.motion.mist_frame() {
                    saw_hidden |= frame.opacity == 0;
                    saw_orb |= frame.orb.is_some();
                    pet.set_frame(frame.pose, true);
                } else {
                    pet.set_frame(0, true);
                }
            }
            assert!(saw_hidden && saw_orb);
            assert_eq!(pet.opacity(), 255);
            assert_eq!(pet.motion.position.y + pet.foot(pet.frame), area.bottom);
            assert!(pet.motion.can_mist());
            assert!(matches!(pet.motion.rest_action(), Some(RestAction::Sleep)));
            assert!(pet.resize_art(Art::load(238).unwrap(), area));
            pet.motion.grab(Point::default());
            pet.motion.release(ReleaseReason::ButtonUp);
            assert!(pet.motion.fire_elapsed().is_some());
            pet.prepare_menu(vec![], area);
            assert!(pet.motion.can_mist());
        }
    }

    #[test]
    fn pending_resize_takes_priority_over_due_mist_without_failed_flight_fallback() {
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        for roomy in [false, true] {
            let mut pet = floor_pet();
            pet.advance_motion(0.0, area, true, 0.0);
            let mut window = resized_window(1200.0);
            pet.set_surfaces(vec![window], area);
            pet.advance_motion(0.0, area, true, 1.0);
            window.bounds.right = if roomy { 900.0 } else { 200.0 };
            pet.set_surfaces(vec![window], area);
            pet.advance_motion(0.0, area, true, 2.0);
            assert!(pet.resize_watch.has_pending());
            // Advance the behavior clock while leaving the resize deadline pending.
            pet.advance_motion(90.0, area, true, 3.0);
            assert!(pet.motion.automatic_mist_due());
            assert!(pet.motion.mist_frame().is_none());
            pet.advance_motion(0.01, area, true, 5.0);
            assert_eq!(matches!(pet.motion.mode, Mode::Flying { .. }), roomy);
            assert!(pet.motion.mist_frame().is_none());
            pet.advance_motion(0.01, area, true, 5.01);
            assert!(
                pet.motion.mist_frame().is_none(),
                "A failed resize flight must not fall back to mist"
            );
        }
    }

    #[test]
    fn runtime_stay_defers_automatic_travel_and_lost_support_prevents_takeoff() {
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        let mut pet = floor_pet();
        pet.motion.set_roaming(Roaming::Stay);
        let position = pet.motion.position;
        for tick in 0..1000 {
            pet.advance_motion(0.1, area, true, tick as f64 * 0.1);
            assert!(pet.motion.mist_frame().is_none());
        }
        assert_eq!(pet.motion.position, position);
        pet.motion.set_roaming(Roaming::Roam);
        pet.advance_motion(1.0, area, true, 101.0);
        assert!(pet.motion.mist_frame().is_none());

        let window = resized_window(900.0);
        pet.motion.position.y = window.bounds.top - pet.foot(0);
        pet.motion.mode = Mode::Descending { speed: 0.0 };
        pet.prepare_menu(vec![window], area);
        assert!(pet.motion.on_window());
        // Invalidate the supporting window on the same update the mist becomes due.
        pet.set_surfaces(vec![], area);
        pet.advance_motion(90.0, area, true, 102.0);
        assert!(matches!(pet.motion.mode, Mode::Descending { .. }));
        assert!(pet.motion.mist_frame().is_none());
    }

    #[test]
    fn opening_menu_interrupts_click_fire_but_preserves_contact_and_bedtime() {
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        let window = WindowGeometry {
            id: WindowId(99),
            bounds: Rect {
                left: 0.0,
                top: 600.0,
                right: 1000.0,
                bottom: 780.0,
            },
        };
        let mut pet = floor_pet();
        for on_window in [false, true] {
            let windows = if on_window { vec![window] } else { vec![] };
            if on_window {
                pet.motion.position.y = window.bounds.top - pet.foot(pet.frame);
                pet.motion.mode = Mode::Descending { speed: 0.0 };
                pet.prepare_menu(windows.clone(), area);
                assert!(pet.motion.on_window());
            }
            pet.motion.grab(Point::default());
            pet.motion.release(ReleaseReason::ButtonUp);
            pet.set_frame(FIRE_START + 2, true);
            let feet = pet.motion.position.y + pet.foot(pet.frame);
            assert!(pet.motion.fire_elapsed().is_some());
            pet.prepare_menu(windows.clone(), area);
            assert!(pet.motion.fire_elapsed().is_none());
            assert!(pet.motion.can_mist());
            assert!(matches!(pet.motion.rest_action(), Some(RestAction::Sleep)));
            assert_eq!(pet.motion.on_window(), on_window);
            assert_eq!(pet.frame, 0);
            assert_eq!(pet.motion.position.y + pet.foot(pet.frame), feet);

            pet.motion.start_bedtime();
            pet.set_frame(FIRE_START + 2, true);
            pet.prepare_menu(windows, area);
            assert!(matches!(pet.motion.mode, Mode::Bedtime { elapsed: 0.0 }));
            assert!(!pet.motion.can_mist());
            assert_eq!(pet.frame, FIRE_START + 2);
            pet.motion.set_roaming(Roaming::Stay);
        }
        pet.motion.grab(Point::default());
        pet.motion.release(ReleaseReason::ButtonUp);
        pet.set_frame(FIRE_START + 2, true);
        pet.prepare_menu(vec![], area);
        assert!(matches!(pet.motion.mode, Mode::Descending { .. }));
        assert!(pet.motion.fire_elapsed().is_none());
        assert!(!pet.motion.can_mist());
        assert!(pet.motion.rest_action().is_none());
    }

    #[test]
    fn native_menu_flags_reenable_after_landing_and_keep_genuinely_busy_commands_disabled() {
        // Unshown HMENUs only: no window, tray icon, focus or synthetic input.
        struct UnshownMenu(HMENU);
        impl Drop for UnshownMenu {
            fn drop(&mut self) {
                unsafe {
                    DestroyMenu(self.0);
                }
            }
        }
        unsafe {
            let menu = UnshownMenu(CreatePopupMenu());
            let sizes = CreatePopupMenu();
            assert!(!menu.0.is_null() && !sizes.is_null());
            assert_ne!(AppendMenuW(menu.0, MF_POPUP, sizes as usize, w!("Size")), 0);
            for id in 1..=5 {
                assert_ne!(AppendMenuW(menu.0, MF_STRING, id, w!("Command")), 0);
            }
            for id in 10..=12 {
                assert_ne!(AppendMenuW(sizes, MF_STRING, id, w!("Size choice")), 0);
            }
            let mut pet = floor_pet();
            pet.motion.grab(Point::default());
            pet.motion.drag(Point { x: 0.0, y: -100.0 }, 1.0);
            pet.motion.release(ReleaseReason::Cancelled);
            Tray::update_commands(menu.0, sizes, &pet, PetSize::Small).unwrap();
            assert_ne!(GetMenuState(menu.0, 3, MF_BYCOMMAND) & MF_GRAYED, 0);
            assert_ne!(GetMenuState(menu.0, 2, MF_BYCOMMAND) & MF_GRAYED, 0);
            pet.motion.position.y = 800.0 - pet.foot(pet.frame);
            pet.prepare_menu(
                vec![],
                Rect {
                    left: 0.0,
                    top: 0.0,
                    right: 1920.0,
                    bottom: 800.0,
                },
            );
            Tray::update_commands(menu.0, sizes, &pet, PetSize::Small).unwrap();
            assert_eq!(GetMenuState(menu.0, 3, MF_BYCOMMAND) & MF_GRAYED, 0);
            assert_eq!(GetMenuState(menu.0, 2, MF_BYCOMMAND) & MF_GRAYED, 0);
            pet.motion.mode = Mode::Sleeping {
                elapsed: 0.0,
                remaining: 40.0,
            };
            Tray::update_commands(menu.0, sizes, &pet, PetSize::Small).unwrap();
            assert_ne!(GetMenuState(menu.0, 3, MF_BYCOMMAND) & MF_GRAYED, 0);
            assert_eq!(
                GetMenuState(menu.0, 2, MF_BYCOMMAND) & MF_GRAYED,
                0,
                "Wake up remains usable"
            );
            pet.motion.set_roaming(Roaming::Roam);
            pet.motion.roam(1.21, 0.0, 1730.0, 1.0, &mut pet.random);
            Tray::update_commands(menu.0, sizes, &pet, PetSize::Small).unwrap();
            assert_eq!(GetMenuState(menu.0, 3, MF_BYCOMMAND) & MF_GRAYED, 0);
        }
    }

    #[test]
    fn resizing_a_just_released_floor_pet_does_not_disable_grounded_commands() {
        let mut pet = floor_pet();
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        pet.motion.grab(Point::default());
        pet.motion.drag(Point { x: 10.0, y: 0.0 }, 1.0);
        pet.motion.release(ReleaseReason::Cancelled);
        pet.set_frame(FLIGHT_START, true);
        assert!(pet.resize_art(Art::load(260).unwrap(), area));
        assert_eq!(pet.motion.position.y + pet.foot(pet.frame), 800.0);
        assert!(
            pet.motion.can_mist(),
            "A pet already on the floor must not be offered a paused airborne menu"
        );
        assert!(pet.motion.rest_action().is_some());
    }

    #[test]
    fn startup_applies_saved_logical_size_dpi_and_stay_choice() {
        let area = Rect {
            left: -1920.0,
            top: -200.0,
            right: 0.0,
            bottom: 880.0,
        };
        let mut pet = Pet::new(
            Preferences {
                size: PetSize::Medium,
                roaming: Roaming::Stay,
            },
            1.5,
            area,
        )
        .unwrap();
        assert_eq!(pet.art.size, 390);
        assert_eq!(pet.motion.roaming(), Roaming::Stay);
        assert_eq!(pet.motion.position.y + pet.foot(0), area.bottom);
        let position = pet.motion.position;
        pet.motion
            .roam(10.0, area.left, area.right - 390.0, 1.5, &mut pet.random);
        assert_eq!(pet.motion.position, position);
        assert!(matches!(pet.motion.mode, Mode::Idle { .. }));
    }

    #[test]
    fn real_art_resize_preserves_center_feet_and_sleep_but_clears_active_warm_fire() {
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        let mut pet = floor_pet();
        pet.motion.position.x = 500.0;
        let center = pet.motion.position.x + 95.0;
        for size in [260, 320, 190] {
            assert!(pet.resize_art(Art::load(size).unwrap(), area));
            assert_eq!(pet.motion.position.x + size as f64 / 2.0, center);
            assert_eq!(pet.motion.position.y + pet.foot(pet.frame), 800.0);
        }
        pet.motion.mode = Mode::Sleeping {
            elapsed: 2.4,
            remaining: 40.0,
        };
        pet.set_frame(SLEEP_START + 3, true);
        for size in [320, 260, 190] {
            assert!(pet.resize_art(Art::load(size).unwrap(), area));
            assert!(matches!(
                pet.motion.mode,
                Mode::Sleeping {
                    elapsed: 2.4,
                    remaining: 40.0
                }
            ));
            assert_eq!(pet.frame, SLEEP_START + 3);
            assert_eq!(pet.motion.position.y + pet.foot(pet.frame), 800.0);
            assert!(pet.breathing_scale() > 1.0);
        }
        for mode in [Mode::Fire { elapsed: 0.7 }, Mode::Bedtime { elapsed: 1.35 }] {
            pet.motion.mode = mode;
            pet.set_frame(FIRE_START + 2, true);
            assert!(pet.resize_art(Art::load(260).unwrap(), area));
            assert!(matches!(pet.motion.mode, Mode::Idle { .. }));
            assert_eq!(pet.frame, 0);
            assert_eq!(pet.motion.position.y + pet.foot(0), 800.0);
        }
    }

    #[test]
    fn stay_and_size_changes_clear_pending_window_requests_without_replaying_them() {
        let mut pet = floor_pet();
        let body = BodyGeometry {
            width: 190.0,
            foot: pet.foot(0),
        };
        pet.windows = vec![resized_window(1200.0)];
        pet.resize_target(true, body, 800.0, 0.0);
        pet.windows = vec![resized_window(900.0)];
        pet.resize_target(true, body, 800.0, 1.0);
        pet.motion.set_roaming(Roaming::Stay);
        assert!(pet.resize_target(false, body, 800.0, 2.0).is_none());
        pet.motion.set_roaming(Roaming::Roam);
        assert!(pet.resize_target(true, body, 800.0, 10.0).is_none());
        pet.windows = vec![resized_window(800.0)];
        pet.resize_target(true, body, 800.0, 11.0);
        assert!(pet.resize_art(
            Art::load(260).unwrap(),
            Rect {
                left: 0.0,
                top: 0.0,
                right: 1920.0,
                bottom: 800.0
            }
        ));
        let body = BodyGeometry {
            width: 260.0,
            foot: pet.foot(pet.frame),
        };
        assert!(pet.resize_target(true, body, 800.0, 100.0).is_none());
    }

    #[test]
    fn mist_shot_begins_inside_the_rendered_open_mouth_in_both_directions_at_each_size() {
        for size in [190, 260, 285, 320, 380] {
            let mut pet = floor_pet();
            if size != 190 {
                pet.art = Art::load(size).unwrap();
            }
            for left in [100.0, 1500.0] {
                let scale = size as f64 / 190.0;
                pet.frame = 0;
                pet.scale = scale;
                pet.motion = Motion::new(Point {
                    x: left,
                    y: 800.0 - pet.foot(0),
                });
                let body = BodyGeometry {
                    width: size as f64,
                    foot: pet.foot(0),
                };
                let area = Rect {
                    left: 0.0,
                    top: 0.0,
                    right: 1920.0,
                    bottom: 800.0,
                };
                assert!(pet.motion.start_mist(
                    body,
                    area,
                    scale,
                    pet.art.mist_mouth_from_feet(),
                    MistCause::Manual
                ));
                let Mode::Mist { plan, .. } = pet.motion.mode else {
                    panic!("Mist did not start")
                };
                assert!(plan.sample(mist::SHOT_AT - 0.000001).orb.is_none());
                pet.motion.mode = Mode::Mist {
                    elapsed: mist::SHOT_AT,
                    plan,
                    cause: MistCause::Manual,
                };
                pet.motion.update_mist(body);
                let frame = pet.motion.mist_frame().unwrap();
                assert_eq!(frame.pose, crate::art::MIST_SHOT_START + 1);
                pet.set_frame(frame.pose, true);
                let orb = frame.orb.unwrap();
                let x = orb.center.x - pet.motion.position.x;
                let y = orb.center.y - pet.motion.position.y;
                let mirrored = pet.motion.direction == Direction::Right;
                let source_x = if mirrored { size as f64 - x } else { x };
                // These bounds surround the blue inner mouth in the supplied
                // picture, independently of the production attachment metadata.
                assert!((0.105..0.18).contains(&(source_x / size as f64)));
                assert!((0.55..0.60).contains(&(y / size as f64)));
                let mut pixels = vec![0; size * size * 4];
                pet.art.frames[frame.pose].paint(&mut pixels, mirrored, 1.0);
                let i = (y.floor() as usize * size + x.floor() as usize) * 4;
                let blue = &pixels[i..i + 4];
                assert!(blue[3] > 230 && blue[0] > blue[1] && blue[1] > blue[2]);
                if size == 190 {
                    write_mist_evidence(
                        &pet,
                        if mirrored {
                            "mist-mouth-right"
                        } else {
                            "mist-mouth-left"
                        },
                    );
                }
            }
        }
    }

    #[test]
    fn mist_uses_real_art_through_hidden_relocation_and_restores_clicks_at_landing() {
        let mut pet = floor_pet();
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        let body = BodyGeometry {
            width: 190.0,
            foot: pet.foot(0),
        };
        assert!(pet.motion.start_mist(
            body,
            area,
            1.0,
            pet.art.mist_mouth_from_feet(),
            MistCause::Manual
        ));
        let Mode::Mist { plan, .. } = pet.motion.mode else {
            panic!("Mist did not start")
        };
        for tick in 0..=432 {
            let t = (tick as f64 * 0.016).min(mist::DURATION);
            pet.motion.mode = Mode::Mist {
                elapsed: t,
                plan,
                cause: MistCause::Manual,
            };
            let expected = plan.sample(t);
            let body = BodyGeometry {
                width: 190.0,
                foot: pet.foot(pet.frame),
            };
            pet.motion.update_mist(body);
            pet.motion.step(
                0.016,
                body,
                Terrain {
                    surfaces: &[],
                    floor: 800.0,
                    scale: 1.0,
                },
            );
            pet.set_frame(expected.pose, true);
            assert!((pet.motion.position.y + pet.foot(pet.frame) - expected.feet.y).abs() < 0.0001);
            assert!(pet.motion.position.y >= area.top);
            let mut pixels = vec![0; 190 * 190 * 4];
            pet.art.frames[pet.frame].paint(&mut pixels, false, 1.0);
            mist::fade(&mut pixels, pet.opacity());
            if pet.opacity() == 0 {
                assert!(pixels.iter().all(|b| *b == 0));
            }
            if matches!(tick, 103 | 175 | 300) {
                write_mist_evidence(&pet, &format!("mist-{:?}", expected.phase));
            }
        }
        assert!(matches!(pet.motion.mode, Mode::Idle { remaining: 5.0 }));
        assert_eq!(pet.opacity(), 255);
        assert_eq!(pet.frame, 0);
        assert_eq!(pet.motion.position.y + pet.foot(0), 800.0);
        pet.motion.grab(Point::default());
        pet.motion.release(ReleaseReason::ButtonUp);
        assert!(pet.motion.fire_elapsed().is_some());
    }

    #[test]
    fn planned_flight_uses_real_wing_poses_and_lands_without_a_foot_offset_jump() {
        let art = Art::load(190).unwrap();
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        let target = Surface {
            id: WindowId(1),
            left: 300.0,
            top: 400.0,
            right: 900.0,
            origin_left: 300.0,
        };
        let position = Point {
            x: 100.0,
            y: area.bottom - art.foot(0),
        };
        let plan = crate::flight::Plan::choose(
            Point {
                x: position.x + 95.0,
                y: 800.0,
            },
            area,
            190.0,
            1.0,
            &[target],
        )
        .unwrap();
        let mut pet = Pet {
            art,
            motion: Motion::new(position),
            frame: 0,
            scale: 1.0,
            animation_start: Instant::now(),
            last_tick: Instant::now(),
            random: fastrand::Rng::with_seed(1),
            surfaces: vec![target],
            flight_surfaces: vec![target],
            windows: Vec::new(),
            resize_watch: resize::Watch::default(),
            surfaces_at: None,
        };
        pet.motion.mode = Mode::Flying { elapsed: 0.0, plan };
        let mut elapsed = 0.0;
        let dt = plan.duration / 120.0;
        for _ in 0..=121 {
            let body = BodyGeometry {
                width: 190.0,
                foot: pet.foot(pet.frame),
            };
            pet.motion.update_flight(body, area, &[target]);
            pet.motion.step(
                dt,
                body,
                Terrain {
                    surfaces: &[target],
                    floor: 800.0,
                    scale: 1.0,
                },
            );
            let frame = match pet.motion.mode {
                Mode::Flying { elapsed, .. } => FLIGHT_START + (elapsed / 0.13) as usize % 4,
                Mode::Idle { .. } => 0,
                _ => panic!("Planned flight unexpectedly became an unsupported fall"),
            };
            pet.set_frame(frame, true);
            let expected = plan.position(elapsed);
            assert!((pet.motion.position.y + pet.foot(pet.frame) - expected.y).abs() < 0.0001);
            assert!((pet.motion.position.x + 95.0 - expected.x).abs() < 0.0001);
            assert!(pet.motion.position.y >= 0.0);
            if pet.motion.on_window() {
                break;
            }
            pet.motion.roam(dt, 0.0, 1730.0, 1.0, &mut pet.random);
            elapsed += dt;
        }
        assert!(pet.motion.on_window());
        assert_eq!(pet.frame, 0);
        assert_eq!(pet.motion.position.y + pet.foot(0), 400.0);
    }

    #[test]
    fn real_art_keeps_window_contact_through_walk_fire_sleep_and_wake() {
        let art = Art::load(190).unwrap();
        let initial = Point {
            x: 200.0,
            y: 100.0 - art.foot(0),
        };
        let mut pet = Pet {
            art,
            motion: Motion::new(initial),
            frame: 0,
            scale: 1.0,
            animation_start: Instant::now(),
            last_tick: Instant::now(),
            random: fastrand::Rng::with_seed(1),
            surfaces: Vec::new(),
            flight_surfaces: Vec::new(),
            windows: Vec::new(),
            resize_watch: resize::Watch::default(),
            surfaces_at: None,
        };
        pet.motion.grab(Point::default());
        pet.motion.release(ReleaseReason::Cancelled);
        pet.set_frame(FLIGHT_START, true);
        let window = Surface {
            id: WindowId(1),
            left: 100.0,
            top: 400.0,
            right: 600.0,
            origin_left: 100.0,
        };
        for _ in 0..1000 {
            pet.motion.step(
                0.016,
                BodyGeometry {
                    width: 190.0,
                    foot: pet.foot(pet.frame),
                },
                Terrain {
                    surfaces: &[window],
                    floor: 800.0,
                    scale: 1.0,
                },
            );
        }
        assert!(pet.motion.on_window());
        pet.set_frame(0, true);
        assert_eq!(pet.motion.position.y + pet.foot(pet.frame), 400.0);
        pet.set_frame(WALK_START, true);
        let body_top = pet.motion.position.y;
        for frame in WALK_START..FLIGHT_START {
            pet.set_frame(frame, true);
            assert_eq!(pet.motion.position.y, body_top);
            assert_eq!(pet.motion.position.y + pet.foot(frame), 400.0);
        }
        pet.set_frame(0, true);
        assert_eq!(pet.motion.position.y + pet.foot(0), 400.0);
        for frame in SLEEP_START..SLEEP_START + 4 {
            pet.set_frame(frame, true);
            assert_eq!(pet.motion.position.y + pet.foot(frame), 400.0);
        }
        pet.motion.mode = Mode::Sleeping {
            elapsed: 2.4,
            remaining: 30.0,
        };
        let stretch = pet.breathing_scale();
        assert!(stretch > 1.0);
        let visible_height = pet.foot(SLEEP_START + 3) - pet.art.frames[SLEEP_START + 3].head();
        assert!(((stretch - 1.0) * visible_height - 4.0).abs() < 0.0001);
        pet.motion.mode = Mode::Waking {
            elapsed: 0.0,
            then: rest::WakeAction::Idle,
        };
        assert_eq!(pet.breathing_scale(), 1.0);
        for time in [0.0, 0.31, 0.61, 0.91] {
            pet.set_frame(rest::waking_frame(time), true);
            assert_eq!(pet.motion.position.y + pet.foot(pet.frame), 400.0);
        }
        for frame in FIRE_START + 1..FIRE_START + 4 {
            pet.set_frame(frame, true);
            assert_eq!(pet.motion.position.y + pet.foot(frame), 400.0);
        }
        pet.set_frame(0, true);
        assert_eq!(pet.motion.position.y + pet.foot(0), 400.0);
    }
    fn write_mist_evidence(pet: &Pet, name: &str) {
        let Ok(folder) = std::env::var("DRAGON_RENDER_EVIDENCE") else {
            return;
        };
        let Some(frame) = pet.motion.mist_frame() else {
            return;
        };
        let mut scene = tiny_skia::Pixmap::new(1920, 800).unwrap();
        let mut body = vec![0; pet.art.size * pet.art.size * 4];
        pet.art.frames[pet.frame].paint(&mut body, pet.motion.direction == Direction::Right, 1.0);
        mist::fade(&mut body, frame.opacity);
        let mut renderer = mist::Renderer::new(pet.art.size);
        let side = renderer.side;
        let mut effect = renderer.render(&frame).to_vec();
        for (bytes, size, x, y) in [
            (
                &mut body,
                pet.art.size,
                pet.motion.position.x,
                pet.motion.position.y,
            ),
            (
                &mut effect,
                side,
                frame.center.x - side as f64 / 2.0,
                frame.center.y - side as f64 / 2.0,
            ),
        ] {
            for p in bytes.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            let image = tiny_skia::Pixmap::from_vec(
                bytes.to_vec(),
                tiny_skia::IntSize::from_wh(size as u32, size as u32).unwrap(),
            )
            .unwrap();
            scene.draw_pixmap(
                x.round() as i32,
                y.round() as i32,
                image.as_ref(),
                &tiny_skia::PixmapPaint::default(),
                tiny_skia::Transform::identity(),
                None,
            );
        }
        let mut rgba = scene.data().to_vec();
        for p in rgba.as_chunks_mut::<4>().0 {
            if p[3] != 0 {
                for c in 0..3 {
                    p[c] = (p[c] as u16 * 255 / p[3] as u16) as u8;
                }
            }
        }
        let file = std::fs::File::create(std::path::Path::new(&folder).join(format!("{name}.png")))
            .unwrap();
        let mut encoder = png::Encoder::new(file, 1920, 800);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
    }

    fn floor_pet() -> Pet {
        let art = Art::load(190).unwrap();
        let position = Point {
            x: 100.0,
            y: 800.0 - art.foot(0),
        };
        Pet {
            art,
            motion: Motion::new(position),
            frame: 0,
            scale: 1.0,
            animation_start: Instant::now(),
            last_tick: Instant::now(),
            random: fastrand::Rng::with_seed(1),
            surfaces: Vec::new(),
            flight_surfaces: Vec::new(),
            windows: Vec::new(),
            resize_watch: resize::Watch::default(),
            surfaces_at: None,
        }
    }

    fn resized_window(right: f64) -> WindowGeometry {
        WindowGeometry {
            id: WindowId(1),
            bounds: Rect {
                left: 100.0,
                top: 300.0,
                right,
                bottom: 700.0,
            },
        }
    }

    #[test]
    fn resize_adapter_refreshes_before_takeoff_and_consumes_an_unusable_target_once() {
        let mut pet = floor_pet();
        let body = BodyGeometry {
            width: 190.0,
            foot: pet.foot(0),
        };
        pet.windows = vec![resized_window(1200.0)];
        assert!(pet.resize_target(true, body, 800.0, 0.0).is_none());
        pet.windows = vec![resized_window(900.0)];
        assert!(pet.resize_target(true, body, 800.0, 1.0).is_none());
        // A geometry change found on the due tick must postpone takeoff.
        pet.windows = vec![resized_window(800.0)];
        assert!(pet.resize_target(true, body, 800.0, 4.0).is_none());
        let id = pet.resize_target(true, body, 800.0, 7.0).unwrap();
        assert_eq!(id, WindowId(1));
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 800.0,
        };
        assert!(!pet.motion.request_flight(id, body, area, 1.0, &[]));
        assert!(pet.resize_target(true, body, 800.0, 100.0).is_none());
        assert!(!matches!(pet.motion.mode, Mode::Flying { .. }));
    }

    #[test]
    fn sleeping_cancels_pending_resize_and_waking_does_not_replay_it() {
        let mut pet = floor_pet();
        let body = BodyGeometry {
            width: 190.0,
            foot: pet.foot(0),
        };
        pet.windows = vec![resized_window(1200.0)];
        pet.resize_target(true, body, 800.0, 0.0);
        pet.windows = vec![resized_window(900.0)];
        pet.resize_target(true, body, 800.0, 1.0);
        pet.motion.start_bedtime();
        assert!(pet.resize_target(false, body, 800.0, 2.0).is_none());
        pet.motion = Motion::new(pet.motion.position);
        assert!(pet.resize_target(true, body, 800.0, 10.0).is_none());
        assert!(pet.resize_target(true, body, 800.0, 100.0).is_none());
        pet.windows = vec![resized_window(800.0)];
        pet.resize_target(true, body, 800.0, 101.0);
        assert_eq!(
            pet.resize_target(true, body, 800.0, 104.0),
            Some(WindowId(1))
        );
    }
}
