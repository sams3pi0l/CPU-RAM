#![windows_subsystem = "windows"]

mod position;
mod tray;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, ViewportCommand};
use std::{path::PathBuf, time::{Duration, Instant}};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HMENU, MF_CHECKED, MF_SEPARATOR,
        MF_STRING, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        TrackPopupMenu,
    },
};

const GADGET_SCALE: f32 = 1.25;
const APP_NAME: &str = "CPU-RAM";
const RING_TOP: f32 = 20.0;
const RING_GAP: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Theme {
    Rings,
    Classic,
}

impl Theme {
    fn dial_radius(large: bool) -> f32 {
        if large {
            51.0
        } else {
            37.0
        }
    }

    fn window_size(self, large: bool) -> Vec2 {
        match self {
            Self::Rings => {
                let diameter = 2.0 * Self::dial_radius(large);
                Vec2::new(136.0, RING_TOP + 2.0 * diameter + RING_GAP + 10.0)
            }
            Self::Classic if large => Vec2::new(198.0, 159.0),
            Self::Classic => Vec2::new(130.0, 101.0),
        }
    }

    fn dials(self, bounds: Rect, large: bool) -> ((Pos2, f32), (Pos2, f32)) {
        let radius = Self::dial_radius(large);
        match self {
            Self::Rings => {
                let cpu = Pos2::new(bounds.center().x, bounds.top() + RING_TOP + radius);
                let ram = cpu + Vec2::new(0.0, 2.0 * radius + RING_GAP);
                ((cpu, radius), (ram, radius))
            }
            Self::Classic if large => (
                (bounds.min + Vec2::new(68.0, 83.0), radius),
                (bounds.min + Vec2::new(142.0, 51.0), 36.0),
            ),
            Self::Classic => (
                (bounds.min + Vec2::new(42.0, 58.0), radius),
                (bounds.min + Vec2::new(96.0, 34.0), 25.0),
            ),
        }
    }
}

const DEFAULT_THEME: Theme = Theme::Rings;
const MENU_LARGE: usize = 1;
const MENU_SMALL: usize = 2;
const MENU_CLASSIC: usize = 3;
const MENU_GLASS_RINGS: usize = 4;
const MENU_TOPMOST: usize = 5;
const MENU_CLOSE: usize = 6;

fn create_widget_menu(large: bool, theme: Theme, topmost: bool) -> Option<HMENU> {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }
    let topmost_label = if topmost { "☑ Sempre in primo piano" } else { "☐ Sempre in primo piano" };
    for (id, label, checked) in [
        (MENU_LARGE, "Dimensione grande", large),
        (MENU_SMALL, "Dimensione piccola", !large),
        (0, "", false),
        (MENU_CLASSIC, "Classic", theme == Theme::Classic),
        (MENU_GLASS_RINGS, "Glass Rings", theme == Theme::Rings),
        (0, "", false),
        (MENU_TOPMOST, topmost_label, false),
        (0, "", false),
        (MENU_CLOSE, "Chiudi", false),
    ] {
        let added = if id == 0 {
            unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()) }
        } else {
            let label: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
            let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
            unsafe { AppendMenuW(menu, flags, id, label.as_ptr()) }
        };
        if added == 0 {
            unsafe { DestroyMenu(menu) };
            return None;
        }
    }
    Some(menu)
}

