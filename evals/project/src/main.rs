use notes::{NoteList, Settings};

fn main() {
    let settings = Settings::default();
    let mut list = NoteList::new();
    let first = list.add("Buy milk", &[settings.default_tag.as_str()]);
    list.add("Write the report", &["work"]);
    list.complete(first);
    for note in list.list() {
        if note.done && !settings.show_done {
            continue;
        }
        println!("{} [{}] {}", note.id, if note.done { "x" } else { " " }, note.title);
    }
    println!("words in the first title: {}", notes::text::word_count(&list.list()[0].title));
}
