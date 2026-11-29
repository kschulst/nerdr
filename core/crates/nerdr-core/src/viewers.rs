use crate::hub::ConnId;
use nerdr_core_protocol::input::{InputEvent, KeyAction, MouseAction};
use nerdr_core_protocol::terminal::Role;

pub type Size = (u16, u16);

pub struct NotControl;

/// What a call changed for the terminal.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The size the terminal should have now. Absent when nothing asks for a new one,
    /// so a terminal without viewers keeps the size it has.
    pub size: Option<Size>,
    pub leader_changed: bool,
}

struct Viewer {
    conn: ConnId,
    role: Role,
    /// The size of the viewer's pane. Kept while it does not lead, for when it does.
    size: Option<Size>,
    /// 0 until the viewer typed or got focus, so a newcomer does not take the lead.
    active: u64,
}

/// Who watches one terminal, and which of them decides its size.
#[derive(Default)]
pub struct Viewers {
    viewers: Vec<Viewer>,
    clock: u64,
}

impl Viewers {
    pub fn is_empty(&self) -> bool {
        self.viewers.is_empty()
    }

    pub fn role(&self, conn: ConnId) -> Option<Role> {
        self.viewers.iter().find(|v| v.conn == conn).map(|v| v.role)
    }

    /// The control viewer that was active last; among those never active, the one that came first.
    pub fn leader(&self) -> Option<ConnId> {
        let mut best: Option<&Viewer> = None;
        for v in self.viewers.iter().filter(|v| v.role == Role::Control) {
            if best.is_none_or(|b| v.active > b.active) {
                best = Some(v);
            }
        }
        best.map(|v| v.conn)
    }

    pub fn attach(&mut self, conn: ConnId, role: Role) -> Change {
        self.change(|vs| match vs.viewers.iter_mut().find(|v| v.conn == conn) {
            Some(v) => {
                if v.role != role {
                    v.active = 0;
                }
                v.role = role;
            }
            None => vs.viewers.push(Viewer {
                conn,
                role,
                size: None,
                active: 0,
            }),
        })
    }

    pub fn detach(&mut self, conn: ConnId) -> Change {
        self.change(|vs| vs.viewers.retain(|v| v.conn != conn))
    }

    pub fn resize(&mut self, conn: ConnId, size: Size) -> Result<Change, NotControl> {
        if self.role(conn) != Some(Role::Control) {
            return Err(NotControl);
        }
        Ok(self.change(|vs| {
            if let Some(v) = vs.viewers.iter_mut().find(|v| v.conn == conn) {
                v.size = Some(size);
            }
        }))
    }

    /// Input from a connection that is not a control viewer changes nothing.
    pub fn activity(&mut self, conn: ConnId) -> Change {
        self.change(|vs| {
            vs.clock += 1;
            let clock = vs.clock;
            if let Some(v) = vs
                .viewers
                .iter_mut()
                .find(|v| v.conn == conn && v.role == Role::Control)
            {
                v.active = clock;
            }
        })
    }

    fn leader_size(&self) -> (Option<ConnId>, Option<Size>) {
        let leader = self.leader();
        let size = leader.and_then(|l| self.viewers.iter().find(|v| v.conn == l)?.size);
        (leader, size)
    }

    fn change(&mut self, apply: impl FnOnce(&mut Viewers)) -> Change {
        let (before, before_size) = self.leader_size();
        apply(self);
        let (after, after_size) = self.leader_size();
        let leader_changed = before != after;
        let size = after_size.filter(|_| leader_changed || before_size != after_size);
        Change {
            size,
            leader_changed,
        }
    }
}

