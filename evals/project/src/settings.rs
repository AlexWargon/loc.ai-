/// Settings of the note list.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Show finished notes in lists.
    pub show_done: bool,
    /// Tag given to notes added without one.
    pub default_tag: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { show_done: true, default_tag: "inbox".to_string() }
    }
}
