use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread;
use std::time::Duration;

extern "C" {
    fn ioctl(fd: std::ffi::c_int, request: std::ffi::c_ulong, ...) -> std::ffi::c_int;
}

const EV_SW: u16 = 0x05;
const SW_TABLET_MODE: usize = 0x01;
const EVIOCGSW_8: std::ffi::c_ulong =
    (2 << 30) | (8 << 16) | ((b'E' as std::ffi::c_ulong) << 8) | 0x1b;
const EVIOCGBIT_SW_8: std::ffi::c_ulong =
    (2 << 30) | (8 << 16) | ((b'E' as std::ffi::c_ulong) << 8) | (0x20 + EV_SW as std::ffi::c_ulong);

#[repr(C)]
struct InputEvent {
    tv_sec: i64,
    tv_usec: i64,
    type_: u16,
    code: u16,
    value: i32,
}

fn bit_is_set(buf: &[u8; 8], bit: usize) -> bool {
    (buf[bit / 8] & (1 << (bit % 8))) != 0
}

pub fn find_tablet_switch() -> Option<(PathBuf, bool)> {
    let entries = fs::read_dir("/sys/class/input").ok()?;
    let mut dirs: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    dirs.sort();
    for dir in dirs {
        let Some(fname) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.starts_with("input") {
            continue;
        }
        let name = fs::read_to_string(dir.join("name"))
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let Ok(subs) = fs::read_dir(&dir) else {
            continue;
        };
        for sub in subs.filter_map(|e| e.ok().map(|e| e.path())) {
            let Some(ev) = sub.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !ev.starts_with("event") {
                continue;
            }
            let dev_path = PathBuf::from(format!("/dev/input/{ev}"));
            let Ok(file) = File::open(&dev_path) else {
                continue;
            };
            let mut caps = [0u8; 8];
            let has_sw = unsafe { ioctl(file.as_raw_fd(), EVIOCGBIT_SW_8, caps.as_mut_ptr()) } >= 0
                && bit_is_set(&caps, SW_TABLET_MODE);
            if has_sw || name.contains("tablet mode") || name.contains("tabletmode") {
                let mut state_bits = [0u8; 8];
                let tablet_now =
                    unsafe { ioctl(file.as_raw_fd(), EVIOCGSW_8, state_bits.as_mut_ptr()) } >= 0
                        && bit_is_set(&state_bits, SW_TABLET_MODE);
                return Some((dev_path, tablet_now));
            }
        }
    }
    None
}

pub fn spawn_watcher(
    initial: Option<(PathBuf, bool)>,
    tablet_flag: Arc<AtomicBool>,
    on_change: impl Fn(bool) + Send + 'static,
) {
    if let Some((_, now)) = &initial {
        tablet_flag.store(*now, Ordering::Relaxed);
    }
    let Some((dev_path, _)) = initial else {
        return;
    };
    thread::spawn(move || loop {
        match File::open(&dev_path) {
            Ok(mut file) => {
                let mut buf = [0u8; std::mem::size_of::<InputEvent>()];
                while file.read_exact(&mut buf).is_ok() {
                    let ev = unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const InputEvent) };
                    if ev.type_ == EV_SW && ev.code as usize == SW_TABLET_MODE {
                        let next = ev.value != 0;
                        let prev = tablet_flag.swap(next, Ordering::Relaxed);
                        if prev != next {
                            on_change(next);
                        }
                    }
                }
            }
            Err(_) => thread::sleep(Duration::from_secs(5)),
        }
        thread::sleep(Duration::from_millis(500));
    });
}

pub fn socket_path() -> PathBuf {
    let base = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    base.join("nami-osk")
}
