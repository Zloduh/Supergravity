//! Hand-rolled HTML → Markdown converter for web tool output.
//!
//! Converts fetched HTML pages into readable markdown so the agent (and the
//! artifact pane) sees content instead of markup soup. Deliberately avoids
//! external crates: a single-pass string scanner handles the common cases
//! (headings, links, lists, paragraphs, code blocks, tables, inline
//! formatting) and strips non-content blocks (script, style, nav, footer,
//! aside, form, noscript).

/// Extract the page `<title>` text, if present.
pub fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_lowercase();
    let start = lower.find("<title")?;
    let open_end = lower[start..].find('>')? + start + 1;
    let close = lower[open_end..].to_lowercase().find("</title>")? + open_end;
    let title = decode_entities(html[open_end..close].trim());
    if title.is_empty() {
        None
    } else {
        Some(title)
    }
}

/// Convert an HTML document (or fragment) into readable markdown.
pub fn html_to_markdown(html: &str) -> String {
    let mut c = Converter::new(html);
    c.run();
    c.finish()
}

struct Converter<'a> {
    src: &'a [u8],
    pos: usize,
    out: String,
    /// List nesting depth, used to pick indentation and ordered markers.
    list_stack: Vec<ListKind>,
    /// Counter for ordered list items per nesting level.
    ol_counters: Vec<usize>,
    /// True while inside a <pre> block (whitespace preserved, no inline parsing).
    in_pre: bool,
    /// Href of the currently open <a> tag, if any.
    pending_href: Option<String>,
    /// Output length right after the opening '[' of the current link.
    link_text_start: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum ListKind {
    Ul,
    Ol,
}

impl<'a> Converter<'a> {
    fn new(html: &'a str) -> Self {
        Self {
            src: html.as_bytes(),
            pos: 0,
            out: String::with_capacity(html.len() / 2),
            list_stack: Vec::new(),
            ol_counters: Vec::new(),
            in_pre: false,
            pending_href: None,
            link_text_start: 0,
        }
    }

    fn run(&mut self) {
        while self.pos < self.src.len() {
            if self.src[self.pos] == b'<' {
                if let Some(end) = self.find_tag_end(self.pos) {
                    let tag_text =
                        String::from_utf8_lossy(&self.src[self.pos..=end]).into_owned();
                    self.handle_tag(&tag_text);
                    // handle_tag may advance pos further (e.g. skipping a
                    // dropped block), so only move past the tag if it didn't.
                    if self.pos <= end {
                        self.pos = end + 1;
                    }
                    continue;
                }
            }
            // Plain text run: copy until the next '<'.
            let next = self.src[self.pos..]
                .iter()
                .position(|&b| b == b'<')
                .map(|i| self.pos + i)
                .unwrap_or(self.src.len());
            let text = String::from_utf8_lossy(&self.src[self.pos..next]).into_owned();
            if !self.in_pre {
                self.push_text(&text);
            } else {
                self.out.push_str(&text);
            }
            self.pos = next;
        }
    }

    fn find_tag_end(&self, start: usize) -> Option<usize> {
        self.src[start..].iter().position(|&b| b == b'>').map(|i| start + i)
    }

