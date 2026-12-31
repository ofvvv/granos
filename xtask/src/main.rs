#[cfg(target_os = "windows")]
use std::fs;
#[cfg(target_os = "windows")]
use std::io;
#[cfg(target_os = "windows")]
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
const VST3_BUNDLE_NAME: &str = "granos.vst3";
#[cfg(target_os = "windows")]
const LEGACY_VST3_BUNDLES: &[&str] = &["ofv_grain.vst3", "grano.vst3"];
#[cfg(target_os = "windows")]
const WINDOWS_VST3_DIR: &str = r"C:\Program Files\Common Files\VST3";

#[cfg(target_os = "windows")]
fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn find_workspace_root() -> Option<PathBuf> {
    let mut cur = std::env::current_dir().ok()?;
    loop {
        let manifest = cur.join("Cargo.toml");
        if manifest.is_file() {
            if let Ok(text) = fs::read_to_string(&manifest) {
                if text.contains("[workspace]") {
                    return Some(cur);
                }
            }
        }
        if !cur.pop() {
            break;
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn install_vst3_windows() {
    let Some(root) = find_workspace_root() else {
        eprintln!("[deploy] No se pudo detectar la raíz del workspace para instalar el VST3.");
        return;
    };

    let src = root.join("target").join("bundled").join(VST3_BUNDLE_NAME);
    if !src.exists() {
        eprintln!("[deploy] No se encontró el bundle VST3 en {}", src.display());
        return;
    }

    let dst_root = PathBuf::from(WINDOWS_VST3_DIR);
    let dst = dst_root.join(VST3_BUNDLE_NAME);

    if !dst_root.exists() {
        if let Err(err) = fs::create_dir_all(&dst_root) {
            eprintln!(
                "[deploy] AVISO: No se pudo crear {} ({err}). Copia manualmente desde {}.",
                dst_root.display(),
                src.display()
            );
            return;
        }
    }

    for old_name in LEGACY_VST3_BUNDLES {
        let legacy = dst_root.join(old_name);
        if legacy.exists() {
            let _ = fs::remove_dir_all(&legacy);
        }
    }

    if dst.exists() {
        if let Err(err) = fs::remove_dir_all(&dst) {
            eprintln!(
                "[deploy] AVISO: No se pudo reemplazar {} ({err}).\n\
                 Probablemente FL Studio tiene cargado el plugin. Cierra FL Studio (o quita la instancia) y vuelve a ejecutar `cargo xtask deploy`.",
                dst.display()
            );
            return;
        }
    }

    match copy_dir_recursive(&src, &dst) {
        Ok(()) => {
            println!("[deploy] VST3 instalado automáticamente en: {}", dst.display());
        }
        Err(err) => {
            eprintln!(
                "[deploy] AVISO: Error copiando {} -> {} ({err}).\n\
                 Cierra FL Studio si el archivo está en uso o verifica permisos de la carpeta VST3.",
                src.display(),
                dst.display()
            );
        }
    }
}

fn main() -> nih_plug_xtask::Result<()> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(target_os = "windows")]
    let no_install = raw_args.iter().any(|a| a == "--no-install");
    let filtered: Vec<String> = raw_args
        .into_iter()
        .filter(|a| a != "--no-install")
        .collect();

    let (is_bundle, xtask_args) = match filtered.first().map(|s| s.as_str()) {
        Some("deploy") => (
            true,
            vec![
                "bundle".to_string(),
                "ofv_grain".to_string(),
                "--release".to_string(),
            ],
        ),
        Some("bundle") | Some("bundle-universal") => (true, filtered),
        _ => (false, filtered),
    };

    nih_plug_xtask::main_with_args("cargo xtask", xtask_args)?;

    #[cfg(target_os = "windows")]
    if is_bundle && !no_install {
        install_vst3_windows();
    }
    #[cfg(not(target_os = "windows"))]
    let _ = is_bundle;

    Ok(())
}
