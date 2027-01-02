#![windows_subsystem = "windows"]

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

const VST3_BIN: &[u8] =
    include_bytes!("../../../../target/bundled/granos.vst3/Contents/x86_64-win/granos.vst3");
const CLAP_BIN: &[u8] = include_bytes!("../../../../target/bundled/granos.clap");

const VST3_DIR: &str = r"C:\Program Files\Common Files\VST3";
const CLAP_DIR: &str = r"C:\Program Files\Common Files\CLAP";
const LEGACY_VST3: &[&str] = &["ofv_grain.vst3", "grano.vst3"];

const MB_OK: u32 = 0x0000_0000;
const MB_OKCANCEL: u32 = 0x0000_0001;
const MB_ICONINFORMATION: u32 = 0x0000_0040;
const MB_ICONERROR: u32 = 0x0000_0010;
const IDOK: i32 = 1;
const SW_SHOWNORMAL: i32 = 1;
const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_INFINITE: u32 = 0xFFFF_FFFF;

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, u_type: u32) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: *mut core::ffi::c_void,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        n_show: i32,
    ) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut core::ffi::c_void;
    fn WaitForSingleObject(handle: *mut core::ffi::c_void, milliseconds: u32) -> u32;
    fn CloseHandle(handle: *mut core::ffi::c_void) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn msgbox(title: &str, body: &str, flags: u32) -> i32 {
    let t = wide(title);
    let b = wide(body);
    unsafe { MessageBoxW(ptr::null_mut(), b.as_ptr(), t.as_ptr(), flags) }
}

fn can_write_dir(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".granos_write_test");
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn relaunch_elevated(auto_update: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let op = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = if auto_update {
        wide("--elevated --auto-update")
    } else {
        wide("--elevated")
    };
    let res = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    res > 32
}

fn wait_for_process_exit(pid: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if !handle.is_null() {
            let _ = WaitForSingleObject(handle, WAIT_INFINITE);
            let _ = CloseHandle(handle);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(600));
}

fn is_auto_update_disabled_in_prefs() -> bool {
    let Ok(appdata) = std::env::var("APPDATA") else {
        return false;
    };
    let prefs = Path::new(&appdata)
        .join("OFV Audio")
        .join("ofv_grain")
        .join("prefs.json");
    let Ok(raw) = fs::read_to_string(prefs) else {
        return false;
    };
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("\"auto_update\":false")
}

fn install_all_with_retries(retries: usize) -> io::Result<()> {
    let mut last_err = None;
    for attempt in 0..=retries {
        match install_all() {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_err = Some(err);
                if attempt < retries {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::new(io::ErrorKind::Other, "Install failed")))
}

fn install_all() -> io::Result<()> {
    let vst3_root = Path::new(VST3_DIR);
    fs::create_dir_all(vst3_root)?;

    for old in LEGACY_VST3 {
        let lp = vst3_root.join(old);
        if lp.exists() {
            let _ = fs::remove_dir_all(&lp);
        }
    }

    let bundle_dir = vst3_root.join("granos.vst3");
    let bin_dir = bundle_dir.join("Contents").join("x86_64-win");
    fs::create_dir_all(&bin_dir)?;
    let vst3_path = bin_dir.join("granos.vst3");
    fs::write(&vst3_path, VST3_BIN)?;

    let clap_root = Path::new(CLAP_DIR);
    fs::create_dir_all(clap_root)?;
    let clap_path = clap_root.join("granos.clap");
    fs::write(&clap_path, CLAP_BIN)?;

    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let elevated = args.iter().any(|a| a == "--elevated");
    let mut auto_update = args.iter().any(|a| a == "--auto-update");
    let mut wait_pid: Option<u32> = None;
    for i in 0..args.len() {
        if args[i] == "--wait-pid" {
            if let Some(val) = args.get(i + 1) {
                wait_pid = val.parse::<u32>().ok();
            }
        }
    }

    let title = "granos by ofv — Installer / Instalador (Windows x64)";

    if !elevated {
        if let Some(pid) = wait_pid {
            wait_for_process_exit(pid);
            if is_auto_update_disabled_in_prefs() {
                return;
            }
            auto_update = true;
        }
    }

    if !elevated && !auto_update {
        let prompt = "This will install granos by ofv v0.3.0 (VST3 + CLAP) into:\n\
            • C:\\Program Files\\Common Files\\VST3\\granos.vst3\n\
            • C:\\Program Files\\Common Files\\CLAP\\granos.clap\n\n\
            Close your DAW before continuing.\n\
            Cierra tu DAW antes de continuar.";
        if msgbox(title, prompt, MB_OKCANCEL | MB_ICONINFORMATION) != IDOK {
            return;
        }
    }

    if !elevated && !can_write_dir(Path::new(VST3_DIR)) {
        if relaunch_elevated(auto_update) {
            return;
        }
        msgbox(
            title,
            "Administrator permission is required to write to Program Files.\n\
            Se requieren permisos de administrador para instalar en Program Files.",
            MB_OK | MB_ICONERROR,
        );
        return;
    }

    let retries = if auto_update { 6 } else { 0 };
    match install_all_with_retries(retries) {
        Ok(()) => {
            if !auto_update {
                msgbox(
                    title,
                    "granos by ofv v0.3.0 installed successfully!\n\
                    Rescan plugins in your DAW to use it.\n\n\
                    ¡granos by ofv v0.3.0 instalado correctamente!\n\
                    Vuelve a escanear plugins en tu DAW.",
                    MB_OK | MB_ICONINFORMATION,
                );
            }
        }
        Err(err) => {
            let msg = format!(
                "Could not install granos by ofv ({err}).\n\
                Make sure your DAW is closed and try again.\n\n\
                No se pudo instalar granos by ofv. Cierra tu DAW e inténtalo de nuevo."
            );
            msgbox(title, &msg, MB_OK | MB_ICONERROR);
        }
    }
}
