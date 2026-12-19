use gpui::{prelude::*, *};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::{ops::Range, sync::LazyLock};
use syntect::{
    easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet, util::LinesWithEndings,
};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

#[derive(Default)]
pub struct Block {
    text: String,
    spans: Vec<(Range<usize>, HighlightStyle)>,
    heading: u8,
    code: bool,
    quote: bool,
}

impl Block {
    pub fn render(&self) -> Div {
        div()
            .flex_shrink_0()
            .w_full()
            .when(self.heading > 0, |s| {
                s.font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(match self.heading {
                        1 => 24.,
                        2 => 20.,
                        _ => 16.,
                    }))
                    .mt_1()
            })
            .when(self.quote, |s| {
                s.pl_3()
                    .border_l_1()
                    .border_color(rgb(0x606060))
                    .text_color(rgb(0xbdbdbd))
            })
            .when(self.code, |s| {
                s.font_family("Consolas")
                    .text_size(px(13.))
                    .bg(rgb(0x101010))
                    .p_2()
            })
            .child(StyledText::new(self.text.clone()).with_highlights(self.spans.iter().cloned()))
    }

    fn source(text: String, language: &str) -> Self {
        let mut block = Self {
            text,
            code: true,
            ..Default::default()
        };
        // Skip expensive tokenization for minified sources.
        if language.is_empty() || block.text.lines().any(|line| line.len() > 2048) {
            return block;
        }
        let Some(syntax) = SYNTAXES.find_syntax_by_token(language) else {
            return block;
        };
        let mut highlighter = HighlightLines::new(syntax, &THEMES.themes["base16-ocean.dark"]);
        let mut offset = 0;
        for line in LinesWithEndings::from(&block.text) {
            let Ok(tokens) = highlighter.highlight_line(line, &SYNTAXES) else {
                break;
            };
            for (style, token) in tokens {
                let end = offset + token.len();
                let c = style.foreground;
                if !token.trim().is_empty() {
                    block.spans.push((
                        offset..end,
                        HighlightStyle {
                            color: Some(rgb(u32::from_be_bytes([0, c.r, c.g, c.b])).into()),
                            ..Default::default()
                        },
                    ));
                }
                offset = end;
            }
        }
        block
    }
}

pub fn format(text: String, extension: &str) -> Vec<Block> {
    if !matches!(extension, "md" | "markdown" | "mdown") {
        return vec![Block::source(text, extension)];
    }
    let mut blocks = Vec::new();
    let mut block = Block::default();
    let mut language = String::new();
    let mut lists = Vec::new();
    let (mut bold, mut italic, mut link, mut quote) = (false, false, false, 0usize);
    let flush = |block: &mut Block, blocks: &mut Vec<Block>| {
        if !block.text.is_empty() {
            blocks.push(std::mem::take(block));
        }
    };
    for event in Parser::new_ext(&text, Options::ENABLE_TASKLISTS) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => block.heading = level as u8,
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote = quote.saturating_sub(1),
            Event::Start(Tag::Strong) => bold = true,
            Event::End(TagEnd::Strong) => bold = false,
            Event::Start(Tag::Emphasis) => italic = true,
            Event::End(TagEnd::Emphasis) => italic = false,
            Event::Start(Tag::Link { .. }) => link = true,
            Event::End(TagEnd::Link) => link = false,
            Event::Start(Tag::List(start)) => {
                flush(&mut block, &mut blocks);
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                block
                    .text
                    .push_str(&"  ".repeat(lists.len().saturating_sub(1).min(8)));
                if let Some(Some(n)) = lists.last_mut() {
                    block.text.push_str(&format!("{n}. "));
                    *n += 1;
                } else {
                    block.text.push_str("• ");
                }
            }
            Event::TaskListMarker(done) => block.text.push_str(if done { "☑ " } else { "☐ " }),
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut block, &mut blocks);
                language.clear();
                if let CodeBlockKind::Fenced(info) = kind {
                    language.push_str(info.split_whitespace().next().unwrap_or_default());
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                blocks.push(Block::source(std::mem::take(&mut block).text, &language));
            }
            Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item) => {
                flush(&mut block, &mut blocks)
            }
            Event::SoftBreak => block.text.push(' '),
            Event::HardBreak => block.text.push('\n'),
            Event::Rule => blocks.push(Block {
                text: "────".into(),
                ..Default::default()
            }),
            Event::Text(ref value)
            | Event::Code(ref value)
            | Event::Html(ref value)
            | Event::InlineHtml(ref value) => {
                let inline = matches!(event, Event::Code(_));
                let start = block.text.len();
                block.text.push_str(value);
                block.quote = quote > 0;
                if bold || italic || link || inline {
                    block.spans.push((
                        start..block.text.len(),
                        HighlightStyle {
                            font_weight: bold.then_some(FontWeight::BOLD),
                            font_style: italic.then_some(FontStyle::Italic),
                            color: (inline || link)
                                .then(|| rgb(if inline { 0xe9bb80 } else { 0x87bffa }).into()),
                            ..Default::default()
                        },
                    ));
                }
            }
            _ => {}
        }
        // Avoid building thousands of GPUI elements from pathological markup.
        if blocks.len() >= 512 {
            return vec![Block::source(text, "")];
        }
    }
    flush(&mut block, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::format;
    #[test]
    fn markdown_keeps_unicode_and_highlights_fences() {
        let blocks = format(
            "# Title\n\n**café** and `x`\n\n- item\n\n```rust\nfn main() {}\n```".into(),
            "md",
        );
        assert_eq!(blocks[0].heading, 1);
        assert_eq!(blocks[1].text, "café and x");
        assert_eq!(blocks[1].spans[0].0, 0..5);
        assert_eq!(blocks[2].text, "• item");
        assert!(blocks[3].code && !blocks[3].spans.is_empty());
    }
    #[test]
    fn unknown_and_long_sources_are_preserved() {
        for (text, ext) in [("abc".into(), "unknown"), ("x".repeat(4096), "rs")] {
            let blocks = format(text.clone(), ext);
            assert_eq!(blocks[0].text, text);
            assert!(blocks[0].spans.is_empty());
        }
    }
}
