(function () {
  var C = window.SENSORYX_SITE || {};
  var $ = function (s) { return document.querySelector(s); };

  /* Captura de tela da tela de configurações, por aba. */
  var imgs = {
    barra: ["img/configuracoes-barra.png", 1470, 1140],
    painel: ["img/configuracoes-painel.png", 1470, 1290],
    atualizacoes: ["img/configuracoes-atualizacoes.png", 1470, 705],
    apoio: ["img/configuracoes-apoio.png", 1470, 1050]
  };
  document.querySelectorAll("#tabs button").forEach(function (b) {
    b.addEventListener("click", function () {
      document.querySelectorAll("#tabs button").forEach(function (x) { x.classList.remove("on"); });
      b.classList.add("on");
      var i = imgs[b.dataset.i], el = $("#cfgimg");
      el.src = i[0]; el.width = i[1]; el.height = i[2];
    });
  });

  /* Última versão: consulta a API pública do GitHub no navegador do visitante.
     Se falhar, os botões continuam apontando para a página de releases. */
  fetch("https://api.github.com/repos/" + C.repo + "/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
    .then(function (r) { return r.ok ? r.json() : Promise.reject(); })
    .then(function (rel) {
      var asset = (rel.assets || []).filter(function (a) { return /^SensoryxSetup-.*\.exe$/.test(a.name); })[0];
      if (!asset) return;
      var ver = String(rel.tag_name || "").replace(/^v/, "");
      $("#dl-main").href = asset.browser_download_url;
      $("#dl-btn").href = asset.browser_download_url;
      $("#dl-ver").textContent = "versão " + ver;
      $("#dl-info").textContent = asset.name + " · " + (asset.size / 1048576).toFixed(1).replace(".", ",") + " MB · publicado em " +
        new Date(rel.published_at).toLocaleDateString("pt-BR");
      $("#dl-meta").textContent = "Versão " + ver + " · Windows 11 (64 bits) · gratuito · licença MIT";
      if (asset.digest && /^sha256:/.test(asset.digest)) $("#dl-sha").textContent = asset.digest.slice(7);
    })
    .catch(function () { /* mantém os links padrão */ });

  if (C.wingetReady) $("#winget-box").classList.remove("hide");

  /* Apoio: só aparece o que estiver configurado. */
  if (C.donateUrl && /^https:\/\//.test(C.donateUrl)) {
    $("#sup-donate").classList.remove("hide");
    $("#sup-dtitle").textContent = C.donateLabel || "Contribuir";
    $("#sup-dbtn").href = C.donateUrl;
  }
  if (C.pixKey) {
    $("#sup-pix").classList.remove("hide");
    $("#sup-pixkey").textContent = C.pixKey;
    $("#sup-pixname").textContent = [C.pixName && "Recebedor: " + C.pixName, C.pixBank && "Banco: " + C.pixBank].filter(Boolean).join(" · ");
    $("#sup-copy").addEventListener("click", function () {
      var b = $("#sup-copy"), ok = function () { b.textContent = "Copiado!"; setTimeout(function () { b.textContent = "Copiar chave"; }, 1800); };
      if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(C.pixKey).then(ok);
    });
  }
})();
