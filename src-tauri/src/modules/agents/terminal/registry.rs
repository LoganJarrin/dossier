//! Which terminals exist, whose thread they belong to and whether their
//! shell still runs. Pure bookkeeping over an opaque handle so the
//! lifecycle rules (the app-wide cap, closing, archiving, quitting) are
//! testable without a PTY.

use std::collections::BTreeMap;

/// At most this many live shells app-wide (8 GB machine).
pub const MAX_LIVE: usize = 4;

pub struct Entry<H> {
    pub thread_id: String,
    pub live: bool,
    pub handle: H,
}

pub struct Registry<H> {
    next: u32,
    terms: BTreeMap<u32, Entry<H>>,
}

impl<H> Default for Registry<H> {
    fn default() -> Self {
        Registry { next: 1, terms: BTreeMap::new() }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct AtCap;

impl<H> Registry<H> {
    pub fn live_count(&self) -> usize {
        self.terms.values().filter(|e| e.live).count()
    }

    pub fn has_room(&self) -> bool {
        self.live_count() < MAX_LIVE
    }

    /// Add a freshly spawned shell. At the cap the handle comes back so the
    /// caller can kill what it spawned.
    pub fn insert(&mut self, thread_id: &str, handle: H) -> Result<u32, (AtCap, H)> {
        if !self.has_room() {
            return Err((AtCap, handle));
        }
        let id = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        self.terms.insert(id, Entry { thread_id: thread_id.to_string(), live: true, handle });
        Ok(id)
    }

    pub fn get(&self, id: u32) -> Option<&Entry<H>> {
        self.terms.get(&id)
    }

    /// The shell exited on its own; the tab stays (its output is still on
    /// screen) but no longer counts toward the cap. True when it was live.
    pub fn mark_exited(&mut self, id: u32) -> bool {
        match self.terms.get_mut(&id) {
            Some(e) if e.live => {
                e.live = false;
                true
            }
            _ => false,
        }
    }

    /// The tab closed.
    pub fn remove(&mut self, id: u32) -> Option<Entry<H>> {
        self.terms.remove(&id)
    }

    /// The thread was archived: every terminal it has, with its id.
    pub fn remove_thread(&mut self, thread_id: &str) -> Vec<(u32, Entry<H>)> {
        let ids: Vec<u32> = self.terms.iter().filter(|(_, e)| e.thread_id == thread_id).map(|(id, _)| *id).collect();
        ids.into_iter().filter_map(|id| self.terms.remove(&id).map(|e| (id, e))).collect()
    }

    /// The app is quitting.
    pub fn drain(&mut self) -> Vec<(u32, Entry<H>)> {
        std::mem::take(&mut self.terms).into_iter().collect()
    }

    /// A thread's terminals, oldest first, with whether each still runs.
    pub fn for_thread(&self, thread_id: &str) -> Vec<(u32, bool)> {
        self.terms.iter().filter(|(_, e)| e.thread_id == thread_id).map(|(id, e)| (*id, e.live)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_live_shells_app_wide() {
        let mut r: Registry<&str> = Registry::default();
        let a = r.insert("t1", "a").unwrap();
        r.insert("t1", "b").unwrap();
        r.insert("t2", "c").unwrap();
        r.insert("t3", "d").unwrap();
        assert_eq!(r.live_count(), 4);
        let (cap, back) = r.insert("t4", "e").unwrap_err();
        assert_eq!(cap, AtCap);
        assert_eq!(back, "e", "the refused handle comes back to be killed");
        assert!(r.remove(a).is_some());
        assert!(r.insert("t4", "e").is_ok(), "closing a tab frees a slot");
    }

    #[test]
    fn exited_shells_free_their_slot_but_keep_their_tab() {
        let mut r: Registry<()> = Registry::default();
        let ids: Vec<u32> = (0..4).map(|_| r.insert("t1", ()).unwrap()).collect();
        assert!(!r.has_room());
        assert!(r.mark_exited(ids[0]));
        assert!(!r.mark_exited(ids[0]), "exiting twice is a no-op");
        assert!(r.has_room());
        assert_eq!(r.for_thread("t1")[0], (ids[0], false));
        assert!(r.get(ids[0]).is_some());
        assert!(!r.mark_exited(999));
    }

    #[test]
    fn archiving_removes_only_that_threads_terminals() {
        let mut r: Registry<u8> = Registry::default();
        let a = r.insert("t1", 1).unwrap();
        let b = r.insert("t2", 2).unwrap();
        let c = r.insert("t1", 3).unwrap();
        let gone: Vec<u32> = r.remove_thread("t1").into_iter().map(|(id, _)| id).collect();
        assert_eq!(gone, vec![a, c]);
        assert_eq!(r.for_thread("t2"), vec![(b, true)]);
        assert!(r.for_thread("t1").is_empty());
        assert!(r.remove_thread("t1").is_empty());
    }

    #[test]
    fn quitting_drains_everything_and_ids_are_never_reused() {
        let mut r: Registry<u8> = Registry::default();
        let a = r.insert("t1", 1).unwrap();
        r.insert("t2", 2).unwrap();
        assert_eq!(r.drain().len(), 2);
        assert_eq!(r.live_count(), 0);
        let b = r.insert("t1", 3).unwrap();
        assert!(b > a);
    }
}
