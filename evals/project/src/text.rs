/// Lower-case words joined with dashes: "Buy Milk!" -> "buy-milk".
pub fn slugify(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Number of words separated by spaces.
pub fn word_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    text.split(' ').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_of_a_title() {
        assert_eq!(slugify("Buy Milk!"), "buy-milk");
    }

    #[test]
    fn counts_words() {
        assert_eq!(word_count("one two three"), 3);
    }
}
