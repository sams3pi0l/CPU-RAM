use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect},
    UI::WindowsAndMessaging::{
        GetWindowRect, IsIconic, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    },
};

pub struct WindowPosition {
    window: HWND,
    path: PathBuf,
    saved: Option<(i32, i32)>,
    last_check: Instant,
}

impl WindowPosition {
    pub fn restore(window: HWND) -> Option<Self> {
        let directory = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        let path = directory.join("CPU-RAM").join("position.txt");
        let saved = read_position(&path).filter(|&(x, y)| {
            let Some(rect) = window_rect(window) else {
                return false;
            };
            let target = RECT {
                left: x,
                top: y,
                right: x.saturating_add(rect.right - rect.left),
                bottom: y.saturating_add(rect.bottom - rect.top),
            };
            unsafe {
                !MonitorFromRect(&target, MONITOR_DEFAULTTONULL).is_null()
                    && SetWindowPos(
                        window,
                        std::ptr::null_mut(),
                        x,
                        y,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                    ) != 0
            }
        });
        Some(Self {
            window,
            path,
            saved,
            last_check: Instant::now(),
        })
    }

    pub fn update(&mut self) {
        if self.last_check.elapsed() >= Duration::from_secs(1) {
            self.last_check = Instant::now();
            self.save();
        }
    }

    pub fn save(&mut self) {
        let Some(rect) = window_rect(self.window) else {
            return;
        };
        let position = (rect.left, rect.top);
        if self.saved != Some(position) && write_position(&self.path, position).is_ok() {
            self.saved = Some(position);
        }
    }
}

fn window_rect(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { (IsIconic(window) == 0 && GetWindowRect(window, &mut rect) != 0).then_some(rect) }
}

fn read_position(path: &Path) -> Option<(i32, i32)> {
    let contents = fs::read_to_string(path).ok()?;
    let (x, y) = contents.trim().split_once(' ')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn write_position(path: &Path, (x, y): (i32, i32)) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().expect("Position file has a parent directory"))?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, format!("{x} {y}\n"))?;
    fs::rename(temporary, path)
}
