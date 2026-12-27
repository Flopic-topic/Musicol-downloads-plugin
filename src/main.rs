//! Расширение Musicol: поиск и скачивание через yt-dlp.
//!
//! Отдельная программа. Ядро плеера не знает ни про площадки, ни про yt-dlp — оно
//! запускает этот файл и обменивается строками JSON через stdin/stdout:
//!
//! ```text
//! → {"id":1,"method":"hello","params":{}}
//! ← {"id":1,"result":{"capabilities":["search","download"]}}
//! → {"id":2,"method":"search","params":{"query":"radiohead creep","limit":10}}
//! ← {"id":2,"result":[{"hit":"https://…","title":"Creep","author":"Radiohead","duration_s":239}]}
//! → {"id":3,"method":"download","params":{"target":"https://…","out":"C:\\Music"}}
//! ← {"event":"progress","target":"https://…","percent":42}
//! ← {"id":3,"result":{"path":"C:\\Music\\Radiohead - Creep.mp3"}}
//! ```
//!
//! Инструменты (yt-dlp, ffmpeg) расширение находит само: рядом с собой, в папке данных
//! плеера или в PATH. Если нигде нет — скачивает с проверкой SHA-256.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const YTDLP_SUMS: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
const FFMPEG_URL: &str =
    "https://github.com/eugeneware/ffmpeg-static/releases/latest/download/ffmpeg-win32-x64.gz";
const FFPROBE_URL: &str =
    "https://github.com/eugeneware/ffmpeg-static/releases/latest/download/ffprobe-win32-x64.gz";
const FFMPEG_ASSETS: &str =
    "https://api.github.com/repos/eugeneware/ffmpeg-static/releases/latest";

/// Отвечает ядру одной строкой JSON.
fn send(payload: Value) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{payload}");
    let _ = out.flush();
}

/// Папка самого расширения: там же лежат скачанные инструменты.
fn home() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Папка данных плеера: туда он сам кладёт yt-dlp и ffmpeg.
fn app_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|path| path.join("Musicol"))
}

/// Команда без окна консоли.
fn hidden(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

const AGENT: &str = "Musicol-downloads-plugin/1.0 (+https://github.com/musicol)";

fn fetch_text(url: &str) -> Option<String> {
    let agent = ureq::Agent::config_builder()
        .user_agent(AGENT)
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .build()
        .new_agent();
    let mut response = agent.get(url).call().ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    response.body_mut().read_to_string().ok()
}

fn fetch_json(url: &str) -> Option<Value> {
    serde_json::from_str(&fetch_text(url)?).ok()
}

fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    let agent = ureq::Agent::config_builder()
        .user_agent(AGENT)
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .call()
        .map_err(|error| format!("запрос не прошёл: {error}"))?;
    if response.status().as_u16() != 200 {
        return Err(format!("ответ {}", response.status()));
    }
    response
        .body_mut()
        .with_config()
        .limit(256 * 1024 * 1024)
        .read_to_vec()
        .map_err(|error| format!("тело не прочиталось: {error}"))
}

/// Хеш файла из списка вида `<hex>  yt-dlp.exe`.
fn checksum_for<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?;
        (file.trim_start_matches('*') == name).then_some(hash)
    })
}

/// Хеш ассета из описания релиза GitHub.
fn asset_digest(asset: &str) -> Option<String> {
    let json = fetch_json(FFMPEG_ASSETS)?;
    json.get("assets")?
        .as_array()?
        .iter()
        .find(|item| item.get("name").and_then(Value::as_str) == Some(asset))?
        .get("digest")?
        .as_str()?
        .strip_prefix("sha256:")
        .map(str::to_string)
}

fn find_near(name: &str) -> Option<PathBuf> {
    let own = home().join(name);
    if own.is_file() {
        return Some(own);
    }
    if let Some(dir) = app_dir() {
        let nearby = dir.join(name);
        if nearby.is_file() {
            return Some(nearby);
        }
        let nested = dir.join("ffmpeg").join(name);
        if nested.is_file() {
            return Some(nested);
        }
    }
    None
}

