//! Rich inline text parsing, Obsidian `[[wikilink]]` styling, word wrapping,
//! and UTF-8-safe formatting toggle helpers.

use crate::io::markdown::{parse_wikilink_inner, scan_link_at};
use crate::layout::Measure;
use crate::scene::LINE_HEIGHT;

pub const DEFAULT_MAX_WIDTH_ROOT: f32 = 340.0;
pub const DEFAULT_MAX_WIDTH_BRANCH: f32 = 280.0;
pub const DEFAULT_MAX_WIDTH_SUB: f32 = 240.0;

/// Default wrap width in map units for a topic at `depth`.
pub fn default_max_width(depth: usize) -> f32 {
    match depth {
        0 => DEFAULT_MAX_WIDTH_ROOT,
        1 => DEFAULT_MAX_WIDTH_BRANCH,
        _ => DEFAULT_MAX_WIDTH_SUB,
    }
}

/// Inline visual attributes applied to a run of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SpanStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub highlight: bool,
    pub is_link: bool,
}

/// A contiguous run of text sharing one style and optional link target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledSpan {
    pub text: String,
    pub style: SpanStyle,
    pub link_target: Option<String>,
}

/// One wrapped visual line of rich text with its measured width in map units.
#[derive(Clone, Debug, PartialEq)]
pub struct StyledLine {
    pub spans: Vec<StyledSpan>,
    pub width: f32,
}

fn push_span(out: &mut Vec<StyledSpan>, text: &str, style: SpanStyle, link_target: Option<&str>) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.style == style && last.link_target.as_deref() == link_target {
            last.text.push_str(text);
            return;
        }
    }
    out.push(StyledSpan {
        text: text.to_string(),
        style,
        link_target: link_target.map(str::to_string),
    });
}

fn is_escapable(ch: char) -> bool {
    matches!(ch, '*' | '~' | '=' | '`' | '[' | ']' | '\\')
}

/// Finds a closing delimiter `delim` in `s[from..]`, skipping backslash-escaped
/// characters and inline code spans. If `require_non_ws_before` is true, the
/// character immediately before the closing delimiter must not be whitespace.
pub(crate) fn find_closing_delim(s: &str, from: usize, delim: &str, require_non_ws_before: bool) -> Option<usize> {
    let bytes = s.as_bytes();
    let dbytes = delim.as_bytes();
    let mut i = from;
    while i + dbytes.len() <= bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            if let Some(ch) = s[i + 1..].chars().next() {
                i += 1 + ch.len_utf8();
                continue;
            }
        }
        // Skip inline code spans so delimiters inside `code` don't close outer formatting.
        if delim != "`" && bytes[i] == b'`' {
            if let Some(rel) = s[i + 1..].find('`') {
                i = i + 1 + rel + 1;
                continue;
            }
        }
        if bytes[i..].starts_with(dbytes) {
            // For `**hello *world***`, let the inner `*` close before the outer `**`.
            if delim == "**" && bytes[i..].starts_with(b"***") {
                i += 1;
                continue;
            }
            if require_non_ws_before {
                let prev = s[from..i].chars().next_back();
                if prev.is_none_or(char::is_whitespace) {
                    if let Some(ch) = s[i..].chars().next() {
                        i += ch.len_utf8();
                        continue;
                    }
                }
            }
            // When matching a single `*`, avoid stopping inside `**` (let outer `**` stay paired).
            if delim == "*" && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                i += 2;
                continue;
            }
            return Some(i);
        }
        if let Some(ch) = s[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    None
}

