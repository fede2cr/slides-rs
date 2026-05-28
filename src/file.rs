//! Filesystem helpers.
//!
//! Mirrors `slides/internal/file/file.go`.

use std::path::Path;

/// Returns whether `path` exists and is a regular file (not a directory).
///
/// Equivalent to the Go `file.Exists` helper.
#[allow(dead_code)] // used by tests; kept for parity with slides/internal/file
pub fn exists<P: AsRef<Path>>(path: P) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => !meta.is_dir(),
        Err(_) => false,
    }
}

/// Returns whether the file at `path` has the executable bit set for
/// owner, group, and other (`0o111`).
///
/// On non-Unix platforms this always returns `false`, matching the
/// practical behavior of the Go version (pre-processing is Unix-only).
pub fn is_executable<P: AsRef<Path>>(path: P) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::metadata(path) {
            Ok(meta) => meta.permissions().mode() & 0o111 == 0o111,
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exists_finds_this_source_file() {
        assert!(exists("src/file.rs"));
    }

    #[test]
    fn exists_returns_false_for_missing_file() {
        assert!(!exists("a_file_that_does_not_exist.rs"));
    }

    #[test]
    fn exists_returns_false_for_directory() {
        assert!(!exists("src"));
    }

    #[cfg(unix)]
    #[test]
    fn is_executable_matches_perm_bits() {
        use std::fs::Permissions;
        use std::os::unix::fs::PermissionsExt;

        let cases: &[(u32, bool)] = &[
            (0o101, false),
            (0o111, true),
            (0o644, false),
            (0o666, false),
            (0o777, true),
        ];

        for (perm, expected) in cases {
            let tmp = tempfile::Builder::new()
                .prefix("slides-")
                .tempfile()
                .expect("create temp file");
            std::fs::set_permissions(tmp.path(), Permissions::from_mode(*perm))
                .expect("chmod temp file");
            assert_eq!(
                is_executable(tmp.path()),
                *expected,
                "perm {perm:#o} expected {expected}",
            );
        }
    }
}
