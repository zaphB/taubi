use std::path::{Path, PathBuf};
use std::fs;
use std::time::Duration;
use rand::{Rng, rng};
use std::thread;
use crate::ChatMessage;

pub struct SyncConflict {
    pub original: PathBuf,
    pub conflict: PathBuf,
}

pub fn detect_conflict_files(dir: &Path) -> Vec<SyncConflict> {
    let mut conflicts = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(file_name) = path.file_name().and_then(|s| s.to_str()) {
                if is_conflict_file(file_name) {
                    let original = derive_original_path(&path);
                    conflicts.push(SyncConflict {
                        original,
                        conflict: path,
                    });
                }
            }
        }
    }
    conflicts
}

fn is_conflict_file(name: &str) -> bool {
    name.contains("conflict") || 
    name.contains(".sync-conflict-") || 
    name.contains("(Conflicted Copy)")
}

fn derive_original_path(conflict_path: &Path) -> PathBuf {
    let file_name = conflict_path.file_name().unwrap().to_string_lossy();
    let original_name = if file_name.contains("(Conflicted Copy)") {
        file_name.replace(" (Conflicted Copy)", "")
    } else if file_name.contains(".sync-conflict-") {
        if let Some(start) = file_name.find(".sync-conflict-") {
            let stem = &file_name[..start];
            let ext = file_name.split('.').last().unwrap_or("");
            format!("{}.{}", stem, ext)
        } else {
            file_name.to_string()
        }
    } else {
        file_name.replace(" conflict", "")
    };
    
    let mut path = conflict_path.to_path_buf();
    path.set_file_name(original_name);
    path
}

pub fn resolve_conflict(original_path: &Path, conflict_path: &Path) -> Result<Vec<ChatMessage>, String> {
    let wait_time = rand::random::<u64>() % 60;
    thread::sleep(Duration::from_secs(wait_time));

    if !conflict_path.exists() {
        return load_messages(original_path);
    }

    let original_msgs = load_messages(original_path)?;
    let conflict_msgs = load_messages(conflict_path)?;

    let mut merged = Vec::new();
    let mut processed_conflict_indices = std::collections::HashSet::new();

    for orig in &original_msgs {
        let mut found_match = false;
        for (idx, conf) in conflict_msgs.iter().enumerate() {
            if processed_conflict_indices.contains(&idx) { continue; }

            if orig.sender == conf.sender && orig.timestamp == conf.timestamp {
                let orig_text = orig.text.as_deref().unwrap_or("");
                let conf_text = conf.text.as_deref().unwrap_or("");

                if orig_text == conf_text {
                    merged.push(orig.clone());
                    processed_conflict_indices.insert(idx);
                    found_match = true;
                    break;
                } else if is_similar(orig_text, conf_text) {
                    let mut merged_msg = orig.clone();
                    merged_msg.text = Some(format!("{} \n {} \n (message was edited in multiple hosts, not sure how to merge)", orig_text, conf_text));
                    merged.push(merged_msg);
                    processed_conflict_indices.insert(idx);
                    found_match = true;
                    break;
                }
            }
        }
        if !found_match {
            merged.push(orig.clone());
        }
    }

    for (idx, conf) in conflict_msgs.iter().enumerate() {
        if !processed_conflict_indices.contains(&idx) {
            merged.push(conf.clone());
        }
    }

    let total_count = merged.len();
    for i in 0..total_count {
        let msg = &merged[i];
        let in_original = original_msgs.iter().any(|m| 
            m.sender == msg.sender && 
            m.timestamp == msg.timestamp && 
            m.text.as_deref() == msg.text.as_deref()
        );
        
        if !in_original && i < total_count - 10 {
            let mut updated_msg = merged[i].clone();
            let current_text = updated_msg.text.as_deref().unwrap_or("");
            updated_msg.text = Some(format!("{} (tried to delete?)", current_text));
            merged[i] = updated_msg;
        }
    }
    
    Ok(merged)
}

fn is_similar(a: &str, b: &str) -> bool {
    a.contains(b) || b.contains(a) || (a.len() > 10 && b.len() > 10 && a[..10] == b[..10])
}

fn load_messages(path: &Path) -> Result<Vec<ChatMessage>, String> {
    if !path.exists() { return Ok(Vec::new()); }
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut msgs = Vec::new();
    for line in content.lines() {
        if line.trim().is_empty() { continue; }
        let parts: Vec<&str> = line.splitn(3, '|').collect();
        if parts.len() == 3 {
            msgs.push(ChatMessage {
                timestamp: parts[0].to_string(),
                sender: parts[1].to_string(),
                text: Some(parts[2].to_string()),
                file_path: None,
                msg_type: "text".to_string(),
            });
        }
    }
    Ok(msgs)
}
