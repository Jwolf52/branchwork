//! MCP connection: lets an AI agent read and edit the map open in the app.
//!
//! Two halves, both in this binary:
//!
//! - **In the app**: [`Server::start`] listens on 127.0.0.1 on a random port
//!   and writes the port and a random token to an endpoint file only this
//!   user can read. Requests are handed to the UI thread, which runs them on
//!   the live editor between frames, so the map updates on screen and every
//!   change goes into the normal undo history.
//! - **`branchwork mcp`**: the command an MCP client runs. It speaks MCP
//!   (JSON-RPC over stdin/stdout), answers `initialize` and `tools/list`
//!   itself, and passes tool calls to the running app, starting the app first
//!   if it isn't open.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bw_core::automation::{self, Output};
use bw_core::io::{self, Format};
use eframe::egui;
use serde_json::{json, Value};

use crate::App;

const MAX_CONNS: usize = 16;
const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const REQUEST_QUEUE_CAP: usize = 64;

const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
/// How long one tool call may wait for the app.
const CALL_TIMEOUT: Duration = Duration::from_secs(60);

const INSTRUCTIONS: &str = "Branchwork is a mind-mapping app whose native file format is Markdown (.md). \
These tools act on the map open in the Branchwork window, live: the person sees every change at once and can undo it with Ctrl+Z. \
Start with get_document (sheets, selection, file), then get_map for topic ids. \
Every editing tool is one undo step and changes nothing if it fails. \
\"The selected topic\" means the selection that get_document reports. \
Use render_preview to see the result. Edits are not saved to disk until you call save.";

// ---- endpoint file ------------------------------------------------------------------

fn endpoint_path() -> Option<PathBuf> {
    // A per-login directory where it exists, so the token never outlives the session.
    #[cfg(unix)]
    if let Some(run) = std::env::var_os("XDG_RUNTIME_DIR") {
        return Some(PathBuf::from(run).join("branchwork").join("mcp-endpoint.json"));
    }
    crate::settings::config_dir().map(|d| d.join("mcp-endpoint.json"))
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(&tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(tmp, path)
}

// ---- in the app -------------------------------------------------------------------

/// A tool call waiting for the UI thread.
pub struct Request {
    tool: String,
    args: Value,
    reply: Sender<Value>,
}

pub struct Server {
    rx: Receiver<Request>,
    token: String,
    endpoint: Option<PathBuf>,
    stop: Arc<AtomicBool>,
}

struct ConnGuard(Arc<AtomicUsize>);

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn read_bounded_line(reader: &mut impl BufRead, out: &mut String, max_bytes: usize) -> std::io::Result<usize> {
    out.clear();
    if out.capacity() > 64 * 1024 {
        out.shrink_to(64 * 1024);
    }
    let mut buf = Vec::new();
    let n = reader.take((max_bytes + 1) as u64).read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(0);
    }
    if buf.len() > max_bytes {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "request too large"));
    }
    *out = String::from_utf8(buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok(n)
}

