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

fn relaunch_elevated() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let op = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide("--elevated");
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
    let elevated = std::env::args().any(|a| a == "--elevated");
    let title = "granos — Installer / Instalador (Windows x64)";

    if !elevated {
        let prompt = "This will install granos v0.1.0 (VST3 + CLAP) into:\n\
            • C:\\Program Files\\Common Files\\VST3\\granos.vst3\n\
            • C:\\Program Files\\Common Files\\CLAP\\granos.clap\n\n\
            Close FL Studio / Ableton Live before continuing.\n\
            Cierra FL Studio / Ableton Live antes de continuar.";
        if msgbox(title, prompt, MB_OKCANCEL | MB_ICONINFORMATION) != IDOK {
            return;
        }
    }

    if !elevated && !can_write_dir(Path::new(VST3_DIR)) {
        if relaunch_elevated() {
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

    match install_all() {
        Ok(()) => {
            msgbox(
                title,
                "granos v0.1.0 installed successfully!\n\
                Rescan plugins in FL Studio or Ableton Live to use it.\n\n\
                ¡granos v0.1.0 instalado correctamente!\n\
                Vuelve a escanear plugins en FL Studio o Ableton Live.",
                MB_OK | MB_ICONINFORMATION,
            );
        }
        Err(err) => {
            let msg = format!(
                "Could not install granos ({err}).\n\
                Make sure FL Studio / Ableton Live is closed and try again.\n\n\
                No se pudo instalar granos. Cierra FL Studio / Ableton Live e inténtalo de nuevo."
            );
            msgbox(title, &msg, MB_OK | MB_ICONERROR);
        }
    }
}
