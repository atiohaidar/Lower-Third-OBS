use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::{
    current_state_version, detect_obs_theme, dock_action_add, dock_action_hide,
    dock_action_open_props, dock_action_select, dock_action_show, dock_action_step,
    dock_get_state_json, notify_state_changed, wait_for_state_change,
};

pub const DOCK_PORT: u16 = 17420;
const MAX_CONCURRENT_CLIENTS: usize = 32;

static RUNNING: AtomicBool = AtomicBool::new(false);
static ACTIVE_CLIENTS: AtomicUsize = AtomicUsize::new(0);
static SERVER_THREAD: OnceLock<Mutex<Option<JoinHandle<()>>>> = OnceLock::new();

fn thread_slot() -> &'static Mutex<Option<JoinHandle<()>>> {
    SERVER_THREAD.get_or_init(|| Mutex::new(None))
}

pub fn start() {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let handle = thread::spawn(|| {
        let Ok(listener) = TcpListener::bind(("127.0.0.1", DOCK_PORT)) else {
            RUNNING.store(false, Ordering::SeqCst);
            return;
        };
        let _ = listener.set_nonblocking(true);

        while RUNNING.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    if ACTIVE_CLIENTS.load(Ordering::SeqCst) >= MAX_CONCURRENT_CLIENTS {
                        drop(stream);
                        continue;
                    }
                    ACTIVE_CLIENTS.fetch_add(1, Ordering::SeqCst);
                    thread::spawn(move || {
                        let mut s = stream;
                        let _ = s.set_nonblocking(false);
                        let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
                        let _ = s.set_write_timeout(Some(Duration::from_millis(1500)));
                        handle_client(&mut s);
                        ACTIVE_CLIENTS.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(30));
                }
                Err(_) => {
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    });
    if let Ok(mut slot) = thread_slot().lock() {
        *slot = Some(handle);
    }
}

pub fn stop() {
    RUNNING.store(false, Ordering::SeqCst);
    notify_state_changed();
    if let Ok(mut slot) = thread_slot().lock() {
        if let Some(h) = slot.take() {
            let _ = h.join();
        }
    }
}

fn handle_client(stream: &mut TcpStream) {
    let mut buf = [0u8; 8192];
    let Ok(mut n) = stream.read(&mut buf) else { return };
    if n == 0 {
        return;
    }

    let header_end = find_subslice(&buf[..n], b"\r\n\r\n");
    let (header_bytes, mut body) = match header_end {
        Some(pos) => (&buf[..pos], buf[pos + 4..n].to_vec()),
        None => (&buf[..n], Vec::new()),
    };

    let header_str = String::from_utf8_lossy(header_bytes);
    let mut lines = header_str.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_path = parts.next().unwrap_or("/");
    let path = raw_path.split('?').next().unwrap_or("/");

    let mut content_len: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0).min(16384);
            }
        }
    }

    while body.len() < content_len {
        let mut tmp = [0u8; 2048];
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(read_n) => {
                n += read_n;
                body.extend_from_slice(&tmp[..read_n]);
                if n > 32768 {
                    break;
                }
            }
        }
    }

    match (method, path) {
        ("GET", "/") | ("GET", "/dock") => {
            send_response(stream, "200 OK", "text/html; charset=utf-8", DOCK_HTML.as_bytes());
        }
        ("GET", "/api/state") => {
            let json = dock_get_state_json();
            send_response(stream, "200 OK", "application/json; charset=utf-8", json.as_bytes());
        }
        ("GET", "/api/events") => {
            handle_sse(stream);
        }
        ("POST", "/api/action") => {
            let body_str = String::from_utf8_lossy(&body);
            let params = parse_form(&body_str);
            let id: usize = get_param(&params, "id").and_then(|s| s.parse().ok()).unwrap_or(0);
            let action = get_param(&params, "action").unwrap_or("");

            match action {
                "show" => dock_action_show(id),
                "hide" => dock_action_hide(id),
                "next" => dock_action_step(id, 1),
                "prev" => dock_action_step(id, -1),
                "select" => {
                    let slot: i64 = get_param(&params, "slot").and_then(|s| s.parse().ok()).unwrap_or(1);
                    dock_action_select(id, slot);
                }
                "add" => {
                    let name = get_param(&params, "name").unwrap_or("").trim();
                    let role = get_param(&params, "role").unwrap_or("").trim();
                    if !name.is_empty() {
                        dock_action_add(id, name, role);
                    }
                }
                "props" => dock_action_open_props(id),
                _ => {}
            }

            let json = dock_get_state_json();
            send_response(stream, "200 OK", "application/json; charset=utf-8", json.as_bytes());
        }
        ("OPTIONS", _) => {
            send_response(stream, "204 No Content", "text/plain", b"");
        }
        _ => {
            send_response(stream, "404 Not Found", "text/plain", b"Not Found");
        }
    }
}

