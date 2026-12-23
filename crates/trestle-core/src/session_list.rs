use crate::SessionId;

#[derive(Debug)]
pub struct Entry<T> {
    id: SessionId,
    name: String,
    value: T,
}

impl<T> Entry<T> {
    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn value(&self) -> &T {
        &self.value
    }
}

#[derive(Debug)]
pub struct SessionList<T> {
    entries: Vec<Entry<T>>,
    selected: Option<usize>,
    counter: u64,
}

pub(crate) fn selected_after_removal(selected: usize, removed: usize, remaining: usize) -> usize {
    if selected > removed {
        selected - 1
    } else {
        selected.min(remaining - 1)
    }
}

impl<T> SessionList<T> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            selected: None,
            counter: 1,
        }
    }

    pub fn next_id(&self) -> SessionId {
        SessionId::new(self.counter)
    }

    pub fn add_in_background(&mut self, name: String, value: T) -> SessionId {
        let id = self.next_id();
        self.counter += 1;
        self.entries.push(Entry { id, name, value });
        if self.selected.is_none() {
            self.selected = Some(self.entries.len() - 1);
        }
        id
    }

    pub fn add(&mut self, name: String, value: T) -> SessionId {
        let id = self.add_in_background(name, value);
        self.selected = Some(self.entries.len() - 1);
        id
    }

    pub fn entries(&self) -> &[Entry<T>] {
        &self.entries
    }

    pub fn selected(&self) -> Option<&Entry<T>> {
        self.selected.map(|index| &self.entries[index])
    }

    pub fn selected_value_mut(&mut self) -> Option<&mut T> {
        let index = self.selected?;
        Some(&mut self.entries[index].value)
    }

    pub fn select(&mut self, index: usize) -> bool {
        if index < self.entries.len() {
            self.selected = Some(index);
            true
        } else {
            false
        }
    }

    pub fn get(&self, id: SessionId) -> Option<&T> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| &entry.value)
    }

    pub fn get_mut(&mut self, id: SessionId) -> Option<&mut T> {
        self.entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .map(|entry| &mut entry.value)
    }

    pub fn close(&mut self, id: SessionId) -> Option<T> {
        let index = self.entries.iter().position(|entry| entry.id == id)?;
        let removed = self.entries.remove(index);
        let remaining = self.entries.len();
        self.selected = self
            .selected
            .filter(|_| remaining > 0)
            .map(|selected| selected_after_removal(selected, index, remaining));
        Some(removed.value)
    }
}

impl<T> Default for SessionList<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> SessionList<&'static str> {
        let mut list = SessionList::new();
        list.add("zsh".to_owned(), "first");
        list.add("npm".to_owned(), "second");
        list.add("vim".to_owned(), "third");
        list
    }

    #[test]
    fn adding_three_sessions_keeps_three_entries_in_order() {
        let list = three();
        let names: Vec<&str> = list.entries().iter().map(|entry| entry.name()).collect();
        assert_eq!(names, ["zsh", "npm", "vim"]);
    }

    #[test]
    fn adding_a_session_selects_it() {
        let list = three();
        assert_eq!(list.selected().map(|entry| entry.name()), Some("vim"));
    }

    #[test]
    fn adding_in_the_background_keeps_the_selection() {
        let mut list = three();
        list.select(0);
        list.add_in_background("htop".to_owned(), "fourth");
        assert_eq!(list.entries().len(), 4);
        assert_eq!(list.selected().map(|entry| entry.name()), Some("zsh"));
    }

    #[test]
    fn adding_in_the_background_to_an_empty_list_selects_it() {
        let mut list = SessionList::new();
        let id = list.add_in_background("zsh".to_owned(), "only");
        assert_eq!(list.selected().map(|entry| entry.id()), Some(id));
    }

    #[test]
    fn the_next_id_is_the_id_the_next_session_gets() {
        let mut list = SessionList::new();
        let reserved = list.next_id();
        assert_eq!(list.next_id(), reserved);
        let added = list.add_in_background("zsh".to_owned(), 1);
        assert_eq!(added, reserved);
        assert_eq!(list.next_id(), SessionId::new(2));
    }

    #[test]
    fn ids_are_not_reused_after_a_session_is_closed() {
        let mut list = SessionList::new();
        let first = list.add("zsh".to_owned(), 1);
        list.close(first);
        let second = list.add("npm".to_owned(), 2);
        assert_ne!(first, second);
        assert_eq!(second, list.entries()[0].id());
    }

    #[test]
    fn selecting_an_index_selects_that_session() {
        let mut list = three();
        assert!(list.select(1));
        assert_eq!(list.selected().map(|entry| *entry.value()), Some("second"));
    }

    #[test]
    fn selected_value_mut_changes_the_selected_session() {
        let mut list = SessionList::new();
        list.add("zsh".to_owned(), 1);
        list.add("npm".to_owned(), 2);
        *list.selected_value_mut().expect("selection") += 10;
        assert_eq!(list.selected().map(|entry| *entry.value()), Some(12));
        assert_eq!(list.entries()[0].value(), &1);
    }

    #[test]
    fn selecting_an_out_of_range_index_changes_nothing() {
        let mut list = three();
        assert!(!list.select(9));
        assert_eq!(list.selected().map(|entry| entry.name()), Some("vim"));
    }

    #[test]
    fn closing_the_selected_session_selects_the_next_one() {
        let mut list = three();
        list.select(1);
        let id = list.entries()[1].id();
        assert_eq!(list.close(id), Some("second"));
        assert_eq!(list.selected().map(|entry| entry.name()), Some("vim"));
    }

    #[test]
    fn closing_the_last_session_selects_the_previous_one() {
        let mut list = three();
        let id = list.entries()[2].id();
        assert_eq!(list.close(id), Some("third"));
        assert_eq!(list.selected().map(|entry| entry.name()), Some("npm"));
    }

    #[test]
    fn closing_a_session_before_the_selected_one_keeps_the_selection() {
        let mut list = three();
        let id = list.entries()[0].id();
        assert_eq!(list.close(id), Some("first"));
        assert_eq!(list.selected().map(|entry| entry.name()), Some("vim"));
    }

    #[test]
    fn closing_the_only_session_leaves_nothing_selected() {
        let mut list = SessionList::new();
        list.add("zsh".to_owned(), "only");
        let id = list.entries()[0].id();
        assert_eq!(list.close(id), Some("only"));
        assert!(list.entries().is_empty());
        assert!(list.selected().is_none());
    }

    #[test]
    fn closing_an_unknown_session_returns_none() {
        let mut list = three();
        assert_eq!(list.close(SessionId::new(999)), None);
        assert_eq!(list.entries().len(), 3);
    }

    #[test]
    fn get_returns_the_value_with_that_id() {
        let mut list = SessionList::new();
        let first = list.add("first".to_owned(), 1);
        let second = list.add("second".to_owned(), 2);
        assert_eq!(list.get(first), Some(&1));
        assert_eq!(list.get(second), Some(&2));
    }

    #[test]
    fn get_mut_changes_the_value_with_that_id() {
        let mut list = SessionList::new();
        let id = list.add("only".to_owned(), 1);
        if let Some(value) = list.get_mut(id) {
            *value = 5;
        }
        assert_eq!(list.get(id), Some(&5));
    }

    #[test]
    fn get_of_a_closed_id_is_none() {
        let mut list = SessionList::new();
        let id = list.add("only".to_owned(), 1);
        list.close(id);
        assert_eq!(list.get(id), None);
        assert!(list.get_mut(id).is_none());
    }
}
