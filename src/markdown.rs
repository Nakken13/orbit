//! Markdown as blocks of styled words, for documents and later for prompts, previews and handoffs.
//! Nothing is interpreted beyond this: HTML stays text, and an image is a link that is never fetched.

use std::sync::Arc;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// Longest words of one block, in bytes, and most lines of it: a longer one is cut into several, so that
/// what is in view can be laid out alone.
pub const PIECE: usize = 2000;
pub const PIECE_LINES: usize = 40;
/// Deepest quote or list that is still indented.
pub const DEEPEST: u8 = 6;

/// Longest address that is kept: a longer one is never opened.
const ADDRESS: usize = 2048;
/// Between the cells of a row.
const CELL: char = '\t';

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub struck: bool,
    pub code: bool,
    /// Shared by the spans of one link, which can be thousands.
    pub link: Option<Arc<str>>,
}

impl Span {
    /// Other words that look the same.
    fn styled(&self, text: &str) -> Self {
        let Self { bold, italic, struck, code, ref link, .. } = *self;
        Self { text: text.to_owned(), bold, italic, struck, code, link: link.clone() }
    }

    fn looks_like(&self, o: &Self) -> bool {
        (self.bold, self.italic, self.struck, self.code) == (o.bold, o.italic, o.struck, o.code)
            && self.link == o.link
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bullet,
    Number(u64),
    Task(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Paragraph,
    Heading(u8),
    Item(Mark),
    Code,
    /// Of a table. Its cells are parted by tabs, see [`Block::cells`].
    Row {
        head: bool,
    },
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: Kind,
    /// Lists around this one.
    pub depth: u8,
    /// Quotes around it.
    pub quote: u8,
    /// Goes on with the block before it, which was cut.
    pub joined: bool,
    pub spans: Vec<Span>,
}

impl Block {
    pub fn cells(&self) -> Vec<Vec<Span>> {
        let mut cells = vec![Vec::new()];
        for span in &self.spans {
            for (i, part) in span.text.split(CELL).enumerate() {
                if i > 0 {
                    cells.push(Vec::new());
                }
                if !part.is_empty() {
                    let last = cells.len() - 1;
                    cells[last].push(span.styled(part));
                }
            }
        }
        cells
    }
}

#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    open: Option<Block>,
    /// The next number of each open list, `None` for one with bullets.
    lists: Vec<Option<u64>>,
    quotes: usize,
    bold: usize,
    italic: usize,
    struck: usize,
    links: Vec<Option<Arc<str>>>,
    head: bool,
    cell: usize,
    /// The block of a footnote is open and waits for its words.
    noted: bool,
}

fn capped(n: usize) -> u8 {
    n.min(DEEPEST.into()) as u8
}

impl Reader {
    fn begin(&mut self, kind: Kind) {
        self.end();
        let depth = match kind {
            Kind::Item(_) => capped(self.lists.len().saturating_sub(1)),
            _ => capped(self.lists.len()),
        };
        let quote = capped(self.quotes);
        self.open = Some(Block { kind, depth, quote, joined: false, spans: Vec::new() });
    }

    /// Keeps the open block if it says something.
    fn end(&mut self) {
        let Some(mut b) = self.open.take() else { return };
        if b.kind == Kind::Code
            && let Some(last) = b.spans.last_mut()
            && last.text.ends_with('\n')
        {
            last.text.pop();
        }
        let task = matches!(b.kind, Kind::Item(_) | Kind::Row { .. });
        if task || b.spans.iter().any(|s| !s.text.trim().is_empty()) {
            self.cut(b);
        }
    }

    fn cut(&mut self, whole: Block) {
        let empty = Block { spans: Vec::new(), ..whole.clone() };
        let mut piece = empty.clone();
        let (mut bytes, mut lines) = (0, 0);
        for span in whole.spans {
            let mut rest = span.text.as_str();
            while !rest.is_empty() {
                let (take, full) = fitting(rest, PIECE - bytes, PIECE_LINES - lines);
                if take > 0 {
                    let text = &rest[..take];
                    bytes += take;
                    lines += text.matches('\n').count();
                    piece.spans.push(span.styled(text));
                    rest = &rest[take..];
                }
                if full || (take == 0 && bytes > 0) {
                    let next = Block { joined: true, ..empty.clone() };
                    self.blocks.push(std::mem::replace(&mut piece, next));
                    (bytes, lines) = (0, 0);
                }
            }
        }
        if !piece.spans.is_empty() || !piece.joined {
            self.blocks.push(piece);
        }
    }

