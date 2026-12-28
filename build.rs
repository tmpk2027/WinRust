use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=payload.txt");
    println!("cargo:rerun-if-env-changed=GITHUB_RUN_NUMBER");
    println!("cargo:rerun-if-env-changed=WINRUST_BUILD_NUMBER");
    // Every build gets a new version: 0.8.9.<build>, where <build> is the GitHub Actions run number
    // (98, 99, ...), so a newer package always compares newer than the installed one. A local build
    // without CI is 0.8.9.0; WINRUST_BUILD_NUMBER overrides either.
    let build: u64 = ["WINRUST_BUILD_NUMBER", "GITHUB_RUN_NUMBER"].iter()
        .find_map(|k| env::var(k).ok().and_then(|v| v.trim().parse().ok())).unwrap_or(0);
    let base = env::var("CARGO_PKG_VERSION").unwrap();
    let version = format!("{base}.{build}");
    println!("cargo:rustc-env=WINRUST_VERSION={version}");
    // app.rc plus a VERSIONINFO with the same version, so Explorer's file properties agree with the
    // installer window and the update check. Icon/manifest paths become absolute: the generated
    // file lives in OUT_DIR, not next to app.ico.
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let rc = fs::read_to_string(Path::new(&root).join("app.rc")).expect("app.rc");
    let mut out = String::new();
    for line in rc.lines() {
        match line.split_once('"') {
            Some((head, rest)) if rest.contains('"') => {
                let (file, tail) = rest.split_once('"').unwrap();
                let abs = Path::new(&root).join(file).display().to_string().replace('\\', "/");
                out += &format!("{head}\"{abs}\"{tail}\n");
            }
            _ => out += &format!("{line}\n"),
        }
    }
    let quad = version.replace('.', ",");
    out += &format!(r#"
1 VERSIONINFO
FILEVERSION {quad}
PRODUCTVERSION {quad}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "WinRust"
            VALUE "FileDescription", "WinRust installer"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "WinRust"
            VALUE "OriginalFilename", "WinRust.exe"
            VALUE "ProductName", "WinRust"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#);
    let gen = Path::new(&env::var("OUT_DIR").unwrap()).join("app-version.rc");
    fs::write(&gen, out).unwrap();
    embed_resource::compile(gen.to_str().unwrap(), embed_resource::NONE).manifest_required().unwrap();

    // payload.txt -> `const PAYLOAD: [(&str, &[u8]); N]` with every listed exe from payload\ embedded.
    let list = fs::read_to_string(Path::new(&root).join("payload.txt")).expect("payload.txt");
    let names: Vec<&str> = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.split('=').next().unwrap().trim()).collect();
    let mut code = format!("pub(crate) const PAYLOAD: [(&str, &[u8]); {}] = [\n", names.len());
    for n in &names {
        let p = Path::new(&root).join("payload").join(n);
        assert!(p.is_file(), r"payload\{n} is missing: run scripts\build-all.ps1 (or scripts\build-plugins.ps1) first");
        println!("cargo:rerun-if-changed={}", p.display());
        code += &format!("    ({n:?}, include_bytes!({:?})),\n", p.display().to_string());
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("payload.rs"), code + "];\n").unwrap();
}
