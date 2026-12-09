//! Tab bookkeeping that doesn't touch the screen: most-recently-used order and
//! switcher filtering. Tested with `cargo test`.

/// Every tab gets a number that never changes, even when tabs before it close
/// (unlike its position in the list).
pub type TabId = u64;

/// Most-recently-used order: front = the tab you're on, next = the one before it, …
#[derive(Default)]
pub struct Mru {
    order: Vec<TabId>,
}

impl Mru {
    /// `id` was just looked at: move it to the front.
    pub fn touch(&mut self, id: TabId) {
        self.order.retain(|&t| t != id);
        self.order.insert(0, id);
    }

    pub fn remove(&mut self, id: TabId) {
        self.order.retain(|&t| t != id);
    }

    /// The tab `steps` back in time, wrapping around: 0 = current, 1 = previous, …
    /// Negative steps wrap from the oldest end.
    pub fn back(&self, steps: isize) -> Option<TabId> {
        let len = self.order.len() as isize;
        (len > 0).then(|| self.order[steps.rem_euclid(len) as usize])
    }
}

/// Positions of the tabs whose title or URL contains every word of `query`,
/// ignoring case. An empty query keeps every tab.
pub fn filter(tabs: &[(String, String)], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    tabs.iter()
        .enumerate()
        .filter(|(_, (title, url))| {
            let text = format!("{title} {url}").to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mru(ids: &[TabId]) -> Mru {
        let mut m = Mru::default();
        for &id in ids {
            m.touch(id);
        }
        m
    }

    #[test]
    fn touch_moves_to_front() {
        let mut m = mru(&[1, 2, 3]); // visited 1, then 2, then 3
        assert_eq!(m.back(0), Some(3));
        assert_eq!(m.back(1), Some(2));
        m.touch(1);
        assert_eq!((m.back(0), m.back(1), m.back(2)), (Some(1), Some(3), Some(2)));
    }

    #[test]
    fn steps_wrap_both_ways() {
        let m = mru(&[1, 2, 3]);
        assert_eq!(m.back(3), Some(3));
        assert_eq!(m.back(-1), Some(1)); // Ctrl+Shift+Tab from the start goes to the oldest
    }

    #[test]
    fn ctrl_tab_twice_toggles_between_two_tabs() {
        let mut m = mru(&[1, 2]);
        let prev = m.back(1).unwrap();
        m.touch(prev);
        assert_eq!(m.back(0), Some(1));
        let prev = m.back(1).unwrap();
        m.touch(prev);
        assert_eq!(m.back(0), Some(2));
    }

    #[test]
    fn remove_and_empty() {
        let mut m = mru(&[1, 2]);
        m.remove(2);
        assert_eq!(m.back(0), Some(1));
        m.remove(1);
        assert_eq!(m.back(0), None);
    }

    #[test]
    fn filter_matches_all_words_in_title_or_url() {
        let tabs = vec![
            ("Rust Book".to_string(), "https://doc.rust-lang.org/book".to_string()),
            ("GitHub".to_string(), "https://github.com/rust-lang".to_string()),
            ("YouTube".to_string(), "https://youtube.com".to_string()),
        ];
        assert_eq!(filter(&tabs, ""), vec![0, 1, 2]);
        assert_eq!(filter(&tabs, "RUST"), vec![0, 1]);
        assert_eq!(filter(&tabs, "rust git"), vec![1]);
        assert_eq!(filter(&tabs, "nothing"), Vec::<usize>::new());
    }
}
