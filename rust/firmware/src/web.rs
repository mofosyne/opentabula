//! The read-only web pages: current screen, status, slots and the API document.

use std::sync::{Arc, Mutex};

use esp_idf_svc::http::server::{Configuration, EspHttpServer};
use esp_idf_svc::http::Method;
use esp_idf_svc::io::Write;

use opentabula_core::json::to_json;
use opentabula_core::png::encode_png;

use crate::Shared;

type Error = Box<dyn std::error::Error>;

const PAGE: &str = "<!doctype html><html><head><meta charset=utf-8>\
<meta name=viewport content='width=device-width'><title>OpenTabula</title>\
<style>body{font-family:sans-serif;margin:1em;max-width:820px}img{width:100%;border:1px solid #888}\
pre{background:#eee;padding:.5em;overflow:auto}</style></head><body>\
<h1>OpenTabula</h1><p>Rust firmware, proof of concept. Settings are changed with the C++ firmware for now.</p>\
<img id=s src=/screen.png alt='The screen'><pre id=t></pre>\
<p><a href=/status.json>status.json</a> · <a href=/slots.json>slots.json</a> · <a href=/api.md>api.md</a></p>\
<script>let v;async function f(){try{const s=await(await fetch('/status.json')).json();\
document.getElementById('t').textContent=JSON.stringify(s,null,1);\
if(s.screen_version!==v){v=s.screen_version;document.getElementById('s').src='/screen.png?'+v}}catch(e){}}\
f();setInterval(f,5000)</script></body></html>";

pub fn start(shared: Arc<Mutex<Shared>>) -> Result<EspHttpServer<'static>, Error> {
    let mut server = EspHttpServer::new(&Configuration { stack_size: 16 * 1024, ..Default::default() })?;
    server.fn_handler("/", Method::Get, |request| -> Result<(), Error> {
        request.into_response(200, None, &[("Content-Type", "text/html; charset=utf-8")])?.write_all(PAGE.as_bytes())?;
        Ok(())
    })?;
    let s = shared.clone();
    server.fn_handler("/screen.png", Method::Get, move |request| -> Result<(), Error> {
        // Copy out, so the drawing loop is not held up by the encoding.
        let frame = s.lock().map_err(|_| "lock")?.shown.clone();
        let png = encode_png(&frame);
        request
            .into_response(200, None, &[("Content-Type", "image/png"), ("Cache-Control", "no-store")])?
            .write_all(&png)?;
        Ok(())
    })?;
    let s = shared.clone();
    server.fn_handler("/status.json", Method::Get, move |request| -> Result<(), Error> {
        let json = to_json(&s.lock().map_err(|_| "lock")?.status());
        request.into_response(200, None, &[("Content-Type", "application/json")])?.write_all(json.as_bytes())?;
        Ok(())
    })?;
    let s = shared.clone();
    server.fn_handler("/slots.json", Method::Get, move |request| -> Result<(), Error> {
        let json = to_json(&s.lock().map_err(|_| "lock")?.slots);
        request.into_response(200, None, &[("Content-Type", "application/json")])?.write_all(json.as_bytes())?;
        Ok(())
    })?;
    server.fn_handler("/api.md", Method::Get, |request| -> Result<(), Error> {
        let doc = opentabula_script::api_markdown();
        request.into_response(200, None, &[("Content-Type", "text/markdown; charset=utf-8")])?.write_all(doc.as_bytes())?;
        Ok(())
    })?;
    Ok(server)
}
