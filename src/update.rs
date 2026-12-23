//! Atualização do app: baixa o instalador de um release do GitHub, confere o SHA-256 publicado
//! e só então o executa. A consulta à API do GitHub é feita pela tela de configurações.

use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::Path,
    process::Command,
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

/// Repositório dos releases no formato `dono/nome`. Se estiver vazio, a aba de atualização
/// avisa que ainda não está configurada.
pub const UPDATE_REPO: &str = "xpedrotx/Sensoryx";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Eventos que a tela de configurações mostra ao usuário.
pub enum Progress {
    Percent(u32),
    Verifying,
    Installing,
    Failed(String),
}

/// A URL precisa ser um arquivo de release do repositório configurado, e o nome precisa ter a forma
/// `SensoryxSetup-<versão>.exe` (evita baixar/executar qualquer outra coisa).
pub fn validate_url(url: &str, repo: &str) -> Result<String, String> {
    if repo.is_empty() {
        return Err("repositório de atualização não configurado".into());
    }
    let prefix = format!("https://github.com/{repo}/releases/download/");
    let rest = url.strip_prefix(&prefix).ok_or("endereço de download não pertence ao repositório oficial")?;
    let name = rest.rsplit('/').next().unwrap_or("");
    let ok = name.starts_with("SensoryxSetup-")
        && name.ends_with(".exe")
        && name.len() < 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
    if !ok || rest.contains("..") {
        return Err("nome de arquivo inesperado".into());
    }
    Ok(name.to_string())
}

fn sha256_hex(mut f: &fs::File) -> std::io::Result<String> {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Confere o SHA-256 do arquivo e devolve o próprio arquivo aberto. Enquanto ele estiver aberto, o Windows não deixa
/// ninguém alterá-lo, trocá-lo ou apagá-lo: o que foi conferido é o que será executado (com privilégio de administrador).
fn verify(path: &Path, expected_sha256: &str) -> Result<fs::File, String> {
    const FILE_SHARE_READ: u32 = 1;
    let read = |e: std::io::Error| format!("não foi possível ler o arquivo: {e}");
    let file = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path).map_err(read)?;
    if !sha256_hex(&file).map_err(read)?.eq_ignore_ascii_case(expected_sha256) {
        return Err("o hash SHA-256 não confere: o arquivo foi descartado por segurança".into());
    }
    Ok(file)
}

/// Baixa (com `curl.exe`, que acompanha o Windows 10/11), confere o hash e executa o instalador.
pub fn download_and_install(url: &str, expected_sha256: &str, size: u64, tx: &Sender<Progress>) {
    let name = match validate_url(url, UPDATE_REPO) {
        Ok(n) => n,
        Err(e) => return fail(tx, &e),
    };
    if expected_sha256.len() != 64 || !expected_sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return fail(tx, "hash SHA-256 inválido");
    }
    let dir = std::env::temp_dir().join("SensoryxUpdate");
    let _ = fs::remove_dir_all(&dir);
    if fs::create_dir_all(&dir).is_err() {
        return fail(tx, "não foi possível criar a pasta temporária");
    }
    let file = dir.join(&name);

    let child = Command::new("curl.exe")
        .args(["--location", "--fail", "--silent", "--show-error", "--proto", "=https", "--max-time", "600", "-o"])
        .arg(&file)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return fail(tx, &format!("curl indisponível: {e}")),
    };

    let t0 = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if size > 0 {
                    let got = fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
                    let _ = tx.send(Progress::Percent(((got * 100) / size).min(99) as u32));
                }
                if t0.elapsed() > Duration::from_secs(660) {
                    let _ = child.kill();
                    return fail(tx, "tempo esgotado no download");
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(e) => return fail(tx, &e.to_string()),
        }
    };
    if !status.success() {
        let _ = fs::remove_file(&file);
        return fail(tx, "o download falhou");
    }
    let _ = tx.send(Progress::Percent(100));

    let _ = tx.send(Progress::Verifying);
    let _locked = match verify(&file, expected_sha256) {
        Ok(f) => f,
        Err(e) => {
            let _ = fs::remove_file(&file);
            return fail(tx, &e);
        }
    };

    let _ = tx.send(Progress::Installing);
    // /SILENT: sem assistente; o instalador fecha o Sensoryx em execução e o reabre ao terminar.
    if let Err(e) = Command::new(&file).args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]).spawn() {
        fail(tx, &format!("não foi possível iniciar o instalador: {e}"));
    }
}

fn fail(tx: &Sender<Progress>, msg: &str) {
    let _ = tx.send(Progress::Failed(msg.to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_official_release_asset() {
        let u = "https://github.com/dono/Sensoryx/releases/download/v0.2.0/SensoryxSetup-0.2.0.exe";
        assert_eq!(validate_url(u, "dono/Sensoryx").unwrap(), "SensoryxSetup-0.2.0.exe");
    }

    #[test]
    fn rejects_other_hosts_repos_and_names() {
        let ok = "https://github.com/dono/Sensoryx/releases/download/v1/SensoryxSetup-1.0.exe";
        assert!(validate_url(ok, "").is_err()); // sem repositório configurado
        assert!(validate_url(ok, "outro/Repo").is_err());
        assert!(validate_url("http://github.com/dono/Sensoryx/releases/download/v1/SensoryxSetup-1.0.exe", "dono/Sensoryx").is_err());
        assert!(validate_url("https://evil.com/dono/Sensoryx/releases/download/v1/SensoryxSetup-1.0.exe", "dono/Sensoryx").is_err());
        assert!(validate_url("https://github.com/dono/Sensoryx/releases/download/v1/malware.exe", "dono/Sensoryx").is_err());
        assert!(validate_url("https://github.com/dono/Sensoryx/releases/download/v1/SensoryxSetup-1.0.exe?x=1", "dono/Sensoryx").is_err());
        assert!(validate_url("https://github.com/dono/Sensoryx/releases/download/../SensoryxSetup-1.0.exe", "dono/Sensoryx").is_err());
    }

    #[test]
    fn verified_file_can_run_but_not_be_replaced() {
        let dir = std::env::temp_dir().join(format!("sensoryx-teste-{}-hash", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("abc.bin");
        fs::write(&p, b"abc").unwrap();
        assert!(verify(&p, "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD").is_ok());
        assert!(verify(&p, &"0".repeat(64)).is_err());

        let exe = dir.join("where.exe");
        fs::copy(r"C:\Windows\System32\where.exe", &exe).unwrap();
        let hash = sha256_hex(&fs::File::open(&exe).unwrap()).unwrap();
        let locked = verify(&exe, &hash).unwrap();
        assert!(fs::write(&exe, b"x").is_err() && fs::remove_file(&exe).is_err() && fs::rename(&p, &exe).is_err());
        assert!(Command::new(&exe).arg("/?").output().unwrap().status.success());
        drop(locked);
        fs::remove_dir_all(&dir).unwrap();
    }
}
