//! The plain markup Magnus writes a Word document's content in, and reads
//! one back as: Markdown's marks for headings, lists, quotes, code, tables,
//! rules and links, bold, italic, `~~strike~~` and `<u>underline</u>`, with
//! magnus-ui blocks for charts and data. It is only how Magnus writes; the
//! document is the Word file built from it
//! (decisions/2026-12-06-a-document-is-its-file.md).
use super::chart::Chart;
use super::word::{Block, Run, Word, MAX_LIST_LEVEL};
use serde_json::Value;

fn heading(line: &str) -> Option<(u8, String)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    let rest = &line[hashes..];
    ((1..=6).contains(&hashes) && rest.starts_with(' ')).then(|| (hashes as u8, rest.trim().trim_end_matches('#').trim().to_string()))
}

fn item(line: &str) -> Option<(bool, u8, String)> {
    let indent = line.chars().take_while(|c| *c == ' ').count() + line.chars().take_while(|c| *c == '\t').count() * 4;
    let t = line.trim_start();
    let level = u8::try_from(indent / 2).unwrap_or(MAX_LIST_LEVEL).min(MAX_LIST_LEVEL);
    for mark in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(mark) {
            return Some((false, level, rest.trim().to_string()));
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let rest = &t[digits..];
    (digits > 0 && (rest.starts_with(". ") || rest.starts_with(") "))).then(|| (true, level, rest[2..].trim().to_string()))
}

fn is_rule(line: &str) -> bool {
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && ["-", "*", "_"].iter().any(|c| t.chars().all(|x| x.to_string() == *c))
}

fn cells(line: &str) -> Vec<String> {
    let t = line.trim().trim_start_matches('|').trim_end_matches('|');
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn is_separator(line: &str) -> bool {
    cells(line).iter().all(|c| !c.is_empty() && c.chars().all(|x| matches!(x, '-' | ':' | ' ')))
}

/// The document written in `text`: Markdown's marks, and magnus-ui blocks
/// as what they show.
pub fn word_of(text: &str) -> Word {
    let mut out = vec![];
    let mut para: Vec<String> = vec![];
    let flush = |para: &mut Vec<String>, out: &mut Vec<Block>| {
        if !para.is_empty() {
            out.push(Block::para(runs(&para.join(" "))));
            para.clear();
        }
    };
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if let Some(info) = t.strip_prefix("```") {
            flush(&mut para, &mut out);
            let body: Vec<String> = lines.by_ref().take_while(|l| !l.trim_start().starts_with("```")).map(String::from).collect();
            if info.starts_with("magnus-ui") {
                ui_spec(&body.join("\n"), &mut out)
            } else {
                out.push(Block::Code { lines: body })
            }
        } else if t.is_empty() {
            flush(&mut para, &mut out);
        } else if let Some((n, h)) = heading(t) {
            flush(&mut para, &mut out);
            out.push(Block::heading(n, runs(&h)));
        } else if is_rule(t) {
            flush(&mut para, &mut out);
            out.push(Block::Rule);
        } else if t.starts_with('|') {
            flush(&mut para, &mut out);
            let mut rows = vec![cells(t)];
            while let Some(next) = lines.peek().map(|l| l.trim()).filter(|l| l.starts_with('|')) {
                if !is_separator(next) {
                    rows.push(cells(next));
                }
                lines.next();
            }
            out.push(Block::table(rows.iter().map(|r| r.iter().map(|c| runs(c)).collect()).collect()));
        } else if let Some(q) = t.strip_prefix('>') {
            flush(&mut para, &mut out);
            let q = q.trim();
            // A callout's marker (`> [!TIP]`) is how the app draws it, not words.
            if !(q.starts_with("[!") && q.ends_with(']')) && !q.is_empty() {
                out.push(Block::Quote { runs: runs(q) });
            }
        } else if let Some((ordered, level, text)) = item(line) {
            flush(&mut para, &mut out);
            out.push(Block::Item { ordered, level, runs: runs(&text) });
        } else {
            para.push(t.to_string());
        }
    }
    flush(&mut para, &mut out);
    Word { blocks: out, theme: None }
}

/// Markdown's inline marks: bold, italic, code, links and images (as their words).
pub(super) fn runs(text: &str) -> Vec<Run> {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut now, mut bold, mut italic, mut strike, mut underline) = (vec![], String::new(), false, false, false, false);
    let push = |out: &mut Vec<Run>, now: &mut String, r: Run| {
        if !now.is_empty() {
            out.push(Run { text: std::mem::take(now), ..r });
        }
    };
    let find = |from: usize, what: &[char]| (from..chars.len().saturating_sub(what.len() - 1)).find(|i| chars[*i..*i + what.len()] == *what);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let style = Run { bold, italic, strike, underline, ..Run::default() };
        if c == '\\' && i + 1 < chars.len() {
            now.push(chars[i + 1]);
            i += 2;
        } else if c == '`' {
            if let Some(end) = find(i + 1, &['`']) {
                push(&mut out, &mut now, style.clone());
                out.push(Run { text: chars[i + 1..end].iter().collect(), code: true, ..style });
                i = end + 1;
            } else {
                now.push(c);
                i += 1;
            }
        } else if c == '~' && chars.get(i + 1) == Some(&'~') {
            push(&mut out, &mut now, style);
            strike = !strike;
            i += 2;
        } else if c == '<' && (chars[i..].starts_with(&['<', 'u', '>']) || chars[i..].starts_with(&['<', '/', 'u', '>'])) {
            push(&mut out, &mut now, style);
            underline = chars[i + 1] == 'u';
            i += if underline { 3 } else { 4 };
        } else if (c == '*' || c == '_') && chars.get(i + 1) == Some(&c) {
            push(&mut out, &mut now, style);
            bold = !bold;
            i += 2;
        } else if (c == '*' || c == '_')
            && (c == '*' || if italic { !chars.get(i + 1).is_some_and(|n| n.is_alphanumeric()) } else { i == 0 || !chars[i - 1].is_alphanumeric() })
            && (italic || chars.get(i + 1).is_some_and(|n| !n.is_whitespace()))
        {
            push(&mut out, &mut now, style);
            italic = !italic;
            i += 1;
        } else if c == '[' || (c == '!' && chars.get(i + 1) == Some(&'[')) {
            let open = if c == '!' { i + 1 } else { i };
            let link = find(open + 1, &[']', '(']).and_then(|close| find(close + 2, &[')']).map(|end| (close, end)));
            match link {
                Some((close, end)) => {
                    push(&mut out, &mut now, style.clone());
                    let words: String = chars[open + 1..close].iter().collect();
                    let url: String = chars[close + 2..end].iter().collect();
                    let external = c != '!' && ["http://", "https://", "mailto:"].iter().any(|p| url.starts_with(p));
                    for mut r in runs(&words) {
                        r.bold |= bold;
                        r.italic |= italic;
                        r.strike |= strike;
                        r.underline |= underline;
                        r.link = external.then(|| url.clone());
                        out.push(r);
                    }
                    i = end + 1;
                }
                None => {
                    now.push(c);
                    i += 1;
                }
            }
        } else {
            now.push(c);
            i += 1;
        }
    }
    push(&mut out, &mut now, Run { bold, italic, strike, underline, ..Run::default() });
    out
}

