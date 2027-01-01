// Copyright © 2026 Konstantin Köppe and Dominik König (Mellow Fellows) and contributors (see CONTRIBUTORS)
// SPDX-License-Identifier: LicenseRef-MellowFellows-Noncommercial-1.0
// See LICENSE.md.
fn main() {
    let target = |name| std::env::var(name).unwrap_or_default();
    let release = std::env::var("PROFILE").as_deref() == Ok("release");
    println!("cargo:rerun-if-env-changed=MF_VERSION");
    if target("CARGO_CFG_TARGET_OS") == "windows" {
        resources();
    }
    if target("CARGO_CFG_TARGET_ENV") == "msvc" && release {
        println!("cargo:rustc-link-arg-bins=/DEBUG:NONE");
        println!("cargo:rustc-link-arg-bins=/Brepro");
        println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
        if let Ok(time) = std::env::var("SOURCE_DATE_EPOCH") {
            println!("cargo:rustc-link-arg-bins=/timestamp:{time}");
        }
    }
    if target("CARGO_CFG_TARGET_OS") == "linux" && release {
        println!("cargo:rustc-link-arg-bins=-Wl,--disable-new-dtags,-rpath,$ORIGIN/../lib");
    }
}

fn resources() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    let env = |name: &str| std::env::var(name).unwrap_or_default();
    let version = std::env::var("MF_VERSION").unwrap_or(env("CARGO_PKG_VERSION"));
    let numbers = ["MAJOR", "MINOR", "PATCH"]
        .map(|n| env(&format!("CARGO_PKG_VERSION_{n}")))
        .join(",")
        + ",0";
    let icon = env("CARGO_MANIFEST_DIR").replace('\\', "/") + "/icons/icon.ico";
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Mellow Fellows"
      VALUE "FileDescription", "Mellow Fellows Launcher"
      VALUE "FileVersion", "{version}"
      VALUE "LegalCopyright", "© Mellow Fellows"
      VALUE "ProductName", "Mellow Fellows Launcher"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let file = std::path::Path::new(&env("OUT_DIR")).join("launcher.rc");
    std::fs::write(&file, rc).expect("the resource file's place");
    embed_resource::compile(&file, embed_resource::NONE)
        .manifest_required()
        .expect("the exe's resources");
}
