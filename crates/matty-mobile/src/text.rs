//! Message Markdown into the blocks and spans the app draws.

use matty_markdown::{Alignment, Block, ImageDimensions, Inline};
pub use matty_model::emoji::glyph as emoji;
use matty_model::emoji::{entries, glyph};
use matty_model::links::{self, Mismatch};
use matty_notify::MentionKeys;

use crate::api::rows::{
    ColumnSide, Disguise, EmojiChoice, EmojiTone, ImageTile, RichBlock, Span, WrittenPicture,
};

/// Every standard emoji, in the order Mattermost shows them.
pub fn emoji_choices() -> impl Iterator<Item = EmojiChoice> {
    entries().iter().map(|entry| EmojiChoice {
        name: entry.names[0].to_owned(),
        emoji: entry.glyph.to_owned(),
        words: format!(
            "{} {} {}",
            entry.names.join(" "),
            entry.label,
            entry.tones.join(" ")
        ),
        group: entry.category.to_owned(),
        tones: entry
            .tones
            .iter()
            .filter_map(|name| {
                Some(EmojiTone {
                    name: (*name).to_owned(),
                    emoji: glyph(name)?.to_owned(),
                })
            })
            .collect(),
    })
}

/// What the words of a message can mean on the server it is on.
pub struct Known<'a> {
    /// What mentions the user.
    pub keys: &'a MentionKeys,
    /// Whether the server has its own emoji of that name.
    pub is_custom: &'a dyn Fn(&str) -> bool,
    /// What the channel with that name in its address is called.
    pub channel: &'a dyn Fn(&str) -> Option<String>,
    /// Whether `:)` is an emoji, which the user can turn off.
    pub emoticons: bool,
}

/// Parses `message` as the desktop app does. `picture` finds the one at an
/// address, for the size the message asks for; without one its description
/// shows.
pub fn blocks(
    message: &str,
    known: &Known<'_>,
    picture: &dyn Fn(&str, Option<&ImageDimensions>) -> Option<ImageTile>,
) -> Vec<RichBlock> {
    let (message, sizes) = matty_markdown::image_dimensions(message);
    let source = matty_markdown::rewrite_source(
        &message,
        known.emoticons,
        &|name| emoji(name).is_some() || (known.is_custom)(name),
        &|_| None,
        &|_| None,
        &[],
    );
    let source = matty_markdown::resolve_channel_links(&source, known.channel);
    let marks: Vec<String> = known.keys.marks().cloned().collect();
    let source = matty_markdown::mark_words_in_source(&source, &marks);
    let document = matty_markdown::parse_source(&source);
    let mut blocks = Vec::new();
    let reader = Reader {
        keys: known.keys,
        picture: &|url| picture(url, sizes.iter().find(|size| size.url == url)),
    };
    reader.push_blocks(&document.blocks, 0, &mut blocks);
    blocks
}

/// A Markdown document, which names nobody and shows no pictures.
pub fn document(text: &str) -> Vec<RichBlock> {
    let known = Known {
        keys: &MentionKeys::default(),
        is_custom: &|_| false,
        channel: &|_| None,
        emoticons: false,
    };
    blocks(text, &known, &|_, _| None)
}

/// `blocks` as one run of text, for a line that shows a whole message.
pub fn one_line(blocks: Vec<RichBlock>) -> Vec<Span> {
    let spans = linked_line(blocks).into_iter();
    spans.map(|span| Span { url: None, ..span }).collect()
}

/// The same with its links, for a line that is not one to tap itself.
pub fn linked_line(blocks: Vec<RichBlock>) -> Vec<Span> {
    let mut line: Vec<Span> = Vec::new();
    for block in blocks {
        let spans = match block {
            RichBlock::Paragraph { spans }
            | RichBlock::Heading { spans, .. }
            | RichBlock::ListItem { spans, .. } => spans,
            RichBlock::Quote { blocks } => linked_line(blocks),
            RichBlock::Code { code, .. } => vec![Span {
                text: code,
                code: true,
                ..Span::default()
            }],
            RichBlock::Table { rows, .. } => {
                let mut spans = Vec::new();
                for cell in rows.into_iter().flatten() {
                    if !spans.is_empty() {
                        spans.push(Span {
                            text: " ".into(),
                            ..Span::default()
                        });
                    }
                    spans.extend(cell);
                }
                spans
            }
            RichBlock::Pictures { pictures } => pictures
                .into_iter()
                .map(|picture| Span {
                    text: format!("{} ", picture.image.name),
                    ..Span::default()
                })
                .collect(),
            RichBlock::Rule => continue,
        };
        if !line.is_empty() && !spans.is_empty() {
            line.push(Span {
                text: " ".into(),
                ..Span::default()
            });
        }
        line.extend(spans.into_iter().map(|span| Span {
            text: span.text.replace('\n', " "),
            ..span
        }));
    }
    line
}