    fn handle_tag(&mut self, tag: &str) {
        let inner = tag[1..tag.len().saturating_sub(1)].trim();
        let closing = inner.starts_with('/');
        let name = inner
            .trim_start_matches('/')
            .split(|ch: char| ch.is_whitespace() || ch == '/')
            .next()
            .unwrap_or("")
            .to_lowercase();

        if closing {
            self.handle_close_tag(&name);
            return;
        }

        match name.as_str() {
            "script" | "style" | "noscript" | "nav" | "footer" | "aside" | "form" => {
                if let Some(end) = self.find_matching_tag(&name) {
                    self.pos = end; // skip past the closing tag
                } else {
                    // Unclosed drop tag: swallow the rest of the input.
                    self.pos = self.src.len();
                }
            }
            n if n.starts_with('h') && n.len() == 2 && n[1..].starts_with(|c: char| c.is_ascii_digit()) => {
                let level: usize = n[1..].parse().unwrap_or(1);
                self.ensure_block_break();
                self.out.push_str(&"#".repeat(level));
                self.out.push(' ');
            }
            "p" => {
                self.ensure_block_break();
            }
            "br" => {
                self.out.push('\n');
            }
            "hr" => {
                self.ensure_block_break();
                self.out.push_str("---\n\n");
            }
            "pre" => {
                self.ensure_block_break();
                self.in_pre = true;
            }
            "code" if !self.in_pre => {
                self.out.push('`');
            }
            "strong" | "b" => self.out.push_str("**"),
            "em" | "i" => self.out.push('*'),
            "a" => {
                let href = self.attr(tag, "href").unwrap_or_default();
                if href.is_empty() {
                    // No link target: keep just the text.
                } else {
                    self.out.push('[');
                    self.pending_href = Some(href);
                    self.link_text_start = self.out.len();
                }
            }
            "img" => {
                let alt = self.attr(tag, "alt").unwrap_or_default();
                let src = self.attr(tag, "src").unwrap_or_default();
                if !alt.is_empty() || !src.is_empty() {
                    self.out.push_str(&format!("![{}]({})", alt, src));
                }
            }
            "ul" => {
                self.ensure_block_break();
                self.list_stack.push(ListKind::Ul);
            }
            "ol" => {
                self.ensure_block_break();
                self.list_stack.push(ListKind::Ol);
                self.ol_counters.push(0);
            }
            "li" => {
                self.ensure_block_break();
                let indent = "  ".repeat(self.list_stack.len().saturating_sub(1));
                match self.list_stack.last() {
                    Some(ListKind::Ol) => {
                        if let Some(counter) = self.ol_counters.last_mut() {
                            *counter += 1;
                        }
                        let n = self.ol_counters.last().copied().unwrap_or(1);
                        self.out.push_str(&format!("{}{}. ", indent, n));
                    }
                    _ => self.out.push_str(&format!("{}- ", indent)),
                }
            }
            "table" => {
                self.ensure_block_break();
            }
            "tr" => {
                if !self.out.ends_with('\n') {
                    self.out.push('\n');
                }
            }
            "th" | "td" => {
                if !self.out.ends_with('|') {
                    if !self.out.ends_with(' ') && !self.out.ends_with('\n') {
                        self.out.push(' ');
                    }
                    self.out.push('|');
                }
                self.out.push(' ');
            }
            "blockquote" => {
                self.ensure_block_break();
                self.out.push_str("> ");
            }
            _ => {}
        }

    }

