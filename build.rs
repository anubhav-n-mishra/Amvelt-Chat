use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/amvelt.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let ico = fs::canonicalize("assets/amvelt.ico").unwrap();
    let rc = output.join("amvelt.rc");
    let path = ico.to_string_lossy();
    let path = path
        .strip_prefix(r"\\?\")
        .unwrap_or(&path)
        .replace('\\', "/");
    fs::write(&rc, format!("1 ICON \"{path}\"\n")).unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let object = output.join(if msvc { "amvelt.res" } else { "amvelt.o" });
    let status = if msvc {
        Command::new("rc.exe")
            .arg("/nologo")
            .arg("/fo")
            .arg(&object)
            .arg(&rc)
            .status()
    } else {
        Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()))
            .arg(&rc)
            .arg(&object)
            .status()
    }
    .expect("Windows resource compiler required (windres or rc.exe)");
    assert!(status.success(), "Could not embed Amvelt icon");
    println!("cargo:rustc-link-arg-bin=amvelt-chats={}", object.display());
}