    fn write(&mut self, text: &str, code: bool) {
        if self.open.is_none() {
            // Words of a tight list item after a list inside it.
            self.begin(Kind::Paragraph);
        }
        let Some(b) = &mut self.open else { return };
        let mut span = Span {
            text: String::new(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            struck: self.struck > 0,
            code,
            link: self.links.last().cloned().flatten(),
        };
        if let Some(last) = b.spans.last_mut()
            && last.looks_like(&span)
        {
            last.text.push_str(text);
            return;
        }
        span.text.push_str(text);
        b.spans.push(span);
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => {
                // The first one of a list item is the text of the item itself.
                let item =
                    matches!(&self.open, Some(b) if matches!(b.kind, Kind::Item(_)) && b.spans.is_empty());
                // Nor does the one of a footnote, which says its name first.
                if !item && !std::mem::take(&mut self.noted) {
                    self.begin(Kind::Paragraph);
                }
            }
            Tag::Heading { level, .. } => self.begin(Kind::Heading(level as u8)),
            Tag::BlockQuote(_) => {
                self.end();
                self.quotes += 1;
            }
            Tag::CodeBlock(_) => self.begin(Kind::Code),
            Tag::HtmlBlock => self.begin(Kind::Paragraph),
            Tag::FootnoteDefinition(name) => {
                self.begin(Kind::Paragraph);
                self.write(&format!("[^{name}]: "), false);
                self.noted = true;
            }
            Tag::List(first) => {
                self.end();
                self.lists.push(first);
            }
            Tag::Item => {
                let mark = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        let mark = Mark::Number(*n);
                        *n = n.saturating_add(1);
                        mark
                    }
                    _ => Mark::Bullet,
                };
                self.begin(Kind::Item(mark));
            }
            Tag::Table(_) => self.end(),
            Tag::TableHead => {
                self.head = true;
                self.row();
            }
            Tag::TableRow => self.row(),
            Tag::TableCell => {
                if self.cell > 0 {
                    self.write(&CELL.to_string(), false);
                }
                self.cell += 1;
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.struck += 1,
            Tag::Link { dest_url, .. } => self.link(&dest_url),
            Tag::Image { dest_url, .. } => {
                self.link(&dest_url);
                self.write("Image: ", false);
            }
            _ => {}
        }
    }

    fn link(&mut self, address: &str) {
        self.links.push((address.len() < ADDRESS).then(|| address.into()));
    }

    fn row(&mut self) {
        self.begin(Kind::Row { head: self.head });
        self.cell = 0;
    }

    fn stop(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::Item
            | TagEnd::TableRow => self.end(),
            TagEnd::TableHead => {
                self.end();
                self.head = false;
            }
            TagEnd::BlockQuote(_) => {
                self.end();
                self.quotes = self.quotes.saturating_sub(1);
            }
            TagEnd::List(_) => {
                self.end();
                self.lists.pop();
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.struck = self.struck.saturating_sub(1),
            TagEnd::Link | TagEnd::Image => {
                self.links.pop();
            }
            _ => {}
        }
    }
}

/// How many bytes of `text` still fit, cut after a line or a word where it can, and whether the block is full.
fn fitting(text: &str, bytes: usize, lines: usize) -> (usize, bool) {
    let by_lines = text.match_indices('\n').nth(lines.saturating_sub(1)).map(|(at, _)| at + 1);
    let end = by_lines.unwrap_or(text.len());
    if end <= bytes {
        return (end, by_lines.is_some());
    }
    let mut end = bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];
    let natural = head.rfind('\n').or_else(|| head.rfind(' ')).map(|at| at + 1);
    (natural.unwrap_or(end), true)
}

