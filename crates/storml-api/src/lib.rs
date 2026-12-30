//! Engine integration layer (docs/design.md §7.1):
//! - Native Rust `StoryHost` managing sessions directly over a Story Base Folder (with hot-reload)
//! - HTTP/1.1 JSON REST server (with CORS for web games like Mực Nôm on Vite)
//! - Line-delimited JSON-RPC 2.0 over `stdio` for subprocess engine integration (Godot, Unity, Unreal, etc.)

mod studio;

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use serde_json::{json, Value as Json};
use storml_check::check_project;
use storml_ir::{compile, Story};
use storml_syntax::Value;
use storml_vm::{RollMode, Session};
use storml_world::Project;

pub struct StoryHost {
    root: PathBuf,
    story: Story,
    sessions: BTreeMap<String, Session>,
    next_id: u64,
}

impl StoryHost {
    pub fn open(path: &Path) -> Result<Self, String> {
        let story = load_story(path)?;
        Ok(Self {
            root: path.to_path_buf(),
            story,
            sessions: BTreeMap::new(),
            next_id: 1,
        })
    }

    /// Opens a story folder for Studio editing even if the project currently has check errors.
    pub fn open_tolerant(path: &Path) -> Result<Self, String> {
        let proj = Project::load(path)?;
        let story = compile(&proj);
        Ok(Self {
            root: path.to_path_buf(),
            story,
            sessions: BTreeMap::new(),
            next_id: 1,
        })
    }

    pub fn from_story(story: Story) -> Self {
        Self { root: PathBuf::new(), story, sessions: BTreeMap::new(), next_id: 1 }
    }

    pub fn reload(&mut self) -> Result<Json, String> {
        let story = load_story(&self.root)?;
        let node_count = story.nodes.len();
        self.story = story.clone();
        for s in self.sessions.values_mut() {
            s.hot_reload(story.clone());
        }
        Ok(json!({ "reloaded": true, "nodes": node_count }))
    }