/// Event-driven Server-Sent Events stream: zero polling while idle, instant push on state change.
fn handle_sse(stream: &mut TcpStream) {
    let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n";
    if stream.write_all(header.as_bytes()).is_err() {
        return;
    }

    let mut last_ver = current_state_version();
    let mut last_theme = detect_obs_theme();
    let initial = dock_get_state_json();
    if write_sse_event(stream, &initial).is_err() {
        return;
    }

    while RUNNING.load(Ordering::SeqCst) {
        let new_ver = wait_for_state_change(last_ver, Duration::from_secs(3));
        if !RUNNING.load(Ordering::SeqCst) {
            break;
        }
        let cur_theme = detect_obs_theme();
        if new_ver != last_ver || cur_theme != last_theme {
            last_ver = new_ver;
            last_theme = cur_theme;
            let json = dock_get_state_json();
            if write_sse_event(stream, &json).is_err() {
                break;
            }
        } else {
            // Lightweight SSE comment heartbeat to detect closed client sockets cleanly
            if stream.write_all(b": ping\n\n").is_err() || stream.flush().is_err() {
                break;
            }
        }
    }
}

fn write_sse_event(stream: &mut TcpStream, json: &str) -> std::io::Result<()> {
    stream.write_all(b"data: ")?;
    stream.write_all(json.as_bytes())?;
    stream.write_all(b"\n\n")?;
    stream.flush()
}

fn send_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_form(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

fn get_param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

const DOCK_HTML: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<title>Lower Third Control</title>
<style>
  :root, body[data-theme="dark"] {
    --bg: #1d1f26;
    --panel: #272a33;
    --border: #3c404d;
    --btn: #323540;
    --btn-hover: #464b59;
    --primary: #284cb8;
    --primary-hover: #476bd7;
    --primary-border: #476bd7;
    --primary-text: #ffffff;
    --live: #c01c37;
    --live-hover: #e33b57;
    --text: #f3f4f6;
    --muted: #9ca3b3;
  }
  body[data-theme="light"] {
    --bg: #e5e5e5;
    --panel: #fefefe;
    --border: #c1c1c1;
    --btn: #f5f5f5;
    --btn-hover: #ececec;
    --primary: #8cb5ff;
    --primary-hover: #7aa4f3;
    --primary-border: #7aa4f3;
    --primary-text: #141414;
    --live: #d9304f;
    --live-hover: #c01c37;
    --text: #1e1e1e;
    --muted: #5a5a5a;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    background: var(--bg);
    color: var(--text);
    font-family: "Segoe UI", -apple-system, BlinkMacSystemFont, sans-serif;
    font-size: 12px;
    padding: 8px;
    user-select: none;
  }
  .stack { display: flex; flex-direction: column; gap: 7px; }
  .row { display: flex; align-items: center; gap: 6px; }
  .header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }
  .src-name {
    font-weight: 600;
    font-size: 12px;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: var(--panel);
    border: 1px solid var(--border);
    color: var(--muted);
    flex-shrink: 0;
  }
  .badge.live {
    background: rgba(201, 54, 54, 0.16);
    border-color: rgba(201, 54, 54, 0.55);
    color: #dc2626;
  }
  body[data-theme="dark"] .badge.live {
    color: #ff6b6b;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--muted);
  }
  .badge.live .dot {
    background: #ef4444;
    animation: pulse 1.2s infinite ease-in-out;
  }
  @keyframes pulse { 0%, 100% { opacity: 1; } 50% { opacity: 0.35; } }

  select, input[type="text"] {
    width: 100%;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 8px;
    font-size: 12px;
    font-family: inherit;
    outline: none;
  }
  select:focus, input[type="text"]:focus {
    border-color: #5b82f0;
  }
  button {
    background: var(--btn);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 10px;
    font-size: 12px;
    font-weight: 600;
    font-family: inherit;
    cursor: pointer;
    transition: background 0.12s ease, border-color 0.12s ease;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
  }
  button:hover { background: var(--btn-hover); }
  button:active { transform: translateY(0.5px); }
  .btn-icon { padding: 5px 8px; min-width: 30px; }
  .btn-main { flex: 1; padding: 7px 12px; }
  .btn-show {
    background: var(--primary);
    border-color: var(--primary-border);
    color: var(--primary-text);
  }
  .btn-show:hover { background: var(--primary-hover); }
  .btn-hide {
    background: var(--live);
    border-color: var(--live);
    color: #fff;
  }
  .btn-hide:hover { background: var(--live-hover); }

  .card {
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 8px;
  }
  .add-toggle {
    width: 100%;
    background: transparent;
    border: 1px dashed var(--border);
    color: var(--muted);
    font-weight: 500;
    padding: 5px 8px;
  }
  .add-toggle:hover { color: var(--text); background: var(--panel); }
  .empty {
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 12px;
    text-align: center;
    color: var(--muted);
    line-height: 1.5;
  }
  .hidden { display: none !important; }