    fn handle_close_tag(&mut self, name: &str) {
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "section" | "article"
            | "main" | "header" | "blockquote" | "figure" | "details" | "summary" => {
                self.ensure_block_break();
            }
            "pre" => {
                self.in_pre = false;
                self.ensure_block_break();
            }
            "code" if !self.in_pre => self.out.push('`'),
            "strong" | "b" => self.out.push_str("**"),
            "em" | "i" => self.out.push('*'),
            "a" => {
                if let Some(href) = self.pending_href.take() {
                    let text = self.out[self.link_text_start..].to_string();
                    if text.trim().is_empty() || text == href {
                        // Bare link: emit the URL as plain text.
                        self.out.truncate(self.link_text_start);
                        self.out.push_str(&href);
                    } else {
                        self.out.push_str(&format!("]({})", href));
                    }
                }
            }
            "ul" | "ol" => {
                self.list_stack.pop();
                if name == "ol" {
                    self.ol_counters.pop();
                }
                self.ensure_block_break();
            }
            "li" => {}
            "th" | "td" => {
                if !self.out.ends_with(' ') {
                    self.out.push(' ');
                }
                self.out.push('|');
            }
            "table" => {
                self.ensure_block_break();
            }
            _ => {}
        }
    }

    fn push_text(&mut self, text: &str) {
        let decoded = decode_entities(text);
        // Collapse whitespace runs to single spaces (markdown ignores them anyway).
        let mut collapsed = String::with_capacity(decoded.len());
        let mut in_ws = false;
        for ch in decoded.chars() {
            if ch.is_whitespace() {
                if !in_ws {
                    collapsed.push(' ');
                    in_ws = true;
                }
            } else {
                collapsed.push(ch);
                in_ws = false;
            }
        }
        if collapsed.trim().is_empty() && !self.out.ends_with(' ') && self.out.is_empty() {
            return;
        }
        self.out.push_str(&collapsed);
    }

    fn ensure_block_break(&mut self) {
        if self.out.is_empty() {
            return;
        }
        let trimmed = self.out.trim_end();
        if trimmed.is_empty() {
            return;
        }
        if !trimmed.ends_with('\n') {
            self.out.push_str("\n\n");
        }
    }

    fn attr(&self, tag: &str, name: &str) -> Option<String> {
        let tag_lower = tag.to_lowercase();
        let idx = tag_lower.find(name)?;
        let rest = &tag[idx + name.len()..];
        let rest = rest.trim_start();
        if !rest.starts_with('=') {
            return None;
        }
        let rest = rest[1..].trim_start();
        let mut chars = rest.chars();
        let quote = chars.next()?;
        let value = if quote == '"' || quote == '\'' {
            let mut v = String::new();
            for ch in chars.by_ref() {
                if ch == quote {
                    break;
                }
                v.push(ch);
            }
            v
        } else {
            let mut v = String::new();
            for ch in chars.by_ref() {
                if ch.is_whitespace() || ch == '>' {
                    break;
                }
                v.push(ch);
            }
            v
        };
        Some(decode_entities(&value))
    }

    /// Find the byte position just past the matching closing tag for `name`,
    /// starting from the current position (which sits on the opening tag).
    fn find_matching_tag(&self, name: &str) -> Option<usize> {
        let mut depth = 0usize;
        let mut i = self.pos;
        while i < self.src.len() {
            if self.src[i] == b'<' {
                if let Some(rel) = self.src[i..].iter().position(|&b| b == b'>') {
                    let end = i + rel;
                    let tag = String::from_utf8_lossy(&self.src[i..=end]).to_lowercase();
                    let inner = tag[1..tag.len() - 1].trim().to_string();
                    let tag_name = inner
                        .trim_start_matches('/')
                        .split(|ch: char| ch.is_whitespace())
                        .next()
                        .unwrap_or("")
                        .to_string();
                    if tag_name == name {
                        if inner.starts_with('/') {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                return Some(end + 1);
                            }
                        } else if !tag.ends_with("/>") {
                            depth += 1;
                        }
                    }
                    i = end + 1;
                    continue;
                }
            }
            i += 1;
        }
        None
    }

    fn finish(self) -> String {
        let mut out = self.out;
        // Collapse 3+ newlines to exactly two.
        while out.contains("\n\n\n") {
            out = out.replace("\n\n\n", "\n\n");
        }
        out.trim().to_string()
    }
}

impl<'a> Default for Converter<'a> {
    fn default() -> Self {
        Self::new("")
    }
}

