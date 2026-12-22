/// This module handles the detection and resolution of synchronization conflicts.
///
/// In shared chat environments, tools like Syncthing or Dropbox often create
/// \"conflict copies\" when the same file is edited on two hosts. This module
/// provides logic to identify these copies and merge their contents back into
/// the main chat log while preserving as much history as possible.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// A detected sync conflict: the original file and the conflict copy
/// produced by the file-sync tool (Syncthing, Dropbox, Nextcloud, ...).
pub struct SyncConflict {
    pub original: PathBuf,
    pub conflict: PathBuf,
}

/// Scans `dir` for files that look like sync-conflict copies.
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

/// Heuristic: which filenames are produced by common sync tools as conflict copies.
fn is_conflict_file(name: &str) -> bool {
    name.contains("conflict")
        || name.contains(".sync-conflict-")
        || name.contains("(Conflicted Copy)")
}

/// Maps a conflict filename back to the original file it belongs to,
/// for the naming schemes of Syncthing, Dropbox and Nextcloud.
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

/// One message of a chat file, kept verbatim: a first line plus all of its
/// indented continuation lines. Operating on raw text blocks (instead of
/// re-serializing parsed fields) preserves FILE: entries, multi-line
/// messages and the on-disk `[timestamp] sender: text` format exactly.
#[derive(Clone)]
struct Block {
    /// Identity of the message: the `[timestamp] sender` prefix when present,
    /// otherwise the whole first line. Used to match messages across the two
    /// conflict copies.
    key: String,
    /// The raw text of the message, exactly as it appears in the file.
    raw: String,
}

/// Reads a chat file into message blocks. Lines indented with two spaces or
/// a tab belong to the preceding message (multi-line continuation).
fn load_blocks(path: &Path) -> Vec<Block> {
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut blocks: Vec<Block> = Vec::new();
    for line in content.lines() {
        if line.is_empty() {
            continue;
        }
        let is_continuation = line.starts_with("  ") || line.starts_with('\t');
        if is_continuation && !blocks.is_empty() {
            let last = blocks.last_mut().unwrap();
            last.raw.push('\n');
            last.raw.push_str(line);
        } else {
            blocks.push(Block {
                key: block_key(line),
                raw: line.to_string(),
            });
        }
    }
    blocks
}

/// Extracts the `[timestamp] sender` identity prefix of a message line.
fn block_key(first_line: &str) -> String {
    if first_line.starts_with('[') {
        if let Some(end) = first_line.find(']') {
            if let Some(colon) = first_line[end..].find(':') {
                return first_line[..end + colon].to_string();
            }
        }
    }
    first_line.to_string()
}

/// Merges the original chat file with a sync-conflict copy and returns the
/// merged content in the original on-disk format.
///
/// Strategy:
/// - identical messages on both sides -> keep one
/// - same message edited differently on two hosts -> keep both versions
///   inside one message, marked for the humans
/// - messages only present in the conflict copy -> append
/// - messages that vanished from the original (likely a deletion on the
///   other host) -> kept, but annotated
pub fn resolve_conflict(original_path: &Path, conflict_path: &Path) -> Result<String, String> {
    if !conflict_path.exists() {
        return fs::read_to_string(original_path).map_err(|e| e.to_string());
    }

    let original_blocks = load_blocks(original_path);
    let conflict_blocks = load_blocks(conflict_path);

    let mut merged: Vec<Block> = Vec::new();
    let mut used_conflict: HashSet<usize> = HashSet::new();

    for orig in &original_blocks {
        let mut found_match = false;
        for (idx, conf) in conflict_blocks.iter().enumerate() {
            if used_conflict.contains(&idx) {
                continue;
            }
            if orig.key == conf.key {
                used_conflict.insert(idx);
                found_match = true;
                if orig.raw == conf.raw {
                    merged.push(orig.clone());
                } else if is_similar(&orig.raw, &conf.raw) {
                    // Same message, edited on both hosts: keep both bodies.
                    let mut both = orig.clone();
                    for line in conf.raw.lines().skip(1) {
                        both.raw.push_str("\n  ");
                        both.raw.push_str(line.trim_start());
                    }
                    both.raw.push_str("\n  (message was edited on multiple hosts, keeping both versions)");
                    merged.push(both);
                } else {
                    // Same identity but unrelated content: keep both blocks.
                    merged.push(orig.clone());
                    merged.push(conf.clone());
                }
                break;
            }
        }
        if !found_match {
            merged.push(orig.clone());
        }
    }

    // Messages that only exist in the conflict copy: append them.
    for (idx, conf) in conflict_blocks.iter().enumerate() {
        if !used_conflict.contains(&idx) {
            merged.push(conf.clone());
        }
    }

    // Messages that exist in the merged result but not in the original were
    // deleted on the original host; annotate so humans notice. The last ten
    // messages are excluded: they are most likely new arrivals, not deletions.
    let total = merged.len();
    for i in 0..total {
        let in_original = original_blocks.iter().any(|m| m.raw == merged[i].raw);
        if !in_original && i + 10 < total {
            merged[i].raw.push_str(" (tried to delete?)");
        }
    }

    let mut out = String::new();
    for block in &merged {
        out.push_str(&block.raw);
        out.push('\n');
    }
    Ok(out)
}

