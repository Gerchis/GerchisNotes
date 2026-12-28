//! `gnotes`: la línea de comandos de la aplicación (ver `docs/api.md`, «CLI»).
//!
//! Es un cliente de la API local: nunca abre la base de datos ni las notas por su cuenta,
//! para que haya un solo escritor y la interfaz se entere de los cambios. Lee `config.ini`
//! para saber el puerto y dónde está el token, y los textos del idioma elegido (`cli.*`).
//!
//! Códigos de salida: 0 correcto, 1 error de la API, 2 uso incorrecto, 3 la aplicación no
//! está en marcha o su API está desactivada.
//!
//! `gnotes mcp` es el servidor MCP por stdio (`mcp.rs`), con su propio token.

mod mcp;

use std::{
    collections::HashMap,
    fs,
    io::{self, Read},
    process::{Command, ExitCode},
    time::Duration,
};

use serde_json::{Map, Value, json};
use tauri_app_lib::cli::{self, Env};

enum Fail {
    /// Uso incorrecto: el detalle, ya traducido.
    Usage(String),
    /// Error de la API: `{ code, message }`.
    Api(Value),
    /// La aplicación no está en marcha o su API está desactivada: el mensaje, ya traducido.
    Down(String),
}

type Out = Result<(), Fail>;

/// Opciones que llevan valor.
const VALUE_OPTIONS: &[&str] = &["--date", "--parent", "--parent-text", "--repeat", "--index", "--from", "--to", "--dates", "--focus"];
const FLAGS: &[&str] = &["--tree", "--json"];

struct Args {
    pos: Vec<String>,
    opts: HashMap<String, String>,
    flags: Vec<String>,
}

struct Ctx {
    env: Env,
    json: bool,
    tree: bool,
    opts: HashMap<String, String>,
}

fn main() -> ExitCode {
    let env = match Env::load() {
        Ok(env) => env,
        Err(e) => {
            eprintln!("gnotes: {e}");
            return ExitCode::from(1);
        }
    };
    let args = match parse(&env, std::env::args().skip(1).collect()) {
        Ok(args) => args,
        Err(fail) => return finish(&env, false, Err(fail)),
    };
    // El servidor MCP habla por stdin y stdout hasta que el agente lo cierra.
    if args.pos.first().is_some_and(|c| c == "mcp") {
        if let Some(extra) = args.pos.get(1).or(args.opts.keys().next()).or(args.flags.first()) {
            let fail = Fail::Usage(env.i18n.tr("cli.unknownOption", &[("option", extra)]));
            return finish(&env, false, Err(fail));
        }
        return match mcp::serve(env) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{message}");
                ExitCode::from(1)
            }
        };
    }
    let json = args.flags.iter().any(|f| f == "--json");
    let tree = args.flags.iter().any(|f| f == "--tree");
    let ctx = Ctx { env, json, tree, opts: args.opts };
    let result = run(&ctx, &args.pos);
    finish(&ctx.env, json, result)
}

fn finish(env: &Env, json: bool, result: Out) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail::Usage(detail)) => {
            eprintln!("{}", env.i18n.tr("cli.usage", &[("error", &detail)]));
            ExitCode::from(2)
        }
        Err(Fail::Api(error)) => {
            if json {
                println!("{error}");
            } else {
                eprintln!("{}", error["message"].as_str().unwrap_or("error"));
            }
            ExitCode::from(1)
        }
        Err(Fail::Down(message)) => {
            eprintln!("{message}");
            ExitCode::from(3)
        }
    }
}

fn parse(env: &Env, raw: Vec<String>) -> Result<Args, Fail> {
    let mut args = Args { pos: Vec::new(), opts: HashMap::new(), flags: Vec::new() };
    let mut iter = raw.into_iter();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            args.pos.extend(iter.by_ref());
            break;
        }
        if arg == "-h" || arg == "--help" {
            args.pos.insert(0, "help".into());
            continue;
        }
        if !arg.starts_with("--") {
            args.pos.push(arg);
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None => (arg.clone(), None),
        };
        if FLAGS.contains(&name.as_str()) && inline.is_none() {
            args.flags.push(name);
        } else if VALUE_OPTIONS.contains(&name.as_str()) {
            let value = inline.or_else(|| iter.next()).ok_or_else(|| Fail::Usage(env.i18n.tr("cli.missingValue", &[("option", &name)])))?;
            args.opts.insert(name, value);
        } else {
            return Err(Fail::Usage(env.i18n.tr("cli.unknownOption", &[("option", &name)])));
        }
    }
    Ok(args)
}

