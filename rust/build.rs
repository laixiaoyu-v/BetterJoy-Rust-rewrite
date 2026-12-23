use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let icon = manifest.join("Icons").join("betterjoyforcemu_icon.ico");
    let cross = manifest.join("Icons").join("cross.bmp");
    let pro4 = manifest.join("Icons").join("pro_4.bmp");
    let pro2 = manifest.join("Icons").join("pro_2.bmp");
    let pro1 = manifest.join("Icons").join("pro_1.bmp");
    let pro0 = manifest.join("Icons").join("pro_0.bmp");
    let rc = out.join("betterjoy.rc");
    let res = out.join("betterjoy.res");
    let escaped = icon
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let bitmap_resource = |id: u8, path: &PathBuf| {
        format!(
            "{id} BITMAP \"{}\"\n",
            path.to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
        )
    };
    std::fs::write(
        &rc,
        format!(
            "1 ICON \"{escaped}\"\n{}{}{}{}{}",
            bitmap_resource(2, &pro4),
            bitmap_resource(3, &cross),
            bitmap_resource(4, &pro2),
            bitmap_resource(5, &pro1),
            bitmap_resource(6, &pro0),
        ),
    )
    .expect("write BetterJoy resource script");

    let compiler = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("WindowsSdkDir").map(|sdk| {
                PathBuf::from(sdk)
                    .join("bin")
                    .join(env::var("WindowsSDKVersion").unwrap_or_default())
                    .join("x64")
                    .join("rc.exe")
            })
        })
        .filter(|path| path.is_file())
        .or_else(|| {
            let kits = PathBuf::from(env::var_os("ProgramFiles(x86)")?)
                .join("Windows Kits")
                .join("10")
                .join("bin");
            let mut versions: Vec<_> = std::fs::read_dir(kits)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .collect();
            versions.sort();
            versions
                .into_iter()
                .rev()
                .map(|version| version.join("x64").join("rc.exe"))
                .find(|path| path.is_file())
        })
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let status = Command::new(compiler)
        .arg("/nologo")
        .arg(format!("/fo{}", res.display()))
        .arg(&rc)
        .status()
        .expect("Windows resource compiler rc.exe is required to embed the BetterJoy icon");
    assert!(
        status.success(),
        "failed to compile BetterJoy icon resource"
    );

    println!("cargo:rustc-link-arg-bin=betterjoy={}", res.display());
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed={}", pro4.display());
    println!("cargo:rerun-if-changed={}", pro2.display());
    println!("cargo:rerun-if-changed={}", pro1.display());
    println!("cargo:rerun-if-changed={}", pro0.display());
    println!("cargo:rerun-if-changed={}", cross.display());
}
