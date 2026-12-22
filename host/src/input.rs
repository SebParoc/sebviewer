//! Input from the phones, applied by one thread, strictly in order. A press and its release must
//! never overtake each other, or the key stays down on the PC.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::backend::Backend;

const MAX_QUEUED: usize = 4096;
/// What a phone sent just before it left still counts, but a long text stops being typed.
const GRACE: Duration = Duration::from_secs(1);
const SHIFT: &str = "Shift_L";

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Move(f64, f64),
    Button(i64, bool),
    Scroll(i64, i64),
    Key(String, bool),
    Text(String),
    Clipboard(String),
    ReleaseAll,
}

impl Action {
    fn is_release(&self) -> bool {
        matches!(self, Action::Button(_, false) | Action::Key(_, false) | Action::ReleaseAll)
    }
}

/// The client an action came from.
#[derive(Default)]
pub struct Owner {
    left: OnceLock<Instant>,
}

impl Owner {
    pub fn leave(&self) {
        let _ = self.left.set(Instant::now());
    }

    fn expired(&self) -> bool {
        self.left.get().is_some_and(|t| t.elapsed() > GRACE)
    }
}

type Item = (Action, Option<Arc<Owner>>);

#[derive(Default)]
struct State {
    items: VecDeque<Item>,
    busy: bool,
    overflowed: bool,
}

#[derive(Default)]
pub struct InputQueue {
    state: Mutex<State>,
    changed: Condvar,
}

impl InputQueue {
    pub fn start(backend: Arc<dyn Backend>) -> Arc<InputQueue> {
        let queue = Arc::new(InputQueue::default());
        let q = queue.clone();
        std::thread::Builder::new()
            .name("input".into())
            .spawn(move || q.work(&*backend))
            .expect("could not start the input thread");
        queue
    }

    /// `owner` is the client it came from; `None` for the host's own releases, which always run.
    pub fn push(&self, action: Action, owner: Option<&Arc<Owner>>) {
        let mut s = self.state.lock().unwrap();
        // Behind on moves: only the newest one matters.
        if let (Action::Move(..), Some((last @ Action::Move(..), _))) = (&action, s.items.back_mut()) {
            *last = action;
            return;
        }
        if s.items.len() >= MAX_QUEUED && !action.is_release() {
            if !s.overflowed {
                s.overflowed = true;
                log::warn!("input arrives faster than the desktop takes it; dropping some");
            }
            return;
        }
        s.items.push_back((action, owner.cloned()));
        self.changed.notify_all();
    }

    /// Waits until everything queued has been applied.
    pub fn flush(&self, limit: Duration) {
        let s = self.state.lock().unwrap();
        let _ = self.changed.wait_timeout_while(s, limit, |s| s.busy || !s.items.is_empty());
    }

    fn work(&self, backend: &dyn Backend) {
        let mut shift = false;
        loop {
            let (action, owner) = {
                let mut s = self.state.lock().unwrap();
                s.busy = false;
                self.changed.notify_all();
                s = self.changed.wait_while(s, |s| s.items.is_empty()).unwrap();
                s.busy = true;
                if s.items.len() == 1 {
                    s.overflowed = false;
                }
                s.items.pop_front().unwrap()
            };
            let expired = || owner.as_ref().is_some_and(|o| o.expired());
            if expired() && !action.is_release() {
                continue;
            }
            match action {
                Action::Move(x, y) => backend.pointer_move(x, y),
                Action::Button(b, down) => backend.pointer_button(b, down),
                Action::Scroll(dx, dy) => backend.scroll(dx, dy),
                Action::Key(name, down) => {
                    if name == SHIFT {
                        shift = down;
                    }
                    backend.key(&name, down);
                }
                // From a keyboard on the phone, "A" comes as Shift held down and the text "A". The
                // desktop would apply Shift a second time and type "a".
                Action::Text(text) if shift => {
                    backend.key(SHIFT, false);
                    backend.type_text(&text, &expired);
                    backend.key(SHIFT, true);
                }
                Action::Text(text) => backend.type_text(&text, &expired),
                Action::Clipboard(text) => backend.set_clipboard(&text),
                Action::ReleaseAll => {
                    shift = false;
                    backend.release_all();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queued(q: &InputQueue) -> Vec<Action> {
        q.state.lock().unwrap().items.iter().map(|i| i.0.clone()).collect()
    }

    #[test]
    fn only_neighbouring_moves_are_merged() {
        let q = InputQueue::default();
        for a in [
            Action::Move(1.0, 1.0),
            Action::Move(2.0, 2.0),
            Action::Button(1, true),
            Action::Move(3.0, 3.0),
            Action::Button(1, false),
        ] {
            q.push(a, None);
        }
        assert_eq!(
            queued(&q),
            [Action::Move(2.0, 2.0), Action::Button(1, true), Action::Move(3.0, 3.0), Action::Button(1, false)]
        );
    }

    #[test]
    fn a_full_queue_still_takes_releases() {
        let q = InputQueue::default();
        for _ in 0..MAX_QUEUED + 10 {
            q.push(Action::Scroll(0, 1), None);
        }
        q.push(Action::Key("a".into(), true), None);
        q.push(Action::Key("Shift_L".into(), false), None);
        let items = queued(&q);
        assert_eq!(items.len(), MAX_QUEUED + 1);
        assert_eq!(items.last(), Some(&Action::Key("Shift_L".into(), false)));
    }
}