fn run(ctx: &Ctx, pos: &[String]) -> Out {
    let word = |i: usize| pos.get(i).map(String::as_str);
    match (word(0), word(1)) {
        (None, _) => {
            eprintln!("{}", ctx.t("cli.help"));
            Err(Fail::Usage(ctx.tr("cli.missingArgument", &[("argument", "<command>")])))
        }
        (Some("help"), _) => {
            println!("{}", ctx.t("cli.help"));
            Ok(())
        }
        (Some("status"), _) => status(ctx),
        (Some("note"), Some("show")) => note_show(ctx, pos.get(2)),
        (Some("note"), Some("append")) => note_append(ctx, &pos[2..]),
        (Some("note"), Some("edit")) => note_edit(ctx, pos.get(2)),
        (Some("task"), Some("list")) => task_list(ctx, pos.get(2)),
        (Some("task"), Some("add")) => task_add(ctx, &pos[2..]),
        (Some("task"), Some(state @ ("done" | "start" | "reopen"))) => task_state(ctx, state, pos.get(2)),
        (Some("task"), Some("edit")) => task_edit(ctx, pos.get(2), &pos[pos.len().min(3)..]),
        (Some("task"), Some("move")) => task_move(ctx, pos.get(2)),
        (Some("task"), Some("rm")) => task_rm(ctx, pos.get(2)),
        (Some("task"), Some("repeat")) => task_repeat(ctx, pos.get(2), pos.get(3)),
        (Some("task"), Some("norepeat")) => task_norepeat(ctx, pos.get(2)),
        (Some("timer"), Some(action @ ("start" | "pause" | "reset"))) => timer(ctx, action, pos.get(2)),
        (Some("repeat"), Some("list")) => repeat_list(ctx),
        (Some("repeat"), Some("show")) => repeat_show(ctx, pos.get(2)),
        (Some("repeat"), Some("upcoming")) => repeat_upcoming(ctx),
        (Some("repeat"), Some("cancel")) => repeat_cancel(ctx, pos.get(2)),
        (Some("import"), _) => import(ctx),
        (Some("days"), _) => days(ctx),
        (Some(action @ ("show" | "hide" | "toggle")), None) => window(ctx, action),
        (Some("open"), _) => open(ctx, pos.get(1)),
        (Some(command), sub) => {
            let command = sub.map_or(command.to_string(), |s| format!("{command} {s}"));
            Err(Fail::Usage(ctx.tr("cli.unknownCommand", &[("command", &command)])))
        }
    }
}

// --- Contexto y llamadas ---

impl Ctx {
    fn t(&self, key: &str) -> String {
        self.env.i18n.t(key)
    }

    fn tr(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.env.i18n.tr(key, args)
    }

    fn opt(&self, name: &str) -> Option<&str> {
        self.opts.get(name).map(String::as_str)
    }

    fn missing(&self, argument: &str) -> Fail {
        Fail::Usage(self.tr("cli.missingArgument", &[("argument", argument)]))
    }

    fn number(&self, value: Option<&String>, argument: &str) -> Result<i64, Fail> {
        let value = value.ok_or_else(|| self.missing(argument))?;
        value.parse().map_err(|_| Fail::Usage(self.tr("cli.badNumber", &[("value", value)])))
    }

    fn settings_file(&self) -> String {
        self.env.settings_file.display().to_string()
    }

    /// Llama a la API con el token de la CLI. `204` da `null`.
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Fail> {
        let file = self.settings_file();
        match request(&self.env, &self.env.token_file, method, path, body, None) {
            Ok(value) => Ok(value),
            Err(CallError::NoToken) => {
                let token_file = self.env.token_file.display().to_string();
                Err(Fail::Down(self.tr("cli.noToken", &[("token", &token_file), ("file", &file)])))
            }
            Err(CallError::Down) => Err(Fail::Down(self.tr("cli.notRunning", &[("port", &self.env.port.to_string()), ("file", &file)]))),
            Err(CallError::Bad(detail)) => Err(Fail::Usage(detail)),
            Err(CallError::Api(value)) if value["code"] == "apiDisabled" => {
                let message = value["message"].as_str().unwrap_or_default();
                Err(Fail::Down(format!("{message}\n{}", self.tr("cli.enableApi", &[("file", &file)]))))
            }
            Err(CallError::Api(value)) => Err(Fail::Api(value)),
        }
    }