impl Server {
    /// Starts listening. Failing to is not fatal: the app works without it.
    pub fn start(ctx: &egui::Context) -> Option<Server> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
        let _ = listener.set_nonblocking(true);
        let port = listener.local_addr().ok()?.port();
        let token = bw_core::model::new_id();
        let endpoint = endpoint_path();
        if let Some(p) = &endpoint {
            let text = json!({"port": port, "token": token, "pid": std::process::id()}).to_string();
            if write_private(p, &text).is_err() {
                return None;
            }
        }
        let (tx, rx) = mpsc::sync_channel(REQUEST_QUEUE_CAP);
        let stop = Arc::new(AtomicBool::new(false));
        let active_conns = Arc::new(AtomicUsize::new(0));
        let ctx = ctx.clone();
        let tok = token.clone();
        let stop_listener = stop.clone();
        std::thread::Builder::new()
            .name("mcp-listener".into())
            .spawn(move || {
                while !stop_listener.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            if active_conns.fetch_add(1, Ordering::Relaxed) >= MAX_CONNS {
                                active_conns.fetch_sub(1, Ordering::Relaxed);
                                continue;
                            }
                            let (tx, ctx, tok) = (tx.clone(), ctx.clone(), tok.clone());
                            let stop_conn = stop_listener.clone();
                            let guard = ConnGuard(active_conns.clone());
                            let _ = std::thread::Builder::new()
                                .name("mcp-conn".into())
                                .spawn(move || {
                                    let _guard = guard;
                                    serve_connection(stream, &tok, &tx, &ctx, &stop_conn);
                                });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        Err(_) => break,
                    }
                }
            })
            .ok()?;
        Some(Server { rx, token, endpoint, stop })
    }

    /// Runs the tool calls that have arrived. Called once per frame.
    pub fn process(app: &mut App, ctx: &egui::Context) {
        let Some(server) = &app.mcp else { return };
        let requests: Vec<Request> = server.rx.try_iter().collect();
        for r in requests {
            let out = run_tool(app, ctx, &r.tool, &r.args);
            let _ = r.reply.send(out);
        }
    }

    /// Signals listener/connection threads to stop and removes the endpoint file,
    /// if it is still ours (another window may have taken over since).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let Some(p) = &self.endpoint else { return };
        let ours = std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .is_some_and(|v| v["token"] == self.token.as_str());
        if ours {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn serve_connection(
    stream: TcpStream,
    token: &str,
    tx: &SyncSender<Request>,
    ctx: &egui::Context,
    stop: &AtomicBool,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(write_half) = stream.try_clone() else { return };
    let mut out = std::io::BufWriter::new(write_half);
    let mut reader = BufReader::new(stream);
    let mut line = String::new();

    // The first line must carry the token from the endpoint file.
    if !matches!(read_bounded_line(&mut reader, &mut line, 16 * 1024), Ok(n) if n > 0) {
        return;
    }
    let given = serde_json::from_str::<Value>(&line).ok();
    if given.as_ref().and_then(|v| v["token"].as_str()) != Some(token) {
        let _ = writeln!(out, "{}", json!({"error": "bad token"}));
        let _ = out.flush();
        return;
    }
    let _ = writeln!(out, "{}", json!({"ok": true}));
    let _ = out.flush();

    while !stop.load(Ordering::Relaxed) {
        match read_bounded_line(&mut reader, &mut line, MAX_REQUEST_BYTES) {
            Ok(0) => return,
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                continue;
            }
            Err(_) => return,
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(v) => {
                let (rtx, rrx) = mpsc::channel();
                let req = Request {
                    tool: v["tool"].as_str().unwrap_or_default().to_string(),
                    args: v.get("args").cloned().unwrap_or(json!({})),
                    reply: rtx,
                };
                match tx.try_send(req) {
                    Ok(()) => {
                        ctx.request_repaint();
                        rrx.recv_timeout(CALL_TIMEOUT)
                            .unwrap_or_else(|_| json!({"error": "Branchwork did not answer in time"}))
                    }
                    Err(mpsc::TrySendError::Full(_)) => json!({"error": "Branchwork is busy; try again"}),
                    Err(mpsc::TrySendError::Disconnected(_)) => return,
                }
            }
            Err(e) => json!({"error": format!("bad request: {e}")}),
        };
        if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}

/// Runs one tool on the UI thread. Returns `{"result": ...}`,
/// `{"image": base64, "text": ...}` or `{"error": ...}`.
fn run_tool(app: &mut App, ctx: &egui::Context, tool: &str, args: &Value) -> Value {
    let read_only = matches!(tool, "get_document" | "get_map" | "find_topics" | "render_preview");
    if !read_only {
        // Commit a title being typed so the agent's edit doesn't fight it.
        app.end_edit(ctx, true);
    }
    let rev = app.tab().ed.revision;
    let res = match automation::call(&mut app.tab_mut().ed, tool, args) {
        Some(r) => r.map(|o| match o {
            Output::Json(v) if tool == "get_document" => Output::Json(add_app_state(app, v)),
            o => o,
        }),
        None => app_tool(app, ctx, tool, args).map(Output::Json),
    };
    app.fix_selection();
    if app.tab().ed.revision != rev {
        ctx.request_repaint();
    }
    match res {
        Ok(Output::Json(v)) => json!({"result": v}),
        Ok(Output::Png { data, note }) => json!({"image": automation::base64(&data), "text": note}),
        Err(e) => json!({"error": e}),
    }
}

fn add_app_state(app: &App, mut v: Value) -> Value {
    let tab = app.tab();
    let sel: Vec<Value> = app
        .selection()
        .iter()
        .filter_map(|id| tab.ed.topic(id).map(|t| json!({"id": t.id, "title": t.title})))
        .collect();
    v["selection"] = json!(sel);
    v["file"] = json!(tab.path.as_ref().map(|p| p.display().to_string()));
    v["unsaved_changes"] = json!(app.dirty());
    v
}

// ---- tools that need the app ------------------------------------------------------------

fn app_tools() -> Vec<Value> {
    let ids = json!({"type": "array", "items": {"type": "string"}});
    let path = |what: &str| json!({"type": "string", "description": what});
    vec![
        json!({
            "name": "select_topics",
            "description": "Selects topics in the app (on the sheet shown), so the person can see what you mean. An empty list selects the central topic.",
            "inputSchema": {"type": "object", "required": ["ids"], "properties": {"ids": ids}}
        }),
        json!({
            "name": "save",
            "description": "Saves the map. Without a path, saves to the file it was opened from. With a path (absolute, ending in .md, .markdown, or .xmind), saves there and keeps that as the map's file. .md is the native full-fidelity format; .xmind loses themes and line styles.",
            "inputSchema": {"type": "object", "properties": {"path": path("Absolute path ending in .md (native default) or .xmind")}}
        }),
        json!({
            "name": "export",
            "description": "Writes a sheet to a file without changing which file the map is saved to. The format comes from the extension: .png .svg .pdf (pictures), .md .opml .mm .txt (outlines), or .xmind (whole map).",
            "inputSchema": {"type": "object", "required": ["path"], "properties": {
                "path": path("Absolute path"),
                "sheet": {"type": "integer", "minimum": 0, "description": "Default: the sheet shown"}
            }}
        }),
        json!({
            "name": "open_file",
            "description": "Opens a map file (.md, .markdown, .xmind, .opml, .mm, .txt, or legacy .bwmap) in the app, replacing the open map. .md files open natively for in-place editing and saving. Refused if the open map has unsaved changes, unless discard_unsaved is true.",
            "inputSchema": {"type": "object", "required": ["path"], "properties": {
                "path": path("Absolute path"),
                "discard_unsaved": {"type": "boolean"}
            }},
            "annotations": {"destructiveHint": true}
        }),
        json!({
            "name": "new_map",
            "description": "Starts a new blank map in the app. Refused if the open map has unsaved changes, unless discard_unsaved is true.",
            "inputSchema": {"type": "object", "properties": {"discard_unsaved": {"type": "boolean"}}},
            "annotations": {"destructiveHint": true}
        }),
    ]
}

fn abs_path(args: &Value) -> Result<PathBuf, String> {
    let p = PathBuf::from(args["path"].as_str().ok_or("path is required")?);
    if !p.is_absolute() {
        return Err("path must be absolute".into());
    }
    Ok(p)
}

fn check_discard(app: &App, args: &Value) -> Result<(), String> {
    if app.dirty() && args["discard_unsaved"].as_bool() != Some(true) {
        return Err("the open map has unsaved changes: save it first, or pass discard_unsaved: true \
                    (only if the person agreed to lose them)"
            .into());
    }
    Ok(())
}

fn app_tool(app: &mut App, ctx: &egui::Context, tool: &str, args: &Value) -> Result<Value, String> {
    match tool {
        "select_topics" => {
            let ids: Vec<String> = args["ids"]
                .as_array()
                .ok_or("ids is required")?
                .iter()
                .map(|v| v.as_str().map(str::to_string).ok_or("ids must be strings"))
                .collect::<Result<_, _>>()?;
            if let Some(bad) = ids.iter().find(|id| app.tab().ed.topic(id).is_none()) {
                return Err(format!("no topic with id {bad:?} on the sheet shown"));
            }
            if ids.is_empty() {
                let root = app.tab().ed.root().id.clone();
                app.select(root);
            } else {
                app.select_many(ids, false);
                let tab = app.tab_mut();
                tab.reveal_map = true;
                tab.reveal_outline = true;
            }
            Ok(json!({"selected": app.selection().len()}))
        }
        "save" => {
            let path = match args.get("path").filter(|v| !v.is_null()) {
                Some(_) => abs_path(args)?,
                None => app.tab().path.clone().ok_or(
                    "this map has no file yet (or was imported): give a path ending in .md or .xmind",
                )?,
            };
            if !matches!(Format::from_path(&path), Some(Format::Markdown | Format::XMind)) {
                return Err("save writes .md or .xmind; use export for other formats".into());
            }
            {
                let save_fold = app.save_fold_state;
                let tab = app.tab_mut();
                io::save_path_with_options(&path, &tab.ed.doc, tab.ed.active, save_fold)?;
                tab.saved_rev = tab.ed.revision;
                tab.path = Some(path.clone());
            }
            app.set_status(ctx, format!("Saved {} (by agent)", path.display()));
            Ok(json!({"saved": path.display().to_string()}))
        }
        "export" => {
            let path = abs_path(args)?;
            let fmt = Format::from_path(&path)
                .ok_or("unknown file type; use .png .svg .pdf .md .opml .mm .txt or .xmind")?;
            let tab = app.tab();
            let sheet = match args.get("sheet").and_then(Value::as_u64) {
                Some(i) if (i as usize) < tab.ed.doc.sheets.len() => i as usize,
                Some(i) => return Err(format!("there is no sheet {i}")),
                None => tab.ed.active,
            };
            if fmt == Format::Markdown && args.get("sheet").is_some() {
                let single = bw_core::model::Document { sheets: vec![tab.ed.doc.sheets[sheet].clone()] };
                io::save_path_with_options(&path, &single, 0, app.save_fold_state)?;
            } else {
                io::save_path_with_options(&path, &tab.ed.doc, sheet, app.save_fold_state)?;
            }
            app.set_status(ctx, format!("Exported {} (by agent)", path.display()));
            Ok(json!({"exported": path.display().to_string()}))
        }
        "open_file" => {
            let path = abs_path(args)?;
            check_discard(app, args)?;
            // Check first, so a bad file is reported to the agent, not in a dialog.
            io::open_path_with_options(&path, app.save_fold_state)
                .map_err(|e| format!("could not open {}: {e}", path.display()))?;
            app.open_file(path);
            let v = automation::call(&mut app.tab_mut().ed, "get_document", &json!({}));
            match v {
                Some(Ok(Output::Json(v))) => Ok(add_app_state(app, v)),
                _ => Ok(json!({})),
            }
        }
        "new_map" => {
            check_discard(app, args)?;
            app.new_doc();
            let root = app.tab().ed.root();
            Ok(json!({"central_topic": {"id": root.id, "title": root.title}}))
        }
        _ => Err(format!("unknown tool {tool:?}")),
    }
}

// ---- `branchwork mcp`: the stdio bridge -----------------------------------------------------

struct Conn {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Conn {
    fn open() -> Result<Conn, String> {
        let path = endpoint_path().ok_or("cannot find the endpoint file location")?;
        let text = std::fs::read_to_string(&path).map_err(|_| "Branchwork is not running".to_string())?;
        let ep: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let port = ep["port"].as_u64().ok_or("bad endpoint file")? as u16;
        let stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2))
            .map_err(|_| "Branchwork is not running".to_string())?;
        stream.set_read_timeout(Some(CALL_TIMEOUT + Duration::from_secs(5))).ok();
        let mut c = Conn { reader: BufReader::new(stream.try_clone().map_err(|e| e.to_string())?), writer: stream };
        let hello = c.exchange(&json!({"token": ep["token"]}))?;
        if hello["ok"] != true {
            return Err("Branchwork refused the connection".into());
        }
        Ok(c)
    }

    fn exchange(&mut self, msg: &Value) -> Result<Value, String> {
        writeln!(self.writer, "{msg}").and_then(|_| self.writer.flush()).map_err(|e| e.to_string())?;
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => Err("lost the connection to Branchwork".into()),
            Ok(_) => serde_json::from_str(&line).map_err(|e| e.to_string()),
        }
    }
}

