//! The ids the core and Claude Code hand out.

use std::borrow::Borrow;
use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! numbered_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// The core counts up and never reuses a number, so it says which
            /// came first. An id from somewhere else sorts last.
            fn number(&self) -> u64 {
                self.0.trim_start_matches(|c: char| c.is_ascii_alphabetic()).parse().unwrap_or(u64::MAX)
            }
        }

        impl Ord for $name {
            fn cmp(&self, other: &Self) -> Ordering {
                self.number().cmp(&other.number()).then_with(|| self.0.cmp(&other.0))
            }
        }

        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        impl From<String> for $name {
            fn from(id: String) -> Self {
                $name(id)
            }
        }

        impl From<&str> for $name {
            fn from(id: &str) -> Self {
                $name(id.to_string())
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.0
            }
        }

        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

numbered_id!(
    /// `t3`, ordered by when the core made the terminal.
    TerminalId
);

numbered_id!(
    /// `s2`. A terminal from a core without sessions has its own id here, like `t3`.
    SessionId
);

/// What Claude Code calls `sessionId`. It goes into a path and after
/// `claude --resume` in a shell, so only letters, digits and `-` get through.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ConversationId(String);

impl ConversationId {
    pub fn parse(id: &str) -> Option<ConversationId> {
        let valid = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        valid.then(|| ConversationId(id.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ConversationId {
    type Error = String;

    fn try_from(id: String) -> Result<Self, String> {
        ConversationId::parse(&id).ok_or_else(|| format!("{id:?} is not a conversation id"))
    }
}

impl From<ConversationId> for String {
    fn from(id: ConversationId) -> String {
        id.0
    }
}

impl Borrow<str> for ConversationId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for ConversationId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for ConversationId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl fmt::Display for ConversationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminals_are_ordered_by_number_not_text() {
        let mut ids: Vec<TerminalId> = ["t10", "t2", "t9", "x"].map(TerminalId::from).into();
        ids.sort();
        assert_eq!(ids, ["t2", "t9", "t10", "x"]);
    }

    #[test]
    fn ids_are_plain_strings_in_json() {
        assert_eq!(serde_json::to_value(TerminalId::from("t3")).unwrap(), "t3");
        assert_eq!(serde_json::from_value::<SessionId>("s2".into()).unwrap(), "s2");
        let id: ConversationId = serde_json::from_value("abc-1".into()).unwrap();
        assert_eq!(serde_json::to_value(id).unwrap(), "abc-1");
    }

    #[test]
    fn a_conversation_id_cannot_leave_its_folder_or_the_shell_word() {
        assert!(ConversationId::parse("00000000-0000-0000-0000-000000000000").is_some());
        for bad in ["", "../abc", "rart; navn", "a b", "a/b"] {
            assert_eq!(ConversationId::parse(bad), None, "{bad}");
        }
        assert!(serde_json::from_value::<ConversationId>("../abc".into()).is_err());
    }
}
