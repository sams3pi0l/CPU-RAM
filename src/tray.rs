use eframe::egui::{Context, IconData, ViewportCommand};
use std::{ptr::{null, null_mut}, sync::mpsc, thread};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const CALLBACK: u32 = WM_APP + 1;

pub struct Tray {
    window: usize,
    thread: Option<thread::JoinHandle<()>>,
}

struct State {
    context: Context,
    monitor_window: usize,
    notification: NOTIFYICONDATAW,
    taskbar_created: u32,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn restore(context: &Context, window: usize) {
    context.send_viewport_cmd(ViewportCommand::Visible(true));
    context.send_viewport_cmd(ViewportCommand::Minimized(false));
    context.send_viewport_cmd(ViewportCommand::Focus);
    unsafe {
        ShowWindowAsync(window as HWND, SW_RESTORE);
        SetForegroundWindow(window as HWND);
    }
    context.request_repaint();
}

fn close(context: &Context, window: usize) {
    context.send_viewport_cmd(ViewportCommand::Visible(true));
    context.send_viewport_cmd(ViewportCommand::Minimized(false));
    context.send_viewport_cmd(ViewportCommand::Close);
    unsafe {
        ShowWindowAsync(window as HWND, SW_SHOWNOACTIVATE);
        PostMessageW(window as HWND, WM_CLOSE, 0, 0);
    }
    context.request_repaint();
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, word: WPARAM, parameter: LPARAM) -> LRESULT {
    unsafe {
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut State;
        if !state.is_null() {
            let state = &*state;
            if message == state.taskbar_created {
                Shell_NotifyIconW(NIM_ADD, &state.notification);
                return 0;
            }
            if message == CALLBACK {
                match parameter as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => restore(&state.context, state.monitor_window),
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        let menu = CreatePopupMenu();
                        if !menu.is_null() {
                            AppendMenuW(menu, MF_STRING, 1, wide("Mostra monitor").as_ptr());
                            AppendMenuW(menu, MF_SEPARATOR, 0, null());
                            AppendMenuW(menu, MF_STRING, 2, wide("Chiudi").as_ptr());
                            let mut point = POINT::default();
                            GetCursorPos(&mut point);
                            SetForegroundWindow(window);
                            let selected = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, 0, window, null());
                            DestroyMenu(menu);
                            PostMessageW(window, WM_NULL, 0, 0);
                            match selected {
                                1 => restore(&state.context, state.monitor_window),
                                2 => close(&state.context, state.monitor_window),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                return 0;
            }
        }
        if message == WM_CLOSE {
            DestroyWindow(window);
            return 0;
        }
        if message == WM_DESTROY {
            PostQuitMessage(0);
            return 0;
        }
        DefWindowProcW(window, message, word, parameter)
    }
}

impl Tray {
    pub fn new(context: Context, icon: IconData, monitor_window: usize) -> Result<Self, String> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || unsafe {
            let instance = GetModuleHandleW(null());
            let class_name = wide("CpuRamTrayHost");
            let class = WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, lpszClassName: class_name.as_ptr(), ..Default::default() };
            if RegisterClassW(&class) == 0 {
                let _ = sender.send(Err("Impossibile inizializzare l'icona di notifica".to_owned()));
                return;
            }
            let window = CreateWindowExW(0, class_name.as_ptr(), wide(&format!("{} - notifiche", super::APP_NAME)).as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
            if window.is_null() {
                UnregisterClassW(class_name.as_ptr(), instance);
                let _ = sender.send(Err("Impossibile creare l'icona di notifica".to_owned()));
                return;
            }
            let mut bgra = icon.rgba;
            for pixel in bgra.chunks_exact_mut(4) { pixel.swap(0, 2); }
            let mask = vec![0u8; (icon.width as usize).div_ceil(16) * 2 * icon.height as usize];
            let handle = CreateIcon(instance, icon.width as i32, icon.height as i32, 1, 32, mask.as_ptr(), bgra.as_ptr());
            let mut notification = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: window,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: CALLBACK,
                hIcon: handle,
                ..Default::default()
            };
            let tooltip = wide(&format!("{} - clic per mostrare", super::APP_NAME));
            notification.szTip[..tooltip.len()].copy_from_slice(&tooltip);
            if handle.is_null() || Shell_NotifyIconW(NIM_ADD, &notification) == 0 {
                if !handle.is_null() { DestroyIcon(handle); }
                DestroyWindow(window);
                UnregisterClassW(class_name.as_ptr(), instance);
                let _ = sender.send(Err("Icona di notifica non disponibile: il monitor resta visibile".to_owned()));
                return;
            }
            let mut state = Box::new(State { context, monitor_window, notification, taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) });
            SetWindowLongPtrW(window, GWLP_USERDATA, (&mut *state as *mut State) as isize);
            if sender.send(Ok(window as usize)).is_ok() {
                let mut message = MSG::default();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            } else {
                DestroyWindow(window);
            }
            Shell_NotifyIconW(NIM_DELETE, &state.notification);
            DestroyIcon(handle);
            UnregisterClassW(class_name.as_ptr(), instance);
        });
        match receiver.recv() {
            Ok(Ok(window)) => Ok(Self { window, thread: Some(worker) }),
            result => {
                let _ = worker.join();
                Err(result.ok().and_then(Result::err).unwrap_or_else(|| "Icona di notifica non disponibile".to_owned()))
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0); }
        if let Some(worker) = self.thread.take() { let _ = worker.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{sync::{Arc, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
    use winit::platform::windows::EventLoopBuilderExtWindows;

    struct IdleApp;

    impl eframe::App for IdleApp {
        fn update(&mut self, _context: &Context, _frame: &mut eframe::Frame) {}
    }

    fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if condition() { return true; }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn hidden_eframe_window_restores_and_closes_without_periodic_repainting() {
        let completed = Arc::new(AtomicBool::new(false));
        let watchdog_completed = completed.clone();
        let watchdog = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                if watchdog_completed.load(Ordering::SeqCst) { return; }
                thread::sleep(Duration::from_millis(20));
            }
            eprintln!("Hidden-window regression test stalled: native event loop did not exit");
            std::process::exit(1);
        });
        let (sender, receiver) = mpsc::sync_channel(1);
        let options = eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1.0, 1.0]).with_position([-32000.0, -32000.0]).with_visible(false).with_active(false).with_decorations(false).with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom),
            renderer: eframe::Renderer::Glow,
            event_loop_builder: Some(Box::new(|builder| { builder.with_any_thread(true); })),
            ..Default::default()
        };
        let result = eframe::run_native("Hidden-window regression test", options, Box::new(move |creation| {
            let window = match creation.window_handle()?.as_raw() {
                RawWindowHandle::Win32(handle) => handle.hwnd.get() as usize,
                _ => panic!("Win32 handle required"),
            };
            let context = creation.egui_ctx.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(150));
                context.send_viewport_cmd(ViewportCommand::Visible(false));
                context.request_repaint();
                let initially_hidden = wait_until(|| unsafe { IsWindowVisible(window as HWND) == 0 });
                eprintln!("Initially hidden: {initially_hidden}");
                restore(&context, window);
                let restored = wait_until(|| unsafe { IsWindowVisible(window as HWND) != 0 });
                eprintln!("Restored: {restored}");
                context.send_viewport_cmd(ViewportCommand::Visible(false));
                context.request_repaint();
                let hidden_again = wait_until(|| unsafe { IsWindowVisible(window as HWND) == 0 });
                eprintln!("Hidden again: {hidden_again}");
                close(&context, window);
                let closed = wait_until(|| unsafe { IsWindow(window as HWND) == 0 });
                eprintln!("Closed: {closed}");
                let _ = sender.send((initially_hidden, restored, hidden_again, closed));
            });
            Ok(Box::new(IdleApp))
        }));
        completed.store(true, Ordering::SeqCst);
        watchdog.join().unwrap();
        result.unwrap();
        let states = receiver.recv_timeout(Duration::from_secs(4)).unwrap();
        assert_eq!(states, (true, true, true, true), "initially hidden, restored, hidden again, closed");
    }

    #[test]
    fn restore_shows_unminimizes_and_focuses() {
        let context = Context::default();
        restore(&context, 0);
        let output = context.run(Default::default(), |_| {});
        let commands = &output.viewport_output[&eframe::egui::ViewportId::ROOT].commands;
        assert!(commands.iter().any(|command| matches!(command, ViewportCommand::Visible(true))));
        assert!(commands.iter().any(|command| matches!(command, ViewportCommand::Minimized(false))));
        assert!(commands.iter().any(|command| matches!(command, ViewportCommand::Focus)));
    }

    #[test]
    fn close_is_requested_without_an_update_pass() {
        let context = Context::default();
        close(&context, 0);
        let output = context.run(Default::default(), |_| {});
        assert!(output.viewport_output[&eframe::egui::ViewportId::ROOT].commands.iter().any(|command| matches!(command, ViewportCommand::Close)));
    }
}