    /// Dispatches a JSON-RPC method or REST route name (`project.info`, `session.start`, ...).
    pub fn dispatch(&mut self, method: &str, params: &Json) -> Result<Json, String> {
        match method {
            "project.info" => Ok(json!({
                "name": self.story.name,
                "entry": self.story.entry,
                "ir_version": self.story.ir_version,
                "nodes": self.story.nodes.keys().collect::<Vec<_>>(),
                "push_nodes": self.story.nodes.values().filter(|n| n.push.is_some()).map(|n| &n.id).collect::<Vec<_>>(),
                "characters": self.story.characters,
                "skills": self.story.skills,
                "initial_state": self.story.initial_state,
                "game_mocks": self.story.game_mocks,
            })),
            "project.reload" => self.reload(),
            "session.start" => {
                let sid = params
                    .get("session_id")
                    .and_then(Json::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        let id = format!("s{}", self.next_id);
                        self.next_id += 1;
                        id
                    });
                let seed = params.get("seed").and_then(Json::as_u64).unwrap_or(0xCAFE_BABE);
                let mut session = Session::new(self.story.clone(), seed);
                if params.get("roll_mode").and_then(Json::as_str) == Some("manual") {
                    session.roll_mode = RollMode::Manual;
                }
                if let Some(loc) = params.get("locale").and_then(Json::as_str) {
                    session.set_locale(Some(loc.to_string()));
                }
                apply_map_patch(params.get("state"), &mut session.state);
                apply_map_patch(params.get("game"), &mut session.game);
                let entry = params.get("entry").and_then(Json::as_str);
                let step = session.start(entry)?;
                self.sessions.insert(sid.clone(), session);
                Ok(json!({ "session_id": sid, "step": step }))
            }
            "session.choose" => {
                let sid = req_str(params, "session_id")?;
                let idx = params
                    .get("choice_index")
                    .and_then(Json::as_u64)
                    .ok_or_else(|| "missing `choice_index`".to_string())? as usize;
                let s = self.session_mut(sid)?;
                apply_map_patch(params.get("game"), &mut s.game);
                let step = s.choose(idx)?;
                Ok(json!({ "session_id": sid, "step": step }))
            }
            "session.push" => {
                let sid = req_str(params, "session_id")?;
                let node = req_str(params, "node")?;
                let now_ms = params.get("now_ms").and_then(Json::as_u64).unwrap_or(0);
                let s = self.session_mut(sid)?;
                apply_map_patch(params.get("game"), &mut s.game);
                let push = s.trigger_push(node, now_ms)?;
                Ok(json!({ "session_id": sid, "push": push }))
            }
            "session.roll" => {
                let sid = req_str(params, "session_id")?;
                let raw = params
                    .get("raw_die")
                    .and_then(Json::as_i64)
                    .ok_or_else(|| "missing `raw_die`".to_string())?;
                let s = self.session_mut(sid)?;
                let step = s.supply_roll(raw)?;
                Ok(json!({ "session_id": sid, "step": step }))
            }
            "session.state" => {
                let sid = req_str(params, "session_id")?;
                let s = self.session_mut(sid)?;
                apply_map_patch(params.get("patch_state"), &mut s.state);
                apply_map_patch(params.get("patch_game"), &mut s.game);
                Ok(json!({ "session_id": sid, "state": s.state, "game": s.game }))
            }
            "session.undo" => {
                let sid = req_str(params, "session_id")?;
                let s = self.session_mut(sid)?;
                let step = s.undo()?;
                Ok(json!({ "session_id": sid, "step": step }))
            }
            "studio.project" => studio::project_snapshot(&self.root),
            "studio.layout" => studio::save_layout(&self.root, params),
            "studio.node.save" => {
                let snap = studio::save_node(&self.root, params)?;
                let _ = self.reload();
                Ok(snap)
            }
            "studio.node.connect" => {
                let snap = studio::connect_nodes(&self.root, params)?;
                let _ = self.reload();
                Ok(snap)
            }
            "studio.node.delete" => {
                let snap = studio::delete_node(&self.root, params)?;
                let _ = self.reload();
                Ok(snap)
            }
            "studio.locale.save" => {
                let snap = studio::save_locale(&self.root, params)?;
                let _ = self.reload();
                Ok(snap)
            }
            "studio.locale.export" => studio::export_locale(&self.root, params),
            "studio.locale.import" => {
                let snap = studio::import_locale(&self.root, params)?;
                let _ = self.reload();
                Ok(snap)
            }
            "studio.manifest.save" => {
                let snap = studio::save_manifest(&self.root, params)?;
                let _ = self.reload();
                Ok(snap)
            }
            "studio.build" => studio::build_story_ir(&self.root, params),
            other => Err(format!("unknown method `{other}`")),
        }
    }

    fn session_mut(&mut self, sid: &str) -> Result<&mut Session, String> {
        self.sessions
            .get_mut(sid)
            .ok_or_else(|| format!("unknown session `{sid}`"))
    }

    /// Runs line-delimited JSON-RPC 2.0 over `stdin` / `stdout`.
    pub fn serve_stdio(&mut self) -> io::Result<()> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let mut reader = BufReader::new(stdin.lock());
        let mut writer = stdout.lock();
        self.serve_rpc(&mut reader, &mut writer)
    }

    pub fn serve_rpc<R: BufRead, W: Write>(&mut self, reader: &mut R, writer: &mut W) -> io::Result<()> {
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let req: Json = match serde_json::from_str(trimmed) {
                Ok(v) => v,
                Err(e) => {
                    let err = json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":e.to_string()}});
                    writeln!(writer, "{err}")?;
                    writer.flush()?;
                    continue;
                }
            };
            let id = req.get("id").cloned().unwrap_or(Json::Null);
            let method = req.get("method").and_then(Json::as_str).unwrap_or("");
            let params = req.get("params").cloned().unwrap_or(json!({}));
            let resp = match self.dispatch(method, &params) {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                Err(msg) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": msg } }),
            };
            writeln!(writer, "{resp}")?;
            writer.flush()?;
        }
        Ok(())
    }

    /// Starts a lightweight HTTP/1.1 JSON REST server with CORS enabled.
    pub fn serve_http(&mut self, addr: &str) -> io::Result<()> {
        self.serve_http_with_static(addr, None)
    }

    /// Starts HTTP/1.1 JSON REST server + optional static directory for StorML Studio UI.
    pub fn serve_http_with_static(&mut self, addr: &str, static_dir: Option<&Path>) -> io::Result<()> {
        let listener = TcpListener::bind(addr)?;
        for stream in listener.incoming().flatten() {
            let _ = self.handle_http(stream, static_dir);
        }
        Ok(())
    }

    fn handle_http(&mut self, mut stream: TcpStream, static_dir: Option<&Path>) -> io::Result<()> {
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut req_line = String::new();
        if reader.read_line(&mut req_line)? == 0 {
            return Ok(());
        }
        let mut parts = req_line.split_whitespace();
        let verb = parts.next().unwrap_or("");
        let raw_path = parts.next().unwrap_or("/");
        let path = raw_path.split('?').next().unwrap_or(raw_path);

        let mut content_len = 0usize;
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
                break;
            }
            if let Some(v) = h.trim().strip_prefix("Content-Length:").or_else(|| h.trim().strip_prefix("content-length:")) {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
        if verb == "OPTIONS" {
            return write_http(&mut stream, "204 No Content", "");
        }
        let mut body = vec![0u8; content_len];
        if content_len > 0 {
            reader.read_exact(&mut body)?;
        }

        // Serve static Studio UI assets for non-API GET requests when configured.
        if verb == "GET" && !path.starts_with("/api/") && path != "/rpc" {
            if let Some(dir) = static_dir {
                return serve_static(&mut stream, dir, path);
            }
        }

        let params: Json = if body.is_empty() {
            json!({})
        } else {
            match serde_json::from_slice(&body) {
                Ok(v) => v,
                Err(e) => {
                    let err = json!({ "error": format!("invalid JSON body: {e}") }).to_string();
                    return write_http(&mut stream, "400 Bad Request", &err);
                }
            }
        };

        let method: Option<String> = match path {
            "/api/v1/project/info" => Some("project.info".into()),
            "/api/v1/project/reload" => Some("project.reload".into()),
            "/api/v1/session/start" => Some("session.start".into()),
            "/api/v1/session/choose" => Some("session.choose".into()),
            "/api/v1/session/push" => Some("session.push".into()),
            "/api/v1/session/roll" => Some("session.roll".into()),
            "/api/v1/session/state" => Some("session.state".into()),
            "/api/v1/session/undo" => Some("session.undo".into()),
            "/api/v1/studio/project" => Some("studio.project".into()),
            "/api/v1/studio/layout" => Some("studio.layout".into()),
            "/api/v1/studio/node/save" => Some("studio.node.save".into()),
            "/api/v1/studio/node/connect" => Some("studio.node.connect".into()),
            "/api/v1/studio/node/delete" => Some("studio.node.delete".into()),
            "/api/v1/studio/locale/save" => Some("studio.locale.save".into()),
            "/api/v1/studio/locale/export" => Some("studio.locale.export".into()),
            "/api/v1/studio/locale/import" => Some("studio.locale.import".into()),
            "/api/v1/studio/manifest/save" => Some("studio.manifest.save".into()),
            "/api/v1/studio/build" => Some("studio.build".into()),
            "/rpc" => params.get("method").and_then(Json::as_str).map(str::to_string),
            _ => None,
        };
        let Some(method) = method else {
            return write_http(&mut stream, "404 Not Found", r#"{"error":"not found"}"#);
        };
        let p = if path == "/rpc" {
            params.get("params").cloned().unwrap_or(json!({}))
        } else {
            params
        };
        match self.dispatch(&method, &p) {
            Ok(v) => write_http(&mut stream, "200 OK", &v.to_string()),
            Err(e) => write_http(&mut stream, "400 Bad Request", &json!({ "error": e }).to_string()),
        }
    }
}