/// A magnus-ui block as what it shows: a chart as a native chart, rows as a
/// table, a list's items as bullets, its words as paragraphs.
fn ui_spec(spec: &str, out: &mut Vec<Block>) {
    let names = crate::ui::catalog::names();
    match crate::ui::spec::compile(spec, &names) {
        Ok(components) => components.iter().for_each(|c| ui(c, out)),
        Err(_) => out.push(Block::Code { lines: spec.lines().map(String::from).collect() }),
    }
}

fn ui(c: &Value, out: &mut Vec<Block>) {
    if let Some(chart) = Chart::of(c) {
        out.push(Block::Chart { part: chart.xml() });
        return;
    }
    let Some(o) = c.as_object() else {
        if let Some(s) = c.as_str() {
            out.push(Block::para(runs(s)));
        }
        return;
    };
    let words = |v: &Value| v.as_str().map(String::from).or_else(|| v.as_number().map(ToString::to_string));
    if let Some(t) = o.get("title").and_then(words) {
        out.push(Block::para(vec![Run { text: t, bold: true, ..Run::default() }]));
    }
    if let (Some(label), Some(value)) = (o.get("label").and_then(words), o.get("value").and_then(words)) {
        out.push(Block::para(runs(&format!("{label}: **{value}**"))));
    }
    let rows: Option<Vec<Vec<String>>> = o.get("rows").and_then(Value::as_array).map(|rows| {
        let line = |r: &Value| r.as_array().map_or_else(|| words(r).into_iter().collect(), |cells| cells.iter().map(|x| words(x).unwrap_or_else(|| x.to_string())).collect());
        let head: Vec<String> = o.get("columns").and_then(Value::as_array).map(|h| h.iter().filter_map(words).collect()).unwrap_or_default();
        (!head.is_empty()).then_some(head).into_iter().chain(rows.iter().map(line)).collect()
    });
    if let Some(rows) = rows.filter(|r| !r.is_empty()) {
        out.push(Block::table(rows.iter().map(|r| r.iter().map(|c| runs(c)).collect()).collect()));
    }
    for (k, v) in o {
        match (k.as_str(), v) {
            ("title" | "label" | "value" | "rows" | "columns" | "type" | "id" | "view" | "file" | "placeholder" | "tone" | "variant" | "icon" | "color", _) => {}
            ("items", Value::Array(items)) if items.iter().all(Value::is_string) => {
                for i in items.iter().filter_map(Value::as_str) {
                    out.push(Block::Item { ordered: false, level: 0, runs: runs(i) });
                }
            }
            (_, Value::String(s)) => out.push(Block::para(runs(s))),
            (_, Value::Array(a)) => a.iter().for_each(|x| ui(x, out)),
            (_, Value::Object(_)) => ui(v, out),
            _ => {}
        }
    }
}

