//! Files as text, in whatever encoding they are. New files are UTF-8. An old one keeps the encoding it has, because the program
//! that it comes from may know no other.
//!
//! Which one it is stands nowhere in most files. UTF-8 and UTF-16 can be told from the bytes. What is neither, and has nothing in
//! it that no text has, is read the way old programs on this Windows wrote: in its code page, `Windows-1252` in Western Europe.
//! The bytes can stop showing it when a file is changed. So whoever changes one remembers which it was
//! (`plugins::files`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use windows_sys::Win32::Globalization::{
    GetACP, MB_ERR_INVALID_CHARS, MultiByteToWideChar, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    #[default]
    Utf8,
    /// With three bytes in front that say so. Windows PowerShell and Excel go by them.
    Utf8Marked,
    /// Two bytes for most letters. `big`: the higher byte comes first. `marked`: two bytes in front say so.
    Utf16 { big: bool, marked: bool },
    /// One of the code pages from before Unicode.
    Page(u32),
}

const MARK: &[u8] = "\u{feff}".as_bytes();

/// The code page of old programs on this PC. A Windows that is set to UTF-8 has none, and its old files come from elsewhere.
pub fn old_page() -> u32 {
    match unsafe { GetACP() } {
        65001 => 1252,
        page => page,
    }
}

/// Does no text have this character?
fn odd(c: char) -> bool {
    // Tabs and line ends, a new page, colours for a terminal, and the end mark of DOS.
    c.is_control() && !"\t\n\r\x0c\x1b\x1a".contains(c)
        // Nobody's letter: a line end in UTF-16 that is read the wrong way round.
        || c == '\u{a00}'
}

/// A file as text, and what it takes to write it back. `None`: it is no text, or nobody can say which.
/// If there are zeros in the text, be careful with it. UTF-8 can have them, but it can also be something else that was not recognized.
pub fn read(bytes: &[u8]) -> Option<(String, Encoding)> {
    let as_one = |how: Encoding| {
        let text = how.read(bytes)?;
        (how.is_utf8() || !text.contains(odd)).then_some((text, how))
    };
    match bytes {
        [0xff, 0xfe, ..] => return as_one(Encoding::Utf16 { big: false, marked: true }),
        [0xfe, 0xff, ..] => return as_one(Encoding::Utf16 { big: true, marked: true }),
        _ if bytes.starts_with(MARK) => return as_one(Encoding::Utf8Marked),
        _ => {}
    }
    if bytes.contains(&0) {
        // UTF-16 without its mark: most letters have a 0, and always on the same side. A few have it on the other one, such as `Ā`.
        let zeros = |side| bytes.iter().skip(side).step_by(2).filter(|b| **b == 0).count();
        let most = |here, there| zeros(here) * 4 >= bytes.len() && zeros(here) >= zeros(there) * 4;
        let found = [(1, 0, false), (0, 1, true)].into_iter().find(|(here, there, _)| most(*here, *there));
        if let Some(text) = found.and_then(|(_, _, big)| as_one(Encoding::Utf16 { big, marked: false })) {
            return Some(text);
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Some((text.into(), Encoding::Utf8)),
        Err(_) if bytes.contains(&0) || is_damaged(bytes) => None,
        Err(_) => as_one(Encoding::Page(old_page())),
    }
}

/// UTF-8 in which a few bytes are wrong, such as a log that was cut off in the middle of a letter. In an old code page hardly any
/// two letters look like one of UTF-8, so what has more of those than of the wrong ones is not from there: read as if it were,
/// every æ, ø and å in it would come out wrong.
fn is_damaged(bytes: &[u8]) -> bool {
    let (mut right, mut wrong) = (0, 0);
    for part in bytes.utf8_chunks() {
        right += part.valid().chars().filter(|c| !c.is_ascii()).count();
        wrong += !part.invalid().is_empty() as usize;
    }
    right > wrong
}

fn from_utf16(bytes: &[u8], big: bool) -> Option<String> {
    let (pairs, []) = bytes.as_chunks::<2>() else { return None };
    let pair = |p: &[u8; 2]| if big { u16::from_be_bytes(*p) } else { u16::from_le_bytes(*p) };
    String::from_utf16(&pairs.iter().map(pair).collect::<Vec<_>>()).ok()
}

fn from_page(bytes: &[u8], page: u32) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    let mut wide = vec![0u16; bytes.len()]; // code pages never need more
    let (from, to) = (bytes.len() as i32, wide.len() as i32);
    let n = unsafe {
        MultiByteToWideChar(page, MB_ERR_INVALID_CHARS, bytes.as_ptr(), from, wide.as_mut_ptr(), to).max(0) as usize
    };
    if n == 0 { None } else { String::from_utf16(&wide[..n]).ok() }
}