/// Moving the pointer or losing focus must not take the lead from the viewer being typed in.
pub fn takes_the_lead(event: &InputEvent) -> bool {
    match event {
        InputEvent::Key(k) => k.action != KeyAction::Release,
        InputEvent::Text { .. } | InputEvent::Paste { .. } => true,
        InputEvent::Mouse(m) => m.action == MouseAction::Press,
        InputEvent::Focus { focused } => *focused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::input::{Key, KeyEvent, MouseButton, MouseEvent};

    const A: ConnId = 1;
    const B: ConnId = 2;

    fn size(change: Result<Change, NotControl>) -> Option<Size> {
        change.ok().unwrap().size
    }

    #[test]
    fn observe_never_changes_the_size() {
        let mut v = Viewers::default();
        v.attach(A, Role::Observe);
        assert!(v.resize(A, (100, 30)).is_err());
        assert_eq!(v.activity(A), Change::default());
        assert_eq!(v.leader(), None);
    }

    #[test]
    fn a_connection_that_is_not_attached_cannot_resize() {
        assert!(Viewers::default().resize(A, (100, 30)).is_err());
    }

    #[test]
    fn the_first_control_viewer_leads_and_its_resize_applies() {
        let mut v = Viewers::default();
        assert_eq!(v.attach(A, Role::Control).size, None);
        assert_eq!(v.leader(), Some(A));
        assert_eq!(size(v.resize(A, (100, 30))), Some((100, 30)));
    }

    #[test]
    fn a_newcomer_does_not_take_the_lead() {
        let mut v = Viewers::default();
        v.attach(A, Role::Control);
        let change = v.attach(B, Role::Control);
        assert!(!change.leader_changed);
        assert_eq!(v.leader(), Some(A));
    }

    #[test]
    fn typing_moves_the_lead_and_its_size() {
        let mut v = Viewers::default();
        v.attach(A, Role::Control);
        v.attach(B, Role::Control);
        v.resize(A, (100, 30)).ok();
        assert_eq!(size(v.resize(B, (60, 20))), None);
        let change = v.activity(B);
        assert!(change.leader_changed);
        assert_eq!(change.size, Some((60, 20)));
        assert_eq!(v.activity(B), Change::default());
    }

    #[test]
    fn a_resize_from_a_viewer_that_does_not_lead_is_kept_for_later() {
        let mut v = Viewers::default();
        v.attach(A, Role::Control);
        v.attach(B, Role::Control);
        v.resize(A, (100, 30)).ok();
        v.resize(B, (60, 20)).ok();
        assert_eq!(v.leader(), Some(A));
        assert_eq!(v.activity(B).size, Some((60, 20)));
        assert_eq!(v.activity(A).size, Some((100, 30)));
    }

    #[test]
    fn when_the_leader_leaves_the_next_most_recent_leads() {
        let mut v = Viewers::default();
        v.attach(A, Role::Control);
        v.attach(B, Role::Control);
        v.resize(A, (100, 30)).ok();
        v.resize(B, (60, 20)).ok();
        v.activity(B);
        v.activity(A);
        assert_eq!(v.detach(A).size, Some((60, 20)));
        assert_eq!(v.leader(), Some(B));
    }

    #[test]
    fn without_viewers_the_size_stays() {
        let mut v = Viewers::default();
        v.attach(A, Role::Control);
        v.resize(A, (100, 30)).ok();
        let change = v.detach(A);
        assert_eq!(change.size, None);
        assert!(change.leader_changed);
        assert!(v.is_empty());
    }

    #[test]
    fn observing_does_not_move_the_lead() {
        let mut v = Viewers::default();
        v.attach(A, Role::Control);
        v.attach(B, Role::Observe);
        v.activity(B);
        assert_eq!(v.leader(), Some(A));
    }

    #[test]
    fn changing_role_to_observe_gives_up_the_lead() {
        let mut v = Viewers::default();
        v.attach(A, Role::Control);
        v.attach(B, Role::Control);
        v.resize(B, (60, 20)).ok();
        assert_eq!(v.attach(A, Role::Observe).size, Some((60, 20)));
        assert_eq!(v.leader(), Some(B));
        assert!(v.resize(A, (1, 1)).is_err());
    }

    #[test]
    fn typing_focus_and_clicks_take_the_lead_but_motion_and_lost_focus_do_not() {
        let key = |action| {
            InputEvent::Key(KeyEvent {
                key: Key::Enter,
                mods: vec![],
                action,
                text: None,
                unshifted: None,
            })
        };
        let mouse = |action| {
            InputEvent::Mouse(MouseEvent {
                action,
                button: Some(MouseButton::Left),
                col: 0,
                row: 0,
                mods: vec![],
            })
        };
        assert!(takes_the_lead(&key(KeyAction::Press)));
        assert!(takes_the_lead(&key(KeyAction::Repeat)));
        assert!(!takes_the_lead(&key(KeyAction::Release)));
        assert!(takes_the_lead(&InputEvent::Text { text: "a".into() }));
        assert!(takes_the_lead(&mouse(MouseAction::Press)));
        assert!(!takes_the_lead(&mouse(MouseAction::Motion)));
        assert!(!takes_the_lead(&mouse(MouseAction::Release)));
        assert!(takes_the_lead(&InputEvent::Focus { focused: true }));
        assert!(!takes_the_lead(&InputEvent::Focus { focused: false }));
    }
}
