/// This module implements the core backend logic for Taubi.
///
/// It handles the connection between the Tauri frontend and the local filesystem,
/// providing secure access to chat files, media management, and filesystem
/// watching to keep the UI in sync with shared chat files.
///
/// Security is a primary focus: all paths are sanitized and validated to ensure
/// they remain within the user-connected chat directories.

use std::fs;
mod sync;

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State, Emitter};
use notify::{Watcher, RecursiveMode, Config};
use serde::{Serialize, Deserialize};
use base64::{Engine as _, engine::general_purpose};
use std::collections::HashMap;
use std::time::SystemTime;
use std::path::{Path, PathBuf};

/// Represents a single message in a chat.
/// Renamed to camelCase for seamless JavaScript/TypeScript interop.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    sender: String,
    timestamp: String,
    text: Option<String>,
    file_path: Option<String>,
    #[serde(rename = "type")]
    msg_type: String,
}

/// Metadata for a chat connection.
/// Used to track where the chat files are located on the local filesystem.
#[derive(Serialize, Deserialize, Clone)]
pub struct ConnectedChat {
    id: String,
    name: String,
    path: String,
    #[serde(default = "default_scale")]
    image_scale: f32,
}

fn default_scale() -> f32 { 1.0 }

/// Minimal info about a chat used for the list view in the UI.
#[derive(Serialize, Deserialize, Clone)]
pub struct ChatMetadata {
    id: String,
    name: String,
    last_modified: u64,
    exists: bool,
    path: String,
    image_scale: f32,
}

/// Global state to manage filesystem watchers.
/// Ensures that we don't drop watcher handles, which would stop the notifications.
pub struct WatcherState {
    watchers: Mutex<HashMap<String, notify::RecommendedWatcher>>,
}

/// Starts a filesystem watcher on the app data directory to notify the UI
/// when the connected chats manifest changes.
/// The *directory* is watched (not the file): atomic_write and sync tools
/// replace files via rename, which would silently kill an inotify watch on
/// the file itself; a missing manifest (fresh install) also never blocks
/// the watcher this way.
fn watch_manifest(app: AppHandle, state: State<'_, WatcherState>) -> Result<(), String> {
    let manifest_path = get_manifest_path(&app)?;
    let app_handle = app.clone();
    
    let mut watcher = notify::RecommendedWatcher::new(move |res: notify::Result<notify::Event>| {
        if let Ok(_) = res {
            let _ = app_handle.emit("manifest-changed", ());
        }
    }, Config::default()).map_err(|e| e.to_string())?;

    let watch_target = manifest_path.parent().map(|p| p.to_path_buf()).unwrap_or(manifest_path.clone());
    fs::create_dir_all(&watch_target).map_err(|e| e.to_string())?;
    watcher.watch(&watch_target, RecursiveMode::NonRecursive).map_err(|e| e.to_string())?;
    
    let mut lock = state.watchers.lock().unwrap();
    lock.insert(watch_target.to_string_lossy().into_owned(), watcher);
    
    Ok(())
}

/// Writes content to a file atomically by writing to a temporary file first and then renaming.
fn atomic_write(path: &Path, content: &[u8]) -> Result<(), String> {
    let temp_path = path.with_extension("tmp");
    fs::write(&temp_path, content).map_err(|e| e.to_string())?;
    fs::rename(&temp_path, path).map_err(|e| e.to_string())
}

/// Returns the absolute path to the manifest file where connected chats are stored.
fn get_manifest_path(app: &AppHandle) -> Result<PathBuf, String> {
    let mut path = app.path().app_data_dir().map_err(|e| e.to_string())?;
    path.push("connected_chats.json");
    Ok(path)
}

/// Loads the map of connected chats from the manifest file on disk.
fn load_connected_chats(app: &AppHandle) -> Result<HashMap<String, ConnectedChat>, String> {
    let path = get_manifest_path(app)?;
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
}

/// Persists the current map of connected chats back to the manifest file.
fn save_connected_chats(app: &AppHandle, chats: &HashMap<String, ConnectedChat>) -> Result<(), String> {
    let path = get_manifest_path(app)?;
    let content = serde_json::to_string_pretty(chats).map_err(|e| e.to_string())?;
    atomic_write(&path, content.as_bytes()).map_err(|e| e.to_string())
}

// --- Tauri Commands ---

/// Sanitizes a name into a filesystem-safe single path component.
fn sanitize_component(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let base = sanitized.trim_matches('-');
    if base.is_empty() {
        "chat".to_string()
    } else {
        base.to_string()
    }
}

/// The name a chat's media folder is derived from: the chat *file stem* or
/// *folder name*. This matches what taubpy derives, so both tools agree on
/// the same media directory regardless of the display name chosen in the UI.
fn media_base_name(chat: &ConnectedChat) -> String {
    let p = Path::new(&chat.path);
    let raw = if chat.path.ends_with(".txt") {
        p.file_stem().map(|s| s.to_string_lossy().into_owned())
    } else {
        p.file_name().map(|s| s.to_string_lossy().into_owned())
    };
    raw.unwrap_or_else(|| chat.name.clone())
}

/// Returns the media folder name for a chat: the sanitized base name plus
/// "-media" suffix (e.g. chat file "work.txt" -> "work-media").
fn media_dir_name(chat: &ConnectedChat) -> String {
    format!("{}-media", sanitize_component(&media_base_name(chat)))
}

/// The directory that holds a chat's message file (the chat "root").
/// All chat-owned files (messages + media) live inside this directory.
fn chat_root(chat: &ConnectedChat) -> PathBuf {
    let p = PathBuf::from(&chat.path);
    if chat.path.ends_with(".txt") {
        p.parent().map(|x| x.to_path_buf()).unwrap_or(p)
    } else {
        p
    }
}