/// `None`: something in it does not exist in that code page.
fn to_page(text: &str, page: u32) -> Option<Vec<u8>> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut out = vec![0u8; wide.len() * 4];
    let (from, to, mut other) = (wide.len() as i32, out.len() as i32, 0);
    // Without that flag Windows would write something similar instead, and say nothing.
    let n = unsafe {
        WideCharToMultiByte(
            page,
            WC_NO_BEST_FIT_CHARS,
            wide.as_ptr(),
            from,
            out.as_mut_ptr(),
            to,
            std::ptr::null(),
            &mut other,
        )
    };
    out.truncate(n.max(0) as usize);
    (other == 0 && (n > 0 || text.is_empty())).then_some(out)
}

impl Encoding {
    pub fn name(self) -> String {
        match self {
            Encoding::Utf8 | Encoding::Utf8Marked => "UTF-8".into(),
            Encoding::Utf16 { .. } => "UTF-16".into(),
            Encoding::Page(page @ (874 | 1250..=1258)) => format!("Windows-{page}"),
            Encoding::Page(page) => format!("the old code page {page}"),
        }
    }

    pub fn is_utf8(self) -> bool {
        matches!(self, Encoding::Utf8 | Encoding::Utf8Marked)
    }

    /// The text of bytes that are known to be in this encoding. `None`: they are not, after all.
    pub fn read(self, bytes: &[u8]) -> Option<String> {
        let plain = |bytes| std::str::from_utf8(bytes).ok().map(str::to_string);
        match self {
            Encoding::Utf8 => plain(bytes),
            Encoding::Utf8Marked => plain(bytes.strip_prefix(MARK)?),
            Encoding::Utf16 { big, marked } => {
                let mark: &[u8] = if big { b"\xfe\xff" } else { b"\xff\xfe" };
                from_utf16(if marked { bytes.strip_prefix(mark)? } else { bytes }, big)
            }
            Encoding::Page(page) => from_page(bytes, page),
        }
    }

