//! Formatted text, kept as HTML.
//!
//! The HTML is cleaned when it's saved and again when it's read, since a
//! column may hold what something other than the panel wrote.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use ammonia::{Builder, UrlRelative};

use crate::resource::{picture::Picture, Field, Kind};

/// What the editor can make, and the common spellings of the same things.
/// Anything else is dropped.
const TAGS: [&str; 18] = [
    "a",
    "b",
    "blockquote",
    "br",
    "code",
    "del",
    "div",
    "em",
    "h1",
    "h2",
    "h3",
    "i",
    "li",
    "ol",
    "p",
    "pre",
    "strong",
    "ul",
];

static CLEANER: LazyLock<Builder<'static>> = LazyLock::new(cleaner);

/// The same, letting through pictures the panel stored.
static WITH_PICTURES: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let mut cleaner = cleaner();
    cleaner
        .add_tags(["img"])
        .add_tag_attributes("img", ["src", "width", "height"])
        // A picture's address is relative, so relative addresses have to get
        // as far as the filter, which turns them away from links.
        .url_relative(UrlRelative::PassThrough)
        .attribute_filter(addresses)
        // The editor's captions aren't kept, so drop their text too.
        .add_clean_content_tags(["figcaption"]);
    cleaner
});

fn addresses<'u>(element: &str, attribute: &str, value: &'u str) -> Option<Cow<'u, str>> {
    let keep = match (element, attribute) {
        ("a", "href") => {
            let lower = value.to_ascii_lowercase();
            ["http:", "https:", "mailto:"]
                .iter()
                .any(|scheme| lower.starts_with(scheme))
        }
        ("img", "src") => Picture::at(value).is_some(),
        ("img", "width" | "height") => value.bytes().all(|b| b.is_ascii_digit()),
        _ => true,
    };
    keep.then_some(Cow::Borrowed(value))
}

fn cleaner() -> Builder<'static> {
    let mut cleaner = Builder::new();
    cleaner
        .tags(HashSet::from(TAGS))
        .generic_attributes(HashSet::new())
        .tag_attributes(HashMap::from([("a", HashSet::from(["href"]))]))
        .url_schemes(HashSet::from(["http", "https", "mailto"]))
        .url_relative(UrlRelative::Deny)
        // A link leaves the panel in a new tab, without a way back into it.
        .set_tag_attribute_value("a", "target", "_blank")
        .link_rel(Some("noopener noreferrer nofollow"));
    cleaner
}

/// `html` with only the formatting the editor offers left in it.
pub(crate) fn clean(html: &str) -> String {
    CLEANER.clean(html).to_string()
}

impl Field {
    /// `html` with only what this field allows left in it.
    pub(crate) fn clean_html(&self, html: &str) -> String {
        if !self.pictures {
            return clean(html);
        }
        without_empty_images(&WITH_PICTURES.clean(html).to_string())
    }
}

/// Drop each `<img>` whose address was refused. After cleaning, an `<img>` holds
/// only an address and numbers, so the next `>` ends it.
fn without_empty_images(html: &str) -> String {
    let mut parts = html.split("<img");
    let mut kept = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (attributes, rest) = part.split_once('>').unwrap_or((part, ""));
        if attributes.contains(" src=\"") {
            kept.push_str("<img");
            kept.push_str(attributes);
            kept.push('>');
        }
        kept.push_str(rest);
    }
    kept
}

