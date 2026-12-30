use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        println!("cargo::error=Possu 仅支持 Windows，请使用 Windows 目标构建。");
        return;
    }
    if !cfg!(feature = "desktop-core") {
        return;
    }
    println!("cargo:rerun-if-changed=assets/possu.rc");
    println!("cargo:rerun-if-changed=assets/possu.ico");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let resource = out.join(if msvc { "possu.res" } else { "possu.o" });
    let result = if msvc {
        Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&resource)
            .arg("assets/possu.rc")
            .status()
    } else {
        let tool = if env::consts::OS == "windows" {
            "windres".to_owned()
        } else {
            format!(
                "{}-w64-mingw32-windres",
                env::var("CARGO_CFG_TARGET_ARCH").unwrap()
            )
        };
        Command::new(tool)
            .args(if cfg!(windows) {
                vec![]
            } else {
                vec!["--preprocessor=cat"]
            })
            .args(["-O", "coff", "-i", "assets/possu.rc", "-o"])
            .arg(&resource)
            .status()
    };
    match result {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bin=possu={}", resource.display())
        }
        _ => println!(
            "cargo:warning=Could not compile Possu icon. Install the Windows SDK resource compiler or MinGW windres."
        ),
    }
}
