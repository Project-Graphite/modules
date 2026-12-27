const PAIRS: [&str; 5] = ["**", "__", "~~", "*", "_"];

pub fn plain(text: &str) -> String {
    let mut fence = None;
    let mut lines = Vec::new();
    for line in text.lines() {
        let bare = line.trim();
        let mark = ["```", "~~~"]
            .into_iter()
            .find(|mark| bare.starts_with(mark));
        match (fence, mark) {
            (Some(open), Some(mark)) if open == mark => fence = None,
            (Some(_), _) => lines.push(line.to_owned()),
            (None, Some(mark)) => fence = Some(mark),
            (None, None) if divides(bare) => {}
            (None, None) => lines.push(inline(&unmarked(bare))),
        }
    }
    lines.join("\n")
}

fn divides(line: &str) -> bool {
    line.len() >= 3
        && line.contains(['-', '*', '_'])
        && line
            .chars()
            .all(|letter| matches!(letter, '-' | '*' | '_' | '|' | ':' | ' '))
        && line.matches(['-', '*', '_']).count() >= 3
}

fn unmarked(line: &str) -> String {
    let mut line = line;
    while let Some(quoted) = line.strip_prefix('>') {
        line = quoted.trim_start();
    }
    let title = line.trim_start_matches('#');
    if (1..=6).contains(&(line.len() - title.len())) && title.starts_with(' ') {
        line = title.trim();
    }
    let digits = line.trim_start_matches(|letter: char| letter.is_ascii_digit());
    let point = if digits.len() < line.len() {
        digits.strip_prefix(['.', ')'])
    } else {
        line.strip_prefix(['-', '*', '+', '•'])
    };
    if let Some(said) = point.and_then(|rest| rest.strip_prefix(' ')) {
        line = said.trim_start();
        line = ["[ ] ", "[x] ", "[X] "]
            .into_iter()
            .find_map(|task| line.strip_prefix(task))
            .unwrap_or(line);
    }
    match line.strip_prefix('|') {
        Some(cells) => cells
            .strip_suffix('|')
            .unwrap_or(cells)
            .split('|')
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("  "),
        None => line.to_owned(),
    }
}

fn inline(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        if let Some((inner, after)) = marked(rest, plain.chars().next_back()) {
            plain.push_str(&inner);
            rest = after;
        } else {
            plain.push(letter);
            rest = &rest[letter.len_utf8()..];
        }
    }
    plain
}

fn marked(text: &str, before: Option<char>) -> Option<(String, &str)> {
    if let Some(escaped) = text.strip_prefix('\\') {
        let letter = escaped
            .chars()
            .next()
            .filter(|letter| letter.is_ascii_punctuation())?;
        return Some((letter.to_string(), &escaped[1..]));
    }
    let after_ticks = text.trim_start_matches('`');
    if after_ticks.len() < text.len() {
        let ticks = &text[..text.len() - after_ticks.len()];
        let end = after_ticks.find(ticks)?;
        let code = &after_ticks[..end];
        let inner = code
            .strip_prefix(' ')
            .and_then(|code| code.strip_suffix(' '))
            .filter(|inner| !inner.trim().is_empty());
        return Some((
            inner.unwrap_or(code).to_owned(),
            &after_ticks[end + ticks.len()..],
        ));
    }
    if let Some(label) = text.strip_prefix("![").or_else(|| text.strip_prefix('[')) {
        let (label, rest) = label.split_once("](")?;
        let (_, after) = rest.split_once(')')?;
        return Some((inline(label), after));
    }
    if let Some(address) = text.strip_prefix('<').filter(|at| at.starts_with("http")) {
        let (address, after) = address.split_once('>')?;
        return Some((address.to_owned(), after));
    }
    let pair = PAIRS.into_iter().find(|pair| text.starts_with(pair))?;
    let is_word = |letter: char| letter.is_alphanumeric() || letter == '_';
    let bound = pair.starts_with('_');
    if bound && before.is_some_and(is_word) {
        return None;
    }
    let inner = &text[pair.len()..];
    if inner.starts_with(|letter: char| letter.is_whitespace() || pair.starts_with(letter)) {
        return None;
    }
    inner.match_indices(pair).find_map(|(end, _)| {
        let after = &inner[end + pair.len()..];
        let closes = end > 0
            && !inner[..end].ends_with(char::is_whitespace)
            && !after.starts_with(&pair[..1])
            && !(bound && after.starts_with(is_word));
        closes.then(|| (inline(&inner[..end]), after))
    })
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn formatting_is_taken_off_and_words_stay() {
        assert_eq!(
            plain("**Cause:** `Icon.Send` was *renamed*, see [the page](https://a.b/c)."),
            "Cause: Icon.Send was renamed, see the page."
        );
        assert_eq!(
            plain("# Plan\n\n- [x] Read `a_b_c`\n2. Run snake_case_name\n> quoted"),
            "Plan\n\nRead a_b_c\nRun snake_case_name\nquoted"
        );
        assert_eq!(
            plain("```rust\nlet a = **b;\n```\n| a | b |\n|---|---|\n| 1 | 2 |"),
            "let a = **b;\na  b\n1  2"
        );
    }

    #[test]
    fn marks_without_a_partner_stay() {
        assert_eq!(plain("2 * 3 * 4 and *open"), "2 * 3 * 4 and *open");
        assert_eq!(plain(r"\*not bold\* a__b__c"), "*not bold* a__b__c");
        assert_eq!(plain("a `tick and <b>"), "a `tick and <b>");
        assert_eq!(plain("***"), "");
    }
}
