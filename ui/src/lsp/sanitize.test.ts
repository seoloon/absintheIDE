import { test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";

// DOMPurify binds to `window` when its module loads: give it a DOM first, then import.
Object.assign(globalThis, { window: new JSDOM("").window });
const { sanitizeHTML } = await import("./sanitize.ts");

test("sanitizeHTML strips scripts, handlers, links, forms and frames", () => {
  const out = sanitizeHTML(
    `<p onclick="x()">doc</p><script>alert(1)</script><a href="https://evil">lien</a>` +
      `<form action="/"><input name="a"><button>ok</button></form><iframe src="x"></iframe>` +
      `<img src="x" onerror="alert(1)"><svg><script>1</script></svg><style>*{}</style><span style="color:red">s</span>`,
  );
  for (const bad of ["<script", "onclick", "onerror", "href", "<form", "<input", "<button", "<iframe", "<svg", "<style", "style="])
    assert.ok(!out.includes(bad), `${bad} left in: ${out}`);
  assert.ok(out.includes("<p>doc</p>"));
  assert.ok(out.includes("lien"), "link text is kept, only the link goes");
});

test("sanitizeHTML keeps code highlighting markup", () => {
  const html = `<pre><code><span class="tok-keyword">fn</span> main</code></pre>`;
  assert.equal(sanitizeHTML(html), html);
});
