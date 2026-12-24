//! The one page of the app, put together from `page/` when the app starts. Its security policy names each script and style in it by
//! its hash, so nothing else can run there.

use super::http::Answer;
use crate::http::base64;
use harewire_core::proc::sha256;

const FRAME: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/page/page.html"));
/// (part, file, text) in the order of `page/parts.txt`. Made by build.rs.
const PARTS: &[(&str, &str, &str)] = &include!(concat!(env!("OUT_DIR"), "/parts.rs"));

pub struct Page {
    html: String,
    policy: String,
}

/// The files of one part, one after the other. Browsers count a line end as LF, whatever git made of it, and so must the hash.
fn joined(part: &str) -> String {
    let files = PARTS.iter().filter(|(p, ..)| *p == part).map(|(.., text)| text.replace("\r\n", "\n"));
    files.collect::<Vec<_>>().join("\n")
}

/// Put the parts in their places, in one go: what looks like a place inside of a part stays as it is.
fn filled(frame: &str, parts: &[(&str, &str)]) -> String {
    let (mut out, mut rest) = (String::new(), frame);
    while let Some(at) = rest.find('%') {
        out += &rest[..at];
        rest = &rest[at..];
        let (name, text) = parts.iter().find(|(name, _)| rest.starts_with(name)).unwrap_or(&("%", "%"));
        out += text;
        rest = &rest[name.len()..];
    }
    out + rest
}

/// The hashes of everything between `<tag …>` and `</tag>`.
fn hashes(html: &str, tag: &str) -> Vec<String> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}"));
    let (mut all, mut rest) = (vec![], html);
    while let Some(at) = rest.find(&open) {
        rest = &rest[at..];
        let begin = rest.find('>').map_or(rest.len(), |n| n + 1);
        let text = &rest[begin..];
        let end = text.find(&close).unwrap_or(text.len());
        let hex = sha256(&text.as_bytes()[..end]);
        let bytes: Vec<u8> = (0..32).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect();
        all.push(format!("'sha256-{}'", base64(&bytes)));
        rest = &text[end..];
    }
    all
}

impl Page {
    pub fn new() -> Result<Page, String> {
        // As in the mock-up: both scripts are strict, whatever their first file says.
        let strict = |part: &str| format!("\"use strict\";\n{}", joined(part));
        Page::of(&FRAME.replace("\r\n", "\n"), &joined("css"), &strict("scene"), &strict("app"))
    }

    fn of(frame: &str, css: &str, scene: &str, app: &str) -> Result<Page, String> {
        for (name, text) in [("css", css), ("scene", scene), ("app", app)] {
            let small = text.to_ascii_lowercase();
            if let Some(bad) = ["</script", "<!--", "</style"].iter().find(|bad| small.contains(**bad)) {
                return Err(format!(
                    "the page cannot be put together: there is `{bad}` in {name}, which would end it early"
                ));
            }
        }
        let fill = |policy| filled(frame, &[("%CSP%", policy), ("%CSS%", css), ("%SCENE%", scene), ("%APP%", app)]);
        let html = fill("");
        let policy = format!(
            "default-src 'none'; script-src {}; style-src {}; img-src data:; worker-src blob:; connect-src 'self'; base-uri 'none'; \
             form-action 'none'; require-trusted-types-for 'script'; trusted-types scene",
            hashes(&html, "script").join(" "),
            hashes(&html, "style").join(" ")
        );
        // Browsers do not take the word about frames from inside the page, and complain about it. So that one is only in the header.
        Ok(Page { html: fill(&policy), policy: format!("{policy}; frame-ancestors 'none'") })
    }

    pub fn answer(&self) -> Answer {
        Answer {
            status: 200,
            kind: "text/html; charset=utf-8",
            more: format!("Content-Security-Policy: {}\r\n", self.policy),
            body: self.html.clone().into_bytes(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_real_page_fits_together() {
        let page = Page::new().unwrap();
        for left in ["%CSP%", "%CSS%", "%SCENE%", "%APP%", "\r"] {
            assert!(
                !FRAME.contains(left) || left == "\r" || !page.html.contains(left),
                "{left:?} is still in the page"
            );
        }
        assert!(!page.html.contains('\r'));
        assert!(page.html.contains("Content-Security-Policy"), "the page has no place for its policy");
    }

    #[test]
    fn every_script_and_style_is_named_by_its_hash_and_parts_cannot_open_others() {
        let frame =
            "<meta content=\"%CSP%\"><style>%CSS%</style><script id=\"a\">%SCENE%</script>\n<script>%APP%</script> 5%";
        let page = Page::of(frame, "a{width:50%}", "let x = '%APP%';", "go()").unwrap();
        assert!(
            page.html.contains("let x = '%APP%';") && page.html.ends_with("<script>go()</script> 5%"),
            "{}",
            page.html
        );
        // printf 'go()' | openssl dgst -sha256 -binary | base64
        assert!(page.policy.contains("'sha256-5KYv+PUboo5h+0+YAtGRPbwv5d/QxzHslP4YGnUaxRw='"), "{}", page.policy);
        assert_eq!(page.policy.matches("sha256-").count(), 3);
        // All of it, so that nobody loosens a rule without saying so here.
        let bare: Vec<_> = page.policy.split(' ').filter(|word| !word.starts_with("'sha256-")).collect();
        let whole = concat!(
            "default-src 'none'; script-src style-src img-src data:; worker-src blob:; connect-src 'self'; base-uri 'none'; ",
            "form-action 'none'; require-trusted-types-for 'script'; trusted-types scene; frame-ancestors 'none'"
        );
        assert_eq!(bare.join(" "), whole);
        assert!(page.html.contains("trusted-types scene\"><style>"));
        for bad in ["</SCRIPT>", "<!-- x"] {
            assert!(Page::of(frame, "", bad, "").is_err(), "{bad}");
        }
    }
}