    /// Con `--json`, la respuesta tal cual; si no, `human`.
    fn show(&self, value: &Value, human: impl FnOnce()) {
        if self.json {
            if !value.is_null() {
                println!("{}", serde_json::to_string_pretty(value).unwrap_or_default());
            }
        } else {
            human();
        }
    }

    /// Avisa si se ha creado la madre por `--parent-text`, para que una errata no pase desapercibida.
    fn warn_created(&self, parent: &Value) {
        if !self.json && parent["created"] == true {
            let id = parent["task"]["id"].to_string();
            let text = parent["task"]["text"].as_str().unwrap_or_default();
            eprintln!("{}", self.tr("cli.parentCreated", &[("id", &id), ("text", text)]));
        }
    }

    fn frequency(&self, frequency: &str) -> String {
        match frequency {
            "daily" | "weekly" | "monthly" => self.t(&format!("cli.frequency.{frequency}")),
            other => other.to_string(),
        }
    }

    fn task_line(&self, task: &Value, depth: usize) -> String {
        let state = if task["done"] == true {
            "[x]"
        } else if task["inProgress"] == true {
            "[~]"
        } else {
            "[ ]"
        };
        let mut line = format!("{}{state} #{} {}", "  ".repeat(depth), task["id"], task["text"].as_str().unwrap_or_default());
        if let Some(f) = task["recurrence"].as_str() {
            line.push_str(&format!("  ↻ {}", self.frequency(f)));
        }
        line
    }

    fn print_tree(&self, nodes: &Value, depth: usize) {
        for node in nodes.as_array().into_iter().flatten() {
            println!("{}", self.task_line(node, depth));
            self.print_tree(&node["children"], depth + 1);
        }
    }

    fn rule_line(&self, rule: &Value, depth: usize) -> String {
        let mut parts = vec![if rule["hostOnly"] == true {
            self.t("cli.rule.hostOnly")
        } else {
            self.frequency(rule["frequency"].as_str().unwrap_or_default())
        }];
        if let Some(next) = rule["nextDate"].as_str() {
            parts.push(self.tr("cli.rule.next", &[("date", next)]));
        }
        if let Some(id) = rule["todayTaskId"].as_i64() {
            parts.push(self.tr("cli.rule.today", &[("id", &id.to_string())]));
        }
        format!("{}#{} {} — {}", "  ".repeat(depth), rule["id"], rule["text"].as_str().unwrap_or_default(), parts.join(", "))
    }

    fn print_rules(&self, rules: &Value, depth: usize) {
        for rule in rules.as_array().into_iter().flatten() {
            println!("{}", self.rule_line(rule, depth));
            self.print_rules(&rule["children"], depth + 1);
        }
    }
}

/// Por qué no ha salido bien una llamada a la API.
enum CallError {
    /// No hay token en el archivo: la sección no se ha activado nunca, o se ha borrado.
    NoToken,
    /// No se puede conectar: la aplicación no está en marcha o no tiene el servidor activado.
    Down,
    /// La petición no se ha podido formar.
    Bad(String),
    /// La API ha respondido con un error: `{ code, message }`.
    Api(Value),
}

