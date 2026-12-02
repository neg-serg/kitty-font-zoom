#![forbid(unsafe_code)]

mod env;
mod json;
mod kitty_font_zoom;
mod proc;
mod text;

fn main() {
    kitty_font_zoom::entry();
}

#[cfg(test)]
mod tests {
    use super::json::Json;
    use super::text;

    #[test]
    fn reads_active_window_pid_forms() {
        let numeric = Json::parse(br#"{"pid":1234}"#).unwrap();
        assert_eq!(numeric.get("pid").unwrap().raw_or_empty(), "1234");

        let string = Json::parse(br#"{"pid":"4321"}"#).unwrap();
        assert_eq!(string.get("pid").unwrap().raw_or_empty(), "4321");
    }

    #[test]
    fn empty_pid_matches_jq_empty_filter() {
        for document in [
            br#"{"pid":null}"#.as_slice(),
            br#"{"pid":false}"#.as_slice(),
        ] {
            let parsed = Json::parse(document).unwrap();
            assert_eq!(parsed.get("pid").unwrap().raw_or_empty(), "");
        }
    }

    #[test]
    fn basename_preserves_coreutils_spelling() {
        assert_eq!(
            text::basename(b"/usr/bin/kitty-font-zoom"),
            b"kitty-font-zoom"
        );
        assert_eq!(text::basename(b"kitty-font-zoom"), b"kitty-font-zoom");
        assert_eq!(text::basename(b"/"), b"/");
    }
}
