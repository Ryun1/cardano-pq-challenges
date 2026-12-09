//! The one sanitiser for text the judge publishes that is derived from a
//! submitted program or from a cases file: refusal details, evaluation
//! messages, result renderings and CLI errors.

/// `s` with every character outside printable ASCII (0x20–0x7E) replaced by
/// `?`, cut to at most `max` characters; a cut string ends in "...".
pub fn published(s: &str, max: usize) -> String {
    let mut out = String::with_capacity(max.min(s.len()));
    for (count, c) in s.chars().enumerate() {
        if count == max {
            let keep = max.saturating_sub(3);
            out.truncate(keep);
            out.push_str(&"..."[..max.min(3)]);
            return out;
        }
        out.push(if (' '..='~').contains(&c) { c } else { '?' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_printable_ascii_survives_and_length_is_bounded() {
        assert_eq!(published("a\u{1b}[31m\n\tb", 200), "a?[31m??b");
        assert_eq!(published("é—…\u{202e}x", 200), "????x");
        assert_eq!(published(&"x".repeat(300), 200).len(), 200);
        assert!(published(&"x".repeat(300), 200).ends_with("..."));
        assert_eq!(
            published(&"é".repeat(300), 200),
            format!("{}...", "?".repeat(197))
        );
        assert_eq!(published("short", 200), "short");
        assert_eq!(published(&"x".repeat(200), 200), "x".repeat(200));
        assert_eq!(published("abcdef", 2), "..");
    }
}
