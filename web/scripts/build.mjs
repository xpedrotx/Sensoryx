// Build em duas etapas: (1) o site para o navegador; (2) uma versão para servidor, só para gerar o HTML
// da página inicial e gravá-lo em dist/index.html. Assim o conteúdo já vem no HTML (rápido e bom para
// buscadores e pré-visualização de links), e o React apenas "liga" a interatividade no navegador.
import { build } from "vite";
import { readFile, writeFile, rm } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..");

await build({ root });
await build({ root, build: { ssr: "src/entry-server.jsx", outDir: "dist-server", emptyOutDir: true } });

const { render } = await import(pathToFileURL(path.join(root, "dist-server", "entry-server.js")).href);
const htmlPath = path.join(root, "dist", "index.html");
let html = await readFile(htmlPath, "utf8");
if (!html.includes("__APP_HTML__")) throw new Error("marcador __APP_HTML__ não encontrado em dist/index.html");
html = html.replace("__APP_HTML__", render());
await writeFile(htmlPath, html);
await rm(path.join(root, "dist-server"), { recursive: true, force: true });
console.log("Site gerado em web/dist (HTML pré-renderizado).");
