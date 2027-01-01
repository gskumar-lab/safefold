use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConflictCopyInfo {
    pub original_path: String,
    pub conflict_copy_path: String,
    pub source_device: String,
    pub created_at_utc: DateTime<Utc>,
    pub is_binary: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConflictResolutionChoice {
    KeepMine,
    KeepTheirs,
    KeepBoth,
}

/// Sanitizes a device name so it is safe to embed in cross-platform conflict filenames.
fn sanitize_device_label(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "OtherDevice".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Formats a human-readable, sortable conflict copy filename alongside the original path.
/// Example: `notes/budget.ledger` -> `notes/budget (Copy from Pixel-8 - 2027-01-01 14-32-05).ledger`
pub fn format_conflict_filename(
    rel_path: &str,
    source_device: &str,
    timestamp: DateTime<Utc>,
) -> String {
    let normalized = rel_path.replace('\\', "/");
    let path = Path::new(&normalized);
    let parent = path
        .parent()
        .and_then(|p| p.to_str())
        .filter(|s| !s.is_empty());

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&normalized);
    let (stem, ext) = match file_name.rfind('.') {
        Some(idx) if idx > 0 => (&file_name[..idx], Some(&file_name[idx + 1..])),
        _ => (file_name, None),
    };

    let device = sanitize_device_label(source_device);
    let ts = timestamp.format("%Y-%m-%d %H-%M-%S");
    let suffix = format!(" (Copy from {device} - {ts})");

    let new_name = match ext {
        Some(e) => format!("{stem}{suffix}.{e}"),
        None => format!("{stem}{suffix}"),
    };

    match parent {
        Some(dir) => format!("{dir}/{new_name}"),
        None => new_name,
    }
}

/// Returns `true` if a path is already a SafeFold conflict copy so we avoid nested suffixes.
pub fn is_conflict_copy_name(rel_path: &str) -> bool {
    rel_path.contains(" (Copy from ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn formats_conflict_copy_preserving_directory_and_extension() {
        let ts = Utc.with_ymd_and_hms(2027, 1, 1, 14, 32, 5).unwrap();
        assert_eq!(
            format_conflict_filename("finances/2027.ledger", "Pixel 8", ts),
            "finances/2027 (Copy from Pixel 8 - 2027-01-01 14-32-05).ledger"
        );
        assert_eq!(
            format_conflict_filename("README", "Work:PC", ts),
            "README (Copy from Work-PC - 2027-01-01 14-32-05)"
        );
    }
}
