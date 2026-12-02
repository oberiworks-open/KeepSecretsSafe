//! The words `kssui`'s window and backend share.

use serde::{Deserialize, Serialize};

/// Whether the store is open, and for how long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Seconds until the agent locks the store again; `None` when it is locked.
    pub locks_in_secs: Option<u64>,
}

impl Status {
    pub fn locked() -> Status {
        Status {
            locks_in_secs: None,
        }
    }

    pub fn unlocked(&self) -> bool {
        self.locks_in_secs.is_some()
    }

    /// "12m 03s", or "59s" under a minute.
    pub fn countdown(&self) -> String {
        match self.locks_in_secs {
            None => String::new(),
            Some(s) if s < 60 => format!("{s}s"),
            Some(s) => format!("{}m {:02}s", s / 60, s % 60),
        }
    }
}

/// A secret's contents, as the window can show them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shown {
    Text(String),
    /// Not text (a key file, an image): the window says so rather than print it.
    Binary {
        len: usize,
    },
}

impl Shown {
    pub fn from_bytes(bytes: &[u8]) -> Shown {
        match std::str::from_utf8(bytes) {
            Ok(text) => Shown::Text(text.to_string()),
            Err(_) => Shown::Binary { len: bytes.len() },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_status_has_no_countdown() {
        assert!(!Status::locked().unlocked());
        assert_eq!(Status::locked().countdown(), "");
    }

    #[test]
    fn the_countdown_reads_like_kss_status() {
        let left = |s| {
            Status {
                locks_in_secs: Some(s),
            }
            .countdown()
        };
        assert_eq!(left(59), "59s");
        assert_eq!(left(60), "1m 00s");
        assert_eq!(left(723), "12m 03s");
    }

    #[test]
    fn text_is_shown_and_anything_else_is_only_counted() {
        assert_eq!(Shown::from_bytes(b"pw: one"), Shown::Text("pw: one".into()));
        assert_eq!(
            Shown::from_bytes(&[0xff, 0xfe, 0x00]),
            Shown::Binary { len: 3 }
        );
    }
}
