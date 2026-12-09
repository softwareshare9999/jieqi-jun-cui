//! `jieqi-uci`: the Jieqi engines behind the protocol the Xiangqi GUIs speak.
//!
//! Jieqifish and JieqiZero speak JEP, JSON messages one per line (jieqi-standard, spec 7).
//! JieqiBox and Pengfei Chess start an engine and speak UCI instead: `uci`, `position fen ...`,
//! `go`, `bestmove`, and `info depth ... score cp ... pv ...`. This program sits between the
//! two. It starts one of the engines beside it, translates what the GUI sends, and translates
//! back, so the GUI needs no knowledge of Jieqi's hidden pieces beyond the letters `X` and `x`
//! it already writes.
//!
//! Nothing about the engines changes: they still speak JEP, and this program starts them as
//! they are. Their networks are found as always, beside the engine's own program, or through
//! `JIEQI_NET`, or through the GUI's `setoption name net`.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jieqi_uci::{board, fen, movecode, score};
use serde_json::{Map, Value, json};

const USAGE: &str = "\
usage: jieqi-uci [--engine FILE] [--pf]

  (no arguments)      speak UCI on standard input and output, for JieqiBox or Pengfei Chess,
                      and start the engine beside this program: jieqifish, else jieqizero
  --engine FILE       start the JEP engine FILE instead
  --pf                answer `uciok pf` rather than `uciok` (Pengfei Chess's own engines do)

The engine loads the network beside its program (jieqifish.jnn or jieqizero.jzn), or the one
JIEQI_NET names, or the one the GUI sets with `setoption name net value FILE`.";

/// The start of a game, as the GUIs write it: the board, the side to move, both sides'
/// remaining identities, and the counters.
const START_FEN: &str =
    "xxxxkxxxx/9/1x5x1/x1x1x1x1x/9/9/X1X1X1X1X/1X5X1/9/XXXXKXXXX w A2B2N2R2C2P5a2b2n2r2c2p5 - 0 1";

fn main() -> ExitCode {
    let mut engine = None;
    let mut pf = false;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--engine" => {
                i += 1;
                match args.get(i) {
                    Some(path) => engine = Some(PathBuf::from(path)),
                    None => {
                        eprintln!("jieqi-uci: --engine needs a file");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--pf" => pf = true,
            "help" | "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("jieqi-uci: unknown argument \"{other}\"\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }
    let path = match engine.map_or_else(find_engine, Ok) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("jieqi-uci: {error}");
            return ExitCode::FAILURE;
        }
    };
    match serve(&path, pf) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("jieqi-uci: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The engine to start when neither the command line nor `JIEQI_ENGINE` names one.
fn find_engine() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("JIEQI_ENGINE") {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!("JIEQI_ENGINE names {}, which is not a file", path.display()))
        };
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let dir = exe.parent().ok_or("this program has no directory")?;
    let suffix = std::env::consts::EXE_SUFFIX;
    for name in ["jieqifish", "jieqizero"] {
        let candidate = dir.join(format!("{name}{suffix}"));
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "there is no jieqifish{suffix} beside {}: put an engine there, name one in JIEQI_ENGINE, or pass --engine",
        exe.display()
    ))
}

/// A line of the GUI's protocol, written whole so that the engine's own thread and the host's
/// cannot interleave.
#[derive(Clone)]
struct Out(Arc<Mutex<BufWriter<std::io::Stdout>>>);

impl Out {
    fn new() -> Out {
        Out(Arc::new(Mutex::new(BufWriter::new(std::io::stdout()))))
    }

    fn line(&self, text: &str) {
        if let Ok(mut out) = self.0.lock() {
            let _ = writeln!(out, "{text}");
            let _ = out.flush();
        }
    }
}

/// A JEP engine, started as it is and spoken to over its pipes.
struct Engine {
    child: Child,
    input: ChildStdin,
    output: Option<BufReader<ChildStdout>>,
    hello: Value,
}