/// Llama a `http://127.0.0.1:<port>/v1{path}` con el token de `token_file`. `204` da `null`.
/// Es síncrona: `gnotes mcp` la llama desde `spawn_blocking`.
fn request(env: &Env, token_file: &std::path::Path, method: &str, path: &str, body: Option<Value>, if_match: Option<&str>) -> Result<Value, CallError> {
    let token = fs::read_to_string(token_file).map(|t| t.trim().to_string()).unwrap_or_default();
    if token.is_empty() {
        return Err(CallError::NoToken);
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let url = format!("http://127.0.0.1:{}/v1{path}", env.port);
    let mut request = ureq::http::Request::builder()
        .method(method)
        .uri(&url)
        .header("Authorization", format!("Bearer {token}"));
    if body.is_some() {
        request = request.header("Content-Type", "application/json");
    }
    if let Some(etag) = if_match {
        request = request.header("If-Match", format!("\"{etag}\""));
    }
    let request = request.body(body.map(|b| b.to_string()).unwrap_or_default()).map_err(|e| CallError::Bad(e.to_string()))?;
    let mut response = agent.run(request).map_err(|_| CallError::Down)?;
    let status = response.status();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    if status == 204 {
        return Ok(Value::Null);
    }
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    if status.is_success() { Ok(value) } else { Err(CallError::Api(value)) }
}

/// Codifica un valor para la URL (fechas, listas de fechas…).
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b',' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn date_or_today(date: Option<&String>) -> String {
    date.map_or("today".to_string(), |d| d.clone())
}

// --- Comandos ---

fn status(ctx: &Ctx) -> Out {
    let s = ctx.call("GET", "/status", None)?;
    ctx.show(&s, || {
        let window = if s["windowVisible"] == true { ctx.t("cli.window.visible") } else { ctx.t("cli.window.hidden") };
        println!(
            "{}",
            ctx.tr("cli.status", &[
                ("version", s["appVersion"].as_str().unwrap_or_default()),
                ("api", &s["apiVersion"].to_string()),
                ("today", s["today"].as_str().unwrap_or_default()),
                ("lang", s["lang"].as_str().unwrap_or_default()),
                ("window", &window),
            ])
        );
    });
    Ok(())
}

fn print_note(content: &str) {
    if content.ends_with('\n') {
        print!("{content}");
    } else {
        println!("{content}");
    }
}

fn note_show(ctx: &Ctx, date: Option<&String>) -> Out {
    let (from, to, dates) = (ctx.opt("--from"), ctx.opt("--to"), ctx.opt("--dates"));
    if from.is_none() && to.is_none() && dates.is_none() {
        let note = ctx.call("GET", &format!("/notes/{}", encode(&date_or_today(date))), None)?;
        ctx.show(&note, || print_note(note["content"].as_str().unwrap_or_default()));
        return Ok(());
    }
    // Varias: se sigue con `next` hasta el final, y con --json se juntan las páginas.
    let mut list: Option<Vec<String>> = dates.map(|d| d.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect());
    let mut range = (from.map(String::from), to.map(String::from));
    let (mut notes, mut missing) = (Vec::new(), Vec::new());
    loop {
        let query = match &list {
            Some(list) => format!("dates={}", encode(&list.join(","))),
            None => format!(
                "from={}&to={}",
                encode(range.0.as_deref().unwrap_or_default()),
                encode(range.1.as_deref().unwrap_or_default())
            ),
        };
        let page = ctx.call("GET", &format!("/notes?{query}"), None)?;
        for note in page["notes"].as_array().into_iter().flatten() {
            if !ctx.json {
                println!("── {} ──", note["date"].as_str().unwrap_or_default());
                print_note(note["content"].as_str().unwrap_or_default());
            }
            notes.push(note.clone());
        }
        missing.extend(page["missing"].as_array().into_iter().flatten().cloned());
        let Some(next) = page["next"].as_str() else { break };
        match &mut list {
            // Las fechas de la lista que faltan: las resueltas por la API, desde `next`.
            Some(list) => {
                let resolved: Vec<String> = list.iter().filter_map(|d| cli::resolve_date(d)).collect();
                *list = resolved.into_iter().filter(|d| d.as_str() >= next).collect();
            }
            None => range.0 = Some(next.to_string()),
        }
    }
    if ctx.json {
        println!("{}", serde_json::to_string_pretty(&json!({ "notes": notes, "missing": missing, "next": null })).unwrap_or_default());
    }
    Ok(())
}

fn note_append(ctx: &Ctx, words: &[String]) -> Out {
    let mut text = words.join(" ");
    if text == "-" {
        text.clear();
        io::stdin().read_to_string(&mut text).map_err(|e| Fail::Usage(e.to_string()))?;
        text = text.trim_end_matches(['\r', '\n']).to_string();
    }
    if text.is_empty() {
        return Err(ctx.missing("<text>"));
    }
    let date = ctx.opt("--date").unwrap_or("today").to_string();
    let result = ctx.call("POST", &format!("/notes/{}/append", encode(&date)), Some(json!({ "text": text })))?;
    ctx.show(&result, || {
        let shown = cli::resolve_date(&date).unwrap_or(date.clone());
        println!("{}", ctx.tr("cli.appended", &[("date", &shown)]));
    });
    Ok(())
}

fn note_edit(ctx: &Ctx, date: Option<&String>) -> Out {
    let date = date_or_today(date);
    let Some(path) = ctx.env.note_path(&date) else {
        return Err(Fail::Usage(ctx.tr("error.invalidDate", &[("date", &date)])));
    };
    // El programa asociado a .md no abre un archivo que no existe: se crea vacío, por la API.
    if !path.exists() {
        ctx.call("PUT", &format!("/notes/{}", encode(&date)), Some(json!({ "content": "" })))?;
    }
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).ok().filter(|e| !e.trim().is_empty());
    let result = match editor {
        Some(editor) => {
            let mut parts = editor.split_whitespace();
            let program = parts.next().unwrap_or_default();
            Command::new(program).args(parts).arg(&path).status().map(|_| ())
        }
        None if cfg!(windows) => Command::new("cmd").args(["/C", "start", ""]).arg(&path).status().map(|_| ()),
        None if cfg!(target_os = "macos") => Command::new("open").arg(&path).status().map(|_| ()),
        None => Command::new("xdg-open").arg(&path).status().map(|_| ()),
    };
    result.map_err(|e| Fail::Api(json!({ "code": "editorFailed", "message": ctx.tr("cli.editorFailed", &[("error", &e.to_string())]) })))
}

