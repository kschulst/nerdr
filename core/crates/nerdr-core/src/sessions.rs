use crate::terminals::invalid;
use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::{ErrorKind, RpcError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

struct Entry {
    name: String,
    terminals: BTreeSet<u64>,
}

#[derive(Default)]
pub struct Sessions {
    entries: BTreeMap<u64, Entry>,
    last: u64,
}

/// The sessions as the next core gets them.
#[derive(Serialize, Deserialize)]
pub struct Handed {
    last: u64,
    sessions: Vec<HandedSession>,
}

#[derive(Serialize, Deserialize)]
struct HandedSession {
    number: u64,
    name: String,
    terminals: Vec<u64>,
}

/// Decided before the program starts, so a start that fails leaves the sessions as they were.
#[derive(Debug, PartialEq, Eq)]
pub enum Place {
    Join(u64),
    New(String),
}

impl Sessions {
    pub fn hand_over(&self) -> Handed {
        Handed {
            last: self.last,
            sessions: self
                .entries
                .iter()
                .map(|(&number, e)| HandedSession {
                    number,
                    name: e.name.clone(),
                    terminals: e.terminals.iter().copied().collect(),
                })
                .collect(),
        }
    }

    pub fn taken_over(handed: Handed) -> Sessions {
        Sessions {
            last: handed.last,
            entries: handed
                .sessions
                .into_iter()
                .map(|s| {
                    let terminals = s.terminals.into_iter().collect();
                    (
                        s.number,
                        Entry {
                            name: s.name,
                            terminals,
                        },
                    )
                })
                .collect(),
        }
    }

    pub fn place(
        &self,
        session: Option<&str>,
        name: Option<&str>,
        cwd: &str,
    ) -> Result<Place, RpcError> {
        match (session, name) {
            (Some(_), Some(_)) => Err(invalid("give session or session_name, not both".into())
                .hint("session joins one that exists, session_name names a new one")),
            (Some(id), None) => self.number(id).map(Place::Join),
            (None, Some(name)) => {
                check_name(name)?;
                Ok(Place::New(self.unique(name)))
            }
            (None, None) => Ok(Place::New(self.unique(&default_name(cwd)))),
        }
    }

    /// The session's id, and the session if the terminal made it.
    pub fn add(&mut self, place: Place, terminal: u64) -> (String, Option<Session>) {
        match place {
            Place::Join(number) => {
                let entry = self
                    .entries
                    .get_mut(&number)
                    .expect("placed in one that exists");
                entry.terminals.insert(terminal);
                (session_id(number), None)
            }
            Place::New(name) => {
                self.last += 1;
                let number = self.last;
                let session = Session {
                    id: session_id(number),
                    name: name.clone(),
                };
                let terminals = BTreeSet::from([terminal]);
                self.entries.insert(number, Entry { name, terminals });
                (session.id.clone(), Some(session))
            }
        }
    }

    /// The id of the session if this was its last terminal.
    pub fn remove(&mut self, terminal: u64) -> Option<String> {
        let (&number, entry) = self
            .entries
            .iter_mut()
            .find(|(_, e)| e.terminals.contains(&terminal))?;
        entry.terminals.remove(&terminal);
        if !entry.terminals.is_empty() {
            return None;
        }
        self.entries.remove(&number);
        Some(session_id(number))
    }

    /// The session, and whether the name changed.
    pub fn rename(&mut self, id: &str, name: &str) -> Result<(Session, bool), RpcError> {
        let number = self.number(id)?;
        check_name(name)?;
        if let Some((&other, _)) = self
            .entries
            .iter()
            .find(|(&n, e)| n != number && e.name == name)
        {
            return Err(RpcError::new(
                ErrorKind::NameTaken,
                format!("session {} is already called {name:?}", session_id(other)),
            )
            .hint("pick another name, or rename that session first"));
        }
        let entry = self.entries.get_mut(&number).expect("just found");
        let changed = entry.name != name;
        entry.name = name.to_string();
        Ok((
            Session {
                id: id.to_string(),
                name: name.to_string(),
            },
            changed,
        ))
    }

    pub fn list(&self) -> Vec<Session> {
        self.entries
            .iter()
            .map(|(&n, e)| Session {
                id: session_id(n),
                name: e.name.clone(),
            })
            .collect()
    }

    fn number(&self, id: &str) -> Result<u64, RpcError> {
        id.strip_prefix('s')
            .and_then(|n| n.parse::<u64>().ok())
            .filter(|n| self.entries.contains_key(n))
            .ok_or_else(|| {
                RpcError::new(ErrorKind::NotFound, format!("no session {id}"))
                    .hint("session.list shows the sessions; one is gone with its last terminal")
            })
    }

    fn unique(&self, wanted: &str) -> String {
        let taken = |name: &str| self.entries.values().any(|e| e.name == name);
        if !taken(wanted) {
            return wanted.to_string();
        }
        (2..)
            .map(|n| format!("{wanted}-{n}"))
            .find(|name| !taken(name))
            .expect("some suffix is free")
    }
}

fn session_id(number: u64) -> String {
    format!("s{number}")
}

/// A name is shown on one line, in tabs and tables.
fn check_name(name: &str) -> Result<(), RpcError> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(invalid(format!(
            "session name {name:?} is blank or has control characters"
        )));
    }
    Ok(())
}

