use ammonia::Builder;
use pulldown_cmark::{html, Options, Parser};

/// Render Markdown into sanitized HTML safe for direct embedding.
/// Allows task lists, tables, strikethrough, and fenced code blocks while
/// stripping scripts, event handlers, and unsafe URLs via `ammonia`.
pub fn render_safe_markdown(input: &str) -> String {
    if input.trim().is_empty() {
        return String::new();
    }

    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(input, options);
    let mut raw_html = String::with_capacity(input.len() + 64);
    html::push_html(&mut raw_html, parser);

    let mut builder = Builder::default();
    builder.add_tags(["input"]);
    builder.add_tag_attributes("input", ["type", "disabled", "checked"]);
    builder.add_tag_attributes("code", ["class"]);
    builder.add_tag_attributes("pre", ["class"]);

    builder.clean(&raw_html).to_string()
}
