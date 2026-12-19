//! Detects an agent run that is going in circles and produces a one-line
//! nudge to append to the latest tool result.
//!
//! Three patterns trip it:
//! - **Repeat**: the same call returned the same output 3 times in a row.
//! - **Ping-pong**: two calls alternate (A B A B A B) with unchanged outputs.
//! - **Failures**: 5 consecutive tool results that start with `Error`.
//!
//! The detector only advises; it never blocks a call. After a trip the window
//! is cleared so the next nudge needs fresh evidence.

use std::collections::hash_map::DefaultHasher;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};

const WINDOW: usize = 8;
const REPEAT_LIMIT: usize = 3;
const PING_PONG_LEN: usize = 6;
const FAILURE_LIMIT: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    call: u64,
    output: u64,
}

#[derive(Default)]
pub(crate) struct LoopDetector {
    recent: VecDeque<Entry>,
    consecutive_errors: usize,
}

fn hash_of(parts: &[&str]) -> u64 {
    let mut h = DefaultHasher::new();
    for p in parts {
        p.hash(&mut h);
    }
    h.finish()
}

impl LoopDetector {
    /// Record one finished tool call. Returns a nudge when a loop is detected.
    pub(crate) fn record(&mut self, name: &str, arguments: &str, output: &str) -> Option<String> {
        if output.trim_start().starts_with("Error:") {
            self.consecutive_errors += 1;
        } else {
            self.consecutive_errors = 0;
        }
        if self.recent.len() == WINDOW {
            self.recent.pop_front();
        }
        self.recent.push_back(Entry {
            call: hash_of(&[name, arguments]),
            output: hash_of(&[output]),
        });

        let reason = if self.is_repeat() {
            format!("the same `{name}` call returned the same result {REPEAT_LIMIT} times in a row")
        } else if self.is_ping_pong() {
            "two tool calls are alternating with unchanged results".to_string()
        } else if self.consecutive_errors >= FAILURE_LIMIT {
            format!("the last {FAILURE_LIMIT} tool calls all failed")
        } else {
            return None;
        };
        self.recent.clear();
        self.consecutive_errors = 0;
        Some(format!(
            "\n\n[Loop Guard: {reason}. Stop repeating this approach — re-read the error or output, change your strategy (different tool, arguments, or file), or ask the user.]"
        ))
    }

    fn is_repeat(&self) -> bool {
        let n = self.recent.len();
        n >= REPEAT_LIMIT && self.recent.iter().skip(n - REPEAT_LIMIT).all(|e| *e == self.recent[n - 1])
    }

    fn is_ping_pong(&self) -> bool {
        let n = self.recent.len();
        if n < PING_PONG_LEN || self.recent[n - 1] == self.recent[n - 2] {
            return false;
        }
        (n - PING_PONG_LEN + 2..n).all(|i| self.recent[i] == self.recent[i - 2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_call_and_output_trips_on_third_repeat() {
        let mut d = LoopDetector::default();
        assert!(d.record("read_file", "{\"Path\":\"a\"}", "x").is_none());
        assert!(d.record("read_file", "{\"Path\":\"a\"}", "x").is_none());
        let nudge = d.record("read_file", "{\"Path\":\"a\"}", "x").unwrap();
        assert!(nudge.contains("Loop Guard"));
        // Window cleared: needs fresh evidence.
        assert!(d.record("read_file", "{\"Path\":\"a\"}", "x").is_none());
    }

    #[test]
    fn changed_output_is_not_a_repeat() {
        let mut d = LoopDetector::default();
        for i in 0..6 {
            assert!(d.record("run_command", "{}", &format!("out {i}")).is_none());
        }
    }

    #[test]
    fn alternating_calls_trip_ping_pong() {
        let mut d = LoopDetector::default();
        let mut tripped = false;
        for i in 0..6 {
            let (args, out) = if i % 2 == 0 { ("a", "1") } else { ("b", "2") };
            tripped = d.record("read_file", args, out).is_some();
        }
        assert!(tripped);
    }

    #[test]
    fn five_consecutive_errors_trip_and_success_resets() {
        let mut d = LoopDetector::default();
        for i in 0..4 {
            assert!(d.record("edit_file", &i.to_string(), &format!("Error: {i}")).is_none());
        }
        assert!(d.record("edit_file", "ok", "Edited f").is_none());
        for i in 0..4 {
            assert!(d.record("edit_file", &format!("n{i}"), &format!("Error: n{i}")).is_none());
        }
        assert!(d.record("edit_file", "last", "Error: last").is_some());
    }
}
