use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/paper.ico");
    for bin in ["paper", "paper-cli"] {
        let resource = format!("assets/{bin}.rc");
        println!("cargo:rerun-if-changed={resource}");
        if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
            continue;
        }
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
        let file = out.join(format!("{bin}.{}", if msvc { "res" } else { "o" }));
        let mut cmd = if msvc {
            let mut cmd = Command::new(env::var_os("RC").unwrap_or_else(|| "rc.exe".into()));
            cmd.arg("/nologo")
                .arg(format!("/fo{}", file.display()))
                .arg(&resource);
            cmd
        } else {
            let mut cmd = Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()));
            cmd.args(["-i", &resource, "-O", "coff", "-o"]).arg(&file);
            cmd
        };
        assert!(
            cmd.status()
                .expect("Could not start Windows resource compiler")
                .success(),
            "Windows resource embedding failed for {bin}"
        );
        println!("cargo:rustc-link-arg-bin={bin}={}", file.display());
    }
}