    /// The bytes of `text` in this encoding, its mark included. `Err`: the characters that it does not have.
    pub fn write(self, text: &str) -> Result<Vec<u8>, String> {
        let bytes = match self {
            Encoding::Utf8 => text.as_bytes().to_vec(),
            Encoding::Utf8Marked => [MARK, text.as_bytes()].concat(),
            Encoding::Utf16 { big, marked } => {
                let pair = |unit: u16| if big { unit.to_be_bytes() } else { unit.to_le_bytes() };
                marked.then_some(0xfeff).into_iter().chain(text.encode_utf16()).flat_map(pair).collect()
            }
            Encoding::Page(page) => to_page(text, page).ok_or_else(|| {
                let all: BTreeSet<char> = text.chars().filter(|c| !c.is_ascii()).collect();
                let not_there = all.into_iter().filter(|c| to_page(&c.to_string(), page).is_none());
                not_there.take(10).map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")
            })?,
        };
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "Blåbær på brød\r\nØl – 5 €\r\n";

    #[test]
    fn every_encoding_is_known_again_and_written_back_byte_for_byte() {
        let utf16 = |big, marked| Encoding::Utf16 { big, marked };
        for how in [
            Encoding::Utf8,
            Encoding::Utf8Marked,
            utf16(false, true),
            utf16(true, true),
            utf16(false, false),
            utf16(true, false),
            Encoding::Page(1252),
        ] {
            let bytes = how.write(TEXT).unwrap();
            // On a PC with another code page the last one is another one.
            if how != Encoding::Page(1252) || old_page() == 1252 {
                assert_eq!(read(&bytes), Some((TEXT.into(), how)));
            }
        }
        // Not from our own code: these are the bytes.
        assert_eq!(Encoding::Page(1252).write("på 5 €").unwrap(), b"p\xe5 5 \x80");
        assert_eq!(utf16(false, true).write("på").unwrap(), b"\xff\xfep\0\xe5\0");
        assert_eq!(from_page(b"p\xe5 5 \x80", 1252).unwrap(), "på 5 €");
        for how in [Encoding::Utf8, Encoding::Utf8Marked, utf16(true, true), Encoding::Page(1252)] {
            let empty = how.write("").unwrap();
            assert_eq!(read(&empty).unwrap().0, "", "{how:?}");
        }
    }

    /// Who knows the encoding does not have to go by the bytes, and can write it down.
    #[test]
    fn what_the_bytes_do_not_show_is_read_by_what_is_known() {
        let utf16 = |big, marked| Encoding::Utf16 { big, marked };
        // Plain ASCII in the old one. The other two have too few letters from around here to be seen as what they are.
        for (how, text) in [
            (Encoding::Page(1252), "Cafe costs 10\r\n"),
            (Encoding::Page(1252), "Ã¸"),
            (Encoding::Page(1252), ""),
            (utf16(false, false), "Имя: Анна\r\n"),
            (utf16(true, false), "Имя: Анна\r\n"),
        ] {
            let bytes = how.write(text).unwrap();
            assert_ne!(read(&bytes).map(|(_, found)| found), Some(how), "{text:?}");
            assert_eq!(how.read(&bytes).as_deref(), Some(text), "{how:?}");
            let kept = serde_json::to_string(&how).unwrap();
            assert_eq!(serde_json::from_str::<Encoding>(&kept).unwrap(), how, "{kept}");
        }
        assert_eq!(utf16(false, true).read(b"\xfe\xff\0a"), None);
    }

    /// Without its mark it can only be told by its zeros. Too few of them, or as many on the other side, and it does not count as that.
    #[test]
    fn utf16_without_a_mark_is_told_by_where_most_zeros_are() {
        for big in [false, true] {
            let how = Encoding::Utf16 { big, marked: false };
            for (text, known) in [
                ("Name: Āda\r\n", true),
                ("mappe\r\n├── plan.txt\r\n└── oppgaver.txt\r\n", true),
                ("──────────\r\nNavn\r\n──────────\r\n", false),
                ("Имя: Анна\r\n", false),
            ] {
                let bytes = how.write(text).unwrap();
                assert_eq!(read(&bytes) == Some((text.into(), how)), known, "{text:?} {big}");
                // Then not as UTF-16 the wrong way round either. As UTF-8 it has zeros in it.
                let zeros = read(&bytes).is_none_or(|(text, how)| how == Encoding::Utf8 && text.contains('\0'));
                assert!(known || zeros, "{text:?} {big}");
            }
        }
    }

    #[test]
    fn what_is_no_text_is_not_taken_for_one() {
        let picture = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\x90\0\0\x01\x2c\x08\x06";
        for bytes in [
            &picture[..],
            b"PK\x03\x04\x14\0\x06\0\x08\0\0\0!\0\xdf\xa4\xd2lZ\x01",
            b"\xff\xfe\0\x01\xff",
            // Half a letter, and half a pair of them.
            b"\xff\xfea\0b",
            b"\xff\xfea\0\x3d\xd8",
            // Not a letter in Windows-1252.
            b"gr\x9dnn\x81",
            b"\xff\xd8\xff\xe1\x02\x03 a photo without a zero",
        ] {
            assert_eq!(read(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn a_damaged_file_is_not_taken_for_an_old_one() {
        let whole = "første linje på norsk, så én til: å".as_bytes();
        let cut_off = &whole[..whole.len() - 1];
        let one_wrong = [TEXT.as_bytes(), b"\xe5 ", TEXT.as_bytes()].concat();
        assert_eq!((read(cut_off), read(&one_wrong)), (None, None));
        // Many old letters, and two that happen to look like one of UTF-8.
        let old = Encoding::Page(1252).write("på brødet lå det smør: Ã¸").unwrap();
        assert!(old_page() != 1252 || read(&old).unwrap().0.starts_with("på brødet"));
    }

    #[test]
    fn what_an_old_encoding_does_not_have_is_named_and_not_replaced_by_something_similar() {
        // Windows would make `->` or `=` or a plain letter of these.
        assert_eq!(Encoding::Page(1252).write("a → b ≤ ā €").unwrap_err(), "`ā`, `→`, `≤`");
        assert!(Encoding::Utf16 { big: false, marked: true }.write("a → 😀").is_ok());
    }
}