/// A run's words, with the marks that would read as markup escaped.
fn escaped(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, c) in chars.iter().enumerate() {
        let word_start = i == 0 || !chars[i - 1].is_alphanumeric();
        let tag = *c == '<' && (chars[i..].starts_with(&['<', 'u', '>']) || chars[i..].starts_with(&['<', '/', 'u', '>']));
        if matches!(c, '\\' | '*' | '`' | '[') || (*c == '_' && word_start) || (*c == '~' && chars.get(i + 1) == Some(&'~')) || tag {
            out.push('\\');
        }
        out.push(*c);
    }
    out
}

/// Runs written with their marks.
pub fn inline(runs: &[Run]) -> String {
    runs.iter()
        .map(|r| {
            let mut t = if r.code { format!("`{}`", r.text.replace('`', "'")) } else { escaped(&r.text) };
            for (on, open, close) in [(r.underline, "<u>", "</u>"), (r.strike, "~~", "~~"), (r.italic, "*", "*"), (r.bold, "**", "**")] {
                if on && !t.trim().is_empty() {
                    t = format!("{open}{t}{close}");
                }
            }
            match &r.link {
                Some(url) => format!("[{t}]({url})"),
                None => t,
            }
        })
        .collect()
}

/// One block written in the markup.
pub fn block_markup(b: &Block) -> String {
    match b {
        Block::Heading { level, runs, .. } => format!("{} {}", "#".repeat(usize::from(*level)), inline(runs)),
        Block::Para { runs, .. } => inline(runs),
        Block::Item { ordered, level, runs } => format!("{}{} {}", "  ".repeat(usize::from(*level)), if *ordered { "1." } else { "-" }, inline(runs)),
        Block::Quote { runs } => format!("> {}", inline(runs)),
        Block::Code { lines } => format!("```\n{}\n```", lines.join("\n")),
        Block::Table { rows, .. } => {
            let line = |r: &Vec<Vec<Run>>| format!("| {} |", r.iter().map(|c| inline(c).replace('|', "\\|")).collect::<Vec<_>>().join(" | "));
            let mut lines: Vec<String> = rows.iter().map(line).collect();
            if let Some(first) = rows.first() {
                lines.insert(1, format!("|{}|", vec!["---"; first.len().max(1)].join("|")));
            }
            lines.join("\n")
        }
        Block::Rule => "---".into(),
        Block::Chart { .. } => "[chart]".into(),
        Block::Image { caption, .. } => format!("[image{}]", caption.as_deref().map(|c| format!(": {c}")).unwrap_or_default()),
        Block::Title { title, subtitle, meta, cover } => {
            let mut out = format!("[{}title] {title}", if *cover { "cover " } else { "" });
            for line in [subtitle, meta].into_iter().flatten() {
                out.push_str(&format!("\n{line}"));
            }
            out
        }
        Block::Callout { tone, title, runs } => {
            let head = title.as_deref().map(|t| format!(" **{t}**")).unwrap_or_default();
            format!("> [{}]{head} {}", tone.name().to_lowercase(), inline(runs))
        }
        Block::Stats { stats } => format!("[stats] {}", stats.iter().map(|s| format!("{}: {}", s.label, s.value)).collect::<Vec<_>>().join(" | ")),
        Block::Toc => "[contents]".into(),
        Block::PageBreak => "[page break]".into(),
    }
}

/// The whole document written in the markup, a blank line between blocks.
pub fn markup_of(w: &Word) -> String {
    let mut out = String::new();
    for (i, b) in w.blocks.iter().enumerate() {
        let tight = i > 0 && matches!((&w.blocks[i - 1], b), (Block::Item { .. }, Block::Item { .. }));
        if i > 0 {
            out.push_str(if tight { "\n" } else { "\n\n" });
        }
        out.push_str(&block_markup(b));
    }
    out
}

#[cfg(test)]
#[path = "markup_tests.rs"]
pub(crate) mod tests;
