//! In-app PDF pages. WebKit's built-in viewer stays blank inside the isolated
//! attachment frame (a sandboxed custom-scheme document), so the bytes are drawn
//! with Mozilla PDF.js. The library is ours: PDF JavaScript stays off.

use std::sync::OnceLock;

use base64::Engine;

const PDFJS: &str = include_str!("../../../assets/pdfjs/pdf.min.js");

fn worker_base64() -> &'static str {
    static CACHED: OnceLock<String> = OnceLock::new();
    CACHED.get_or_init(|| {
        base64::engine::general_purpose::STANDARD
            .encode(include_bytes!("../../../assets/pdfjs/pdf.worker.min.js"))
    })
}

pub(crate) fn pdf_viewer_document(bytes: &[u8]) -> String {
    let pdf = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<meta name="referrer" content="no-referrer">
<style>
html,body{{margin:0;background:#525659;color:#f2f2f2}}
#status{{font:13px/1.4 -apple-system,BlinkMacSystemFont,sans-serif;padding:16px}}
#pages{{display:flex;flex-direction:column;align-items:center;gap:8px;padding:8px 8px 24px}}
canvas{{background:#fff;box-shadow:0 1px 4px rgba(0,0,0,.35)}}
</style>
</head>
<body>
<div id="status">Loading…</div>
<div id="pages"></div>
<script>{pdfjs}</script>
<script>
const statusEl = document.getElementById("status");
const pages = document.getElementById("pages");
function fail() {{
  statusEl.textContent = "无法显示这个 PDF。Could not show this PDF.";
}}
function bytesFrom(value) {{
  const raw = atob(value);
  const out = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}}
try {{
  const workerUrl = URL.createObjectURL(new Blob([bytesFrom("{worker}")], {{type:"text/javascript"}}));
  pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl;
  pdfjsLib.getDocument({{
    data: bytesFrom("{pdf}"),
    isEvalSupported: false,
    enableScripting: false,
    useSystemFonts: false
  }}).promise.then(async (doc) => {{
    const width = Math.max(280, document.documentElement.clientWidth - 16);
    const pixelRatio = Math.min(window.devicePixelRatio || 1, 2);
    for (let i = 1; i <= doc.numPages; i++) {{
      const page = await doc.getPage(i);
      const fitted = page.getViewport({{scale: width / page.getViewport({{scale: 1}}).width}});
      const viewport = page.getViewport({{scale: fitted.scale * pixelRatio}});
      const canvas = document.createElement("canvas");
      canvas.width = Math.floor(viewport.width);
      canvas.height = Math.floor(viewport.height);
      canvas.style.width = Math.floor(viewport.width / pixelRatio) + "px";
      canvas.style.height = Math.floor(viewport.height / pixelRatio) + "px";
      const context = canvas.getContext("2d");
      if (!context) throw new Error("canvas");
      pages.appendChild(canvas);
      await page.render({{canvasContext: context, viewport}}).promise;
    }}
    statusEl.remove();
  }}).catch(fail);
}} catch (error) {{
  fail();
}}
</script>
</body>
</html>"#,
        pdfjs = PDFJS,
        worker = worker_base64(),
        pdf = pdf,
    )
}