/// The words of some HTML, one block to a line.
pub(crate) fn plain_text(html: &str) -> String {
    let mut lines = clean(html);
    for end in [
        "<br>",
        "</blockquote>",
        "</div>",
        "</h1>",
        "</h2>",
        "</h3>",
        "</li>",
        "</p>",
        "</pre>",
    ] {
        lines = lines.replace(end, &format!("{end}\n"));
    }
    // Only entities are left once the tags are gone, and `&` goes last so it
    // doesn't make new ones.
    Builder::empty()
        .clean(&lines)
        .to_string()
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

impl Field {
    /// Formatted text, edited with a toolbar and stored as HTML in a text
    /// column. Hidden from the table.
    ///
    /// Only the formatting the editor offers is kept: headings, bold, italic,
    /// strikethrough, links, quotes, code and lists.
    ///
    /// ```ignore
    /// Field::rich_text("body")
    /// ```
    pub fn rich_text(key: &str) -> Self {
        Self::new(key, Kind::RichText).hide_on_index()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: &str = "/admin/pictures/posts/body/ab12/image.png";

    fn with_pictures(html: &str) -> String {
        Field::rich_text("body").pictures().clean_html(html)
    }

    #[test]
    fn keeps_only_pictures_the_panel_stored() {
        let own = format!("<img src=\"{PICTURE}\" width=\"40\" height=\"30\">");
        assert_eq!(with_pictures(&own), own);
        // Unless the field didn't ask for pictures.
        assert_eq!(Field::rich_text("body").clean_html(&own), "");
        for other in [
            "<img src=\"https://evil.test/track.gif\">",
            "<img src=\"//evil.test/track.gif\">",
            "<img src=\"data:image/png;base64,AAAA\">",
            "<img src=\"javascript:alert(1)\">",
            "<img src=\"/admin/api/resources/users\">",
            "<img src=x onerror=alert(1)>",
            "<img alt=\"a > b\">",
            "<img>",
        ] {
            assert_eq!(with_pictures(&format!("a{other}b")), "ab", "{other}");
        }
        assert_eq!(
            with_pictures(&format!(
                "<img src=\"{PICTURE}\" onerror=\"alert(1)\" width=\"x\" style=\"a\">"
            )),
            format!("<img src=\"{PICTURE}\">")
        );
    }

    /// What the editor wraps a picture in goes, its caption included.
    #[test]
    fn unwraps_the_editors_pictures() {
        let written = format!(
            "<div><figure data-trix-attachment=\"{{}}\" class=\"attachment\">\
             <img src=\"{PICTURE}\"><figcaption>cat.png 3 KB</figcaption></figure></div>"
        );
        assert_eq!(
            with_pictures(&written),
            format!("<div><img src=\"{PICTURE}\"></div>")
        );
    }

    #[test]
    fn letting_pictures_in_lets_nothing_else_in() {
        for attack in [
            "<a href=\"javascript:alert(1)\">x</a>",
            "<a href=\"/admin\">x</a>",
            "<a href=\"//evil.test\">x</a>",
            "<a href=\" JAVASCRIPT:alert(1)\">x</a>",
        ] {
            assert!(!with_pictures(attack).contains("href"), "{attack}");
        }
        assert!(with_pictures("<a href=\"HTTPS://example.test\">x</a>").contains("href"));
        let script = with_pictures("<script>alert(1)</script><svg onload=alert(1)>");
        assert!(!script.contains("alert"), "{script}");
    }

    /// Ways of getting a script to run, none of which may survive.
    #[test]
    fn nothing_that_could_run_survives() {
        for attack in [
            "<script>alert(1)</script>",
            "<SCRIPT SRC=//evil.test/x.js></SCRIPT>",
            "<scr<script>ipt>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "<svg onload=alert(1)><circle/></svg>",
            "<svg><script>alert(1)</script></svg>",
            "<iframe src=\"https://evil.test\"></iframe>",
            "<object data=\"x.swf\"></object><embed src=\"x.swf\">",
            "<form action=\"https://evil.test\"><input name=p><button>go</button></form>",
            "<div onclick=\"alert(1)\">x</div>",
            "<div ONMOUSEOVER=alert(1)>x</div>",
            "<a href=\"javascript:alert(1)\">x</a>",
            "<a href=\"JaVaScRiPt:alert(1)\">x</a>",
            "<a href=\"&#106;avascript:alert(1)\">x</a>",
            "<a href=\"java\tscript:alert(1)\">x</a>",
            "<a href=\"data:text/html,<script>alert(1)</script>\">x</a>",
            "<a href=\"vbscript:msgbox(1)\">x</a>",
            "<style>body{background:url(javascript:alert(1))}</style>",
            "<div style=\"background:url(javascript:alert(1))\">x</div>",
            "<math><mtext><table><mglyph><style><img src=x onerror=alert(1)>",
            "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\">",
            "<meta http-equiv=\"refresh\" content=\"0;url=javascript:alert(1)\">",
            "<base href=\"https://evil.test/\">",
            "<!--<img src=x onerror=alert(1)>-->",
        ] {
            let safe = clean(attack).to_ascii_lowercase();
            for danger in [
                "<script",
                "<img",
                "<svg",
                "<iframe",
                "<object",
                "<embed",
                "<form",
                "<input",
                "<style",
                "<meta",
                "<base",
                "<math",
                "onerror",
                "onload",
                "onclick",
                "onmouseover",
                "javascript:",
                "vbscript:",
                "data:",
                "style=",
            ] {
                assert!(!safe.contains(danger), "{attack:?} became {safe:?}");
            }
        }
    }

    #[test]
    fn what_the_editor_makes_is_kept() {
        let written = "<h1>Title</h1><div><strong>bold</strong> <em>it</em> <del>no</del><br>\
                       next</div><blockquote>said</blockquote><pre>code()</pre>\
                       <ul><li>one</li></ul><ol><li>two</li></ol>";
        assert_eq!(clean(written), written);
    }

    #[test]
    fn links_are_kept_but_cannot_reach_back() {
        let link = clean("<a href=\"https://example.test/a?b=1\" target=\"_self\" id=\"x\">go</a>");
        assert_eq!(
            link,
            "<a href=\"https://example.test/a?b=1\" target=\"_blank\" \
             rel=\"noopener noreferrer nofollow\">go</a>"
        );
        assert!(clean("<a href=\"mailto:a@example.test\">m</a>").contains("href=\"mailto:"));
        // A relative link would point into the app itself.
        assert!(!clean("<a href=\"/admin\">x</a>").contains("href"));
    }

    #[test]
    fn reads_as_plain_text() {
        assert_eq!(
            plain_text(
                "<h1>Title</h1><div>a &amp; b &lt;c&gt;<br>d&nbsp;e</div><ul><li>f</li></ul>"
            ),
            "Title\na & b <c>\nd e\nf"
        );
        assert_eq!(plain_text("<div><br></div>"), "");
        assert_eq!(plain_text("<script>alert(1)</script>"), "");
        // Text that looks like an entity stays text.
        assert_eq!(plain_text("<div>&amp;lt;</div>"), "&lt;");
    }
}