fn parse_inline_segment(
    s: &str,
    base: SpanStyle,
    link_target: Option<&str>,
    out: &mut Vec<StyledSpan>,
    found_link: &mut bool,
) {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut plain_start = 0;

    let flush = |out: &mut Vec<StyledSpan>, plain_start: &mut usize, end: usize| {
        if end > *plain_start {
            push_span(out, &s[*plain_start..end], base, link_target);
        }
        *plain_start = end;
    };

    while i < bytes.len() {
        // Backslash escape for formatting characters.
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            if let Some(next_ch) = s[i + 1..].chars().next() {
                if is_escapable(next_ch) {
                    flush(out, &mut plain_start, i);
                    let mut buf = [0u8; 4];
                    push_span(out, next_ch.encode_utf8(&mut buf), base, link_target);
                    i += 1 + next_ch.len_utf8();
                    plain_start = i;
                    continue;
                }
            }
        }

        // Skip image embeds `![...]` so they aren't parsed as clickable links.
        if bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[') {
            if let Some((end, _)) = scan_link_at(s, i + 1) {
                i = end;
                continue;
            }
        }

        // Obsidian `[[target]]` / `[[target|alias]]` and Markdown `[label](dest)` links.
        if bytes[i] == b'[' {
            if let Some((end, link)) = scan_link_at(s, i) {
                // Double-check wikilink validity explicitly for clarity.
                let valid = if bytes.get(i + 1) == Some(&b'[') {
                    s.get(i + 2..end.saturating_sub(2)).and_then(parse_wikilink_inner).is_some()
                } else {
                    true
                };
                if valid {
                    flush(out, &mut plain_start, i);
                    let mut link_style = base;
                    link_style.bold = true;
                    link_style.underline = true;
                    link_style.is_link = true;
                    *found_link = true;
                    push_span(out, &link.label, link_style, Some(&link.target));
                    i = end;
                    plain_start = i;
                    continue;
                }
            }
        }

        // Exact `<u>...</u>` underline tag (do not touch other `<...>` text).
        if s[i..].starts_with("<u>") {
            if let Some(rel_end) = s[i + 3..].find("</u>") {
                let inner_end = i + 3 + rel_end;
                flush(out, &mut plain_start, i);
                let mut u_style = base;
                u_style.underline = true;
                parse_inline_segment(&s[i + 3..inner_end], u_style, link_target, out, found_link);
                i = inner_end + 4;
                plain_start = i;
                continue;
            }
        }

        // Inline code `` `...` ``.
        if bytes[i] == b'`' {
            if let Some(rel_end) = s[i + 1..].find('`') {
                let inner_end = i + 1 + rel_end;
                flush(out, &mut plain_start, i);
                let mut c_style = base;
                c_style.code = true;
                push_span(out, &s[i + 1..inner_end], c_style, link_target);
                i = inner_end + 1;
                plain_start = i;
                continue;
            }
        }

        // Strikethrough `~~...~~`.
        if s[i..].starts_with("~~") {
            let inner_start = i + 2;
            if s[inner_start..].chars().next().is_some_and(|c| !c.is_whitespace()) {
                if let Some(inner_end) = find_closing_delim(s, inner_start, "~~", true) {
                    if inner_end > inner_start {
                        flush(out, &mut plain_start, i);
                        let mut st_style = base;
                        st_style.strikethrough = true;
                        parse_inline_segment(&s[inner_start..inner_end], st_style, link_target, out, found_link);
                        i = inner_end + 2;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        // Highlight `==...==`.
        if s[i..].starts_with("==") {
            let inner_start = i + 2;
            if s[inner_start..].chars().next().is_some_and(|c| !c.is_whitespace()) {
                if let Some(inner_end) = find_closing_delim(s, inner_start, "==", true) {
                    if inner_end > inner_start {
                        flush(out, &mut plain_start, i);
                        let mut hl_style = base;
                        hl_style.highlight = true;
                        parse_inline_segment(&s[inner_start..inner_end], hl_style, link_target, out, found_link);
                        i = inner_end + 2;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        // Bold + italic `***...***`.
        if s[i..].starts_with("***") {
            let inner_start = i + 3;
            if s[inner_start..].chars().next().is_some_and(|c| !c.is_whitespace() && c != '*') {
                if let Some(inner_end) = find_closing_delim(s, inner_start, "***", true) {
                    if inner_end > inner_start {
                        flush(out, &mut plain_start, i);
                        let mut bi_style = base;
                        bi_style.bold = true;
                        bi_style.italic = true;
                        parse_inline_segment(&s[inner_start..inner_end], bi_style, link_target, out, found_link);
                        i = inner_end + 3;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        // Bold `**...**`.
        if s[i..].starts_with("**") {
            let inner_start = i + 2;
            if s[inner_start..].chars().next().is_some_and(|c| !c.is_whitespace() && c != '*') {
                if let Some(inner_end) = find_closing_delim(s, inner_start, "**", true) {
                    if inner_end > inner_start {
                        flush(out, &mut plain_start, i);
                        let mut b_style = base;
                        b_style.bold = true;
                        parse_inline_segment(&s[inner_start..inner_end], b_style, link_target, out, found_link);
                        i = inner_end + 2;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        // Italic `*...*` (require non-whitespace after opening and before closing `*`).
        if bytes[i] == b'*' {
            let inner_start = i + 1;
            if s[inner_start..].chars().next().is_some_and(|c| !c.is_whitespace() && c != '*') {
                if let Some(inner_end) = find_closing_delim(s, inner_start, "*", true) {
                    if inner_end > inner_start {
                        flush(out, &mut plain_start, i);
                        let mut it_style = base;
                        it_style.italic = true;
                        parse_inline_segment(&s[inner_start..inner_end], it_style, link_target, out, found_link);
                        i = inner_end + 1;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        if let Some(ch) = s[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    flush(out, &mut plain_start, bytes.len());
}

/// Parses inline rich text and splits on `\n` into paragraphs (always returning
/// at least 1 paragraph, even for empty input).
pub fn parse_inline(text: &str, base: SpanStyle, whole_link: Option<&str>) -> Vec<Vec<StyledSpan>> {
    let mut found_link = false;
    let mut paragraphs: Vec<Vec<StyledSpan>> = text
        .split('\n')
        .map(|raw| {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            let mut spans = Vec::new();
            parse_inline_segment(line, base, None, &mut spans, &mut found_link);
            spans
        })
        .collect();
    if paragraphs.is_empty() {
        paragraphs.push(Vec::new());
    }

    if !found_link {
        if let Some(target) = whole_link.map(str::trim).filter(|s| !s.is_empty()) {
            for para in &mut paragraphs {
                for span in para.iter_mut() {
                    span.style.bold = true;
                    span.style.underline = true;
                    span.style.is_link = true;
                    span.link_target = Some(target.to_string());
                }
            }
        }
    }

    paragraphs
}

/// Returns a link target that requires a standalone jump badge box because no
/// visible non-whitespace bold+underlined clickable span covers it.
pub fn fallback_link_badge(title: &str, explicit_link: Option<&str>) -> Option<String> {
    let explicit = explicit_link.map(str::trim).filter(|s| !s.is_empty());
    let paras = parse_inline(title, SpanStyle::default(), explicit);

    let mut any_clickable = false;
    let mut covers_explicit = false;
    for para in &paras {
        for span in para {
            if span.style.is_link && !span.text.trim().is_empty() {
                any_clickable = true;
                if let (Some(exp), Some(tgt)) = (explicit, span.link_target.as_deref()) {
                    if tgt == exp {
                        covers_explicit = true;
                    }
                }
            }
        }
    }

    if let Some(exp) = explicit {
        return (!covers_explicit).then(|| exp.to_string());
    }
    if !any_clickable {
        return crate::io::markdown::extract_inline_links(title)
            .into_iter()
            .next()
            .map(|l| l.target);
    }
    None
}

#[derive(Clone)]
struct Token {
    is_ws: bool,
    spans: Vec<StyledSpan>,
}

/// Groups a paragraph's styled spans into alternating whitespace and
/// non-whitespace word tokens so styled punctuation stays attached to its word.
fn tokenize(spans: &[StyledSpan]) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    for span in spans {
        let mut iter = span.text.char_indices().peekable();
        while let Some((start, ch)) = iter.next() {
            let is_ws = ch.is_whitespace();
            let mut end = start + ch.len_utf8();
            while let Some(&(next_i, next_ch)) = iter.peek() {
                if next_ch.is_whitespace() != is_ws {
                    break;
                }
                end = next_i + next_ch.len_utf8();
                iter.next();
            }
            let slice = &span.text[start..end];
            if let Some(last) = tokens.last_mut().filter(|t| t.is_ws == is_ws) {
                push_span(&mut last.spans, slice, span.style, span.link_target.as_deref());
            } else {
                let mut v = Vec::new();
                push_span(&mut v, slice, span.style, span.link_target.as_deref());
                tokens.push(Token { is_ws, spans: v });
            }
        }
    }
    tokens
}

fn measure_styled(m: &dyn Measure, s: &str, style: SpanStyle, font_size: f32) -> f32 {
    m.measure_span(s, font_size, style.bold, style.italic, style.code)
}

fn measure_spans(m: &dyn Measure, spans: &[StyledSpan], font_size: f32) -> f32 {
    spans.iter().map(|sp| measure_styled(m, &sp.text, sp.style, font_size)).sum()
}

fn finalize_line(m: &dyn Measure, raw: Vec<StyledSpan>, font_size: f32, trim_trailing_ws: bool) -> StyledLine {
    let mut merged: Vec<StyledSpan> = Vec::new();
    for sp in raw {
        push_span(&mut merged, &sp.text, sp.style, sp.link_target.as_deref());
    }
    if trim_trailing_ws {
        while let Some(last) = merged.last_mut() {
            let trimmed = last.text.trim_end();
            if trimmed.is_empty() {
                merged.pop();
            } else {
                if trimmed.len() != last.text.len() {
                    last.text.truncate(trimmed.len());
                }
                break;
            }
        }
    }
    let width = measure_spans(m, &merged, font_size);
    StyledLine { spans: merged, width }
}

/// Breaks an oversized word cluster across lines at UTF-8 character boundaries
/// so text never overflows `max_w`.
fn place_long_word(
    m: &dyn Measure,
    word: &[StyledSpan],
    font_size: f32,
    max_w: f32,
    cur: &mut Vec<StyledSpan>,
    cur_w: &mut f32,
    lines: &mut Vec<StyledLine>,
) {
    for sp in word {
        for ch in sp.text.chars() {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            let cw = measure_styled(m, s, sp.style, font_size);
            if !cur.is_empty() && *cur_w + cw > max_w {
                let done = std::mem::take(cur);
                lines.push(finalize_line(m, done, font_size, true));
                *cur_w = 0.0;
            }
            push_span(cur, s, sp.style, sp.link_target.as_deref());
            *cur_w += cw;
        }
    }
}

/// Parses and word-wraps `text` to `max_width` using `m`.
/// Returns `(lines, actual_width, total_height)`.
pub fn wrap_text(
    text: &str,
    base: SpanStyle,
    whole_link: Option<&str>,
    font_size: f32,
    max_width: f32,
    m: &dyn Measure,
) -> (Vec<StyledLine>, f32, f32) {
    let max_w = max_width.max(font_size * 2.0);
    let paragraphs = parse_inline(text, base, whole_link);
    let mut lines: Vec<StyledLine> = Vec::new();

    for para in paragraphs {
        let tokens = tokenize(&para);
        if tokens.is_empty() {
            lines.push(StyledLine { spans: Vec::new(), width: 0.0 });
            continue;
        }

        let mut cur: Vec<StyledSpan> = Vec::new();
        let mut cur_w = 0.0_f32;
        let mut pending_ws: Option<(Vec<StyledSpan>, f32)> = None;

        for tok in tokens {
            let tok_w = measure_spans(m, &tok.spans, font_size);
            if tok.is_ws {
                pending_ws = Some((tok.spans, tok_w));
                continue;
            }

            let ws_w = pending_ws.as_ref().map_or(0.0, |(_, w)| *w);
            if cur.is_empty() {
                // Drop leading whitespace on wrapped continuation lines.
                pending_ws = None;
                if tok_w <= max_w {
                    for sp in tok.spans {
                        push_span(&mut cur, &sp.text, sp.style, sp.link_target.as_deref());
                    }
                    cur_w = tok_w;
                } else {
                    place_long_word(m, &tok.spans, font_size, max_w, &mut cur, &mut cur_w, &mut lines);
                }
            } else if cur_w + ws_w + tok_w <= max_w {
                if let Some((ws_spans, _)) = pending_ws.take() {
                    for sp in ws_spans {
                        push_span(&mut cur, &sp.text, sp.style, sp.link_target.as_deref());
                    }
                }
                for sp in tok.spans {
                    push_span(&mut cur, &sp.text, sp.style, sp.link_target.as_deref());
                }
                cur_w = measure_spans(m, &cur, font_size);
            } else {
                // Wrap to a new line: trim trailing whitespace and drop pending whitespace.
                pending_ws = None;
                let done = std::mem::take(&mut cur);
                lines.push(finalize_line(m, done, font_size, true));
                cur_w = 0.0;
                if tok_w <= max_w {
                    for sp in tok.spans {
                        push_span(&mut cur, &sp.text, sp.style, sp.link_target.as_deref());
                    }
                    cur_w = tok_w;
                } else {
                    place_long_word(m, &tok.spans, font_size, max_w, &mut cur, &mut cur_w, &mut lines);
                }
            }
        }

        lines.push(finalize_line(m, cur, font_size, true));
    }

    if lines.is_empty() {
        lines.push(StyledLine { spans: Vec::new(), width: 0.0 });
    }

    let actual_width = lines.iter().map(|l| l.width).fold(0.0_f32, f32::max);
    let total_height = lines.len().max(1) as f32 * font_size * LINE_HEIGHT;
    (lines, actual_width, total_height)
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    s.char_indices().nth(char_idx).map_or(s.len(), |(b, _)| b)
}

fn is_single_star_wrapped_not_double(before: &str, after: &str) -> bool {
    let b = before.ends_with('*') && !before.ends_with("**");
    let a = after.starts_with('*') && !after.starts_with("**");
    b && a
}

fn is_single_star_inner_not_double(inner: &str) -> bool {
    let s = inner.starts_with('*') && !inner.starts_with("**");
    let e = inner.ends_with('*') && !inner.ends_with("**");
    s && e
}

/// Pure UTF-8-safe helper for wrapping or unwrapping a character selection with
/// inline markers (e.g. `("**", "**")`, `("*", "*")`, `("<u>", "</u>")`).
///
/// Returns `(new_text, new_char_start, new_char_end)`.
pub fn toggle_wrap_marker(
    text: &str,
    char_start: usize,
    char_end: usize,
    open: &str,
    close: &str,
) -> (String, usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    let open_chars = open.chars().count();
    let close_chars = close.chars().count();

    let a = char_start.min(total);
    let b = char_end.min(total);
    let (mut start, mut end) = (a.min(b), a.max(b));

    if start == end {
        let left_word = start > 0 && !chars[start - 1].is_whitespace();
        let right_word = start < total && !chars[start].is_whitespace();
        if left_word || right_word {
            while start > 0 && !chars[start - 1].is_whitespace() {
                start -= 1;
            }
            while end < total && !chars[end].is_whitespace() {
                end += 1;
            }
        } else {
            let split = char_to_byte(text, start);
            let mut out = String::with_capacity(text.len() + open.len() + close.len());
            out.push_str(&text[..split]);
            out.push_str(open);
            out.push_str(close);
            out.push_str(&text[split..]);
            let caret = start + open_chars;
            return (out, caret, caret);
        }
    }

    let sb = char_to_byte(text, start);
    let eb = char_to_byte(text, end);
    let before = &text[..sb];
    let inner = &text[sb..eb];
    let after = &text[eb..];

    // Check if markers wrap immediately outside `[start, end]`.
    let wrapped_outside = if open == "*" && close == "*" {
        is_single_star_wrapped_not_double(before, after)
    } else {
        before.ends_with(open) && after.starts_with(close)
    };
    if wrapped_outside {
        let mut out = String::with_capacity(text.len() - open.len() - close.len());
        out.push_str(&before[..before.len() - open.len()]);
        out.push_str(inner);
        out.push_str(&after[close.len()..]);
        let new_start = start - open_chars;
        let new_end = end - open_chars;
        return (out, new_start, new_end);
    }

    // Check if markers sit right inside `[start, end]`.
    let wrapped_inside = inner.len() >= open.len() + close.len()
        && if open == "*" && close == "*" {
            is_single_star_inner_not_double(inner)
        } else {
            inner.starts_with(open) && inner.ends_with(close)
        };
    if wrapped_inside {
        let unwrapped = &inner[open.len()..inner.len() - close.len()];
        let mut out = String::with_capacity(text.len() - open.len() - close.len());
        out.push_str(before);
        out.push_str(unwrapped);
        out.push_str(after);
        let new_end = end - open_chars - close_chars;
        return (out, start, new_end);
    }

    // Otherwise wrap `[start, end]` with `open`..`close`.
    let mut out = String::with_capacity(text.len() + open.len() + close.len());
    out.push_str(before);
    out.push_str(open);
    out.push_str(inner);
    out.push_str(close);
    out.push_str(after);
    let new_start = start + open_chars;
    let new_end = end + open_chars;
    (out, new_start, new_end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::ApproxMeasure;

    fn flat_text(paras: &[Vec<StyledSpan>]) -> String {
        paras
            .iter()
            .map(|p| p.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn parses_all_inline_syntaxes() {
        let paras = parse_inline(
            "**bold** *italic* ***both*** <u>under</u> ~~strike~~ ==mark== `code`",
            SpanStyle::default(),
            None,
        );
        assert_eq!(paras.len(), 1);
        let p = &paras[0];
        let find = |word: &str| p.iter().find(|s| s.text == word).expect(word);
        assert!(find("bold").style.bold);
        assert!(find("italic").style.italic);
        assert!(find("both").style.bold && find("both").style.italic);
        assert!(find("under").style.underline);
        assert!(find("strike").style.strikethrough);
        assert!(find("mark").style.highlight);
        assert!(find("code").style.code);
    }

    #[test]
    fn parses_nested_inline_formatting() {
        let paras = parse_inline("**hello *world* [[Plan]]**", SpanStyle::default(), None);
        let p = &paras[0];
        assert_eq!(p[0].text, "hello ");
        assert!(p[0].style.bold && !p[0].style.italic);
        assert_eq!(p[1].text, "world");
        assert!(p[1].style.bold && p[1].style.italic);
        assert_eq!(p[3].text, "Plan");
        assert!(p[3].style.bold && p[3].style.underline && p[3].style.is_link);
        assert_eq!(p[3].link_target.as_deref(), Some("[[Plan]]"));

        let p2 = &parse_inline("**hello *world***", SpanStyle::default(), None)[0];
        assert_eq!(p2[0].text, "hello ");
        assert!(p2[0].style.bold && !p2[0].style.italic);
        assert_eq!(p2[1].text, "world");
        assert!(p2[1].style.bold && p2[1].style.italic);
    }

    #[test]
    fn parses_wikilinks_and_markdown_links() {
        let paras = parse_inline(
            "See [[dir/Spec.md]] and [[Target|Custom]] and [Docs](https://example.com) and ![img](a.png)",
            SpanStyle::default(),
            None,
        );
        let links: Vec<_> = paras[0].iter().filter(|s| s.style.is_link).collect();
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].text, "Spec");
        assert_eq!(links[0].link_target.as_deref(), Some("[[dir/Spec.md]]"));
        assert!(links[0].style.bold && links[0].style.underline);
        assert_eq!(links[1].text, "Custom");
        assert_eq!(links[1].link_target.as_deref(), Some("[[Target]]"));
        assert_eq!(links[2].text, "Docs");
        assert_eq!(links[2].link_target.as_deref(), Some("https://example.com"));
        // Image embed stays literal.
        assert!(flat_text(&paras).contains("![img](a.png)"));
    }

    #[test]
    fn whole_topic_link_applies_when_no_inline_link() {
        let paras = parse_inline("Roadmap\nQ4", SpanStyle::default(), Some("[[Roadmap]]"));
        assert_eq!(paras.len(), 2);
        for p in &paras {
            for s in p {
                assert!(s.style.bold && s.style.underline && s.style.is_link);
                assert_eq!(s.link_target.as_deref(), Some("[[Roadmap]]"));
            }
        }

        // Inline link takes precedence over whole_link.
        let paras2 = parse_inline("See [[A]] here", SpanStyle::default(), Some("[[B]]"));
        assert!(!paras2[0][0].style.is_link);
        assert_eq!(paras2[0][1].link_target.as_deref(), Some("[[A]]"));
        assert!(!paras2[0][2].style.is_link);
    }

    #[test]
    fn preserves_literal_angles_and_spaced_asterisks() {
        let paras = parse_inline("Central & <topic> and A * B * C", SpanStyle::default(), None);
        assert_eq!(paras.len(), 1);
        assert_eq!(paras[0].len(), 1);
        assert_eq!(paras[0][0].text, "Central & <topic> and A * B * C");
        assert_eq!(paras[0][0].style, SpanStyle::default());
    }

    #[test]
    fn handles_backslash_escapes_and_empty_input() {
        let empty = parse_inline("", SpanStyle::default(), None);
        assert_eq!(empty.len(), 1);
        assert!(empty[0].is_empty());

        let esc = parse_inline(r"\*not italic\* and \[\[raw\]\] and \\slash", SpanStyle::default(), None);
        assert_eq!(flat_text(&esc), "*not italic* and [[raw]] and \\slash");
        assert!(!esc[0].iter().any(|s| s.style.italic || s.style.is_link));
    }

    #[test]
    fn wraps_long_titles_and_breaks_oversized_words() {
        let (lines, w, h) = wrap_text(
            "This is a deliberately long single-line mind map topic title that should wrap neatly across multiple lines",
            SpanStyle::default(),
            None,
            14.0,
            180.0,
            &ApproxMeasure,
        );
        assert!(lines.len() >= 3, "expected >=3 lines, got {}", lines.len());
        assert!(w <= 180.0, "max width exceeded: {w}");
        assert!((h - lines.len() as f32 * 14.0 * LINE_HEIGHT).abs() < 0.01);

        // Unbroken URL / long word must split at UTF-8 boundaries.
        let url = "https://example.com/averyveryveryveryveryveryveryverylongpathsegment/end";
        let (ulines, uw, _) = wrap_text(url, SpanStyle::default(), None, 14.0, 140.0, &ApproxMeasure);
        assert!(ulines.len() >= 3);
        assert!(uw <= 140.0, "URL line overflowed: {uw}");
        let joined: String = ulines.iter().flat_map(|l| l.spans.iter().map(|s| s.text.as_str())).collect();
        assert_eq!(joined, url);
    }

    #[test]
    fn wrap_preserves_explicit_newlines_and_trims_edges() {
        let (lines, _, _) = wrap_text("First line   \nSecond line", SpanStyle::default(), None, 14.0, 400.0, &ApproxMeasure);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].spans[0].text, "First line");
        assert_eq!(lines[1].spans[0].text, "Second line");
    }

    #[test]
    fn wrap_handles_multibyte_long_word() {
        let word = "日本語のとても長い単語テスト文字列";
        let (lines, w, _) = wrap_text(word, SpanStyle::default(), None, 14.0, 80.0, &ApproxMeasure);
        assert!(lines.len() >= 3);
        assert!(w <= 80.0);
        let joined: String = lines.iter().flat_map(|l| l.spans.iter().map(|s| s.text.as_str())).collect();
        assert_eq!(joined, word);
    }

    #[test]
    fn toggle_wrap_marker_cases() {
        // Wrap selection.
        assert_eq!(toggle_wrap_marker("hello world", 0, 5, "**", "**"), ("**hello** world".into(), 2, 7));
        // Unwrap outside.
        assert_eq!(toggle_wrap_marker("**hello** world", 2, 7, "**", "**"), ("hello world".into(), 0, 5));
        // Unwrap inside.
        assert_eq!(toggle_wrap_marker("**hello** world", 0, 9, "**", "**"), ("hello world".into(), 0, 5));
        // Word expand from cursor inside word.
        assert_eq!(toggle_wrap_marker("hello world", 2, 2, "*", "*"), ("*hello* world".into(), 1, 6));
        // Word expand unwraps existing marker around word.
        assert_eq!(toggle_wrap_marker("**hello** world", 4, 4, "**", "**"), ("hello world".into(), 0, 5));
        // Insert empty markers when surrounded by whitespace or empty text.
        assert_eq!(toggle_wrap_marker("", 0, 0, "**", "**"), ("****".into(), 2, 2));
        assert_eq!(toggle_wrap_marker("a   b", 2, 2, "<u>", "</u>"), ("a <u></u>  b".into(), 5, 5));
        // UTF-8 safety with multi-byte chars.
        assert_eq!(toggle_wrap_marker("café résumé", 0, 4, "**", "**"), ("**café** résumé".into(), 2, 6));
        assert_eq!(toggle_wrap_marker("**café** résumé", 2, 6, "**", "**"), ("café résumé".into(), 0, 4));
        // Single `*` toggle must not tear apart `**bold**`.
        assert_eq!(toggle_wrap_marker("**hi**", 2, 4, "*", "*"), ("***hi***".into(), 3, 5));
        // Reversed selection indices are ordered cleanly.
        assert_eq!(toggle_wrap_marker("hello world", 5, 0, "~~", "~~"), ("~~hello~~ world".into(), 2, 7));
    }

    #[test]
    fn fallback_link_badge_cases() {
        // 1. Inline wikilink / markdown link -> clickable span covers it, no box.
        assert_eq!(fallback_link_badge("See [[MSP Business]]", None), None);
        assert_eq!(fallback_link_badge("Docs [here](https://example.com)", None), None);
        // 2. Whole-topic link with non-empty title -> whole title is clickable, no box.
        assert_eq!(fallback_link_badge("Design", Some("[[Spec]]")), None);
        // 3. Empty / whitespace title with explicit link -> needs box.
        assert_eq!(fallback_link_badge("   ", Some("https://example.com")), Some("https://example.com".into()));
        assert_eq!(fallback_link_badge("", Some("[[Target]]")), Some("[[Target]]".into()));
        // 4. Inline link + different explicit link -> needs box for explicit link.
        assert_eq!(fallback_link_badge("See [[A]]", Some("[[B]]")), Some("[[B]]".into()));
        // 5. Inline link + same explicit link -> covered, no box.
        assert_eq!(fallback_link_badge("See [[A]]", Some("[[A]]")), None);
        // 6. Plain title with no link -> no box.
        assert_eq!(fallback_link_badge("Plain topic", None), None);
    }
}