fn default_name(cwd: &str) -> String {
    let last = Path::new(cwd)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name: String = last.chars().filter(|c| !c.is_control()).collect();
    if name.trim().is_empty() {
        "/".to_string()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(e: RpcError) -> ErrorKind {
        e.data.kind
    }

    fn new(s: &mut Sessions, name: Option<&str>, cwd: &str, terminal: u64) -> Session {
        let place = s.place(None, name, cwd).unwrap();
        s.add(place, terminal).1.expect("a new session")
    }

    fn names(s: &Sessions) -> Vec<String> {
        s.list().into_iter().map(|s| s.name).collect()
    }

    #[test]
    fn a_name_that_is_taken_gets_the_first_free_number() {
        let mut s = Sessions::default();
        for t in 1..=3 {
            new(&mut s, Some("api"), "/x", t);
        }
        assert_eq!(names(&s), ["api", "api-2", "api-3"]);
        s.remove(2);
        assert_eq!(new(&mut s, Some("api"), "/x", 4).name, "api-2");
    }

    #[test]
    fn without_a_name_the_session_is_named_after_the_directory() {
        let mut s = Sessions::default();
        new(&mut s, None, "/home/me/nerdr", 1);
        new(&mut s, None, "/work/nerdr/", 2);
        new(&mut s, None, "/", 3);
        assert_eq!(names(&s), ["nerdr", "nerdr-2", "/"]);
    }

    #[test]
    fn joining_takes_an_id_that_exists() {
        let mut s = Sessions::default();
        let first = new(&mut s, Some("api"), "/x", 1);
        let place = s.place(Some(&first.id), None, "/y").unwrap();
        assert_eq!(s.add(place, 2), (first.id.clone(), None));
        for id in ["s9", "api", "", "t1"] {
            assert_eq!(
                kind(s.place(Some(id), None, "/x").unwrap_err()),
                ErrorKind::NotFound
            );
        }
        let both = s.place(Some(&first.id), Some("web"), "/x").unwrap_err();
        assert_eq!(kind(both), ErrorKind::Invalid);
    }

    #[test]
    fn a_blank_name_or_one_with_control_characters_is_invalid() {
        let mut s = Sessions::default();
        let api = new(&mut s, Some("api"), "/x", 1);
        for bad in ["", "  ", "a\nb", "a\tb"] {
            assert_eq!(
                kind(s.place(None, Some(bad), "/x").unwrap_err()),
                ErrorKind::Invalid
            );
            assert_eq!(
                kind(s.rename(&api.id, bad).unwrap_err()),
                ErrorKind::Invalid
            );
        }
        assert_eq!(names(&s), ["api"]);
    }

    #[test]
    fn a_session_ends_with_its_last_terminal_and_its_id_is_not_reused() {
        let mut s = Sessions::default();
        let a = new(&mut s, None, "/x", 1);
        let place = s.place(Some(&a.id), None, "/x").unwrap();
        s.add(place, 2);
        assert_eq!(s.remove(1), None);
        assert_eq!(s.remove(2), Some(a.id.clone()));
        assert!(s.list().is_empty());
        assert_eq!(s.remove(2), None);
        assert_eq!(new(&mut s, None, "/x", 3).id, "s2");
    }

    #[test]
    fn rename_refuses_a_name_another_session_has() {
        let mut s = Sessions::default();
        let api = new(&mut s, Some("api"), "/x", 1);
        let web = new(&mut s, Some("web"), "/x", 2);
        assert_eq!(
            kind(s.rename(&web.id, "api").unwrap_err()),
            ErrorKind::NameTaken
        );
        assert_eq!(
            s.rename(&api.id, "api").unwrap(),
            (api.clone(), false),
            "its own name is not taken"
        );
        let (renamed, changed) = s.rename(&api.id, "backend").unwrap();
        assert!(changed);
        assert_eq!(renamed.name, "backend");
        assert_eq!(names(&s), ["backend", "web"]);
        assert_eq!(kind(s.rename("s9", "x").unwrap_err()), ErrorKind::NotFound);
    }
}