/// Starts the app (its window opens) and waits until it accepts connections.
fn launch_app() -> Result<Conn, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // Its own process group, so the window stays open when the agent stops.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn().map_err(|e| format!("could not start Branchwork: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        std::thread::sleep(Duration::from_millis(250));
        match Conn::open() {
            Ok(c) => return Ok(c),
            Err(e) if Instant::now() > deadline => return Err(format!("started Branchwork but could not reach it: {e}")),
            Err(_) => {}
        }
    }
}

struct Bridge {
    conn: Option<Conn>,
}

impl Bridge {
    fn call_app(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let msg = json!({"tool": tool, "args": args});
        // Reuse the connection; if it went away (app restarted), connect again once.
        for attempt in 0..2 {
            if self.conn.is_none() {
                self.conn = Some(match Conn::open() {
                    Ok(c) => c,
                    Err(_) if attempt == 0 => launch_app()?,
                    Err(e) => return Err(e),
                });
            }
            match self.conn.as_mut().unwrap().exchange(&msg) {
                Ok(v) => return Ok(v),
                Err(_) => self.conn = None,
            }
        }
        Err("lost the connection to Branchwork".into())
    }

    fn tools_call(&mut self, params: &Value) -> Value {
        let name = params["name"].as_str().unwrap_or_default();
        let args = params.get("arguments").cloned().unwrap_or(json!({}));
        let text = |s: String, err: bool| json!({"content": [{"type": "text", "text": s}], "isError": err});
        match self.call_app(name, args) {
            Ok(v) if v.get("image").is_some() => json!({"content": [
                {"type": "image", "data": v["image"], "mimeType": "image/png"},
                {"type": "text", "text": v["text"]}
            ]}),
            Ok(v) if v.get("error").is_some() => text(v["error"].as_str().unwrap_or("error").to_string(), true),
            Ok(v) => text(serde_json::to_string_pretty(&v["result"]).unwrap_or_default(), false),
            Err(e) => text(e, true),
        }
    }