/// Есть ли программа в PATH.
fn in_path(name: &str) -> bool {
    hidden(Path::new(name))
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn ensure_ytdlp() -> Result<PathBuf, String> {
    if let Some(found) = find_near("yt-dlp.exe") {
        return Ok(found);
    }
    let target = home().join("yt-dlp.exe");
    let bytes = fetch_bytes(YTDLP_URL).map_err(|error| format!("yt-dlp не скачался: {error}"))?;
    if let Some(sums) = fetch_text(YTDLP_SUMS) {
        if let Some(expected) = checksum_for(&sums, "yt-dlp.exe") {
            if !expected.eq_ignore_ascii_case(&sha256_hex(&bytes)) {
                return Err("yt-dlp: хеш не совпал с релизом".to_string());
            }
        }
    }
    std::fs::write(&target, bytes).map_err(|error| format!("yt-dlp не сохранился: {error}"))?;
    Ok(target)
}

fn ensure_ffmpeg() -> Option<PathBuf> {
    if let Some(found) = find_near("ffmpeg.exe") {
        return Some(found);
    }
    if in_path("ffmpeg") {
        return Some(PathBuf::from("ffmpeg"));
    }
    let dir = home();
    let target = dir.join("ffmpeg.exe");
    let probe = dir.join("ffprobe.exe");
    let pairs = [("ffmpeg-win32-x64.gz", "ffmpeg.exe"), ("ffprobe-win32-x64.gz", "ffprobe.exe")];
    let urls = [FFMPEG_URL, FFPROBE_URL];
    for (index, (asset, name)) in pairs.iter().enumerate() {
        let bytes = fetch_bytes(urls[index]).ok()?;
        if let Some(expected) = asset_digest(asset) {
            if !expected.eq_ignore_ascii_case(&sha256_hex(&bytes)) {
                return None;
            }
        }
        let mut decoder = flate2::read::GzDecoder::new(bytes.as_slice());
        let mut unpacked = Vec::new();
        std::io::Read::read_to_end(&mut decoder, &mut unpacked).ok()?;
        std::fs::write(dir.join(name), unpacked).ok()?;
    }
    if target.is_file() && probe.is_file() {
        Some(target)
    } else {
        None
    }
}

/// Готовая команда yt-dlp. ffmpeg добавляется только при скачивании: поиску он не нужен,
/// а весит больше полутора сотен мегабайт.
fn ytdlp() -> Result<Command, String> {
    let program = ensure_ytdlp()?;
    let mut command = hidden(&program);
    command
        .arg("--encoding")
        .arg("utf-8")
        .arg("--no-playlist")
        .arg("--no-warnings");
    Ok(command)
}

fn search(query: &str, limit: usize) -> Result<Vec<Value>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let output = ytdlp()?
        .arg(format!("ytsearch{limit}:{query}"))
        .arg("--flat-playlist")
        .arg("--dump-single-json")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("yt-dlp не запустился: {error}"))?;
    if !output.status.success() {
        return Err("yt-dlp ничего не нашёл или площадка не ответила".to_string());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let data: Value = serde_json::from_str(text.trim())
        .map_err(|error| format!("ответ yt-dlp не разобрался: {error}"))?;
    let entries = data
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let hits = entries
        .iter()
        .filter_map(|item| {
            let url = item
                .get("webpage_url")
                .or_else(|| item.get("url"))
                .and_then(Value::as_str)?;
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            let url = if url.starts_with("http") {
                url.to_string()
            } else {
                format!("https://www.youtube.com/watch?v={id}")
            };
            Some(json!({
                "hit": url,
                "title": item.get("title").and_then(Value::as_str).unwrap_or_default(),
                "author": item.get("uploader").or_else(|| item.get("channel"))
                    .and_then(Value::as_str).unwrap_or_default(),
                "duration_s": item.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
            }))
        })
        .collect();
    Ok(hits)
}