/// Anything can be read: what Markdown does not know is text.
pub fn parse(text: &str) -> Vec<Block> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        // Without it a footnote would be taken for the address of a link, and not be shown.
        | Options::ENABLE_FOOTNOTES;
    let mut r = Reader::default();
    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(tag) => r.start(tag),
            Event::End(tag) => r.stop(tag),
            Event::Text(t) => r.write(&t, false),
            Event::Html(t) | Event::InlineHtml(t) => r.write(&t, false),
            Event::Code(t) => r.write(&t, true),
            Event::FootnoteReference(name) => r.write(&format!("[^{name}]"), false),
            Event::SoftBreak => r.write(" ", false),
            Event::HardBreak => r.write("\n", false),
            Event::Rule => {
                r.begin(Kind::Rule);
                r.blocks.extend(r.open.take());
            }
            Event::TaskListMarker(done) => {
                if let Some(b) = &mut r.open {
                    b.kind = Kind::Item(Mark::Task(done));
                }
            }
            _ => {}
        }
    }
    r.end();
    r.blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(b: &Block) -> String {
        b.spans.iter().map(|s| s.text.as_str()).collect()
    }

    fn sample() -> Vec<Block> {
        parse(include_str!("../tests/fixtures/sample.md"))
    }

    fn find<'a>(blocks: &'a [Block], what: &str) -> &'a Block {
        blocks.iter().find(|b| words(b).contains(what)).unwrap_or_else(|| panic!("{what}"))
    }

    fn span<'a>(blocks: &'a [Block], what: &str) -> &'a Span {
        blocks.iter().flat_map(|b| &b.spans).find(|s| s.text == what).unwrap_or_else(|| panic!("{what}"))
    }

    #[test]
    fn headings_paragraphs_and_emphasis() {
        let b = sample();
        assert_eq!(find(&b, "Release plan").kind, Kind::Heading(1));
        assert_eq!(find(&b, "Steps").kind, Kind::Heading(2));
        assert_eq!(find(&b, "version two").kind, Kind::Paragraph);
        assert!(span(&b, "version two").bold);
        assert!(span(&b, "care").italic);
        assert!(span(&b, "haste").struck);
        assert!(span(&b, "cargo test").code);
    }

    #[test]
    fn lists_and_task_lists_keep_depth_and_state() {
        let b = sample();
        let item = |what| {
            let b = find(&b, what);
            (b.kind.clone(), b.depth)
        };
        assert_eq!(item("Write the tests"), (Kind::Item(Mark::Bullet), 0));
        assert_eq!(item("Renderer"), (Kind::Item(Mark::Number(2)), 1));
        assert_eq!(item("Draft"), (Kind::Item(Mark::Task(true)), 0));
        assert_eq!(item("Review"), (Kind::Item(Mark::Task(false)), 0));
    }

    #[test]
    fn code_quotes_tables_and_rules() {
        let b = sample();
        assert_eq!(find(&b, "fn main").kind, Kind::Code);
        assert_eq!(words(find(&b, "fn main")), "fn main() {}");
        assert_eq!(find(&b, "stays a quote").quote, 1);
        assert_eq!(find(&b, "Area").kind, Kind::Row { head: true });
        assert_eq!(find(&b, "Images").kind, Kind::Row { head: false });
        assert_eq!(find(&b, "Images").cells().len(), 2);
        assert!(b.iter().any(|b| b.kind == Kind::Rule));
    }

    #[test]
    fn links_keep_their_address_and_images_are_not_fetched() {
        let b = sample();
        assert_eq!(span(&b, "specification").link.as_deref(), Some("https://example.com/spec"));
        let image = span(&b, "Image: logo");
        assert_eq!(image.link.as_deref(), Some("https://example.com/logo.png"));
    }

    #[test]
    fn html_and_scripts_are_text() {
        let b = sample();
        assert!(words(find(&b, "alert")).contains("<script>alert(1)</script>"));
        assert!(words(find(&b, "in it.")).contains("<b>HTML</b>"));
    }

    #[test]
    fn what_has_no_form_of_its_own_stays_readable() {
        let b = parse("Term[^1]\n\n[^1]: note\n\nTwo  \nlines and\na soft break");
        assert!(words(&b[0]).contains("[^1]"));
        assert_eq!(words(b.last().unwrap()), "Two\nlines and a soft break");
        assert!(parse("").is_empty());
        assert!(parse("\n \n").is_empty());
    }

    #[test]
    fn no_block_is_too_large_to_lay_out_in_one_frame() {
        let code = format!("```\n{}```\n", "x\n".repeat(1000));
        let paragraph = "word ".repeat(100_000);
        for text in [code, paragraph, "y".repeat(200_000)] {
            let blocks = parse(&text);
            assert!(blocks.len() > 1);
            for b in &blocks {
                let s = words(b);
                assert!(s.len() <= PIECE && s.lines().count() <= PIECE_LINES, "{} bytes", s.len());
            }
            let all: String = blocks.iter().map(words).collect();
            assert!(all.len() >= text.trim_matches(['`', '\n', ' ']).len() * 9 / 10);
        }
    }

    #[test]
    fn a_link_is_kept_once_however_many_spans_it_has() {
        let blocks = parse(&format!("[{}](https://example.com/a)", "a*b*".repeat(50)));
        let links: Vec<_> = blocks[0].spans.iter().map(|s| s.link.clone().unwrap()).collect();
        assert!(links.len() > 40);
        assert!(links.iter().all(|l| std::sync::Arc::ptr_eq(l, &links[0])));
        // One that could never be opened is not kept at all.
        let long = parse(&format!("[a](https://example.com/{})", "x".repeat(3000)));
        assert_eq!(long[0].spans[0].link, None);
    }

    #[test]
    fn deep_nesting_does_not_overflow() {
        let quotes = parse(&format!("{} deep", ">".repeat(20_000)));
        assert!(quotes.iter().all(|b| b.quote <= DEEPEST));
        let lists: String = (0..500).map(|i| format!("{}- a\n", "  ".repeat(i))).collect();
        assert!(parse(&lists).iter().all(|b| b.depth <= DEEPEST));
    }
}
