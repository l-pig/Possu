fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(feature = "distribution")]
    manifest();
}

#[cfg(feature = "distribution")]
fn manifest() {
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::Path};
    let root = Path::new("../..");
    let list = root.join("packaging/windows/assets.txt");
    println!("cargo::rerun-if-changed={}", list.display());
    let mut entries = Vec::new();
    for line in fs::read_to_string(list).unwrap().lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (source, dest) = line.split_once('|').unwrap();
        if let Some(folder) = source.strip_suffix("*.svg") {
            let path = root.join(folder);
            println!("cargo::rerun-if-changed={}", path.display());
            for file in fs::read_dir(path).unwrap() {
                let name = file.unwrap().file_name().into_string().unwrap();
                if name.ends_with(".svg") {
                    entries.push((source.replace("*.svg", &name), dest.replace("*.svg", &name)));
                }
            }
        } else {
            entries.push((source.to_owned(), dest.to_owned()));
        }
    }
    entries.sort();
    println!("cargo:rerun-if-env-changed=POSSU_UPDATE_PUBLIC");
    let signed = env::var_os("POSSU_UPDATE_PUBLIC").is_some();
    let mut code = String::from("&[\n");
    for (source, dest) in entries {
        let path = root.join(&source);
        println!("cargo::rerun-if-changed={}", path.display());
        let bytes = if signed {
            Vec::new()
        } else {
            fs::read(path).unwrap()
        };
        let hash: [u8; 32] = Sha256::digest(&bytes).into();
        code.push_str(&format!(
            "({source:?},{dest:?},{},{hash:?}),\n",
            bytes.len()
        ));
    }
    code.push(']');
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("assets.rs"),
        code,
    )
    .unwrap();
}