fn task_list(ctx: &Ctx, date: Option<&String>) -> Out {
    let date = date_or_today(date);
    // En texto siempre se muestra en árbol; --tree cambia la forma de la respuesta con --json.
    let tree = ctx.tree || !ctx.json;
    let list = ctx.call("GET", &format!("/days/{}/tasks{}", encode(&date), if tree { "?tree=true" } else { "" }), None)?;
    ctx.show(&list, || {
        if list.as_array().is_none_or(Vec::is_empty) {
            let shown = cli::resolve_date(&date).unwrap_or(date.clone());
            println!("{}", ctx.tr("cli.noTasks", &[("date", &shown)]));
        }
        ctx.print_tree(&list, 0);
    });
    Ok(())
}

/// `--parent <id|none>` y `--parent-text t` como campos del cuerpo.
fn parent_fields(ctx: &Ctx, body: &mut Map<String, Value>, none_is_root: bool) -> Result<(), Fail> {
    if let Some(parent) = ctx.opt("--parent") {
        if parent.eq_ignore_ascii_case("none") {
            if none_is_root {
                body.insert("parentId".into(), Value::Null);
            }
        } else {
            body.insert("parentId".into(), json!(ctx.number(Some(&parent.to_string()), "--parent")?));
        }
    }
    if let Some(text) = ctx.opt("--parent-text") {
        body.insert("parentText".into(), json!(text));
    }
    Ok(())
}

fn task_add(ctx: &Ctx, words: &[String]) -> Out {
    let text = words.join(" ");
    if text.trim().is_empty() {
        return Err(ctx.missing("<text>"));
    }
    let mut body = Map::new();
    body.insert("text".into(), json!(text));
    parent_fields(ctx, &mut body, false)?;
    if let Some(frequency) = ctx.opt("--repeat") {
        body.insert("frequency".into(), json!(frequency));
    }
    let date = ctx.opt("--date").unwrap_or("today");
    let created = ctx.call("POST", &format!("/days/{}/tasks", encode(date)), Some(Value::Object(body)))?;
    ctx.warn_created(&created["parent"]);
    ctx.show(&created, || println!("{}: {}", ctx.t("cli.taskCreated"), ctx.task_line(&created["task"], 0)));
    Ok(())
}

fn patch(ctx: &Ctx, id: i64, body: Value) -> Out {
    let patched = ctx.call("PATCH", &format!("/tasks/{id}"), Some(body))?;
    if let Some(parent) = patched.get("parent") {
        ctx.warn_created(parent);
    }
    ctx.show(&patched, || println!("{}", ctx.task_line(&patched["task"], 0)));
    Ok(())
}