/// Новейший аудиофайл в папке: так узнаём, что именно скачалось.
fn newest_audio(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let audio = path
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| {
                ["mp3", "m4a", "opus", "webm", "ogg", "flac", "wav"]
                    .contains(&value.to_lowercase().as_str())
            })
            .unwrap_or(false);
        if !audio {
            continue;
        }
        let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
        if best.as_ref().map(|(time, _)| modified > *time).unwrap_or(true) {
            best = Some((modified, path));
        }
    }
    best.map(|(_, path)| path)
}

fn percent_of(line: &str) -> Option<f64> {
    let marker = line.find('%')?;
    let token = line[..marker].split_whitespace().last()?;
    token.parse::<f64>().ok()
}

fn download(target: &str, out_dir: &Path, id: Value) -> Result<Value, String> {
    std::fs::create_dir_all(out_dir).map_err(|error| format!("папка не создалась: {error}"))?;
    let before = newest_audio(out_dir);
    let template = out_dir.join("%(title)s.%(ext)s");
    let mut command = ytdlp()?;
    if let Some(ffmpeg) = ensure_ffmpeg() {
        let dir = ffmpeg.parent().map(Path::to_path_buf).unwrap_or_default();
        if !dir.as_os_str().is_empty() {
            command.arg("--ffmpeg-location").arg(dir);
        }
    }
    let mut child = command
        .arg(target)
        .arg("-f")
        .arg("bestaudio[ext=m4a]/bestaudio")
        .arg("--extract-audio")
        .arg("--audio-format")
        .arg("mp3")
        .arg("--audio-quality")
        .arg("0")
        .arg("--newline")
        .arg("-o")
        .arg(&template)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("yt-dlp не запустился: {error}"))?;

    let stdout = child.stdout.take().ok_or("нет вывода yt-dlp")?;
    // stderr читаем отдельным потоком: иначе причина ошибки теряется
    let errors = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let logger = child.stderr.take().map(|pipe| {
        let errors = errors.clone();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(pipe).lines().map_while(Result::ok) {
                if let Ok(mut text) = errors.lock() {
                    text.clear();
                    text.push_str(line.trim());
                }
            }
        })
    });
    let mut last = 255u8;
    let mut tail = String::new();
    for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(percent) = percent_of(&line) {
            let value = percent.clamp(0.0, 100.0) as u8;
            if value != last {
                last = value;
                send(json!({"event": "progress", "target": target, "percent": value}));
            }
        }
        if line.starts_with("ERROR") {
            tail = line;
        }
    }
    let status = child.wait().map_err(|error| error.to_string())?;
    if let Some(handle) = logger {
        let _ = handle.join();
    }
    if !status.success() {
        let reason = errors
            .lock()
            .map(|text| text.trim().to_string())
            .unwrap_or_default();
        return Err(if !reason.is_empty() {
            reason
        } else if !tail.is_empty() {
            tail
        } else {
            "yt-dlp не смог скачать".to_string()
        });
    }
    let path = newest_audio(out_dir)
        .filter(|path| Some(path) != before.as_ref())
        .ok_or("файл не появился в папке")?;
    if last != 100 {
        send(json!({"event": "progress", "target": target, "percent": 100}));
    }
    let _ = id;
    Ok(json!({"path": path.to_string_lossy()}))
}

fn handle(message: &Value) {
    let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let answer = match method {
        "hello" => Ok(json!({"capabilities": ["search", "download"]})),
        "search" => {
            let query = params.get("query").and_then(Value::as_str).unwrap_or_default();
            let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(10) as usize;
            search(query, limit).map(Value::Array)
        }
        "download" => {
            let target = params.get("target").and_then(Value::as_str).unwrap_or_default();
            let out = params
                .get("out")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .unwrap_or_else(|| home());
            download(target, &out, id.clone())
        }
        other => Err(format!("неизвестный метод: {other}")),
    };
    match answer {
        Ok(result) => send(json!({"id": id, "result": result})),
        Err(error) => send(json!({"id": id, "error": error})),
    }
}

fn main() {
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        handle(&message);
    }
}