impl Engine {
    fn start(path: &Path) -> Result<Engine, String> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", path.display()))?;
        let input = child.stdin.take().ok_or("the engine has no standard input")?;
        let output = child.stdout.take().ok_or("the engine has no standard output")?;
        let mut engine =
            Engine { child, input, output: Some(BufReader::new(output)), hello: Value::Null };
        engine.send(json!({"type": "hello", "protocol": "jep", "host": {"name": "jieqi-uci"}}))?;
        engine.hello = engine.read_hello()?;
        Ok(engine)
    }

    fn read_hello(&mut self) -> Result<Value, String> {
        let reader = self.output.as_mut().ok_or("the engine was not started")?;
        let mut line = String::new();
        loop {
            line.clear();
            let read = reader
                .read_line(&mut line)
                .map_err(|error| format!("cannot read from the engine: {error}"))?;
            if read == 0 {
                return Err("the engine stopped before it said hello".to_string());
            }
            let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            match message.get("type").and_then(Value::as_str) {
                Some("hello") => return Ok(message),
                Some("error") => {
                    let text = message.get("message").and_then(Value::as_str).unwrap_or("?");
                    return Err(format!("the engine refused hello: {text}"));
                }
                _ => {}
            }
        }
    }

    fn send(&mut self, message: Value) -> Result<(), String> {
        writeln!(self.input, "{message}")
            .and_then(|()| self.input.flush())
            .map_err(|error| format!("cannot write to the engine: {error}"))
    }

    /// Asks the engine to quit and waits for it, killing it if it will not go.
    fn finish(&mut self) {
        let _ = self.send(json!({"type": "quit"}));
        for _ in 0..50 {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn serve(path: &Path, pf: bool) -> Result<(), String> {
    let out = Out::new();
    let mut engine = Engine::start(path)?;
    let hello = engine.hello.clone();
    let reader = engine.output.take().ok_or("the engine was not started")?;
    let searching = Arc::new(AtomicBool::new(false));
    {
        let out = out.clone();
        let searching = Arc::clone(&searching);
        std::thread::spawn(move || translate(reader, out, searching));
    }

    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut line = String::new();
    let mut started = false;
    let mut positioned = false;
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => return Err(format!("cannot read the host's input: {error}")),
        }
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        let mut parts = text.splitn(2, char::is_whitespace);
        let command = parts.next().unwrap_or("").to_ascii_lowercase();
        let rest = parts.next().unwrap_or("").trim();
        match command.as_str() {
            "uci" | "ucci" => announce(&hello, pf, &out),
            "isready" => out.line("readyok"),
            "setoption" => set_option(&mut engine, &hello, rest),
            "ucinewgame" => {
                started = true;
                positioned = false;
                if let Err(error) = engine.send(json!({"type": "newgame", "rules": "jieqi"})) {
                    eprintln!("jieqi-uci: {error}");
                }
            }
            "position" => match position_message(rest) {
                Ok((start, view, moves)) => {
                    if !started {
                        started = true;
                        let _ = engine.send(json!({"type": "newgame", "rules": "jieqi"}));
                    }
                    positioned = true;
                    let message =
                        json!({"type": "position", "view": view, "start": start, "moves": moves});
                    if let Err(error) = engine.send(message) {
                        eprintln!("jieqi-uci: {error}");
                    }
                }
                Err(error) => {
                    positioned = false;
                    eprintln!("jieqi-uci: {error}");
                }
            },
            "go" => {
                if !positioned {
                    // Nothing to search: the host still gets an answer, so that it cannot hang.
                    out.line("bestmove 0000");
                    continue;
                }
                searching.store(true, Ordering::SeqCst);
                if let Err(error) = engine.send(go_message(rest)) {
                    eprintln!("jieqi-uci: {error}");
                }
            }
            "stop" => {
                let _ = engine.send(json!({"type": "stop"}));
            }
            "ponderhit" | "debug" | "register" => {}
            "quit" => break,
            _ => {}
        }
    }
    engine.finish();
    Ok(())
}

/// What the GUI asked for with `uci`.
fn announce(hello: &Value, pf: bool, out: &Out) {
    let name = hello.pointer("/engine/name").and_then(Value::as_str).unwrap_or("jieqi");
    let author = hello
        .pointer("/engine/author")
        .and_then(Value::as_str)
        .unwrap_or("jieqi-standard contributors");
    out.line(&format!("id name {name} (jieqi-uci)"));
    out.line(&format!("id author {author}"));
    for option in hello.get("options").and_then(Value::as_array).into_iter().flatten() {
        if let Some(line) = option_line(option) {
            out.line(&line);
        }
    }
    out.line(if pf { "uciok pf" } else { "uciok" });
}

/// One of the engine's options, as UCI lists it.
fn option_line(option: &Value) -> Option<String> {
    let name = option.get("name").and_then(Value::as_str)?;
    let kind = option.get("kind").and_then(Value::as_str).unwrap_or("string");
    let default = option.get("default").cloned().unwrap_or(Value::Null);
    let kind_name = match kind {
        "integer" => "spin",
        "boolean" => "check",
        "choice" => "combo",
        _ => "string",
    };
    let mut line = format!("option name {name} type {kind_name} default {}", plain(&default));
    if kind == "integer" {
        if let Some(min) = option.get("min") {
            line.push_str(&format!(" min {}", plain(min)));
        }
        if let Some(max) = option.get("max") {
            line.push_str(&format!(" max {}", plain(max)));
        }
    }
    if let Some(choices) = option.get("choices").and_then(Value::as_array) {
        for choice in choices {
            line.push_str(&format!(" var {}", plain(choice)));
        }
    }
    Some(line)
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(text) if text.is_empty() => "<empty>".to_string(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => "false".to_string(),
        other => other.to_string(),
    }
}