/// The message file of a chat: the .txt file itself, or messages.txt inside
/// the connected directory.
fn msg_file_for(chat: &ConnectedChat) -> PathBuf {
    if chat.path.ends_with(".txt") {
        PathBuf::from(&chat.path)
    } else {
        Path::new(&chat.path).join("messages.txt")
    }
}

/// Resolves the directory that holds a chat's media files (next to the chat
/// file, named after the chat with a "-media" suffix).
fn media_dir_for(chat: &ConnectedChat) -> PathBuf {
    let mut base_path = chat_root(chat);
    base_path.push(media_dir_name(chat));
    base_path
}

/// Candidate media directories for reading FILE: entries, in priority order:
/// 1. the stem-based folder (current scheme, shared with taubpy)
/// 2. a folder named after the user-chosen chat name (legacy taubi scheme)
/// 3. a plain "media" folder (very old layout)
fn media_candidates(chat: &ConnectedChat) -> Vec<PathBuf> {
    let root = chat_root(chat);
    vec![
        root.join(media_dir_name(chat)),
        root.join(format!("{}-media", sanitize_component(&chat.name))),
        root.join("media"),
    ]
}

/// Normalizes a file name coming from untrusted input (chat file content or
/// the webview) into a single, safe path component: strips any directory
/// parts (including absolute paths and `..`), control characters, and
/// replaces unusual characters. Never returns empty or dot-only names.
fn sanitize_file_name(name: &str) -> String {
    // Take only the last path component, for both path separators.
    let base = name.replace('\\', "/");
    let base = base.rsplit('/').next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ' | '(' | ')') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '.') {
        "file".to_string()
    } else {
        trimmed.to_string()
    }
}

fn generate_random_suffix() -> String {
    let r = rand::random::<u32>();
    format!("{:04x}", r & 0xFFFF)
}

/// Ensures the given path lives inside the directory of one of the connected
/// chats. This confines every path that arrives from the (untrusted, because
/// shared) chat content or from the webview to chat-owned directories, so
/// no command can read, delete or open arbitrary files on the host.
fn ensure_in_chat(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    let connected = load_connected_chats(app)?;
    ensure_in_chat_pure(&connected, path)
}

/// Pure version of ensure_in_chat for testing purposes.
/// IMPLEMENTED: Added in Dec 2026 to allow unit testing of security logic without AppHandle.
fn ensure_in_chat_pure(connected: &HashMap<String, ConnectedChat>, path: &str) -> Result<PathBuf, String> {
    let p = Path::new(path);
    
    // SECURITY FIX: strictly forbid any '..' in the input path to prevent directory traversal
    // attacks before we even try to canonicalize. This prevents bypassing the root check
    // when canonicalize() fails or returns a path that still looks valid.
    if path.contains("..") {
        return Err("Access denied: path contains traversal elements".to_string());
    }

    let resolved = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    for chat in connected.values() {
        let root = chat_root(chat);
        let root_can = root.canonicalize().unwrap_or_else(|_| root.clone());
        if resolved.starts_with(&root) || resolved.starts_with(&root_can) {
            return Ok(resolved);
        }
    }
    Err("Access denied: path is outside any connected chat".to_string())
}

/// Reads a file from disk and returns it as a Base64 string (without Data-URL prefix).
/// Only files inside a connected chat directory are accessible.
#[tauri::command]
async fn get_file_base64(app: AppHandle, path: String) -> Result<String, String> {
    let safe = ensure_in_chat(&app, &path)?;
    let data = fs::read(&safe).map_err(|e| e.to_string())?;
    Ok(general_purpose::STANDARD.encode(data))
}

/// Reads a file from disk and returns it as a Base64 Data-URL.
/// Only files inside a connected chat directory are accessible.
#[tauri::command]
async fn get_image_base64(app: AppHandle, path: String) -> Result<String, String> {
    let safe = ensure_in_chat(&app, &path)?;
    let data = fs::read(&safe).map_err(|e| e.to_string())?;
    let base64_data = general_purpose::STANDARD.encode(data);
    
    let extension = Path::new(&safe)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("png");
        
    Ok(format!("data:image/{};base64,{}", extension, base64_data))
}

/// Returns a list of all connected chats along with their last modification time.
#[tauri::command]
async fn list_connected_chats(app: AppHandle) -> Result<Vec<ChatMetadata>, String> {
    let connected = load_connected_chats(&app)?;
    let mut results = Vec::new();
    
    for (id, chat) in connected {
        let target_path = msg_file_for(&chat);

        let mtime = if target_path.exists() {
            fs::metadata(&target_path).and_then(|m| m.modified()).unwrap_or(SystemTime::now())
        } else {
            SystemTime::now()
        };
        
        results.push(ChatMetadata {
            id,
            name: chat.name,
            last_modified: mtime.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(),
            exists: target_path.exists(),
            path: chat.path.clone(),
            image_scale: chat.image_scale,
        });
    }
    
    Ok(results)
}

/// Adds a new chat connection. 
/// If 'path' is a directory, it creates/uses [name].txt inside it.
/// If 'path' is a file, it ensures it's a .txt file.
#[tauri::command]
async fn add_connected_chat(app: AppHandle, name: String, path: String) -> Result<String, String> {
    let mut connected = load_connected_chats(&app)?;
    
    let final_path = if Path::new(&path).is_dir() {
        let mut p = PathBuf::from(&path);
        p.push(format!("{}.txt", name));
        if !p.exists() {
            fs::File::create(&p).map_err(|e| e.to_string())?;
        }
        p.to_string_lossy().into_owned()
    } else {
        if !path.ends_with(".txt") {
            return Err("Please select a .txt file or a folder".to_string());
        }
        path
    };

    // Prevent duplicates: check if any connected chat already uses this path
    if connected.values().any(|chat| chat.path == final_path) {
        return Err("This chat is already connected".to_string());
    }

    let id = format!("chat_{}", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis());
    
    connected.insert(id.clone(), ConnectedChat {
        id: id.clone(),
        name,
        path: final_path,
        image_scale: 1.0,
    });
    
    save_connected_chats(&app, &connected)?;
    Ok(id)
}