struct Reader<'a> {
    keys: &'a MentionKeys,
    picture: &'a dyn Fn(&str) -> Option<ImageTile>,
}

impl Reader<'_> {
    fn push_blocks(&self, from: &[Block], depth: i32, out: &mut Vec<RichBlock>) {
        for block in from {
            match block {
                Block::Paragraph(inlines) => self.push_paragraph(inlines, out),
                Block::Heading { level, content } => out.push(RichBlock::Heading {
                    level: i32::from(*level),
                    spans: self.spans(content),
                }),
                Block::CodeBlock { language, code } => out.push(RichBlock::Code {
                    language: language.clone().unwrap_or_default(),
                    code: code.trim_end().to_owned(),
                }),
                Block::BlockQuote(inner) => {
                    let mut blocks = Vec::new();
                    self.push_blocks(inner, 0, &mut blocks);
                    out.push(RichBlock::Quote { blocks });
                }
                Block::List { start, items } => {
                    for (ix, item) in items.iter().enumerate() {
                        let marker = match (item.checked, start) {
                            (Some(true), _) => "☑".to_owned(),
                            (Some(false), _) => "☐".to_owned(),
                            (None, Some(start)) => format!("{}.", start + ix as u64),
                            (None, None) => "•".to_owned(),
                        };
                        let mut rest = item.blocks.as_slice();
                        let mut blocks = Vec::new();
                        if let Some((Block::Paragraph(inlines), tail)) = rest.split_first() {
                            self.push_paragraph(inlines, &mut blocks);
                            rest = tail;
                        }
                        // Its first line goes next to the marker, and its
                        // pictures under that.
                        let first = blocks.first_mut().and_then(|block| match block {
                            RichBlock::Paragraph { spans } => Some(std::mem::take(spans)),
                            _ => None,
                        });
                        let written = usize::from(first.is_some());
                        out.push(RichBlock::ListItem {
                            depth,
                            marker,
                            spans: first.unwrap_or_default(),
                        });
                        out.extend(blocks.into_iter().skip(written));
                        self.push_blocks(rest, depth + 1, out);
                    }
                }
                Block::Table {
                    alignments,
                    header,
                    rows,
                } => out.push(RichBlock::Table {
                    rows: std::iter::once(header)
                        .chain(rows)
                        .map(|cells| cells.iter().map(|cell| self.spans(cell)).collect())
                        .collect(),
                    sides: alignments
                        .iter()
                        .map(|side| match side {
                            Alignment::None | Alignment::Left => ColumnSide::Start,
                            Alignment::Center => ColumnSide::Center,
                            Alignment::Right => ColumnSide::End,
                        })
                        .collect(),
                }),
                Block::ThematicBreak => out.push(RichBlock::Rule),
            }
        }
    }

    /// A paragraph, and the pictures in it between its lines.
    fn push_paragraph(&self, inlines: &[Inline], out: &mut Vec<RichBlock>) {
        let mut text = Vec::new();
        let mut pictures = Vec::new();
        for inline in inlines {
            if let Some(picture) = self.written_picture(inline) {
                self.push_text(&mut text, out);
                pictures.push(picture);
                continue;
            }
            // What only keeps two pictures apart is not a line of its own.
            if text.is_empty() && is_blank(inline) {
                continue;
            }
            if !pictures.is_empty() {
                let pictures = std::mem::take(&mut pictures);
                out.push(RichBlock::Pictures { pictures });
            }
            text.push(inline.clone());
        }
        self.push_text(&mut text, out);
        if !pictures.is_empty() {
            out.push(RichBlock::Pictures { pictures });
        }
    }

    fn push_text(&self, text: &mut Vec<Inline>, out: &mut Vec<RichBlock>) {
        while text.last().is_some_and(is_blank) {
            text.pop();
        }
        if let Some(Inline::Text(first)) = text.first_mut() {
            *first = first.trim_start().to_owned();
        }
        if let Some(Inline::Text(last)) = text.last_mut() {
            *last = last.trim_end().to_owned();
        }
        if !text.is_empty() {
            out.push(RichBlock::Paragraph {
                spans: self.spans(text),
            });
            text.clear();
        }
    }

    /// The picture `inline` is, by itself or as a link.
    fn written_picture(&self, inline: &Inline) -> Option<WrittenPicture> {
        match inline {
            Inline::Image { url, alt, .. } if !url.starts_with("emoji:") => {
                let mut image = (self.picture)(url)?;
                if !alt.is_empty() {
                    image.name.clone_from(alt);
                }
                Some(WrittenPicture {
                    image,
                    url: None,
                    disguise: None,
                })
            }
            Inline::Link { url, children, .. } => match children.as_slice() {
                [only @ Inline::Image { alt, .. }] => Some(WrittenPicture {
                    url: openable(url),
                    disguise: disguise(alt, url),
                    ..self.written_picture(only)?
                }),
                _ => None,
            },
            _ => None,
        }
    }

    fn spans(&self, inlines: &[Inline]) -> Vec<Span> {
        let mut out = Vec::new();
        self.walk(inlines, &Span::default(), &mut out);
        out
    }

    fn walk(&self, inlines: &[Inline], style: &Span, out: &mut Vec<Span>) {
        for inline in inlines {
            let mut s = style.clone();
            match inline {
                Inline::Text(text) => s.text = text.clone(),
                Inline::Code(text) | Inline::Math(text) => {
                    s.text = text.clone();
                    s.code = true;
                }
                Inline::Emphasis(inner) => {
                    s.italic = true;
                    self.walk(inner, &s, out);
                    continue;
                }
                Inline::Strong(inner) => {
                    s.bold = true;
                    self.walk(inner, &s, out);
                    continue;
                }
                Inline::Strikethrough(inner) => {
                    s.strike = true;
                    self.walk(inner, &s, out);
                    continue;
                }
                Inline::Link { url, children, .. } => {
                    if let Some(name) = url.strip_prefix("matty://emoji/") {
                        show_emoji(name, &mut s);
                    } else if url == "mark:" {
                        s.mentions_me = true;
                        self.walk(children, &s, out);
                        continue;
                    } else if let Some(entity) = url.strip_prefix("matty://") {
                        s.mention = true;
                        let (kind, name) = entity.split_once('/').unwrap_or((entity, ""));
                        s.mentions_me = match kind {
                            "special" => self.keys.channel_wide,
                            "user" => std::iter::once(&self.keys.username)
                                .chain(&self.keys.groups)
                                .any(|mine| mine.eq_ignore_ascii_case(name)),
                            _ => false,
                        };
                        let opens = matches!(kind, "user" | "channel" | "hashtag");
                        s.url = opens.then(|| url.clone());
                        self.walk(children, &s, out);
                        continue;
                    } else {
                        s.url = openable(url);
                        let from = out.len();
                        self.walk(children, &s, out);
                        let label: String = out[from..].iter().map(|s| s.text.as_str()).collect();
                        if let Some(sites) = disguise(&label, url) {
                            // A mention inside it goes elsewhere.
                            let same = |span: &&mut Span| span.url.as_ref() == Some(url);
                            for span in out[from..].iter_mut().filter(same) {
                                span.disguise = Some(sites.clone());
                            }
                        }
                        continue;
                    }
                }
                Inline::Image { url, .. } if url.starts_with("emoji:") => {
                    show_emoji(&url["emoji:".len()..], &mut s);
                }
                Inline::Image { url, alt, .. } => {
                    s.text = if alt.is_empty() {
                        url.clone()
                    } else {
                        alt.clone()
                    };
                    // Inside a link it goes where the link goes.
                    if s.url.is_none() {
                        s.url = openable(url);
                        s.disguise = disguise(&s.text, url);
                    }
                }
                Inline::SoftBreak | Inline::HardBreak => s.text = "\n".into(),
            }
            out.push(s);
        }
    }
}

/// Whether `inline` is only space.
fn is_blank(inline: &Inline) -> bool {
    match inline {
        Inline::Text(text) => text.trim().is_empty(),
        Inline::SoftBreak | Inline::HardBreak => true,
        _ => false,
    }
}

/// Makes `span` show the emoji called `name`.
fn show_emoji(name: &str, span: &mut Span) {
    match emoji(name) {
        Some(character) => span.text = character.to_owned(),
        None => {
            span.text = format!(":{name}:");
            span.custom_emoji = Some(name.to_owned());
        }
    }
}

/// The site `label` names and the one `url` goes to, when they differ.
pub fn disguise(label: &str, url: &str) -> Option<Disguise> {
    let Mismatch { shown, real } = links::mismatch(label, url)?;
    Some(Disguise { shown, real })
}

/// `url` when a tap may open it: a web page, an email or a phone number. Anyone can write a
/// link, and other schemes can act inside other apps on the phone.
pub fn openable(url: &str) -> Option<String> {
    let (scheme, _) = url.split_once(':')?;
    ["http", "https", "mailto", "tel"]
        .iter()
        .any(|safe| scheme.eq_ignore_ascii_case(safe))
        .then(|| url.to_owned())
}