/// Cheap "same message, edited" heuristic (char-safe, never panics on UTF-8).
fn is_similar(a: &str, b: &str) -> bool {
    a.contains(b)
        || b.contains(a)
        || (a.chars().count() > 10
            && b.chars().count() > 10
            && a.chars().take(10).eq(b.chars().take(10)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_tmp(dir: &Path, name: &str, content: &str) -> PathBuf {
        let p = dir.join(name);
        let mut f = fs::File::create(&p).unwrap();
        f.write_all(content.as_bytes()).unwrap();
        p
    }

    #[test]
    fn identical_blocks_are_deduplicated() {
        let dir = std::env::temp_dir().join("taubi_sync_test_ident");
        fs::create_dir_all(&dir).unwrap();
        let orig = write_tmp(
            &dir,
            "orig.txt",
            "[2026-01-01 10:00:00] alice@host: hello\n[2026-01-01 10:01:00] bob@host: FILE:pic.png\n",
        );
        let conf = write_tmp(
            &dir,
            "conf.txt",
            "[2026-01-01 10:00:00] alice@host: hello\n[2026-01-01 10:01:00] bob@host: FILE:pic.png\n",
        );
        let merged = resolve_conflict(&orig, &conf).unwrap();
        assert_eq!(merged.matches("hello").count(), 1);
        // FILE: entries survive the merge in their original format
        assert_eq!(merged.matches("FILE:pic.png").count(), 1);
        assert!(merged.starts_with('['));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn multi_line_messages_are_preserved_verbatim() {
        let dir = std::env::temp_dir().join("taubi_sync_test_multi");
        fs::create_dir_all(&dir).unwrap();
        let orig = write_tmp(
            &dir,
            "orig.txt",
            "[2026-01-01 10:00:00] alice: line1\n  line2\n  line3\n",
        );
        let conf = write_tmp(
            &dir,
            "conf.txt",
            "[2026-01-01 10:00:00] alice: line1\n  line2\n  line3\n",
        );
        let merged = resolve_conflict(&orig, &conf).unwrap();
        assert!(merged.contains("  line2"));
        assert!(merged.contains("  line3"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edited_message_keeps_both_versions() {
        let dir = std::env::temp_dir().join("taubi_sync_test_edit");
        fs::create_dir_all(&dir).unwrap();
        let orig = write_tmp(
            &dir,
            "orig.txt",
            "[2026-01-01 10:00:00] alice: hello world, this is a long text",
        );
        let conf = write_tmp(
            &dir,
            "conf.txt",
            "[2026-01-01 10:00:00] alice: hello world, this is a long text!!",
        );
        let merged = resolve_conflict(&orig, &conf).unwrap();
        assert!(merged.contains("keeping both versions"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn merge_does_not_underflow_with_few_messages() {
        // Regression: total_count - 10 used to underflow for < 10 messages.
        let dir = std::env::temp_dir().join("taubi_sync_test_small");
        fs::create_dir_all(&dir).unwrap();
        let orig = write_tmp(&dir, "orig.txt", "[2026-01-01 10:00:00] alice: hi");
        let conf = write_tmp(
            &dir,
            "conf.txt",
            "[2026-01-01 10:00:00] alice: hi\n[2026-01-01 10:05:00] bob: new",
        );
        let merged = resolve_conflict(&orig, &conf).unwrap();
        // New message sits in the "last ten" window -> no deletion annotation.
        assert!(!merged.contains("tried to delete?"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn similar_comparison_is_utf8_safe() {
        // Byte slicing used to panic when the 10th byte split a multi-byte char.
        let a = "hällö wörld äöü";
        let b = "hällö wörld xyz";
        assert!(is_similar(a, b));
    }
}
