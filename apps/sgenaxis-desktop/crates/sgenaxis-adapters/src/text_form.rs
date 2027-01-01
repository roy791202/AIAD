//! What an edited text keeps of the file it replaces. An editor of the UI gives every line
//! ending as LF, so the file has to say which ones it has.

/// The largest text that is edited here.
pub const MAX_TEXT_BYTES: usize = 1_048_576;

const BOM: char = '\u{feff}';

/// The line endings and the byte order mark of a UTF-8 text. For a new file: LF and none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextForm {
    bom: bool,
    crlf: bool,
}

impl TextForm {
    /// The error says why the file cannot be edited here.
    pub fn of(bytes: &[u8]) -> Result<Self, String> {
        let text = text(bytes, MAX_TEXT_BYTES, "1 MB")?;
        let lines = text.matches('\n').count();
        let crlf = text.matches("\r\n").count();
        if text.matches('\r').count() != crlf || (crlf != 0 && crlf != lines) {
            return Err("檔案混用不同的換行格式，不能在這裡編輯。".into());
        }
        Ok(Self {
            bom: text.starts_with(BOM),
            crlf: crlf != 0,
        })
    }

    /// `edited` in this form.
    pub fn apply(self, edited: &str) -> Result<String, String> {
        let mut out = edited.replace("\r\n", "\n");
        if out.contains('\r') {
            return Err("內容有無法辨識的換行字元，沒有寫入。".into());
        }
        if self.crlf {
            out = out.replace('\n', "\r\n");
        }
        if self.bom && !out.starts_with(BOM) {
            out.insert(0, BOM);
        }
        text(out.as_bytes(), MAX_TEXT_BYTES, "1 MB")?;
        Ok(out)
    }
}

/// The text of a file that has at most `most` bytes, which the user reads as `size`.
pub(crate) fn text<'a>(bytes: &'a [u8], most: usize, size: &str) -> Result<&'a str, String> {
    if bytes.len() > most {
        return Err(too_large(size));
    }
    if bytes.contains(&0) {
        return Err("這是二進位檔，不能在這裡編輯。".into());
    }
    std::str::from_utf8(bytes).map_err(|_| "檔案不是 UTF-8 文字，不能在這裡編輯。".into())
}

pub(crate) fn too_large(size: &str) -> String {
    format!("檔案太大（超過 {size}），不能在這裡編輯。")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn again(file: &[u8], edited: &str) -> Vec<u8> {
        TextForm::of(file)
            .unwrap()
            .apply(edited)
            .unwrap()
            .into_bytes()
    }

    #[test]
    fn line_endings_and_mark_stay() {
        // What an editor gives for each of them is the text with LF and with the mark.
        for (file, edited, expected) in [
            ("a\nb\n", "a\nc\n", "a\nc\n"),
            ("a\r\nb\r\n", "a\nc\n", "a\r\nc\r\n"),
            ("a\r\nb", "a\nc", "a\r\nc"),
            ("a\r\nb\r\n", "a\r\nc\r\n", "a\r\nc\r\n"),
            ("a\nb\n", "a\r\nc\r\n", "a\nc\n"),
            ("a", "a\nb", "a\nb"),
            ("", "a\n", "a\n"),
            ("a\r\n", "", ""),
            ("\u{feff}a\r\n", "b\n", "\u{feff}b\r\n"),
            ("\u{feff}a\n", "\u{feff}b\n", "\u{feff}b\n"),
            ("中文\r\n", "中文😀\n", "中文😀\r\n"),
        ] {
            let found = again(file.as_bytes(), edited);
            assert_eq!(found, expected.as_bytes(), "{file:?} {edited:?}");
        }
    }

    #[test]
    fn what_cannot_be_kept_is_refused() {
        for (file, why) in [
            (&b"a\0b"[..], "二進位"),
            (b"\xff\xfea\0", "二進位"),
            (b"\xa4\xa4\xa4\xe5\n", "UTF-8"),
            (b"a\r\nb\n", "換行"),
            (b"a\nb\r\n", "換行"),
            (b"a\rb", "換行"),
            (b"a\r\r\n", "換行"),
        ] {
            let refused = TextForm::of(file).unwrap_err();
            assert!(refused.contains(why), "{file:?}: {refused}");
        }
        let form = TextForm::default();
        assert!(form.apply("a\0").unwrap_err().contains("二進位"));
        assert!(form.apply("a\rb").unwrap_err().contains("換行"));
    }

    #[test]
    fn the_size_has_a_limit() {
        let most = vec![b'a'; MAX_TEXT_BYTES];
        assert!(TextForm::of(&most).is_ok());
        let more = [&most[..], b"a"].concat();
        assert!(TextForm::of(&more).unwrap_err().contains("1 MB"));
        let form = TextForm::default();
        assert!(form.apply(&"a".repeat(MAX_TEXT_BYTES)).is_ok());
        assert!(form.apply(&"a".repeat(MAX_TEXT_BYTES + 1)).is_err());
        // As it would be written.
        let crlf = TextForm::of(b"\r\n").unwrap();
        assert!(crlf.apply(&"\n".repeat(MAX_TEXT_BYTES / 2)).is_ok());
        assert!(crlf.apply(&"\n".repeat(MAX_TEXT_BYTES / 2 + 1)).is_err());
    }
}