/// Decode the common HTML entities plus numeric references.
fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        let after = &rest[idx..];
        let semi = after.find(';').unwrap_or(0);
        let entity = if semi > 0 && semi <= 10 { &after[1..semi] } else { "" };
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            "nbsp" => out.push(' '),
            "mdash" => out.push('—'),
            "ndash" => out.push('–'),
            "hellip" => out.push('…'),
            "copy" => out.push('©'),
            "reg" => out.push('®'),
            "trade" => out.push('™'),
            _ => {
                if let Some(num) = entity.strip_prefix('#') {
                    let cp = if let Some(hex) = num.strip_prefix('x').or(num.strip_prefix('X')) {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        num.parse::<u32>().ok()
                    };
                    if let Some(cp) = cp {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                            rest = &after[semi + 1..];
                            continue;
                        }
                    }
                }
                out.push('&');
            }
        }
        if semi > 0 {
            rest = &after[semi + 1..];
        } else {
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_title() {
        let html = "<html><head><title>My &amp; Page</title></head><body>hi</body></html>";
        assert_eq!(extract_title(html), Some("My & Page".to_string()));
        assert_eq!(extract_title("<html><body>x</body></html>"), None);
        assert_eq!(extract_title("<title>  </title>"), None);
    }

    #[test]
    fn converts_headings_and_paragraphs() {
        let html = "<h1>Title</h1><p>First para.</p><h2>Sub</h2><p>Second.</p>";
        let md = html_to_markdown(html);
        assert!(md.contains("# Title"));
        assert!(md.contains("First para."));
        assert!(md.contains("## Sub"));
        assert!(md.contains("Second."));
    }

    #[test]
    fn converts_links() {
        let html = r#"<p>See <a href="https://example.com">example</a> now.</p>"#;
        let md = html_to_markdown(html);
        assert!(md.contains("[example](https://example.com)"), "got: {md}");
    }

    #[test]
    fn converts_lists() {
        let html = "<ul><li>one</li><li>two</li></ul><ol><li>first</li><li>second</li></ol>";
        let md = html_to_markdown(html);
        assert!(md.contains("- one"), "got: {md}");
        assert!(md.contains("- two"), "got: {md}");
        assert!(md.contains("1. first"), "got: {md}");
        assert!(md.contains("2. second"), "got: {md}");
    }

    #[test]
    fn converts_nested_lists() {
        let html = "<ul><li>outer<ul><li>inner</li></ul></li></ul>";
        let md = html_to_markdown(html);
        assert!(md.contains("- outer"), "got: {md}");
        assert!(md.contains("  - inner"), "got: {md}");
    }

    #[test]
    fn strips_script_and_style() {
        let html = "<style>.x{color:red}</style><script>var a = 1;</script><p>Keep me.</p>";
        let md = html_to_markdown(html);
        assert!(md.contains("Keep me."));
        assert!(!md.contains("color"), "got: {md}");
        assert!(!md.contains("var a"), "got: {md}");
    }

    #[test]
    fn strips_nav_footer_aside() {
        let html = "<nav>menu</nav><footer>foot</footer><aside>side</aside><main>body text</main>";
        let md = html_to_markdown(html);
        assert!(md.contains("body text"));
        assert!(!md.contains("menu"), "got: {md}");
        assert!(!md.contains("foot"), "got: {md}");
        assert!(!md.contains("side"), "got: {md}");
    }

    #[test]
    fn converts_code_blocks() {
        let html = "<pre><code>fn main() {\n    println!(\"hi\");\n}</code></pre>";
        let md = html_to_markdown(html);
        assert!(md.contains("fn main()"), "got: {md}");
        assert!(md.contains("println!"), "got: {md}");
    }

    #[test]
    fn converts_inline_formatting() {
        let html = "<p><strong>bold</strong> and <em>italic</em> and <code>code</code></p>";
        let md = html_to_markdown(html);
        assert!(md.contains("**bold**"), "got: {md}");
        assert!(md.contains("*italic*"), "got: {md}");
        assert!(md.contains("`code`"), "got: {md}");
    }

    #[test]
    fn converts_tables() {
        let html = "<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>";
        let md = html_to_markdown(html);
        assert!(md.contains("| A |"), "got: {md}");
        assert!(md.contains("| 1 |"), "got: {md}");
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(decode_entities("a &amp; b"), "a & b");
        assert_eq!(decode_entities("&lt;tag&gt;"), "<tag>");
        assert_eq!(decode_entities("&#65;&#x42;"), "AB");
        assert_eq!(decode_entities("100&nbsp;yes"), "100 yes");
        assert_eq!(decode_entities("no entities"), "no entities");
    }

    #[test]
    fn handles_empty_input() {
        assert_eq!(html_to_markdown(""), "");
        assert_eq!(html_to_markdown("<html><body></body></html>").trim(), "");
    }

    #[test]
    fn handles_unclosed_tags() {
        let html = "<p>para one<p>para two";
        let md = html_to_markdown(html);
        assert!(md.contains("para one"), "got: {md}");
        assert!(md.contains("para two"), "got: {md}");
    }

    #[test]
    fn converts_images() {
        let html = r#"<img src="/img.png" alt="Pic">"#;
        let md = html_to_markdown(html);
        assert!(md.contains("![Pic](/img.png)"), "got: {md}");
    }
}