fn task_state(ctx: &Ctx, state: &str, id: Option<&String>) -> Out {
    let id = ctx.number(id, "<id>")?;
    let body = match state {
        "done" => json!({ "done": true }),
        "start" => json!({ "done": false, "inProgress": true }),
        _ => json!({ "done": false, "inProgress": false }),
    };
    patch(ctx, id, body)
}

fn task_edit(ctx: &Ctx, id: Option<&String>, words: &[String]) -> Out {
    let id = ctx.number(id, "<id>")?;
    let mut body = Map::new();
    let text = words.join(" ");
    if !text.trim().is_empty() {
        body.insert("text".into(), json!(text));
    }
    parent_fields(ctx, &mut body, true)?;
    if body.is_empty() {
        return Err(ctx.missing("[text] | --parent | --parent-text"));
    }
    patch(ctx, id, Value::Object(body))
}

fn task_move(ctx: &Ctx, id: Option<&String>) -> Out {
    let id = ctx.number(id, "<id>")?;
    let index = ctx.number(ctx.opts.get("--index"), "--index")?;
    let mut body = Map::new();
    parent_fields(ctx, &mut body, true)?;
    if body.is_empty() {
        return Err(ctx.missing("--parent | --parent-text"));
    }
    body.insert("index".into(), json!(index.max(0)));
    let moved = ctx.call("POST", &format!("/tasks/{id}/move"), Some(Value::Object(body)))?;
    ctx.warn_created(&moved["parent"]);
    ctx.show(&moved, || println!("{}", ctx.tr("cli.taskMoved", &[("id", &id.to_string())])));
    Ok(())
}

fn task_rm(ctx: &Ctx, id: Option<&String>) -> Out {
    let id = ctx.number(id, "<id>")?;
    let result = ctx.call("DELETE", &format!("/tasks/{id}"), None)?;
    ctx.show(&result, || println!("{}", ctx.tr("cli.taskDeleted", &[("id", &id.to_string())])));
    Ok(())
}

fn task_repeat(ctx: &Ctx, id: Option<&String>, frequency: Option<&String>) -> Out {
    let id = ctx.number(id, "<id>")?;
    let frequency = frequency.ok_or_else(|| ctx.missing("daily|weekly|monthly"))?;
    let result = ctx.call("PUT", &format!("/tasks/{id}/recurrence"), Some(json!({ "frequency": frequency })))?;
    ctx.show(&result, || {
        println!("{}", ctx.tr("cli.repeats", &[("id", &id.to_string()), ("frequency", &ctx.frequency(frequency))]));
    });
    Ok(())
}

fn task_norepeat(ctx: &Ctx, id: Option<&String>) -> Out {
    let id = ctx.number(id, "<id>")?;
    let result = ctx.call("DELETE", &format!("/tasks/{id}/recurrence"), None)?;
    ctx.show(&result, || println!("{}", ctx.tr("cli.noRepeat", &[("id", &id.to_string())])));
    Ok(())
}

/// Inicia, pausa o reinicia el temporizador de una tarea; muestra cómo queda.
fn timer(ctx: &Ctx, action: &str, id: Option<&String>) -> Out {
    let id = ctx.number(id, "<id>")?;
    let task = ctx.call("POST", &format!("/tasks/{id}/timer"), Some(json!({ "action": action })))?;
    ctx.show(&task, || println!("{}", ctx.task_line(&task, 0)));
    Ok(())
}

fn repeat_list(ctx: &Ctx) -> Out {
    let tree = ctx.tree || !ctx.json;
    let rules = ctx.call("GET", if tree { "/recurrences?tree=true" } else { "/recurrences" }, None)?;
    ctx.show(&rules, || {
        if rules.as_array().is_none_or(Vec::is_empty) {
            println!("{}", ctx.t("cli.noRules"));
        }
        ctx.print_rules(&rules, 0);
    });
    Ok(())
}

fn repeat_show(ctx: &Ctx, id: Option<&String>) -> Out {
    let id = ctx.number(id, "<rule>")?;
    let rule = ctx.call("GET", &format!("/recurrences/{id}"), None)?;
    ctx.show(&rule, || ctx.print_rules(&Value::Array(vec![rule.clone()]), 0));
    Ok(())
}