/// `setoption name NAME value VALUE`, handed to the engine with the type it advertised.
/// `setoption name NAME value VALUE`, with as many pairs on the line as the host put there.
fn set_option(engine: &mut Engine, hello: &Value, rest: &str) {
    let mut text = rest.trim();
    while let Some(after_name) = strip_word(text, "name") {
        let body = after_name.trim_start();
        let (pair, tail) = match find_word(body, "name") {
            Some(at) => (&body[..at], &body[at..]),
            None => (body, ""),
        };
        apply_option(engine, hello, pair);
        text = tail.trim_start();
    }
}

fn apply_option(engine: &mut Engine, hello: &Value, pair: &str) {
    let (name, value) = match find_word(pair, "value") {
        Some(at) => (&pair[..at], pair[at + "value".len()..].trim()),
        None => (pair, ""),
    };
    let name = name.trim();
    let listed = find_option(hello, name)
        .or_else(|| alias(name).and_then(|engine_name| find_option(hello, engine_name)));
    let Some(listed) = listed else {
        // An option this engine never offered: drop it rather than make the engine refuse it.
        return;
    };
    let name = listed.get("name").and_then(Value::as_str).unwrap_or(name);
    let kind = listed.get("kind").and_then(Value::as_str).unwrap_or("string");
    let value = match kind {
        "integer" => value.parse::<u64>().map_or_else(|_| json!(value), |number| json!(number)),
        "number" => value.parse::<f64>().map_or_else(|_| json!(value), |number| json!(number)),
        "boolean" => json!(value.eq_ignore_ascii_case("true")),
        _ => json!(if value == "<empty>" { "" } else { value }),
    };
    if let Err(error) = engine.send(json!({"type": "option", "name": name, "value": value})) {
        eprintln!("jieqi-uci: {error}");
    }
}

/// The rest of the text when it begins with a word, ignoring case.
fn strip_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    if text[..end].eq_ignore_ascii_case(word) { Some(&text[end..]) } else { None }
}

/// The byte offset of the word in the text, as the start of a separate word.
fn find_word(text: &str, word: &str) -> Option<usize> {
    let needle = format!(" {word} ");
    text.to_ascii_lowercase().find(&needle).map(|at| at + 1)
}

/// The option the engine lists under that name, ignoring case.
fn find_option<'a>(hello: &'a Value, name: &str) -> Option<&'a Value> {
    hello.get("options").and_then(Value::as_array).into_iter().flatten().find(|option| {
        option
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|listed| listed.eq_ignore_ascii_case(name))
    })
}

/// A GUI's usual name for one of the engines' options. JieqiBox's arena and most Xiangqi GUIs
/// send `Threads` and `Hash`, which are the engines' `threads` and `hash_mb`.
fn alias(name: &str) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("threads") {
        Some("threads")
    } else if name.eq_ignore_ascii_case("hash") {
        Some("hash_mb")
    } else {
        None
    }
}

/// The `position` command as the JEP message that sets it: the position before the moves the
/// host lists, the view of the side to move at the end, and those moves as outcome codes.
fn position_message(rest: &str) -> Result<(String, &'static str, Vec<String>), String> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.is_empty() {
        return Err("position needs a FEN or startpos".to_string());
    }
    let cut = tokens.iter().position(|token| token.eq_ignore_ascii_case("moves"));
    let (head, moves) = match cut {
        Some(at) => (&tokens[..at], &tokens[at + 1..]),
        None => (&tokens[..], &tokens[tokens.len()..]),
    };
    let text = match head.first() {
        Some(word) if word.eq_ignore_ascii_case("startpos") => START_FEN.to_string(),
        Some(word) if word.eq_ignore_ascii_case("fen") => head[1..].join(" "),
        _ => head.join(" "),
    };
    let position = fen::parse(&text)?;
    let view = (position.turn + moves.len()) % 2;
    // Following the moves on a board of our own is what tells a capture of a face-down piece
    // apart from a capture of a revealed one, when the host has hidden the identity it took.
    let mut pieces = board::Board::parse(&position.board)?;
    let mut turn = position.turn;
    let mut codes = Vec::with_capacity(moves.len());
    for mv in moves {
        let parsed = movecode::parse(mv, turn == 0)?;
        let captured = pieces.apply(parsed.from, parsed.to, revealed(turn, &parsed));
        let captured_dark = board::is_dark(captured);
        codes.push(movecode::code(&parsed, turn == view, captured_dark));
        turn = 1 - turn;
    }
    Ok((position.jps(), if view == 0 { "red" } else { "black" }, codes))
}