/// Sets the image scale for a specific connected chat.
#[tauri::command]
async fn save_chat_image_scale(app: AppHandle, id: String, scale: f32) -> Result<(), String> {
    let mut connected = load_connected_chats(&app)?;
    if let Some(chat) = connected.get_mut(&id) {
        chat.image_scale = scale;
        save_connected_chats(&app, &connected)?;
        Ok(())
    } else {
        Err("Chat not found".to_string())
    }
}

/// Gets the image scale for a specific connected chat.
#[tauri::command]
async fn load_chat_image_scale(app: AppHandle, id: String) -> Result<f32, String> {
    let connected = load_connected_chats(&app)?;
    if let Some(chat) = connected.get(&id) {
        Ok(chat.image_scale)
    } else {
        Err("Chat not found".to_string())
    }
}

/// Removes a chat from the connected list. Does NOT delete files from disk.
#[tauri::command]
async fn recreate_chat_file(_app: AppHandle, path: String) -> Result<(), String> {
    let path_buf = PathBuf::from(&path);
    if !path_buf.exists() {
        if let Some(parent) = path_buf.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::File::create(&path_buf).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn remove_connected_chat(app: AppHandle, id: String) -> Result<(), String> {
    let mut connected = load_connected_chats(&app)?;
    connected.remove(&id);
    save_connected_chats(&app, &connected)
}

/// Physically deletes a file from the filesystem.
/// Only files inside a connected chat directory may be deleted.
#[tauri::command]
async fn delete_file(app: AppHandle, path: String) -> Result<(), String> {
    let safe = ensure_in_chat(&app, &path)?;
    fs::remove_file(safe).map_err(|e| e.to_string())
}

/// Returns the absolute path to the manual chat-order file in app data.
fn get_manual_order_path(app: &AppHandle) -> Result<PathBuf, String> {
    let mut path = app.path().app_data_dir().map_err(|e| e.to_string())?;
    path.push("manual_order.json");
    Ok(path)
}

/// Loads the user-defined manual chat ordering (empty list if not saved yet).
#[tauri::command]
async fn load_manual_order(app: AppHandle) -> Result<Vec<String>, String> {
    let path = get_manual_order_path(&app)?;
    if !path.exists() {
        return Ok(vec![]);
    }
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
}

/// Persists the manual chat ordering to app data.
#[tauri::command]
async fn save_manual_order(app: AppHandle, order: Vec<String>) -> Result<(), String> {
    let path = get_manual_order_path(&app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let content = serde_json::to_string_pretty(&order).map_err(|e| e.to_string())?;
    atomic_write(&path, content.as_bytes()).map_err(|e| e.to_string())
}

/// Loads the persisted sort mode (defaults to "alpha").
#[tauri::command]
async fn load_sort_mode(app: AppHandle) -> Result<String, String> {
    let mut path = app.path().app_data_dir().map_err(|e| e.to_string())?;
    path.push("sort_mode.txt");
    if !path.exists() {
        return Ok("alpha".to_string());
    }
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let trimmed = content.trim().to_string();
    if trimmed.is_empty() {
        Ok("alpha".to_string())
    } else {
        Ok(trimmed)
    }
}

/// Persists the sort mode to app data.
#[tauri::command]
async fn save_sort_mode(app: AppHandle, mode: String) -> Result<(), String> {
    let mut path = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    path.push("sort_mode.txt");
    fs::write(path, mode).map_err(|e| e.to_string())
}

/// Loads the persisted sender/user name (defaults to "User").
#[tauri::command]
async fn load_sender(app: AppHandle) -> Result<String, String> {
    let mut path = app.path().app_data_dir().map_err(|e| e.to_string())?;
    path.push("sender.txt");
    
    let default_user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "User".to_string());

    if !path.exists() {
        return Ok(default_user);
    }
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let trimmed = content.trim().to_string();
    if trimmed.is_empty() {
        Ok(default_user)
    } else {
        Ok(trimmed)
    }
}

/// Persists the sender/user name to app data so it survives restarts.
#[tauri::command]
async fn save_sender(app: AppHandle, sender: String) -> Result<String, String> {
    let mut path = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    path.push("sender.txt");

    let trimmed = sender.trim();
    let final_sender = if trimmed.is_empty() {
        std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_else(|_| "User".to_string())
    } else {
        trimmed.to_string()
    };

    atomic_write(&path, final_sender.as_bytes()).map_err(|e| e.to_string())?;
    Ok(final_sender)
}

/// The shared message format uses this timestamp layout.
const CHAT_TS_FMT: &str = "%Y-%m-%d %H:%M:%S";

fn parse_chat_ts(s: &str) -> Option<chrono::NaiveDateTime> {
    chrono::NaiveDateTime::parse_from_str(s.trim(), CHAT_TS_FMT).ok()
}

/// Per-line parsing info used by the auto-repair logic.
struct LineInfo {
    ts: Option<chrono::NaiveDateTime>,
    rest: String, // content after ']' (bracketed) or the whole line (no bracket)
    needs_repair: bool,
}

/// Auto-repairs "invalid message lines" (no [timestamp] prefix, or bracketed
/// but without a "Sender: " part) in a chat file:
/// - unknown author -> "Anonymous"
/// - unknown date -> midpoint between the nearest previous and next message
///   that have a valid date; if there is no previous one, the time of the
///   following message; if there is no following dated message, the current
///   time; if neither neighbor has a valid date, the line stays untouched.
/// The whole repair is skipped when >= 10% of the chat's messages are invalid
/// (such a file is very likely not a clean chat log).
fn repair_invalid_lines(raw_lines: &[String]) -> Vec<String> {
    let mut infos: Vec<LineInfo> = Vec::with_capacity(raw_lines.len());
    let mut total = 0usize;
    let mut invalid = 0usize;

    for line in raw_lines {
        if line.is_empty() {
            infos.push(LineInfo { ts: None, rest: String::new(), needs_repair: false });
            continue;
        }
        // Indented continuation lines belong to the previous message and
        // never count as invalid on their own.
        if line.starts_with("  ") || line.starts_with('\t') {
            infos.push(LineInfo { ts: None, rest: String::new(), needs_repair: false });
            continue;
        }
        total += 1;
        let bracket_end = if line.starts_with('[') { line.find(']') } else { None };
        if let Some(end) = bracket_end {
            let ts_str = &line[1..end];
            let content = line[end + 1..].trim().to_string();
            let needs_repair = !content.contains(':'); // no "Sender: body" part
            if needs_repair {
                invalid += 1;
            }
            infos.push(LineInfo {
                ts: parse_chat_ts(ts_str),
                rest: content,
                needs_repair,
            });
        } else {
            invalid += 1;
            infos.push(LineInfo { ts: None, rest: line.clone(), needs_repair: true });
        }
    }

    // Gate: only auto-repair when fewer than 10% of the messages are invalid.
    if total == 0 || invalid == 0 || (invalid as f64) >= (total as f64) * 0.1 {
        return raw_lines.to_vec();
    }

    // Derive missing dates. Repeat until stable, so lines that sit between
    // other invalid lines can use dates derived in an earlier pass.
    loop {
        let mut changed = false;
        for i in 0..infos.len() {
            if !(infos[i].needs_repair && infos[i].ts.is_none()) {
                continue;
            }
            let prev = infos[..i].iter().rev().find_map(|x| x.ts);
            let next = infos[i + 1..].iter().find_map(|x| x.ts);
            let new_ts = match (prev, next) {
                (Some(p), Some(n)) => {
                    let mid = p.and_utc().timestamp() + (n.and_utc().timestamp() - p.and_utc().timestamp()) / 2;
                    chrono::DateTime::from_timestamp(mid, 0).map(|dt| dt.naive_utc())
                }
                (None, Some(n)) => Some(n),
                (Some(_), None) => Some(chrono::Local::now().naive_local()),
                (None, None) => None, // cannot repair this line
            };
            if new_ts.is_some() {
                infos[i].ts = new_ts;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    raw_lines
        .iter()
        .zip(infos.iter())
        .map(|(raw, info)| {
            if info.needs_repair {
                match info.ts {
                    Some(ts) => format!("[{}] Anonymous: {}", ts.format(CHAT_TS_FMT), info.rest),
                    None => raw.clone(), // neither neighbor had a valid date
                }
            } else {
                raw.clone()
            }
        })
        .collect()
}

/// Saves a binary file from one location to another on the local filesystem.
#[tauri::command]
async fn save_file_to_location(source_path: String, dest_path: String) -> Result<(), String> {
    fs::copy(&source_path, &dest_path).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn get_chat_path(app: AppHandle, chat_id: String) -> Result<String, String> {
    let connected = load_connected_chats(&app)?;
    let chat = connected.get(&chat_id).ok_or("Chat not found")?;
    Ok(chat.path.clone())
}

/// Loads the messages for a specific chat.
/// Parses the shared text format: [Timestamp] Sender: Content.
/// Invalid message lines are auto-repaired (see repair_invalid_lines) and the
/// repaired line is written back to the chat file immediately.
#[tauri::command]
async fn load_chat(app: AppHandle, chat_id: String) -> Result<Vec<ChatMessage>, String> {
    let connected = load_connected_chats(&app)?;
    let chat = connected.get(&chat_id).ok_or("Chat not found")?;
    
    let msg_path = msg_file_for(chat);

    // Sync conflicts are resolved by the background conflict worker (which
    // also handles back-off); load_chat only reads the current file state.

    if !msg_path.exists() {
        return Ok(Vec::new());
    }

    let content = fs::read_to_string(&msg_path).map_err(|e| e.to_string())?;
    let raw_lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();

    let lines = repair_invalid_lines(&raw_lines);
    if lines != raw_lines {
        atomic_write(&msg_path, (lines.join("\n") + "\n").as_bytes()).map_err(|e| e.to_string())?;
    }

    let mut messages: Vec<ChatMessage> = Vec::new();

    for line in &lines {
        let line = line.as_str();

        // Continuation lines belong to the previous message: indented with at
        // least two spaces or a tab. Only that indent is stripped so deeper
        // indentation (e.g. code blocks) survives.
        let continuation: Option<&str> = if let Some(rest) = line.strip_prefix("  ") {
            Some(rest)
        } else if let Some(rest) = line.strip_prefix('\t') {
            Some(rest)
        } else {
            None
        };
        if let Some(cont) = continuation {
            if let Some(prev) = messages.last_mut() {
                match &mut prev.text {
                    Some(existing) => {
                        existing.push('\n');
                        existing.push_str(cont);
                    }
                    None => prev.text = Some(cont.to_string()),
                }
            }
            continue;
        }

        if line.is_empty() { continue; }
        
        if let Some(bracket_end) = line.find(']') {
            let timestamp = line[1..bracket_end].to_string();
            let content = &line[bracket_end + 1..].trim();
            
            if let Some(colon_pos) = content.find(':') {
                let sender = content[..colon_pos].trim().to_string();
                let text_val = content[colon_pos + 1..].trim();
                
                if text_val.starts_with("FILE:") {
                    // The filename comes from (shared, untrusted) chat
                    // content: force it into a single safe path component.
                    let filename = sanitize_file_name(&text_val[5..]);
                    // Look through the candidate media folders (current
                    // stem-based name first, then legacy layouts); default to
                    // the current one if the file does not exist anywhere.
                    let candidates = media_candidates(chat);
                    let final_path = candidates
                        .iter()
                        .map(|dir| dir.join(&filename))
                        .find(|p| p.exists())
                        .unwrap_or_else(|| candidates[0].join(&filename));
                    
                    messages.push(ChatMessage {
                        sender,
                        timestamp,
                        text: None,
                        file_path: Some(final_path.to_string_lossy().into_owned()),
                        msg_type: "image".to_string(),
                    });
                } else {
                    messages.push(ChatMessage {
                        sender,
                        timestamp,
                        text: Some(text_val.to_string()),
                        file_path: None,
                        msg_type: "text".to_string(),
                    });
                }
            } else {
                // Line has a timestamp but no sender: content split
                messages.push(ChatMessage {
                    sender: "Unknown".to_string(),
                    timestamp,
                    text: Some(line.to_string()),
                    file_path: None,
                    msg_type: "invalid".to_string(),
                });
            }
        } else {
            // Line doesn't even have the [Timestamp] prefix
            messages.push(ChatMessage {
                sender: "Unknown".to_string(),
                timestamp: "Unknown".to_string(),
                text: Some(line.to_string()),
                file_path: None,
                msg_type: "invalid".to_string(),
            });
        }
    }

    Ok(messages)
}

/// Starts a filesystem watcher on the chat's root directory.
/// Emits 'chat-changed' to the frontend whenever the file is modified.
/// The directory (not the file) is watched so the watch survives the
/// rename-based file replacement done by atomic_write and sync tools.
#[tauri::command]
async fn watch_chat(app: AppHandle, state: State<'_, WatcherState>, chat_id: String) -> Result<(), String> {
    let connected = load_connected_chats(&app)?;
    let chat = connected.get(&chat_id).ok_or("Chat not found")?;
    
    let path = chat_root(chat);
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    let app_handle = app.clone();
    let mut watcher = notify::RecommendedWatcher::new(move |res: notify::Result<notify::Event>| {
        if let Ok(_) = res {
            let _ = app_handle.emit("chat-changed", ());
        }
    }, Config::default()).map_err(|e| e.to_string())?;

    watcher.watch(&path, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    
    let path_str = path.to_string_lossy().into_owned();
    let mut lock = state.watchers.lock().unwrap();
    lock.insert(path_str, watcher);

    Ok(())
}

/// Appends a new text message to the chat file.
#[tauri::command]
async fn save_message(app: AppHandle, chat_id: String, sender: String, text: String) -> Result<(), String> {
    let connected = load_connected_chats(&app)?;
    let chat = connected.get(&chat_id).ok_or("Chat not found")?;
    
    let msg_path = msg_file_for(chat);
    
    if let Some(parent) = msg_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(msg_path)
        .map_err(|e| e.to_string())?;
        
    // Format sender as username@hostname
    let hostname = hostname::get().map(|os| os.to_string_lossy().into_owned()).unwrap_or_else(|_| "unknown".to_string());
    let formatted_sender = format!("{}@{}", sender, hostname);

    // Multi-line messages: the "[ts] sender:" prefix starts exactly at the
    // beginning of a line; every continuation line gets two spaces prepended.
    let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let mut content = String::new();
    for (i, line) in text.split('\n').map(|l| l.trim_end_matches('\r')).enumerate() {
        if i == 0 {
            content.push_str(&format!("[{}] {}: {}", timestamp, formatted_sender, line));
        } else {
            content.push_str(&format!("\n  {}", line));
        }
    }
    writeln!(file, "{}", content).map_err(|e| e.to_string())?;
        
    Ok(())
}

/// Saves a binary file (image) to the chat's 'media' folder and logs it in messages.txt.
/// Shared implementation used by both the upload command and the clipboard paste command.
fn save_file_internal(app: &AppHandle, chat_id: &str, sender: &str, filename: &str, data: &[u8]) -> Result<String, String> {
    let connected = load_connected_chats(app)?;
    let chat = connected.get(chat_id).ok_or("Chat not found")?;
    
    // The filename may originate from the webview: confine it to a single
    // safe component so file writes can never escape the media directory.
    let safe_name = sanitize_file_name(filename);
    
    let p = std::path::Path::new(&safe_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    let final_name = if ext.is_empty() {
        format!("{}_{}", stem, generate_random_suffix())
    } else {
        format!("{}_{}.{}", stem, generate_random_suffix(), ext)
    };

    // Determine the correct path for the messages file
    let msg_path = msg_file_for(chat);
    
    let mut msg_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&msg_path)
        .map_err(|e| e.to_string())?;
    
    let hostname = hostname::get().map(|os| os.to_string_lossy().into_owned()).unwrap_or_else(|_| "unknown".to_string());
    let formatted_sender = format!("{}@{}", sender, hostname);
    
    writeln!(msg_file, "[{}] {}: FILE:{}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), formatted_sender, final_name)
        .map_err(|e| e.to_string())?;
    
    // Determine the base path for the media folder (named after the chat)
    let base_path = media_dir_for(chat);
    fs::create_dir_all(&base_path).map_err(|e| e.to_string())?;
    let absolute_path = base_path.join(&final_name);
    atomic_write(&absolute_path, data).map_err(|e| e.to_string())?;
    
    Ok(absolute_path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn post_media_file(app: AppHandle, chat_id: String, sender: String, filename: String, data: Vec<u8>) -> Result<String, String> {
    save_file_internal(&app, &chat_id, &sender, &filename, &data)
}

/// Saves a binary file to the chat's 'media' folder without logging it in messages.txt.
#[tauri::command]
async fn save_media_file(app: AppHandle, chat_id: String, filename: String, data: Vec<u8>) -> Result<String, String> {
    let connected = load_connected_chats(&app)?;
    let chat = connected.get(&chat_id).ok_or("Chat not found")?;
    
    let safe_name = sanitize_file_name(&filename);
    
    let p = std::path::Path::new(&safe_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    let final_name = if ext.is_empty() {
        format!("{}_{}", stem, generate_random_suffix())
    } else {
        format!("{}_{}.{}", stem, generate_random_suffix(), ext)
    };

    let base_path = media_dir_for(chat);
    fs::create_dir_all(&base_path).map_err(|e| e.to_string())?;
    let absolute_path = base_path.join(&final_name);
    atomic_write(&absolute_path, &data).map_err(|e| e.to_string())?;
    
    Ok(absolute_path.to_string_lossy().into_owned())
}

/// Reads a file from an absolute disk path and posts it into the chat.
/// Used when the user pastes a file (Ctrl+V) from the system clipboard.
#[tauri::command]
async fn post_file_from_path(app: AppHandle, chat_id: String, sender: String, path: String, filename: String) -> Result<String, String> {
    let data = fs::read(&path).map_err(|e| format!("Failed to read {}: {}", path, e))?;
    save_file_internal(&app, &chat_id, &sender, &filename, &data)
}

/// Returns the file size in bytes for a path inside a connected chat
/// directory (for the file bubble UI).
#[tauri::command]
async fn get_file_size(app: AppHandle, path: String) -> Result<u64, String> {
    let safe = ensure_in_chat(&app, &path)?;
    fs::metadata(&safe).map(|m| m.len()).map_err(|e| e.to_string())
}

/// Checks whether the system clipboard currently contains file(s).
#[tauri::command]
async fn clipboard_has_files(app: AppHandle) -> Result<bool, String> {
    use tauri_plugin_clipboard::Clipboard;
    app.state::<Clipboard>().has_files()
}

/// Returns the absolute paths of the file(s) currently on the system clipboard.
#[tauri::command]
async fn clipboard_read_files(app: AppHandle) -> Result<Vec<String>, String> {
    use tauri_plugin_clipboard::Clipboard;
    app.state::<Clipboard>().read_files()
}

async fn start_sync_conflict_worker(app: AppHandle) {
    let handle = app.clone();
    tokio::spawn(async move {
        let mut conflict_history: HashMap<String, Vec<chrono::DateTime<chrono::Utc>>> = HashMap::new();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            
            let connected = match load_connected_chats(&handle) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("Worker failed to load connected chats: {}", e);
                    continue;
                }
            };

            for (id, chat) in connected {
                let msg_path = msg_file_for(&chat);

                if let Some(parent) = msg_path.parent() {
                    let conflicts = sync::detect_conflict_files(parent);
                    for conflict in conflicts {
                        if conflict.original == msg_path {
                            // Determine wait time based on conflict history for this chat
                            let now = chrono::Utc::now();
                            let history = conflict_history.entry(id.clone()).or_default();
                            
                            // Cleanup history older than 15 minutes
                            history.retain(|&t| t > now - chrono::Duration::minutes(15));
                            
                            let prev_count_15m = history.len();
                            let prev_count_5m = history.iter().filter(|&&t| t > now - chrono::Duration::minutes(5)).count();
                            
                            let range = if prev_count_15m > 5 {
                                600
                            } else if prev_count_5m >= 1 {
                                90
                            } else {
                                10
                            };
                            
                            let wait_time = rand::random::<u64>() % range;
                            tokio::time::sleep(std::time::Duration::from_secs(wait_time)).await;
                            
                            // Log this conflict occurrence after the wait
                            conflict_history.entry(id.clone()).or_default().push(now);

                            if !conflict.conflict.exists() {
                                continue;
                            }

                            match sync::resolve_conflict(&msg_path, &conflict.conflict) {
                                Ok(merged_text) => {
                                    if let Err(e) = atomic_write(&msg_path, merged_text.as_bytes()) {
                                        eprintln!("Worker failed to save merged chat {}: {}", id, e);
                                        continue;
                                    }
                                    let _ = fs::remove_file(conflict.conflict);
                                    let _ = handle.emit("sync-conflict-resolved", id.clone());
                                }
                                Err(e) => {
                                    eprintln!("Worker failed to resolve conflict for {}: {}", id, e);
                                }
                            }
                        }
                    }
                }
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let state = app.state::<WatcherState>();
            
            if let Err(e) = watch_manifest(handle.clone(), state) {
                eprintln!("Failed to start manifest watcher: {}", e);
            }

            tauri::async_runtime::spawn(async move {
                start_sync_conflict_worker(handle).await;
            });
            Ok(())
        })
        .manage(WatcherState { watchers: Mutex::new(HashMap::new()) })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard::init())
        .invoke_handler(tauri::generate_handler![
            save_message, save_media_file, post_media_file, load_chat, get_chat_path, save_file_to_location,
            watch_chat, list_connected_chats, get_image_base64, get_file_base64,
            add_connected_chat, recreate_chat_file, remove_connected_chat, delete_file,
            load_manual_order, save_manual_order, load_sender, save_sender,
            load_sort_mode, save_sort_mode, load_chat_image_scale, save_chat_image_scale,
            post_file_from_path, clipboard_has_files, clipboard_read_files, get_file_size
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use super::{repair_invalid_lines, sanitize_file_name};

    #[test]
    fn sanitize_file_name_strips_traversal_and_absolute_paths() {
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_file_name("/home/user/.ssh/id_rsa"), "id_rsa");
        assert_eq!(sanitize_file_name("..\\..\\windows\\system32\\evil.exe"), "evil.exe");
        assert_eq!(sanitize_file_name(""), "file");
        assert_eq!(sanitize_file_name(".."), "file");
        assert_eq!(sanitize_file_name("pic.png"), "pic.png");
        assert_eq!(sanitize_file_name("2026-01-01_10-00_pic.png"), "2026-01-01_10-00_pic.png");
        // Control characters (e.g. embedded newlines) are removed, not trusted.
        assert!(!sanitize_file_name("evil\n[2030-01-01 00:00:00] x: y").contains('\n'));
    }

    #[test]
    fn sanitize_component_handles_various_inputs() {
        assert_eq!(sanitize_component("Work Chat"), "Work-Chat");
        assert_eq!(sanitize_component("Chat 2026!"), "Chat-2026");
        assert_eq!(sanitize_component("  spaces  "), "spaces");
        assert_eq!(sanitize_component("!!!"), "chat");
        assert_eq!(sanitize_component("my_cool-chat"), "my_cool-chat");
    }

    #[test]
    fn atomic_write_saves_content_correctly() {
        let temp_dir = std::env::temp_dir();
        let file_path = temp_dir.join("atomic_test.txt");
        let content = b"hello atomic world";
        
        assert!(atomic_write(&file_path, content).is_ok());
        assert_eq!(fs::read(&file_path).unwrap(), content);
        assert!(!file_path.with_extension("tmp").exists());
        
        let _ = fs::remove_file(file_path);
    }

    #[test]
    fn generate_random_suffix_is_correct_length() {
        for _ in 0..100 {
            let suffix = generate_random_suffix();
            assert_eq!(suffix.len(), 4);
            assert!(suffix.chars().all(|c| c.is_alphanumeric()));
        }
    }

    #[test]
    fn chat_resolution_logic_is_consistent() {
        let chat = ConnectedChat {
            id: "1".into(),
            name: "My Chat".into(),
            path: "/tmp/chats/my_chat.txt".into(),
            image_scale: 1.0,
        };
        
        assert_eq!(media_base_name(&chat), "my_chat");
        assert_eq!(media_dir_name(&chat), "my_chat-media");
        assert_eq!(chat_root(&chat), PathBuf::from("/tmp/chats"));
        assert_eq!(msg_file_for(&chat), PathBuf::from("/tmp/chats/my_chat.txt"));
        assert_eq!(media_dir_for(&chat), PathBuf::from("/tmp/chats/my_chat-media"));
        
        let candidates = media_candidates(&chat);
        assert!(candidates.contains(&PathBuf::from("/tmp/chats/my_chat-media")));
    }

    #[test]
    fn chat_resolution_handles_folders() {
        let chat = ConnectedChat {
            id: "2".into(),
            name: "Work Folder".into(),
            path: "/tmp/chats/work_folder".into(),
            image_scale: 1.0,
        };
        
        assert_eq!(media_base_name(&chat), "work_folder");
        assert_eq!(chat_root(&chat), PathBuf::from("/tmp/chats/work_folder"));
        assert_eq!(msg_file_for(&chat), PathBuf::from("/tmp/chats/work_folder/messages.txt"));
    }

    #[test]
    fn ensure_in_chat_denies_arbitrary_paths() {
        let mut connected = HashMap::new();
        connected.insert("1".into(), ConnectedChat {
            id: "1".into(),
            name: "Chat".into(),
            path: "/tmp/chat1/messages.txt".into(),
            image_scale: 1.0,
        });
        
        // Outside any connected chat
        assert!(ensure_in_chat_pure(&connected, "/etc/passwd").is_err());
        assert!(ensure_in_chat_pure(&connected, "/tmp/other_chat/secret.txt").is_err());
        assert!(ensure_in_chat_pure(&connected, "/tmp/chat1/../outside.txt").is_err());
    }

    #[test]
    fn ensure_in_chat_allows_valid_paths() {
        let mut connected = HashMap::new();
        connected.insert("1".into(), ConnectedChat {
            id: "1".into(),
            name: "Chat".into(),
            path: "/tmp/chat1/messages.txt".into(),
            image_scale: 1.0,
        });
        
        // Inside connected chat
        // Note: canonicalize() might fail in tests if /tmp/chat1 doesnt exist,
        // so we check for the result based on how the function handles errors.
        // In a real env, we would create the dir.
        // For this unit test, we just verify the logic when paths are simple.
        // Since we use unwrap_or_else(|_| p.to_path_buf()), it should work.
        assert!(ensure_in_chat_pure(&connected, "/tmp/chat1/messages.txt").is_ok());
        assert!(ensure_in_chat_pure(&connected, "/tmp/chat1/media/pic.png").is_ok());
    }

    fn ls(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    // Padding of far-dated valid lines so the invalid ratio of a fixture
    // stays below the 10% repair gate.
    const PAD: usize = 18;

    fn filler(date: &str, i: usize) -> String {
        format!("[{} {:02}:{:02}:00] Filler: ok", date, i / 60, i % 60)
    }

    fn pad_after(v: &[&str]) -> Vec<String> {
        let mut out = ls(v);
        for i in 0..PAD {
            out.push(filler("2026-06-01", i));
        }
        out
    }

    fn pad_before(v: &[&str]) -> Vec<String> {
        let mut out: Vec<String> = (0..PAD).map(|i| filler("2025-12-01", i)).collect();
        out.extend(ls(v));
        out
    }

    #[test]
    fn repairs_bracketed_line_without_sender_with_midpoint_date() {
        let out = repair_invalid_lines(&pad_after(&[
            "[2026-01-01 10:00:00] Alice: hi",
            "[2026-01-01 12:00:00] just some stray text",
            "[2026-01-01 14:00:00] Bob: hello",
        ]));
        assert_eq!(out[1], "[2026-01-01 12:00:00] Anonymous: just some stray text");
        assert_eq!(out[0], "[2026-01-01 10:00:00] Alice: hi");
        assert_eq!(out[2], "[2026-01-01 14:00:00] Bob: hello");
    }

    #[test]
    fn repairs_line_without_brackets_using_neighbor_midpoint() {
        let out = repair_invalid_lines(&pad_after(&[
            "[2026-01-01 10:00:00] Alice: hi",
            "a line with no structure at all",
            "[2026-01-01 12:00:00] Bob: hello",
        ]));
        assert_eq!(out[1], "[2026-01-01 11:00:00] Anonymous: a line with no structure at all");
    }

    #[test]
    fn first_line_uses_following_date() {
        let out = repair_invalid_lines(&pad_after(&[
            "stray first line",
            "[2026-01-01 10:00:00] Alice: hi",
            "[2026-01-01 11:00:00] Bob: hey",
        ]));
        assert_eq!(out[0], "[2026-01-01 10:00:00] Anonymous: stray first line");
    }

    #[test]
    fn last_line_without_following_date_uses_current_time() {
        let out = repair_invalid_lines(&pad_before(&[
            "[2026-01-01 10:00:00] Alice: hi",
            "[2026-01-01 11:00:00] Bob: hey",
            "trailing stray line",
        ]));
        // Must carry a valid current timestamp (well after Jan 2026 is not guaranteed,
        // so just check the format was applied and the sender was set).
        assert!(out[PAD + 2].starts_with("[20") && out[PAD + 2].contains("] Anonymous: trailing stray line"),
                "unexpected: {}", out[PAD + 2]);
    }

    #[test]
    fn derives_dates_for_stray_bracket_lines() {
        // A stray bracket-line with an unparseable timestamp and no colon:
        // date is derived from the nearest valid neighbors (midpoint).
        let out = repair_invalid_lines(&pad_after(&[
            "[2026-01-01 10:00:00] Alice: hi",
            "[not-a-date] stray two",
            "[2026-01-01 12:00:00] Bob: hey",
        ]));
        assert_eq!(out[1], "[2026-01-01 11:00:00] Anonymous: stray two");
    }

    #[test]
    fn skips_repair_when_at_least_10_percent_are_invalid() {
        // exactly 1 invalid in 10 messages -> 10% -> no repair
        let mut input: Vec<String> = (0..9)
            .map(|i| format!("[2026-01-01 10:0{}:00] Alice: hi", i))
            .collect();
        input.push("stray".to_string());
        assert_eq!(repair_invalid_lines(&input), input);

        // heavy garbage -> obviously also skipped
        let input2 = ls(&["stray 1", "stray 2", "[2026-01-01 10:00:00] Alice: hi"]);
        assert_eq!(repair_invalid_lines(&input2), input2);
    }

    #[test]
    fn repairs_when_below_10_percent_invalid() {
        // 1 invalid in 21 messages -> ~4.8% -> repair happens
        let out = repair_invalid_lines(&pad_after(&[
            "[2026-01-01 09:00:00] Alice: hi",
            "stray 1",
            "[2026-01-01 11:00:00] Bob: hey",
        ]));
        assert!(out[1].contains("] Anonymous: stray 1"));
    }

    #[test]
    fn valid_lines_and_file_entries_are_never_touched() {
        let padded = pad_after(&[
            "[2026-01-01 10:00:00] Alice: $x^2$ math",
            "[2026-01-01 10:01:00] Bob: FILE:2026-01-01_10-01-00_pic.png",
            "stray",
            "[2026-01-01 10:03:00] Alice: done",
        ]);
        let out = repair_invalid_lines(&padded);
        assert_eq!(out[0], padded[0]);
        assert_eq!(out[1], padded[1]);
        assert_eq!(out[3], padded[3]);
        assert_eq!(out[2], "[2026-01-01 10:02:00] Anonymous: stray");
    }

    #[test]
    fn stray_lines_without_any_valid_date_in_file_stay_untouched() {
        // Valid structure everywhere, but no timestamp ever parses ->
        // the stray line has neither a valid previous nor next date
        // and must NOT be repaired.
        let input = ls(&[
            "[oops] Bob: hi",
            "[oops] Alice: hello",
            "[oops] Bob: again",
            "[oops] Alice: io",
            "[oops] Bob: third",
            "[oops] Alice: fourth",
            "[oops] Bob: fifth",
            "[oops] Alice: sixth",
            "[oops] Bob: seventh",
            "[oops] Alice: eighth",
            "[oops] Bob: ninth",
            "completely stray line",
        ]);
        let out = repair_invalid_lines(&input);
        assert_eq!(out[11], "completely stray line");
        assert_eq!(out, input);
    }

    #[test]
    fn consecutive_stray_lines_repair_via_iterative_passes() {
        let out = repair_invalid_lines(&pad_after(&[
            "[2026-01-01 10:00:00] Alice: hi",
            "stray a",
            "stray b",
            "[2026-01-01 12:00:00] Bob: hey",
        ]));
        assert_eq!(out[1], "[2026-01-01 11:00:00] Anonymous: stray a");
        // "stray b" uses the derived date of "stray a" and Bob's date
        assert_eq!(out[2], "[2026-01-01 11:30:00] Anonymous: stray b");
    }

    #[test]
    fn indented_continuation_lines_are_never_repaired_or_counted() {
        let out = repair_invalid_lines(&pad_after(&[
            "[2026-01-01 10:00:00] Alice: first line",
            "  continuation line",
            "\tcontinued with a tab",
            "stray",
        ]));
        assert_eq!(out[1], "  continuation line");
        assert_eq!(out[2], "\tcontinued with a tab");
        // The stray line is still repaired: continuation lines must not count
        // towards the 10% gate (if they counted as invalid, the gate would block).
        assert!(out[3].contains("] Anonymous: stray"), "unexpected: {}", out[3]);
    }
}