fn repeat_upcoming(ctx: &Ctx) -> Out {
    let mut query = Vec::new();
    for (option, name) in [("--from", "from"), ("--to", "to")] {
        if let Some(value) = ctx.opt(option) {
            query.push(format!("{name}={}", encode(value)));
        }
    }
    let path = if query.is_empty() { "/recurrences/upcoming".to_string() } else { format!("/recurrences/upcoming?{}", query.join("&")) };
    let days = ctx.call("GET", &path, None)?;
    ctx.show(&days, || {
        let Some(days) = days.as_object().filter(|d| !d.is_empty()) else {
            return println!("{}", ctx.t("cli.noUpcoming"));
        };
        for (date, planned) in days {
            println!("{date}");
            // La profundidad sale de `parentId`, que apunta a otra prevista del mismo día.
            let mut depth: HashMap<i64, usize> = HashMap::new();
            for p in planned.as_array().into_iter().flatten() {
                let d = p["parentId"].as_i64().and_then(|parent| depth.get(&parent)).map_or(0, |d| d + 1);
                if let Some(id) = p["id"].as_i64() {
                    depth.insert(id, d);
                }
                let frequency = ctx.frequency(p["frequency"].as_str().unwrap_or_default());
                println!("  {}{} — {frequency}", "  ".repeat(d), p["text"].as_str().unwrap_or_default());
            }
        }
    });
    Ok(())
}

fn repeat_cancel(ctx: &Ctx, id: Option<&String>) -> Out {
    let id = ctx.number(id, "<rule>")?;
    let result = ctx.call("DELETE", &format!("/recurrences/{id}"), None)?;
    ctx.show(&result, || println!("{}", ctx.tr("cli.ruleCancelled", &[("id", &id.to_string())])));
    Ok(())
}

fn import(ctx: &Ctx) -> Out {
    let from = ctx.opt("--from").ok_or_else(|| ctx.missing("--from"))?;
    let to = ctx.opt("--to").unwrap_or("today");
    let result = ctx.call("POST", &format!("/days/{}/import", encode(to)), Some(json!({ "from": from })))?;
    ctx.show(&result, || {
        let (from, to) = (cli::resolve_date(from).unwrap_or(from.into()), cli::resolve_date(to).unwrap_or(to.into()));
        println!("{}", ctx.tr("cli.imported", &[("from", &from), ("to", &to), ("count", &result["count"].to_string())]));
    });
    Ok(())
}

/// `show`, `hide` o `toggle`. Sin salida: el cambio se ve en la pantalla.
fn window(ctx: &Ctx, action: &str) -> Out {
    ctx.call("POST", &format!("/window/{action}"), Some(json!({})))?;
    Ok(())
}

/// Muestra la ventana en ese día y, con `--focus`, pone el cursor en las tareas o en la nota.
fn open(ctx: &Ctx, date: Option<&String>) -> Out {
    let mut body = json!({ "date": date_or_today(date) });
    if let Some(focus) = ctx.opt("--focus") {
        if !matches!(focus, "tasks" | "note") {
            return Err(Fail::Usage(ctx.tr("cli.badFocus", &[("value", focus)])));
        }
        body["focus"] = json!(focus);
    }
    ctx.call("POST", "/ui/open", Some(body))?;
    Ok(())
}

fn days(ctx: &Ctx) -> Out {
    let from = ctx.opt("--from").ok_or_else(|| ctx.missing("--from"))?;
    let to = ctx.opt("--to").ok_or_else(|| ctx.missing("--to"))?;
    let marks = ctx.call("GET", &format!("/days?from={}&to={}", encode(from), encode(to)), None)?;
    ctx.show(&marks, || {
        let Some(days) = marks.as_object().filter(|d| !d.is_empty()) else {
            return println!("{}", ctx.t("cli.noDays"));
        };
        for (date, mark) in days {
            let mut parts = Vec::new();
            if mark["pending"].as_i64() > Some(0) || mark["done"].as_i64() > Some(0) {
                let (pending, done) = (mark["pending"].to_string(), mark["done"].to_string());
                parts.push(ctx.tr("cli.day.counts", &[("pending", &pending), ("done", &done)]));
            }
            if mark["note"] == true {
                parts.push(ctx.t("cli.day.note"));
            }
            if mark["planned"].as_i64() > Some(0) {
                parts.push(ctx.tr("cli.day.planned", &[("count", &mark["planned"].to_string())]));
            }
            println!("{date}  {}", parts.join(" · "));
        }
    });
    Ok(())
}
