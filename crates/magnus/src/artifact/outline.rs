//! What reading an artifact gives by default: its shape, not its words, so
//! a long document costs a few lines until a part of it is wanted.

/// A heading and the text under it, up to the next heading of its level or above.
#[derive(Debug, PartialEq)]
pub struct Section<'a> {
    pub title: &'a str,
    pub level: usize,
    pub body: &'a str,
}

/// Each heading outside a code or `magnus-ui` block, with its byte offset.
fn headings(text: &str) -> Vec<(usize, usize, &str)> {
    let mut out = vec![];
    let (mut at, mut fenced) = (0, false);
    for line in text.split_inclusive('\n') {
        let t = line.trim_end();
        if t.starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            let level = t.chars().take_while(|c| *c == '#').count();
            if (1..=6).contains(&level) && t[level..].starts_with(' ') {
                out.push((at, level, t[level..].trim()));
            }
        }
        at += line.len();
    }
    out
}

/// Every section, in order.
pub fn sections(text: &str) -> Vec<Section<'_>> {
    let hs = headings(text);
    hs.iter()
        .enumerate()
        .map(|(i, &(start, level, title))| {
            let end = hs[i + 1..].iter().find(|(_, l, _)| *l <= level).map_or(text.len(), |(s, _, _)| *s);
            Section { title, level, body: &text[start..end] }
        })
        .collect()
}

/// The section whose heading is `name`, case aside.
pub fn section<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    sections(text).into_iter().find(|s| s.title.eq_ignore_ascii_case(name.trim().trim_start_matches('#').trim())).map(|s| s.body)
}

/// One line per heading, indented by level, with how long it is, and each
/// named block; short enough to read whole every time.
pub fn outline(text: &str) -> String {
    let mut lines: Vec<String> = sections(text).iter().map(|s| format!("{}{} ({} chars)", "  ".repeat(s.level - 1), s.title, s.body.len())).collect();
    for f in crate::ui::docs::fences(text) {
        if let Some(id) = f.id {
            lines.push(format!("block {id} ({} chars)", f.body.len()));
        }
    }
    if lines.is_empty() {
        lines.push("(no headings)".into());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# Plan\nIntro.\n## Costs\nA lot.\n```magnus-ui id=k\nstat label=a value=1\n# not a heading\n```\n## Dates\nMarch.\n# Appendix\nMore.\n";

    #[test]
    fn a_section_runs_to_the_next_heading_of_its_level() {
        assert_eq!(section(DOC, "costs").unwrap(), "## Costs\nA lot.\n```magnus-ui id=k\nstat label=a value=1\n# not a heading\n```\n");
        assert_eq!(section(DOC, "## Plan").unwrap().lines().count(), 10, "a level-1 section holds its level-2 ones");
        assert_eq!(section(DOC, "Appendix").unwrap(), "# Appendix\nMore.\n");
        assert!(section(DOC, "not a heading").is_none(), "a heading inside a block is the block's");
    }

    #[test]
    fn the_outline_names_headings_and_blocks_only() {
        let o = outline(DOC);
        assert_eq!(o.lines().count(), 5, "{o}");
        assert!(o.contains("  Costs (") && o.contains("block k ("), "{o}");
        assert!(!o.contains("A lot"), "the outline has no body text: {o}");
    }
}
