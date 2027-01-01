use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertKind {
    ConflictCreated,
    ActionRequired,
    Recovered,
}

pub trait AlertSink: Send + Sync {
    fn send(&self, title: &str, body: &str, kind: AlertKind);
}

/// Native Linux D-Bus desktop notification sink.
#[derive(Debug, Default)]
pub struct DesktopNotifier;

impl AlertSink for DesktopNotifier {
    fn send(&self, title: &str, body: &str, _kind: AlertKind) {
        let _ = notify_rust::Notification::new()
            .appname("SafeFold")
            .summary(title)
            .body(body)
            .show();
    }
}

/// Anti-spam notification dispatcher: never notifies on routine syncs, deduplicates
/// repeated errors during cooldown, and notifies once when a folder transitions
/// into or recovers from an attention-needed state.
pub struct NotificationDispatcher<S: AlertSink> {
    sink: S,
    cooldown: Duration,
    last_sent: HashMap<String, Instant>,
    active_issues: HashMap<String, String>,
}

impl<S: AlertSink> NotificationDispatcher<S> {
    pub fn new(sink: S, cooldown: Duration) -> Self {
        Self {
            sink,
            cooldown,
            last_sent: HashMap::new(),
            active_issues: HashMap::new(),
        }
    }

    pub fn notify_conflict(
        &mut self,
        folder_name: &str,
        file_count: usize,
        now: Instant,
    ) -> bool {
        let key = format!("conflict:{folder_name}");
        if !self.can_send(&key, now) {
            return false;
        }
        let msg = if file_count == 1 {
            format!("Simultaneous edit in {folder_name}. Both copies were kept safely.")
        } else {
            format!("{file_count} simultaneous edits in {folder_name}. All copies were kept safely.")
        };
        self.sink
            .send("SafeFold — Review Simultaneous Edit", &msg, AlertKind::ConflictCreated);
        self.last_sent.insert(key, now);
        true
    }

    pub fn notify_issue(
        &mut self,
        folder_id: &str,
        folder_name: &str,
        message: &str,
        now: Instant,
    ) -> bool {
        let key = format!("issue:{folder_id}:{message}");
        let unchanged = self
            .active_issues
            .get(folder_id)
            .map(|prev| prev == message)
            .unwrap_or(false);
        if unchanged && !self.can_send(&key, now) {
            return false;
        }
        self.active_issues
            .insert(folder_id.to_string(), message.to_string());
        self.last_sent.insert(key, now);
        self.sink.send(
            &format!("SafeFold — {folder_name} Needs Attention"),
            message,
            AlertKind::ActionRequired,
        );
        true
    }

    pub fn clear_issue(&mut self, folder_id: &str, folder_name: &str) {
        if self.active_issues.remove(folder_id).is_some() {
            self.sink.send(
                &format!("SafeFold — {folder_name} Synced"),
                "Syncing has resumed normally.",
                AlertKind::Recovered,
            );
        }
    }

    fn can_send(&self, key: &str, now: Instant) -> bool {
        match self.last_sent.get(key) {
            Some(prev) => now.duration_since(*prev) >= self.cooldown,
            None => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default, Clone)]
    struct MockSink {
        sent: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl AlertSink for MockSink {
        fn send(&self, title: &str, body: &str, _kind: AlertKind) {
            self.sent
                .lock()
                .unwrap()
                .push((title.to_string(), body.to_string()));
        }
    }

    #[test]
    fn suppresses_duplicate_error_notifications_until_cooldown_or_recovery() {
        let sink = MockSink::default();
        let mut dispatcher = NotificationDispatcher::new(sink.clone(), Duration::from_secs(3600));
        let t0 = Instant::now();

        assert!(dispatcher.notify_issue("f1", "Notes", "Sign in again", t0));
        // Repeated poll 5 minutes later should be suppressed.
        assert!(!dispatcher.notify_issue(
            "f1",
            "Notes",
            "Sign in again",
            t0 + Duration::from_secs(300)
        ));
        assert_eq!(sink.sent.lock().unwrap().len(), 1);

        // Clearing issue sends recovery notification.
        dispatcher.clear_issue("f1", "Notes");
        assert_eq!(sink.sent.lock().unwrap().len(), 2);
    }
}