fn serve_static(stream: &mut TcpStream, dir: &Path, req_path: &str) -> io::Result<()> {
    let clean = req_path.trim_start_matches('/');
    if clean.contains("..") {
        return write_http(stream, "403 Forbidden", r#"{"error":"forbidden"}"#);
    }
    let candidate = if clean.is_empty() { dir.join("index.html") } else { dir.join(clean) };
    let target = if candidate.is_file() { candidate } else { dir.join("index.html") };
    let Ok(bytes) = std::fs::read(&target) else {
        return write_http(stream, "404 Not Found", r#"{"error":"studio dist not built"}"#);
    };
    let mime = match target.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("json") => "application/json; charset=utf-8",
        _ => "application/octet-stream",
    };
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    )?;
    stream.write_all(&bytes)?;
    stream.flush()
}

fn write_http(stream: &mut TcpStream, status: &str, body: &str) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

fn req_str<'a>(params: &'a Json, key: &str) -> Result<&'a str, String> {
    params
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("missing `{key}`"))
}

fn apply_map_patch(val: Option<&Json>, target: &mut BTreeMap<String, Value>) {
    if let Some(Json::Object(map)) = val {
        for (k, v) in map {
            if let Ok(sv) = serde_json::from_value::<Value>(v.clone()) {
                target.insert(k.clone(), sv);
            }
        }
    }
}

fn load_story(path: &Path) -> Result<Story, String> {
    let proj = Project::load(path)?;
    let res = check_project(&proj);
    if res.has_errors() {
        let msg = res
            .diagnostics
            .iter()
            .filter(|d| d.is_error())
            .map(|d| format!("[{}] {}:{} {}", d.code, proj.file_name(d.span.file), d.span.line, d.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(msg);
    }
    Ok(compile(&proj))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_session_lifecycle() {
        let proj = Project::from_sources(
            PathBuf::new(),
            None,
            vec![(
                "s.storml".into(),
                PathBuf::from("s.storml"),
                "# intro\n@entry\nmoi: Hello {game.book_key}!\n* [Go] -> END\n# bark\n@bubble\nmoi: Hey!\n".into(),
            )],
        );
        let mut host = StoryHost::from_story(compile(&proj));
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"project.info\",\"params\":{}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session.start\",\"params\":{\"game\":{\"book_key\":\"J\"}}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"session.push\",\"params\":{\"session_id\":\"s1\",\"node\":\"bark\"}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"session.choose\",\"params\":{\"session_id\":\"s1\",\"choice_index\":0}}\n"
        );
        let mut out = Vec::new();
        host.serve_rpc(&mut input.as_bytes(), &mut out).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(s.contains("Hello J!"), "{s}");
        assert!(s.contains("Hey!"), "{s}");
        assert!(s.contains("\"ended\""), "{s}");
    }

    #[test]
    fn studio_project_snapshot_returns_graph_and_locales() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/muc-nom");
        let mut host = StoryHost::open_tolerant(&dir).unwrap();
        let snap = host.dispatch("studio.project", &json!({})).unwrap();
        assert!(snap["nodes"].as_array().unwrap().len() >= 5);
        assert!(!snap["edges"].as_array().unwrap().is_empty());
        assert!(snap["locales"]["langs"].as_array().unwrap().iter().any(|v| v == "en"));
    }
}