/// The identity a revealed piece stands on the board with, in the mover's case.
fn revealed(turn: usize, mv: &movecode::Move) -> Option<char> {
    let identity = mv.extensions.reveal?;
    Some(if turn == 0 { identity } else { identity.to_ascii_lowercase() })
}

/// The `go` command as the JEP message that starts the search.
fn go_message(rest: &str) -> Value {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let mut limits = Map::new();
    let mut clock = Map::new();
    let mut infinite = false;
    let mut i = 0;
    while i < tokens.len() {
        let number = tokens.get(i + 1).and_then(|token| token.parse::<u64>().ok());
        let key = tokens[i].to_ascii_lowercase();
        let mut used = 1;
        match (key.as_str(), number) {
            ("movetime", Some(value)) => {
                limits.insert("time_ms".to_string(), json!(value));
                used = 2;
            }
            ("depth", Some(value)) => {
                limits.insert("depth".to_string(), json!(value));
                used = 2;
            }
            ("nodes", Some(value)) => {
                limits.insert("nodes".to_string(), json!(value));
                used = 2;
            }
            ("wtime", Some(value)) => {
                clock.insert("red_ms".to_string(), json!(value));
                used = 2;
            }
            ("btime", Some(value)) => {
                clock.insert("black_ms".to_string(), json!(value));
                used = 2;
            }
            ("winc", Some(value)) => {
                clock.insert("red_inc_ms".to_string(), json!(value));
                used = 2;
            }
            ("binc", Some(value)) => {
                clock.insert("black_inc_ms".to_string(), json!(value));
                used = 2;
            }
            ("infinite", _) => infinite = true,
            ("searchmoves", _) => {
                // JEP has no way to name the moves to search; the engine searches them all.
                while tokens.get(i + used).is_some_and(|token| is_move(token)) {
                    used += 1;
                }
            }
            _ => {}
        }
        i += used;
    }
    let mut message = json!({"type": "go", "id": "uci"});
    if !limits.is_empty() {
        message["limits"] = Value::Object(limits);
    }
    if !clock.is_empty() {
        message["clock"] = Value::Object(clock);
    }
    if infinite {
        message["infinite"] = json!(true);
    }
    message
}

fn is_move(token: &str) -> bool {
    let mut chars = token.chars();
    matches!(chars.next(), Some(file) if ('a'..='i').contains(&file))
        && matches!(chars.next(), Some(rank) if rank.is_ascii_digit())
}

/// What the engine says, as the lines of the GUI's protocol.
fn translate(reader: BufReader<ChildStdout>, out: Out, searching: Arc<AtomicBool>) {
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        match message.get("type").and_then(Value::as_str).unwrap_or("") {
            "info" => {
                if let Some(text) = info_line(&message) {
                    out.line(&text);
                }
            }
            "move" => {
                searching.store(false, Ordering::SeqCst);
                if let Some(mv) = message.get("move").and_then(Value::as_str) {
                    out.line(&format!("bestmove {}", movecode::strip(mv)));
                }
            }
            "resign" => {
                searching.store(false, Ordering::SeqCst);
                out.line("bestmove 0000");
            }
            "error" => {
                let text = message.get("message").and_then(Value::as_str).unwrap_or("?");
                eprintln!("jieqi-uci: the engine refused a message: {text}");
                if searching.swap(false, Ordering::SeqCst) {
                    // A search the engine never answered would leave the GUI waiting forever.
                    out.line("bestmove 0000");
                }
            }
            _ => {}
        }
    }
}

fn info_line(message: &Value) -> Option<String> {
    let mut parts: Vec<String> = vec!["info".to_string()];
    if let Some(depth) = message.get("depth").and_then(Value::as_u64) {
        parts.push(format!("depth {depth}"));
    }
    if let Some(seldepth) = message.get("seldepth").and_then(Value::as_u64) {
        parts.push(format!("seldepth {seldepth}"));
    }
    if let Some(score) = message.get("score") {
        if let Some(kill) = score.get("kill").and_then(Value::as_i64) {
            parts.push(format!("score mate {kill}"));
        } else if let Some(ev) = score.get("ev").and_then(Value::as_f64) {
            parts.push(format!("score cp {}", score::centipawns(ev)));
        }
    }
    if let Some(nodes) = message.get("nodes").and_then(Value::as_u64) {
        parts.push(format!("nodes {nodes}"));
    }
    if let Some(nps) = message.get("nps").and_then(Value::as_u64) {
        parts.push(format!("nps {nps}"));
    }
    if let Some(time) = message.get("time_ms").and_then(Value::as_u64) {
        parts.push(format!("time {time}"));
    }
    let pv: Vec<&str> = message
        .get("line")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(movecode::strip)
        .collect();
    if !pv.is_empty() {
        parts.push(format!("pv {}", pv.join(" ")));
    }
    if parts.len() == 1 {
        return None;
    }
    Some(parts.join(" "))
}