fn configure_ring_font(context: &egui::Context) -> egui::FontFamily {
    let ring_family = egui::FontFamily::Name("Ring dial".into());
    let name = "Segoe UI Semibold";
    let mut fonts = egui::FontDefinitions::default();
    let mut family = fonts.families[&egui::FontFamily::Proportional].clone();
    if let Some(data) = std::env::var_os("WINDIR")
        .and_then(|path| std::fs::read(PathBuf::from(path).join("Fonts/seguisb.ttf")).ok())
    {
        fonts.font_data.insert(name.to_owned(), egui::FontData::from_owned(data).into());
        family.insert(0, name.to_owned());
    }
    fonts.families.insert(ring_family.clone(), family);
    context.set_fonts(fonts);
    ring_family
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorTimes {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupt_count: u32,
}

#[repr(C)]
#[derive(Default)]
struct MemoryStatus {
    length: u32,
    load: u32,
    total: u64,
    available: u64,
    page_total: u64,
    page_available: u64,
    virtual_total: u64,
    virtual_available: u64,
    extended_available: u64,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, buffer: *mut std::ffi::c_void, length: u32, returned: *mut u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
}

struct Snapshot {
    clock: i64,
    processors: Vec<ProcessorTimes>,
}

fn snapshot() -> Option<Snapshot> {
    let mut time_info = [0i64; 6];
    let mut processors = vec![ProcessorTimes::default(); 1024];
    let mut returned = 0;
    unsafe {
        if NtQuerySystemInformation(3, time_info.as_mut_ptr().cast(), 48, &mut returned) < 0 {
            return None;
        }
        if NtQuerySystemInformation(8, processors.as_mut_ptr().cast(), std::mem::size_of_val(processors.as_slice()) as u32, &mut returned) < 0 {
            return None;
        }
    }
    processors.truncate(returned as usize / std::mem::size_of::<ProcessorTimes>());
    if processors.is_empty() { return None; }
    Some(Snapshot { clock: time_info[1], processors })
}

fn cpu_usage(previous: &Snapshot, current: &Snapshot) -> Option<f32> {
    let elapsed = current.clock - previous.clock;
    if elapsed <= 0 || current.processors.len() != previous.processors.len() { return None; }
    let total: f64 = previous.processors.iter().zip(&current.processors).map(|(before, after)| {
        100.0 - (after.idle - before.idle) as f64 / elapsed as f64 * 100.0 + 0.5
    }).sum();
    Some((total / current.processors.len() as f64).clamp(0.0, 100.0) as f32)
}

fn memory_usage() -> Option<(f32, u64, u64)> {
    let mut status = MemoryStatus { length: std::mem::size_of::<MemoryStatus>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 { return None; }
    let total = status.total >> 20;
    let available = status.available >> 20;
    let percentage = if total > available && total > 0 { (100.0 - available as f64 / total as f64 * 100.0).min(100.0) as f32 } else { 0.0 };
    Some((percentage, status.total - status.available, status.total))
}

fn percentage(value: Option<f32>) -> String {
    value.map_or_else(|| "--%".to_owned(), |value| format!("{:02.0}%", value.clamp(0.0, 100.0).round()))
}

struct Monitor {
    position: Option<position::WindowPosition>,
    tray: Option<tray::Tray>,
    tray_error: Option<String>,
    previous: Option<Snapshot>,
    cpu: Option<f32>,
    memory: Option<(f32, u64, u64)>,
    sampled: Instant,
    warmed: bool,
    large: bool,
    theme: Theme,
    ring_font: egui::FontFamily,
    topmost: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
}

impl Monitor {
    fn new(creation: &eframe::CreationContext<'_>, icon: egui::IconData, screenshot: Option<PathBuf>) -> Self {
        creation.egui_ctx.set_zoom_factor(GADGET_SCALE);
        let ring_font = configure_ring_font(&creation.egui_ctx);
        let window = creation.window_handle().ok().and_then(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
            _ => None,
        });
        let (tray, tray_error, position) = if screenshot.is_none() {
            let position = window.and_then(position::WindowPosition::restore);
            match window.ok_or_else(|| "Finestra del monitor non disponibile".to_owned()).and_then(|window| tray::Tray::new(creation.egui_ctx.clone(), icon, window as usize)) {
                Ok(tray) => (Some(tray), None, position),
                Err(error) => (None, Some(error), position),
            }
        } else { (None, None, None) };
        Self { position, tray, tray_error, previous: snapshot(), cpu: None, memory: memory_usage(), sampled: Instant::now(), warmed: false, large: true, theme: DEFAULT_THEME, ring_font, topmost: false, screenshot, frames: 0, shot_requested: false }
    }

    fn resize(&self, context: &egui::Context) {
        context.send_viewport_cmd(ViewportCommand::InnerSize(self.theme.window_size(self.large)));
    }

    fn open_menu(&mut self, context: &egui::Context, frame: &eframe::Frame) {
        let Ok(handle) = frame.window_handle() else { return };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
        let window = handle.hwnd.get() as HWND;

        let mut pointer = POINT::default();
        if unsafe { GetCursorPos(&mut pointer) } == 0 {
            return;
        }
        let Some(menu) = create_widget_menu(self.large, self.theme, self.topmost) else {
            return;
        };
        let selected = unsafe {
            SetForegroundWindow(window);
            let selected = TrackPopupMenu(
                menu,
                TPM_NONOTIFY | TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pointer.x,
                pointer.y,
                0,
                window,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            selected as usize
        };
        match selected {
            MENU_LARGE | MENU_SMALL => {
                self.large = selected == MENU_LARGE;
                self.resize(context);
            }
            MENU_CLASSIC | MENU_GLASS_RINGS => {
                self.theme = if selected == MENU_CLASSIC { Theme::Classic } else { Theme::Rings };
                self.resize(context);
            }
            MENU_TOPMOST => {
                self.topmost = !self.topmost;
                let level = if self.topmost { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
                context.send_viewport_cmd(ViewportCommand::WindowLevel(level));
            }
            MENU_CLOSE => context.send_viewport_cmd(ViewportCommand::Close),
            _ => {}
        }
    }
}

fn direction(degrees: f32) -> Vec2 {
    let angle = degrees.to_radians();
    Vec2::new(angle.sin(), -angle.cos())
}

fn classic_dial(painter: &egui::Painter, center: Pos2, radius: f32, reading: Option<f32>, label: &str) {
    painter.circle_filled(center + Vec2::new(1.0, 3.0), radius + 3.0, Color32::from_black_alpha(70));
    painter.circle_filled(center, radius + 2.0, Color32::from_rgb(35, 40, 40));
    for band in (0..12).rev() {
        let shade = (110 + band * 11) as u8;
        painter.circle_stroke(center, radius - 3.0 + band as f32 * 0.42, Stroke::new(1.0_f32, Color32::from_gray(shade)));
    }
    painter.circle_filled(center, radius - 4.0, Color32::from_rgb(244, 245, 239));
    for index in 0..50 {
        let start = -125.0 + index as f32 * 5.0;
        let end = start + 5.1;
        let color = match index {
            38..=43 => Color32::from_rgb(255, 206, 113),
            44.. => Color32::from_rgb(239, 109, 84),
            _ => Color32::from_rgb(226, 229, 224),
        };
        let points = vec![center + direction(start) * (radius - 5.0), center + direction(end) * (radius - 5.0), center + direction(end) * (radius - 12.0), center + direction(start) * (radius - 12.0)];
        painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }
    for index in 0..=10 {
        let angle = -125.0 + index as f32 * 25.0;
        painter.line_segment([center + direction(angle) * (radius - 5.0), center + direction(angle) * (radius - 14.0)], Stroke::new(0.8_f32, Color32::from_rgb(156, 77, 65)));
    }
    painter.text(center - Vec2::new(0.0, radius * 0.34), Align2::CENTER_CENTER, label, FontId::proportional(radius * 0.19), Color32::from_gray(116));
    if let Some(value) = reading {
        let needle = direction(value * 2.5 - 125.0);
        let side = Vec2::new(-needle.y, needle.x);
        painter.add(egui::Shape::convex_polygon(vec![center + needle * (radius - 12.0), center - needle * 7.0 + side * 2.5, center - needle * 7.0 - side * 2.5], Color32::from_rgb(186, 47, 42), Stroke::NONE));
    }
    painter.circle_filled(center, radius * 0.075, Color32::from_gray(158));
    painter.circle_filled(center - Vec2::splat(0.6), radius * 0.04, Color32::from_gray(222));
    let display = Rect::from_center_size(center + Vec2::new(0.0, radius * 0.49), Vec2::new(radius * 0.68, radius * 0.27));
    painter.rect_filled(display.expand(1.0), 2.5, Color32::from_gray(145));
    painter.rect_filled(display, 2.0, Color32::from_rgb(35, 39, 39));
    painter.text(display.center(), Align2::CENTER_CENTER, percentage(reading), FontId::monospace(radius * 0.23), Color32::WHITE);
}

fn ring_dial(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    reading: Option<f32>,
    label: &str,
    accent: Color32,
    font: &egui::FontFamily,
) {
    const SEGMENTS: u32 = 96;
    let font_id = |size| FontId::new(radius * size, font.clone());
    let light = egui::Rgba::from(Color32::from_rgba_unmultiplied(38, 48, 57, 214));
    let dark = egui::Rgba::from(Color32::from_rgba_unmultiplied(17, 22, 29, 214));
    let mut face = egui::Mesh::default();
    face.colored_vertex(center, (light * 0.5 + dark * 0.5).into());
    for step in 0..SEGMENTS {
        let offset = direction(360.0 * step as f32 / SEGMENTS as f32);
        let shade = 0.5 + 0.5 * offset.dot(Vec2::new(0.6, 0.8));
        face.colored_vertex(
            center + offset * radius,
            (light * (1.0 - shade) + dark * shade).into(),
        );
        face.add_triangle(0, step + 1, (step + 1) % SEGMENTS + 1);
    }
    painter.add(egui::Shape::mesh(face));
    let outline_width = radius * 0.02;
    painter.circle_stroke(
        center,
        radius - outline_width * 0.5,
        Stroke::new(outline_width, Color32::from_white_alpha(31)),
    );

    let track_radius = radius * 0.84;
    let width = radius * 0.10;
    let value = reading.map(|value| value.clamp(0.0, 100.0).round());
    let track = Stroke::new(width, Color32::from_white_alpha(26));
    if value == Some(100.0) {
        painter.circle_stroke(center, track_radius, Stroke::new(width, accent));
    } else {
        painter.circle_stroke(center, track_radius, track);
        if let Some(value) = value.filter(|value| *value > 0.0) {
            let steps = ((value / 100.0 * SEGMENTS as f32).ceil() as u32).max(1);
            let sweep = value * 3.6;
            let points = (0..=steps)
                .map(|step| center + direction(sweep * step as f32 / steps as f32) * track_radius)
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(width, accent)));
            for angle in [0.0, sweep] {
                painter.circle_filled(center + direction(angle) * track_radius, width * 0.5, accent);
            }
        }
    }

    let mut title = egui::text::LayoutJob::default();
    title.append(
        label,
        0.0,
        egui::TextFormat {
            font_id: font_id(0.22),
            extra_letter_spacing: radius * 0.047,
            color: Color32::from_rgb(0xA5, 0xB1, 0xC2),
            ..Default::default()
        },
    );
    let title = painter.layout_job(title);
    let title_center = center - Vec2::new(0.0, radius * 0.37);
    painter.galley(title_center - title.size() * 0.5, title, Color32::WHITE);

    let number = value.map_or_else(|| "--".to_owned(), |value| format!("{value:.0}"));
    let text_color = Color32::from_rgb(0xF3, 0xF5, 0xFA);
    let number = painter.layout_no_wrap(number, font_id(0.63), text_color);
    let symbol = painter.layout_no_wrap("%".to_owned(), font_id(0.28), text_color);
    let baseline = center.y + radius * 0.31;
    let mut x = center.x - (number.size().x + symbol.size().x) * 0.5;
    for galley in [number, symbol] {
        let row = &galley.rows[0];
        let y = baseline - row.pos.y - row.glyphs[0].pos.y;
        let width = galley.size().x;
        painter.galley(Pos2::new(x, y), galley, text_color);
        x += width;
    }
}

impl eframe::App for Monitor {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] { [0.0; 4] }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(position) = &mut self.position {
            position.save();
        }
    }

    fn update(&mut self, context: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(position) = &mut self.position {
            position.update();
        }
        self.frames += 1;
        let interval = if self.warmed { Duration::from_secs(3) } else { Duration::from_millis(250) };
        if self.sampled.elapsed() >= interval {
            let current = snapshot();
            self.cpu = self.previous.as_ref().zip(current.as_ref()).and_then(|(previous, current)| cpu_usage(previous, current));
            self.previous = current;
            self.memory = memory_usage();
            self.sampled = Instant::now();
            self.warmed = true;
        }
        if let Some(path) = self.screenshot.as_ref() {
            let captured = context.input(|input| input.events.iter().find_map(|event| {
                if let egui::Event::Screenshot { image, .. } = event { Some(image.clone()) } else { None }
            }));
            if let Some(captured) = captured {
                if let Some(parent) = path.parent() { if !parent.as_os_str().is_empty() { std::fs::create_dir_all(parent).expect("Cannot create screenshot directory"); } }
                let rgba: Vec<u8> = captured.pixels.iter().flat_map(|pixel| pixel.to_srgba_unmultiplied()).collect();
                image::save_buffer(path, &rgba, captured.size[0] as u32, captured.size[1] as u32, image::ColorType::Rgba8).expect("Cannot save screenshot");
                context.send_viewport_cmd(ViewportCommand::Close);
            } else if self.frames >= 120 && !self.shot_requested {
                context.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                self.shot_requested = true;
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(context, |ui| {
            let bounds = ui.max_rect();
            let close = Rect::from_min_size(bounds.right_top() + Vec2::new(-18.0, 1.0), Vec2::splat(16.0));
            let hide = close.translate(Vec2::new(-18.0, 0.0));
            let over_controls = context.input(|input| input.pointer.interact_pos().is_some_and(|point| close.union(hide).expand(2.0).contains(point)));
            let response = ui.allocate_rect(bounds, Sense::click_and_drag());
            if !over_controls && response.drag_started_by(egui::PointerButton::Primary) { context.send_viewport_cmd(ViewportCommand::StartDrag); }
            if !over_controls && response.double_clicked() { self.large = !self.large; self.resize(context); }
            if response.secondary_clicked() && self.screenshot.is_none() {
                self.open_menu(context, frame);
            }
            let ((cpu_center, cpu_radius), (ram_center, ram_radius)) = self.theme.dials(bounds, self.large);
            let ram = self.memory.map(|value| value.0);
            match self.theme {
                Theme::Rings => {
                    ring_dial(ui.painter(), cpu_center, cpu_radius, self.cpu, "CPU", Color32::from_rgb(0x29, 0xD9, 0xED), &self.ring_font);
                    ring_dial(ui.painter(), ram_center, ram_radius, ram, "RAM", Color32::from_rgb(0xA7, 0x8B, 0xFA), &self.ring_font);
                }
                Theme::Classic => {
                    classic_dial(ui.painter(), ram_center, ram_radius, ram, "RAM");
                    classic_dial(ui.painter(), cpu_center, cpu_radius, self.cpu, "CPU");
                }
            }
            if let Some(pointer) = response.hover_pos() {
                if pointer.distance(cpu_center) <= cpu_radius {
                    response.clone().on_hover_text(format!("Utilizzo CPU: {}\nTasto destro: opzioni · Doppio clic: dimensione", percentage(self.cpu)));
                } else if pointer.distance(ram_center) <= ram_radius {
                    let details = self.memory.map(|(_, used, total)| format!("\n{:.1} / {:.1} GB", used as f64 / 1073741824.0, total as f64 / 1073741824.0)).unwrap_or_default();
                    response.clone().on_hover_text(format!("Memoria RAM: {}{}", percentage(ram), details));
                }
            }
            if self.tray_error.is_some() {
                egui::Window::new("Icona di notifica").collapsible(false).resizable(false).show(context, |ui| {
                    ui.label(self.tray_error.as_deref().unwrap_or_default());
                    if ui.button("OK").clicked() { self.tray_error = None; }
                });
            }
            let controls_visible = pointer_near_gadget(context, bounds);
            draw_controls(ui, close, hide, self.tray.is_some(), controls_visible);
        });
        if context.input(|input| input.key_pressed(egui::Key::Escape)) { context.send_viewport_cmd(ViewportCommand::Close); }
        context.request_repaint_after(Duration::from_millis(if self.screenshot.is_some() { 33 } else { 100 }));
    }
}

fn pointer_near_gadget(context: &egui::Context, bounds: Rect) -> bool {
    context.input(|input| input.pointer.hover_pos().is_some_and(|position| bounds.contains(position)))
}

fn draw_controls(ui: &mut egui::Ui, close: Rect, hide: Rect, tray_ready: bool, visible: bool) {
    ui.scope(|ui| {
        ui.set_opacity(if visible { 1.0 } else { 0.0 });
        if ui.put(hide, egui::Button::new(egui::RichText::new("_").color(Color32::WHITE)).fill(Color32::from_black_alpha(180))).on_hover_text(if tray_ready { "Nascondi vicino all'orologio" } else { "Icona di notifica non disponibile" }).clicked() && tray_ready {
            ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
        }
        if ui.put(close, egui::Button::new(egui::RichText::new("×").color(Color32::WHITE)).fill(Color32::from_black_alpha(180))).on_hover_text("Chiudi").clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    });
}

fn load_icon() -> egui::IconData {
    let external = std::env::current_exe().ok().and_then(|path| path.parent().map(|directory| directory.join("assets/icon.png")));
    let decoded = external.and_then(|path| image::open(path).ok()).unwrap_or_else(|| image::load_from_memory(include_bytes!("../assets/icon.png")).expect("Embedded icon is valid"));
    let rgba = decoded.resize_exact(64, 64, image::imageops::FilterType::Lanczos3).into_rgba8();
    egui::IconData { rgba: rgba.into_raw(), width: 64, height: 64 }
}

fn main() -> eframe::Result {
    let mut arguments = std::env::args_os().skip(1);
    let mut screenshot = None;
    while let Some(argument) = arguments.next() {
        if argument == "--screenshot" {
            screenshot = Some(PathBuf::from(arguments.next().expect("--screenshot requires a PNG file")));
        }
    }
    let icon = load_icon();
    let mut viewport = egui::ViewportBuilder::default().with_inner_size(DEFAULT_THEME.window_size(true) * GADGET_SCALE).with_taskbar(false).with_decorations(false).with_resizable(false).with_transparent(true).with_icon(icon.clone()).with_title(APP_NAME);
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        { viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom); }
    }
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, multisampling: 4, ..Default::default() };
    eframe::run_native(APP_NAME, options, Box::new(move |creation| Ok(Box::new(Monitor::new(creation, icon, screenshot)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMenuItemCount, GetMenuState, GetMenuStringW, MF_BYPOSITION,
    };

    #[test]
    fn windows_menu_has_the_requested_order_and_selection() {
        for (large, theme, topmost) in [(true, Theme::Rings, false), (false, Theme::Classic, true)] {
            let menu = create_widget_menu(large, theme, topmost).expect("Windows popup menu");
            let items = unsafe { GetMenuItemCount(menu) };
            let rows: Vec<_> = (0..items as u32)
                .map(|index| {
                    let mut label = [0u16; 128];
                    let (len, flags) = unsafe {
                        (
                            GetMenuStringW(menu, index, label.as_mut_ptr(), label.len() as i32, MF_BYPOSITION),
                            GetMenuState(menu, index, MF_BYPOSITION),
                        )
                    };
                    (String::from_utf16_lossy(&label[..len as usize]), flags)
                })
                .collect();
            unsafe { DestroyMenu(menu) };

            assert_eq!(
                rows.iter().map(|(label, _)| label.as_str()).collect::<Vec<_>>(),
                [
                    "Dimensione grande", "Dimensione piccola", "", "Classic", "Glass Rings", "",
                    if topmost { "☑ Sempre in primo piano" } else { "☐ Sempre in primo piano" },
                    "", "Chiudi",
                ],
            );
            for index in [2, 5, 7] {
                assert_ne!(rows[index].1 & MF_SEPARATOR, 0);
            }
            for (index, checked) in [(0, large), (1, !large), (3, theme == Theme::Classic), (4, theme == Theme::Rings)] {
                assert_eq!(rows[index].1 & MF_CHECKED != 0, checked);
            }
        }
    }

    fn click_control(target: Pos2, tray_ready: bool) -> Vec<ViewportCommand> {
        let context = egui::Context::default();
        let bounds = Rect::from_min_size(Pos2::ZERO, DEFAULT_THEME.window_size(true));
        let ((cpu_center, _), _) = DEFAULT_THEME.dials(bounds, true);
        let mut commands = Vec::new();
        let stages = [
            vec![egui::Event::PointerMoved(cpu_center)],
            vec![egui::Event::PointerMoved(target)],
            vec![egui::Event::PointerButton { pos: target, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }],
            vec![egui::Event::PointerButton { pos: target, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }],
        ];
        for events in stages {
            let input = egui::RawInput { screen_rect: Some(bounds), events, ..Default::default() };
            let output = context.run(input, |context| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(context, |ui| {
                    let bounds = ui.max_rect();
                    ui.allocate_rect(bounds, Sense::click_and_drag());
                    let close = Rect::from_min_size(bounds.right_top() + Vec2::new(-18.0, 1.0), Vec2::splat(16.0));
                    draw_controls(ui, close, close.translate(Vec2::new(-18.0, 0.0)), tray_ready, pointer_near_gadget(context, bounds));
                });
            });
            for viewport in output.viewport_output.into_values() { commands.extend(viewport.commands); }
        }
        commands
    }

    #[test]
    fn close_remains_clickable_over_the_drag_surface() {
        let target = Pos2::new(DEFAULT_THEME.window_size(true).x - 10.0, 9.0);
        assert!(click_control(target, true).iter().any(|command| matches!(command, ViewportCommand::Close)));
    }

    #[test]
    fn underscore_hides_without_closing() {
        let target = Pos2::new(DEFAULT_THEME.window_size(true).x - 28.0, 9.0);
        let commands = click_control(target, true);
        assert!(commands.iter().any(|command| matches!(command, ViewportCommand::Visible(false))));
        assert!(!commands.iter().any(|command| matches!(command, ViewportCommand::Close)));
    }

    #[test]
    fn missing_tray_never_hides_the_only_window() {
        let target = Pos2::new(DEFAULT_THEME.window_size(true).x - 28.0, 9.0);
        assert!(!click_control(target, false).iter().any(|command| matches!(command, ViewportCommand::Visible(false))));
    }

    #[test]
    fn controls_follow_pointer_without_disappearing_over_buttons() {
        let context = egui::Context::default();
        let bounds = Rect::from_min_size(Pos2::ZERO, DEFAULT_THEME.window_size(true));
        let ((cpu_center, _), _) = DEFAULT_THEME.dials(bounds, true);
        for (events, expected) in [
            (vec![], false),
            (vec![egui::Event::PointerMoved(cpu_center)], true),
            (vec![egui::Event::PointerMoved(bounds.right_top() + Vec2::new(-10.0, 9.0))], true),
            (vec![egui::Event::PointerGone], false),
        ] {
            let _ = context.run(egui::RawInput { screen_rect: Some(bounds), events, ..Default::default() }, |context| {
                assert_eq!(pointer_near_gadget(context, bounds), expected);
            });
        }
    }
}
