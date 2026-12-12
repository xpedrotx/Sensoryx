//! Aba "Apoie o criador": endereços públicos do projeto e das formas de apoio.
//! Preencha os valores abaixo; o que ficar vazio não aparece na tela (nenhum link inventado).
//! O Sensoryx não pede nem coleta nada: a tela só mostra os dados e abre o navegador quando o usuário clica.

/// Chave Pix (CPF/CNPJ, e-mail, telefone ou chave aleatória). Vazio = o cartão do Pix não aparece.
pub const PIX_KEY: &str = "contato@pedrotx.com.br";
/// Nome do recebedor exibido junto da chave (opcional).
pub const PIX_NAME: &str = "Pedro Henrique de Lisboa Teixeira";
/// Banco da chave Pix (opcional).
pub const PIX_BANK: &str = "Nubank";
/// Página do Ko-fi ou do Buy Me a Coffee (https://...). Vazio = o botão não aparece.
pub const DONATE_URL: &str = "https://ko-fi.com/pedrotx";
/// Texto do botão de doação (ex.: "Ko-fi" ou "Buy Me a Coffee").
pub const DONATE_LABEL: &str = "Ko-fi";

pub const REPO_URL: &str = "https://github.com/xpedrotx/Sensoryx";
pub const SITE_URL: &str = "https://sensoryx.com.br";

/// Só estes endereços podem ser abertos pela tela (evita abrir qualquer coisa vinda da página).
pub fn url_allowed(url: &str) -> bool {
    if url.len() > 300 || url.chars().any(|c| c.is_whitespace() || c == '"' || c == '<' || c == '>') {
        return false;
    }
    let mut ok = vec![REPO_URL, SITE_URL];
    if DONATE_URL.starts_with("https://") {
        ok.push(DONATE_URL);
    }
    ok.iter().any(|base| {
        url == *base || url.strip_prefix(base).is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#'))
    })
}

/// Abre o endereço no navegador padrão do usuário. O app roda como administrador; o `explorer.exe`
/// abre o navegador no contexto do usuário, sem herdar a elevação.
pub fn open_url(url: &str) -> bool {
    url_allowed(url) && std::process::Command::new("explorer.exe").arg(url).spawn().is_ok()
}

/// Dados para a tela, em JSON simples.
pub fn to_json() -> String {
    fn esc(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }
    format!(
        "{{pix:\"{}\",pixName:\"{}\",pixBank:\"{}\",donateUrl:\"{}\",donateLabel:\"{}\",repo:\"{}\",site:\"{}\"}}",
        esc(PIX_KEY),
        esc(PIX_NAME),
        esc(PIX_BANK),
        if DONATE_URL.starts_with("https://") { esc(DONATE_URL) } else { String::new() },
        esc(DONATE_LABEL),
        REPO_URL,
        SITE_URL
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_urls_open() {
        assert!(url_allowed("https://github.com/xpedrotx/Sensoryx"));
        assert!(url_allowed("https://github.com/xpedrotx/Sensoryx/issues/new"));
        assert!(url_allowed("https://sensoryx.com.br/privacidade.html"));
        assert!(!url_allowed("https://github.com/xpedrotx/Sensoryx-evil"));
        assert!(!url_allowed("https://github.com/outro/repo"));
        assert!(!url_allowed("https://sensoryx.com.br.evil.com/"));
        assert!(!url_allowed("file:///C:/Windows/System32/cmd.exe"));
        assert!(!url_allowed("https://github.com/xpedrotx/Sensoryx x"));
        assert!(!url_allowed("calc.exe"));
    }
}
