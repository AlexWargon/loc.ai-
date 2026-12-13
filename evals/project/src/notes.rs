use crate::text::slugify;

/// One note.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub title: String,
    pub slug: String,
    pub done: bool,
    pub tags: Vec<String>,
}

/// Notes in the order they were added.
#[derive(Default, Debug)]
pub struct NoteList {
    notes: Vec<Note>,
    next_id: u32,
}

impl NoteList {
    pub fn new() -> Self {
        Self { notes: Vec::new(), next_id: 1 }
    }

    /// Adds a note and returns its id.
    pub fn add(&mut self, title: &str, tags: &[&str]) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.notes.push(Note {
            id,
            title: title.to_string(),
            slug: slugify(title),
            done: false,
            tags: tags.iter().map(|t| t.to_string()).collect(),
        });
        id
    }

    /// Marks a note done; false when there is no such note.
    pub fn complete(&mut self, id: u32) -> bool {
        match self.notes.iter_mut().find(|n| n.id == id) {
            Some(note) => {
                note.done = true;
                true
            }
            None => false,
        }
    }

    /// Notes whose title contains the text, ignoring case.
    pub fn find(&self, text: &str) -> Vec<&Note> {
        let text = text.to_lowercase();
        self.notes.iter().filter(|n| n.title.to_lowercase().contains(&text)).collect()
    }

    /// Notes with the tag.
    pub fn tagged(&self, tag: &str) -> Vec<&Note> {
        self.notes.iter().filter(|n| n.tags.iter().any(|t| t == tag)).collect()
    }

    pub fn list(&self) -> &[Note] {
        &self.notes
    }

    pub fn len(&self) -> usize {
        self.notes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_and_complete() {
        let mut list = NoteList::new();
        let id = list.add("Buy milk", &["home"]);
        assert_eq!(list.len(), 1);
        assert!(list.complete(id));
        assert!(list.list()[0].done);
        assert!(!list.complete(99));
    }

    #[test]
    fn find_ignores_case() {
        let mut list = NoteList::new();
        list.add("Call Anna", &[]);
        list.add("Write report", &["work"]);
        assert_eq!(list.find("anna").len(), 1);
        assert_eq!(list.tagged("work")[0].title, "Write report");
    }
}
