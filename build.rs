use std::{env, fs, path::PathBuf};

fn main() {
    let release = env::var("PROFILE").as_deref() == Ok("release");
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    if !windows {
        return;
    }

    // Manifesto com a compatibilidade do Windows (vale em debug e release).
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let manifest = root.join("assets").join("sensoryx.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    // O driver PawnIO e o ETW (FPS) exigem administrador: só no release,
    // para `cargo run` em debug continuar funcionando sem elevação.
    if release {
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator'");
    }

    // Ícone do app (recurso 1, usado pelo Explorer, pela barra de tarefas e pela janela de configurações)
    // e informações de versão (Propriedades do arquivo, Gerenciador de Tarefas).
    // O .rc é gerado aqui para levar a versão do Cargo.toml e o caminho absoluto do ícone.
    let icon = root.join("assets").join("sensoryx.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed=build.rs");

    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut nums: Vec<u16> = version.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    nums.resize(3, 0);
    let (a, b, c) = (nums[0], nums[1], nums[2]);
    let icon_path = icon.display().to_string().replace('\\', "\\\\");

    let rc = format!(
        r#"1 ICON "{icon_path}"

1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "PEDROTX SERVICES"
      VALUE "FileDescription", "Sensoryx"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "sensoryx"
      VALUE "LegalCopyright", "Copyright (c) 2026 PEDROTX SERVICES - MIT License"
      VALUE "OriginalFilename", "sensoryx.exe"
      VALUE "ProductName", "Sensoryx"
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
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("sensoryx.rc");
    fs::write(&out, rc).expect("gravar sensoryx.rc");
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_optional()
        .expect("compilar os recursos (ícone e versão)");
}
