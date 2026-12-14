//! Filename / path sanitisation (ТЗ §2.5: safe paths; §5.1: no traversal).

/// NTFS/Windows reserved device names (case-insensitive, with or without extension).
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Characters forbidden in Windows filenames (control chars + shell/NTFS specials).
const FORBIDDEN: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Sanitise a server- or user-provided filename. Never panics; always returns a
/// non-empty, traversal-free, single-component name.
///
/// Rules:
/// - strip directory components (both `/` and `\`);
/// - drop `..` segments and control characters (incl. NUL, DEL);
/// - replace forbidden chars with `_`;
/// - reject/repair reserved device names (CON.txt → CON_.txt);
/// - trim trailing dots/spaces (Windows);
/// - cap length at 120 chars preserving extension;
/// - fall back to `download` if nothing survives.
pub fn sanitize_filename(input: &str) -> String {
    // 1. Take the last path component (both separators, so `..\..\evil` and
    //    `C:\evil` collapse to a single name).
    let last = input
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or("")
        .trim();

    // 2. Remove control chars and forbidden chars.
    let mut cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_control() || FORBIDDEN.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();

    // 3. Windows dislikes trailing dots/spaces on a component.
    while cleaned.ends_with('.') || cleaned.ends_with(' ') {
        cleaned.pop();
    }

    // 4. Reserved device names: `CON`, `con.txt`, `AUX.tar.gz` → insert `_` stem.
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        cleaned.insert(0, '_');
        // re-trim in case we created "_."
        while cleaned.ends_with('.') || cleaned.ends_with(' ') {
            cleaned.pop();
        }
    }

    // 5. Empty result → neutral fallback.
    if cleaned.is_empty() {
        return "download".to_string();
    }

    // 6. Length cap (255 is the usual FS limit; keep headroom for suffixes).
    const MAX: usize = 120;
    if cleaned.len() > MAX {
        let rebuilt = match cleaned.rfind('.') {
            Some(i) if i > 0 && cleaned.len() - i <= 16 => {
                let (head, ext) = cleaned.split_at(i);
                let cut = floor_char_boundary(head, MAX.saturating_sub(ext.len()));
                format!("{}{}", &head[..cut], ext)
            }
            _ => {
                let cut = floor_char_boundary(&cleaned, MAX);
                cleaned[..cut].to_string()
            }
        };
        cleaned = rebuilt;
    }

    // 7. Absolute-path / traversal leftovers (defence in depth).
    if cleaned == "." || cleaned == ".." {
        return "download".to_string();
    }
    cleaned
}

/// Build a safe relative save path under `download_dir` from a filename.
/// Rejects absolute inputs and `..` traversal: the result is always a single
/// safe component (subdirs can be added by explicit, validated API later).
pub fn sanitize_save_path(download_dir: &str, filename: &str) -> Result<String, String> {
    let dir = download_dir.trim();
    if dir.is_empty() {
        return Err("empty download directory".into());
    }
    // The caller's base dir must not itself traverse (basic sanity).
    if dir.split(['/', '\\']).any(|seg| seg == "..") {
        return Err("download directory must not contain '..'".into());
    }
    let safe = sanitize_filename(filename);
    Ok(format!(
        "{}/{}",
        dir.trim_end_matches(['/', '\\']),
        safe
    ))
}

/// Largest char boundary ≤ `max` (avoids panics on multi-byte UTF-8).
fn floor_char_boundary(s: &str, max: usize) -> usize {
    if s.len() <= max {
        return s.len();
    }
    let mut i = max;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_traversal() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("..\\..\\evil.exe"), "evil.exe");
        assert_eq!(sanitize_filename("C:\\Users\\me\\report.pdf"), "report.pdf");
        assert_eq!(sanitize_filename("../.."), "download");
        assert_eq!(sanitize_filename(".."), "download");
    }

    #[test]
    fn blocks_absolute_and_dotdot_in_save_path() {
        assert!(sanitize_save_path("/downloads", "..\\..\\x").is_ok());
        assert!(sanitize_save_path("/downloads", "").is_ok()); // becomes "download"
        assert!(sanitize_save_path("", "a.txt").is_err());
        assert!(sanitize_save_path("dl/../dl", "a.txt").is_err());
    }

    #[test]
    fn forbids_special_chars() {
        assert_eq!(sanitize_filename("a<b>c:d|e*f?.txt"), "a_b_c_d_e_f_.txt");
        assert_eq!(sanitize_filename("na\0me.txt"), "na_me.txt");
        assert_eq!(sanitize_filename("line\nbreak.txt"), "line_break.txt");
    }

    #[test]
    fn reserved_names_neutralised() {
        assert_eq!(sanitize_filename("CON"), "_CON");
        assert_eq!(sanitize_filename("con.txt"), "_con.txt");
        assert_eq!(sanitize_filename("aux.tar.gz"), "_aux.tar.gz");
        assert_eq!(sanitize_filename("lpt9.doc"), "_lpt9.doc");
        assert_eq!(sanitize_filename("console.txt"), "console.txt"); // NOT reserved
    }

    #[test]
    fn trailing_dots_spaces_trimmed() {
        assert_eq!(sanitize_filename("file.txt..."), "file.txt");
        assert_eq!(sanitize_filename("file.txt   "), "file.txt");
    }

    #[test]
    fn length_capped_preserving_ext() {
        let long = format!("{}.exe", "a".repeat(500));
        let out = sanitize_filename(&long);
        assert!(out.len() <= 120);
        assert!(out.ends_with(".exe"));
    }

    #[test]
    fn empty_fallback() {
        assert_eq!(sanitize_filename(""), "download");
        assert_eq!(sanitize_filename("///"), "download");
        assert_eq!(sanitize_filename("   "), "download");
    }
}
