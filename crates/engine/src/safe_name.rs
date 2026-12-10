// SPDX-License-Identifier: MIT OR Apache-2.0
//! File names built from names a person typed (a template, an exported frame).
//!
//! Windows treats `CON`, `NUL`, `COM1`, `LPT¹`… (with or without an extension) as devices, not
//! files, and silently drops trailing dots and spaces. A name like that must never reach the file
//! system as it is, on any platform, because the file would not open on the other one.

/// True when `stem` (the part before the first dot) names a Windows device.
fn is_device_name(stem: &str) -> bool {
    let up = stem.trim_end_matches(' ').to_ascii_uppercase();
    let numbered = |prefix: &str| up.strip_prefix(prefix).is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"));
    matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT")
}

/// `name` as one file name component: the characters Windows forbids become `_`, trailing dots
/// and spaces are dropped, a device name gets a leading `_`, and an empty result is `_`.
pub fn file_component(name: &str) -> String {
    let cleaned: String =
        name.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let trimmed = cleaned.trim_end_matches(['.', ' ']).trim_start();
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    match trimmed {
        "" => "_".to_string(),
        _ if is_device_name(stem) => format!("_{trimmed}"),
        _ => trimmed.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::file_component;

    #[test]
    fn device_names_are_not_used_as_they_are() {
        for bad in ["CON", "nul", "Com1", "LPT9.backup", "aux ", "COM¹", "NUL."] {
            let got = file_component(bad);
            assert!(got.starts_with('_'), "{bad} -> {got}");
        }
    }

    #[test]
    fn ordinary_names_keep_their_characters() {
        assert_eq!(file_component("Intro (v2)"), "Intro (v2)");
        assert_eq!(file_component("console"), "console");
        assert_eq!(file_component("com10"), "com10");
        assert_eq!(file_component("a/b:c"), "a_b_c");
    }

    #[test]
    fn trailing_dots_spaces_and_empty_names_are_fixed() {
        assert_eq!(file_component("title. . "), "title");
        assert_eq!(file_component("..."), "_");
        assert_eq!(file_component(""), "_");
    }
}
