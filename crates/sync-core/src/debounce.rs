use std::time::{Duration, Instant};

/// Determines whether a filesystem event path should be discarded in memory before
/// running `stat()`, hashing, or scheduling a sync cycle.
pub fn should_ignore_event_path(rel_path: &str) -> bool {
    let normalized = rel_path.replace('\\', "/");
    if normalized == ".git" || normalized.starts_with(".git/") || normalized.contains("/.git/") {
        return true;
    }

    let file_name = normalized.rsplit('/').next().unwrap_or(&normalized);
    if file_name.is_empty() {
        return true;
    }

    file_name.ends_with(".tmp")
        || file_name.ends_with(".temp")
        || file_name.ends_with(".swp")
        || file_name.ends_with(".swo")
        || file_name.ends_with('~')
        || file_name.starts_with("~$")
        || file_name.starts_with(".~lock.")
}

/// Coalesces rapid editor saves into clean batched sync triggers using a quiet
/// window bounded by a max-wait ceiling.
#[derive(Debug, Clone)]
pub struct DebounceTracker {
    quiet_window: Duration,
    max_wait: Duration,
    first_event_at: Option<Instant>,
    last_event_at: Option<Instant>,
    pending_paths: Vec<String>,
}

impl DebounceTracker {
    pub fn new(quiet_window: Duration, max_wait: Duration) -> Self {
        Self {
            quiet_window,
            max_wait,
            first_event_at: None,
            last_event_at: None,
            pending_paths: Vec::new(),
        }
    }

    /// Records a relative path event if not filtered; returns `true` if queued.
    pub fn record_event(&mut self, rel_path: &str, now: Instant) -> bool {
        if should_ignore_event_path(rel_path) {
            return false;
        }
        if self.first_event_at.is_none() {
            self.first_event_at = Some(now);
        }
        self.last_event_at = Some(now);
        if !self.pending_paths.iter().any(|p| p == rel_path) {
            self.pending_paths.push(rel_path.to_string());
        }
        true
    }

    pub fn is_dirty(&self) -> bool {
        !self.pending_paths.is_empty()
    }

    /// Returns `true` when either the quiet window has elapsed since the last edit
    /// or `max_wait` has elapsed since the first edit in the current burst.
    pub fn should_flush(&self, now: Instant) -> bool {
        let (Some(first), Some(last)) = (self.first_event_at, self.last_event_at) else {
            return false;
        };
        now.duration_since(last) >= self.quiet_window || now.duration_since(first) >= self.max_wait
    }

    pub fn take_pending(&mut self) -> Vec<String> {
        self.first_event_at = None;
        self.last_event_at = None;
        std::mem::take(&mut self.pending_paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_git_and_editor_swap_files() {
        assert!(should_ignore_event_path(".git/index.lock"));
        assert!(should_ignore_event_path("notes/.note.md.swp"));
        assert!(should_ignore_event_path("budget.xlsx~"));
        assert!(should_ignore_event_path("~$budget.xlsx"));
        assert!(!should_ignore_event_path("notes/today.md"));
    }

    #[test]
    fn coalesces_burst_and_respects_max_wait() {
        let t0 = Instant::now();
        let mut tracker = DebounceTracker::new(Duration::from_secs(5), Duration::from_secs(12));

        assert!(tracker.record_event("notes/a.md", t0));
        assert!(!tracker.should_flush(t0 + Duration::from_secs(4)));

        // Continuous edits at t+4s and t+8s keep pushing quiet window forward.
        assert!(tracker.record_event("notes/a.md", t0 + Duration::from_secs(4)));
        assert!(tracker.record_event("notes/b.md", t0 + Duration::from_secs(8)));
        assert!(!tracker.should_flush(t0 + Duration::from_secs(11)));

        // Max wait (12s from t0) triggers flush even if last edit was 4s ago.
        assert!(tracker.should_flush(t0 + Duration::from_secs(12)));
        let flushed = tracker.take_pending();
        assert_eq!(flushed, vec!["notes/a.md", "notes/b.md"]);
        assert!(!tracker.is_dirty());
    }
}