</style>
</head>
<body>
  <div id="emptyState" class="empty hidden">
    Belum ada source <strong>Lower Third</strong>.<br />
    Klik <strong>+</strong> di panel Sources OBS &rarr; pilih <strong>Lower Third</strong>.
  </div>

  <div id="app" class="stack hidden">
    <div class="header">
      <div class="row" style="min-width:0; flex:1;">
        <span id="singleSrcLabel" class="src-name">Lower Third</span>
        <select id="srcSelect" class="hidden" style="padding:3px 6px;"></select>
      </div>
      <div class="row" style="flex-shrink:0;">
        <span id="statusBadge" class="badge"><span class="dot"></span><span id="statusText">HIDDEN</span></span>
        <button id="propsBtn" class="btn-icon" title="Open Source Properties">&#9881;</button>
      </div>
    </div>

    <select id="speakerSelect" aria-label="Select Speaker"></select>

    <div class="row">
      <button id="prevBtn" class="btn-icon" title="Previous Speaker">&#9664;</button>
      <button id="toggleBtn" class="btn-main btn-show">&#9654; Show</button>
      <button id="nextBtn" class="btn-icon" title="Next Speaker">&#9654;</button>
    </div>

    <button id="toggleAddBtn" class="add-toggle">+ Quick Add Speaker</button>

    <form id="addForm" class="card stack hidden">
      <input id="newName" type="text" placeholder="Speaker Name" required />
      <input id="newRole" type="text" placeholder="Role / Subtitle (optional)" />
      <div class="row">
        <button type="button" id="cancelAddBtn" style="flex:1;">Cancel</button>
        <button type="submit" class="btn-show" style="flex:1;">Add &amp; Select</button>
      </div>
    </form>
  </div>

