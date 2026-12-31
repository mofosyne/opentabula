// Answers the device's pages shown inside the helper (../helper.html) from the device itself,
// over USB: the helper's page holds the port. Only pages under device/ are concerned.
// SPDX-License-Identifier: GPL-3.0-or-later

const BASE = new URL("./", location.href).pathname;

addEventListener("install", () => skipWaiting());
addEventListener("activate", (event) => event.waitUntil(clients.claim()));

addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  // The device's pages use nothing from elsewhere, but for the check of an address for bin days
  // (bins.js), which the browser does itself.
  if (event.request.method === "GET" && url.origin === "https://bindays.au" && url.pathname === "/v1/collections") return;
  if (url.origin !== location.origin) return event.respondWith(Response.error());
  const path = (url.pathname.startsWith(BASE) ? "/" + url.pathname.slice(BASE.length) : url.pathname) + url.search;
  event.respondWith(answer(event.request, path));
});

async function answer(request, path) {
  const headers = {};
  for (const name of ["Content-Type", "X-Code", "X-Approve"]) {
    if (request.headers.has(name)) headers[name] = request.headers.get(name);
  }
  const body = request.method === "POST" ? await request.arrayBuffer() : new ArrayBuffer(0);
  const got = await ask({ method: request.method, path, headers, body, page: request.mode === "navigate" });
  if (got.error) {
    const text = `${got.error}\n`;
    return new Response(text, { status: 503, headers: { "Content-Type": "text/plain; charset=utf-8" } });
  }
  let { status, type, body: bytes } = got.answer;
  if (gzipped(bytes)) bytes = await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
  if (request.mode === "navigate" && type.startsWith("text/html")) bytes = withLinks(new TextDecoder().decode(bytes));
  return new Response(bytes, { status, headers: { "Content-Type": type, "Cache-Control": "no-store" } });
}

// The device keeps its pages gzipped, and the tunnel says only the type of what it brings. None of
// the types the device sends otherwise starts with these two bytes.
function gzipped(bytes) {
  const start = new Uint8Array(bytes.buffer ?? bytes, bytes.byteOffset ?? 0, Math.min(2, bytes.byteLength));
  return start[0] === 0x1F && start[1] === 0x8B;
}

// The pages' links start at "/", which here is the website's: they are turned as they are clicked.
function withLinks(html) {
  const script = `<script>addEventListener("click", event => {
    const link = event.target.closest?.("a[href^='/']"), base = ${JSON.stringify(BASE)};
    if (link && !link.getAttribute("href").startsWith(base)) link.setAttribute("href", base + link.getAttribute("href").slice(1));
  }, true);</script>`;
  return html.replace("<title>", () => script + "<title>");
}

// The helper may be open in several tabs; the one with the device answers.
async function ask(request) {
  const helpers = (await clients.matchAll({ type: "window", includeUncontrolled: true }))
    .filter((client) => !new URL(client.url).pathname.startsWith(BASE));
  return new Promise((resolve) => {
    let left = helpers.length, taken = false;
    const nobody = () => { if (!taken) resolve({ error: "Not connected: connect the device on the helper page first." }); };
    if (!left) return nobody();
    // Another page of the site does not listen, and says nothing.
    setTimeout(nobody, 3000);
    for (const helper of helpers) {
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = ({ data }) => {
        if (data.taken) taken = true;
        else if (!data.away) resolve(data);
        else if (--left === 0) nobody();
      };
      helper.postMessage({ opentabula: "request", request }, [port2]);
    }
  });
}
