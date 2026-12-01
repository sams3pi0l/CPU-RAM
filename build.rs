use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").expect("Windows SDK location")).join("Windows Kits/10/bin");
    let mut compilers: Vec<_> = fs::read_dir(kits).expect("Windows SDK is required").filter_map(Result::ok).map(|entry| entry.path().join("x64/rc.exe")).filter(|path| path.is_file()).collect();
    compilers.sort();
    let compiler = compilers.last().expect("Windows SDK resource compiler is required");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build output directory"));
    let version = env::var("CARGO_PKG_VERSION").expect("Cargo package version");
    let major = env::var("CARGO_PKG_VERSION_MAJOR").expect("Cargo major version");
    let minor = env::var("CARGO_PKG_VERSION_MINOR").expect("Cargo minor version");
    let patch = env::var("CARGO_PKG_VERSION_PATCH").expect("Cargo patch version");
    fs::write(
        out.join("version.h"),
        format!("#define CPU_RAM_VERSION_NUM {major},{minor},{patch},0\n#define CPU_RAM_VERSION_TEXT \"{version}\"\n"),
    )
    .expect("Write Windows version resource header");
    let resource = out.join("icon.res");
    let result = Command::new(compiler)
        .arg("/nologo")
        .arg("/I")
        .arg(&out)
        .arg("/fo")
        .arg(&resource)
        .arg("assets/icon.rc")
        .status()
        .expect("Run Windows resource compiler");
    assert!(result.success(), "Compiling executable icon failed");
    println!("cargo:rustc-link-arg={}", resource.display());
}