<script>
  let sources = [];
  let selectedId = null;
  let lastSpeakerSig = "";
  let es = null;

  const emptyState = document.getElementById("emptyState");
  const app = document.getElementById("app");
  const singleSrcLabel = document.getElementById("singleSrcLabel");
  const srcSelect = document.getElementById("srcSelect");
  const statusBadge = document.getElementById("statusBadge");
  const statusText = document.getElementById("statusText");
  const speakerSelect = document.getElementById("speakerSelect");
  const toggleBtn = document.getElementById("toggleBtn");
  const toggleAddBtn = document.getElementById("toggleAddBtn");
  const addForm = document.getElementById("addForm");
  const newName = document.getElementById("newName");
  const newRole = document.getElementById("newRole");

  function getActiveSource() {
    if (!sources.length) return null;
    let found = sources.find(s => s.id === selectedId);
    if (!found) {
      found = sources[0];
      selectedId = found.id;
    }
    return found;
  }

  function applyState(data) {
    if (!data) return;
    if (data.theme) document.body.dataset.theme = data.theme;
    sources = data.sources || [];
    render();
  }

  function render() {
    const src = getActiveSource();
    if (!src) {
      emptyState.classList.remove("hidden");
      app.classList.add("hidden");
      return;
    }
    emptyState.classList.add("hidden");
    app.classList.remove("hidden");

    if (sources.length > 1) {
      singleSrcLabel.classList.add("hidden");
      srcSelect.classList.remove("hidden");
      const srcSig = sources.map(s => s.id + ":" + s.name).join("|");
      if (srcSelect.dataset.sig !== srcSig) {
        srcSelect.dataset.sig = srcSig;
        srcSelect.innerHTML = "";
        sources.forEach(s => {
          const opt = document.createElement("option");
          opt.value = String(s.id);
          opt.textContent = s.name;
          srcSelect.appendChild(opt);
        });
      }
      srcSelect.value = String(src.id);
    } else {
      srcSelect.classList.add("hidden");
      singleSrcLabel.classList.remove("hidden");
      singleSrcLabel.textContent = src.name || "Lower Third";
    }

    if (src.showing) {
      statusBadge.classList.add("live");
      statusText.textContent = "ON AIR";
      toggleBtn.className = "btn-main btn-hide";
      toggleBtn.innerHTML = "&#9632; Hide";
    } else {
      statusBadge.classList.remove("live");
      statusText.textContent = "HIDDEN";
      toggleBtn.className = "btn-main btn-show";
      toggleBtn.innerHTML = "&#9654; Show";
    }

    const sig = src.id + "::" + src.speakers.map((sp, i) => (i + 1) + ":" + sp.name + "|" + sp.role).join("\n");
    if (sig !== lastSpeakerSig) {
      lastSpeakerSig = sig;
      speakerSelect.innerHTML = "";
      src.speakers.forEach((sp, i) => {
        const opt = document.createElement("option");
        opt.value = String(i + 1);
        opt.textContent = (i + 1) + ". " + sp.name + (sp.role ? " — " + sp.role : "");
        speakerSelect.appendChild(opt);
      });
    }
    if (document.activeElement !== speakerSelect) {
      speakerSelect.value = String(src.active_slot);
    }
  }

  function connectEvents() {
    if (es) { try { es.close(); } catch (_) {} }
    es = new EventSource("/api/events");
    es.onmessage = (ev) => {
      try { applyState(JSON.parse(ev.data)); } catch (_) {}
    };
    es.onerror = () => {
      try { es.close(); } catch (_) {}
      setTimeout(connectEvents, 1500);
    };
  }

  async function sendAction(params) {
    const src = getActiveSource();
    if (!src) return;
    const body = new URLSearchParams({ id: String(src.id), ...params });
    try {
      const r = await fetch("/api/action", {
        method: "POST",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: body.toString(),
      });
      if (r.ok) {
        applyState(await r.json());
      }
    } catch (_) {}
  }

  srcSelect.addEventListener("change", () => {
    selectedId = Number(srcSelect.value);
    lastSpeakerSig = "";
    render();
  });

  speakerSelect.addEventListener("change", () => {
    sendAction({ action: "select", slot: speakerSelect.value });
  });

  toggleBtn.addEventListener("click", () => {
    const src = getActiveSource();
    if (!src) return;
    sendAction({ action: src.showing ? "hide" : "show" });
  });

  document.getElementById("prevBtn").addEventListener("click", () => sendAction({ action: "prev" }));
  document.getElementById("nextBtn").addEventListener("click", () => sendAction({ action: "next" }));
  document.getElementById("propsBtn").addEventListener("click", () => sendAction({ action: "props" }));

  toggleAddBtn.addEventListener("click", () => {
    addForm.classList.toggle("hidden");
    if (!addForm.classList.contains("hidden")) newName.focus();
  });
  document.getElementById("cancelAddBtn").addEventListener("click", () => {
    addForm.classList.add("hidden");
  });
  addForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    const n = newName.value.trim();
    if (!n) return;
    await sendAction({ action: "add", name: n, role: newRole.value.trim() });
    newName.value = "";
    newRole.value = "";
    addForm.classList.add("hidden");
  });

  connectEvents();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_form_and_json_helpers() {
        let params = parse_form("id=123&action=add&name=Wafi+Pratama&role=Host%20%26%20MC");
        assert_eq!(get_param(&params, "id"), Some("123"));
        assert_eq!(get_param(&params, "name"), Some("Wafi Pratama"));
        assert_eq!(get_param(&params, "role"), Some("Host & MC"));
        assert_eq!(json_escape("A \"B\" \\ C\nD"), "A \\\"B\\\" \\\\ C\\nD");
    }
}