    fn handle(&mut self, msg: &Value) -> Option<Value> {
        let id = msg.get("id")?.clone(); // notifications get no answer
        let method = msg["method"].as_str().unwrap_or_default();
        let result = match method {
            "initialize" => {
                let asked = msg["params"]["protocolVersion"].as_str().unwrap_or_default();
                let version = PROTOCOL_VERSIONS.iter().find(|v| **v == asked).unwrap_or(&PROTOCOL_VERSIONS[0]);
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "branchwork", "title": "Branchwork", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                })
            }
            "ping" => json!({}),
            "tools/list" => {
                let mut tools = automation::tools();
                tools.extend(app_tools());
                json!({"tools": tools})
            }
            "tools/call" => self.tools_call(&msg["params"]),
            _ => {
                return Some(json!({"jsonrpc": "2.0", "id": id,
                    "error": {"code": -32601, "message": format!("method not found: {method}")}}))
            }
        };
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }
}

/// `branchwork mcp`: serve MCP on stdin/stdout until stdin closes.
pub fn run_bridge() {
    let mut bridge = Bridge { conn: None };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let out: Vec<Value> = batch.iter().filter_map(|m| bridge.handle(m)).collect();
                (!out.is_empty()).then_some(Value::Array(out))
            }
            Ok(msg) => bridge.handle(&msg),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null,
                "error": {"code": -32700, "message": format!("parse error: {e}")}})),
        };
        if let Some(r) = reply {
            if writeln!(stdout, "{r}").and_then(|_| stdout.flush()).is_err() {
                break;
            }
        }
    }
}
