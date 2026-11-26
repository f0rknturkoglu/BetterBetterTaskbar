use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    let target = env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }

    let out_dir = env::var("OUT_DIR").unwrap_or_default();
    if out_dir.is_empty() {
        return;
    }

    let rc_path = Path::new(&out_dir).join("app.rc");
    let manifest_path = Path::new("app.manifest")
        .canonicalize()
        .unwrap_or_else(|_| Path::new("app.manifest").to_path_buf());
    let manifest_str = manifest_path.to_string_lossy().replace('\\', "/");
    let rc_content = format!("1 24 \"{}\"\n", manifest_str);
    if std::fs::write(&rc_path, rc_content).is_err() {
        return;
    }

    let res_obj = Path::new(&out_dir).join("app.res.o");
    if let Ok(status) = Command::new("windres")
        .arg(&rc_path)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&res_obj)
        .status()
    {
        if status.success() {
            println!("cargo:rustc-link-arg={}", res_obj.display());
        }
    }
}
