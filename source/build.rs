use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/paperflow.ico");
    println!("cargo:rerun-if-changed=assets/paperflow.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let file = out.join(if msvc {
        "paperflow.res"
    } else {
        "paperflow-icon.o"
    });
    let mut cmd = if msvc {
        let mut cmd = Command::new(env::var_os("RC").unwrap_or_else(|| "rc.exe".into()));
        cmd.arg("/nologo")
            .arg(format!("/fo{}", file.display()))
            .arg("assets/paperflow.rc");
        cmd
    } else {
        let mut cmd = Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()));
        cmd.args(["-i", "assets/paperflow.rc", "-O", "coff", "-o"])
            .arg(&file);
        cmd
    };
    assert!(
        cmd.status()
            .expect("Could not start Windows icon resource compiler")
            .success(),
        "Windows icon embedding failed"
    );
    println!("cargo:rustc-link-arg-bins={}", file.display());
}
