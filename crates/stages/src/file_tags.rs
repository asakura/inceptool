//! A subset of [identify](https://github.com/pre-commit/identify)'s file tags,
//! for matching pre-commit's `types`, `types_or` and `exclude_types`.
//!
//! Tags come from the file's name and extension, its first bytes (a NUL byte
//! makes it `binary`, a `#!` line names its interpreter when the name gave no
//! language) and its mode bits. When the file cannot be read, only the name
//! counts and the file is taken to be text.

use crate::path_utils::basename;

use std::{
    fs::{self, File},
    io::Read as _,
    path::Path,
};

/// How many leading bytes are inspected for NUL bytes and a shebang.
const SNIFF_LEN: u64 = 1024;

/// Tags every file may carry, whatever its name.
const GENERIC: &[&str] = &[
    "file",
    "text",
    "binary",
    "executable",
    "non-executable",
    "symlink",
    "directory",
];

/// Extensions (lowercase, no dot) and the tags they imply.
const BY_EXTENSION: &[(&str, &[&str])] = &[
    ("sh", &["shell"]),
    ("bash", &["shell", "bash"]),
    ("zsh", &["shell", "zsh"]),
    ("ksh", &["shell", "ksh"]),
    ("toml", &["toml"]),
    ("yaml", &["yaml"]),
    ("yml", &["yaml"]),
    ("json", &["json"]),
    ("md", &["markdown"]),
    ("markdown", &["markdown"]),
    ("rs", &["rust"]),
    ("py", &["python"]),
    ("pyi", &["python", "pyi"]),
    ("ipynb", &["jupyter", "json"]),
    ("js", &["javascript"]),
    ("mjs", &["javascript"]),
    ("cjs", &["javascript"]),
    ("ts", &["ts"]),
    ("tsx", &["tsx"]),
    ("jsx", &["jsx"]),
    ("go", &["go"]),
    ("c", &["c"]),
    ("h", &["c", "header"]),
    ("cc", &["c++"]),
    ("cpp", &["c++"]),
    ("hpp", &["c++", "header"]),
    ("nix", &["nix"]),
    ("html", &["html"]),
    ("css", &["css"]),
    ("xml", &["xml"]),
    ("sql", &["sql"]),
    ("lua", &["lua"]),
    ("rb", &["ruby"]),
    ("pl", &["perl"]),
    ("java", &["java"]),
    ("tf", &["terraform"]),
    ("txt", &["plain-text"]),
];

/// Extensions known to be binary, for when the content cannot be read.
const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "ico", "pdf", "zip", "gz", "tar", "xz", "bz2", "zst", "woff",
    "woff2", "ttf", "otf", "so", "a", "o", "wasm", "exe", "dll",
];

/// Whole file names and the tags they imply.
const BY_NAME: &[(&str, &[&str])] = &[
    ("Cargo.lock", &["toml"]),
    ("Dockerfile", &["dockerfile"]),
    ("Makefile", &["makefile"]),
    (".bashrc", &["shell", "bash"]),
    (".zshrc", &["shell", "zsh"]),
    (".envrc", &["shell", "bash"]),
];

/// Shebang interpreters (by basename, version suffix stripped) and their tags.
const BY_INTERPRETER: &[(&str, &[&str])] = &[
    ("sh", &["shell"]),
    ("dash", &["shell"]),
    ("bash", &["shell", "bash"]),
    ("zsh", &["shell", "zsh"]),
    ("ksh", &["shell", "ksh"]),
    ("python", &["python"]),
    ("node", &["javascript"]),
    ("ruby", &["ruby"]),
    ("perl", &["perl"]),
    ("lua", &["lua"]),
];

/// Returns whether some file can carry `tag`, so a hook naming any other tag
/// (which would silently never match) can be reported.
#[must_use = "discards whether the tag is one that files can carry"]
pub fn is_known(tag: &str) -> bool {
    GENERIC.contains(&tag)
        || [BY_EXTENSION, BY_NAME, BY_INTERPRETER]
            .iter()
            .flat_map(|table| table.iter())
            .any(|(_, tags)| tags.contains(&tag))
}

/// Returns the tags of `file_path`, a path relative to `root`.
///
/// A file that cannot be read is text with only its name's tags.
#[must_use = "discards the file's tags, leaving no way to apply types filters"]
pub fn tags_for(root: &Path, file_path: &str) -> Vec<&'static str> {
    let full = root.join(file_path);
    let mut tags = vec!["file"];

    let named = tags_from_name(file_path);
    let head = read_head(&full);

    let binary = head.as_ref().map_or_else(
        || has_binary_extension(file_path),
        |bytes| bytes.contains(&0),
    );
    tags.push(if binary { "binary" } else { "text" });

    if fs::symlink_metadata(&full).is_ok_and(|m| m.is_symlink()) {
        tags.push("symlink");
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        match fs::metadata(&full) {
            Ok(m) if m.permissions().mode() & 0o111 != 0 => tags.push("executable"),
            Ok(_) => tags.push("non-executable"),
            Err(_) => {}
        }
    }

    tags.extend_from_slice(&named);

    if named.is_empty()
        && !binary
        && let Some(bytes) = &head
    {
        tags.extend_from_slice(&tags_from_shebang(bytes));
    }

    tags
}

/// Tags implied by the file name and extension alone.
fn tags_from_name(file_path: &str) -> Vec<&'static str> {
    let mut tags = Vec::new();
    let Some(name) = basename(file_path) else {
        return tags;
    };

    if let Some((_, extra)) = BY_NAME.iter().find(|(n, _)| *n == name) {
        tags.extend_from_slice(extra);
    }

    if let Some((_, ext)) = name.rsplit_once('.') {
        let ext = ext.to_ascii_lowercase();
        if let Some((_, extra)) = BY_EXTENSION.iter().find(|(e, _)| *e == ext) {
            tags.extend_from_slice(extra);
        }
    }

    tags
}

/// Tags implied by a `#!` first line, following `env` to the real interpreter.
fn tags_from_shebang(head: &[u8]) -> Vec<&'static str> {
    let Some(rest) = head.strip_prefix(b"#!") else {
        return Vec::new();
    };
    let line = rest.split(|b| *b == b'\n').next().unwrap_or_default();
    let Ok(line) = str::from_utf8(line) else {
        return Vec::new();
    };

    let mut words = line.split_whitespace();
    let mut program = words.next().and_then(basename);
    if program == Some("env") {
        program = words
            .find(|w| !w.starts_with('-') && !w.contains('='))
            .and_then(basename);
    }
    let Some(program) = program else {
        return Vec::new();
    };

    let program = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');

    BY_INTERPRETER
        .iter()
        .find(|(name, _)| *name == program)
        .map_or_else(Vec::new, |(_, tags)| tags.to_vec())
}

fn has_binary_extension(file_path: &str) -> bool {
    basename(file_path)
        .and_then(|n| n.rsplit_once('.'))
        .is_some_and(|(_, ext)| BINARY_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Reads up to [`SNIFF_LEN`] leading bytes, or `None` when that fails.
fn read_head(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(SNIFF_LEN)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use std::io;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
    }

    /// Tags of a nonexistent file: by name alone.
    fn named(path: &str) -> Vec<&'static str> {
        tags_for(Path::new("/nonexistent-root"), path)
    }

    #[rstest]
    #[case::shell("scripts/run.sh", "shell")]
    #[case::toml("Cargo.toml", "toml")]
    #[case::rust("src/main.rs", "rust")]
    #[case::case_insensitive("SCRIPT.SH", "shell")]
    #[case::by_name(".envrc", "shell")]
    #[case::generic("README", "file")]
    #[case::unreadable_is_text("README", "text")]
    #[case::binary_extension("logo.PNG", "binary")]
    #[case::jupyter("nb.ipynb", "jupyter")]
    fn has_tag(#[case] path: &str, #[case] tag: &str) {
        assert!(named(path).contains(&tag));
    }

    #[rstest]
    #[case::rust_is_not_shell("src/main.rs", "shell")]
    #[case::rust_is_not_toml("src/main.rs", "toml")]
    #[case::no_extension("shell", "shell")]
    #[case::binary_is_not_text("logo.png", "text")]
    fn lacks_tag(#[case] path: &str, #[case] tag: &str) {
        assert!(!named(path).contains(&tag));
    }

    #[rstest]
    #[case::sh("#!/bin/sh\necho\n", "shell")]
    #[case::env_bash("#!/usr/bin/env bash\n", "bash")]
    #[case::env_dash_s("#!/usr/bin/env -S python3 -u\n", "python")]
    #[case::versioned("#!/usr/bin/python3.12\n", "python")]
    fn shebang_tags_an_extensionless_file(
        #[case] content: &str,
        #[case] tag: &str,
    ) -> Result<(), TestError> {
        let dir = tempfile::TempDir::new()?;
        fs::write(dir.path().join("tool"), content)?;

        assert!(tags_for(dir.path(), "tool").contains(&tag));

        Ok(())
    }

    #[rstest]
    fn shebang_does_not_override_the_extension() -> Result<(), TestError> {
        let dir = tempfile::TempDir::new()?;
        fs::write(dir.path().join("a.rs"), "#!/bin/sh\n")?;

        assert!(!tags_for(dir.path(), "a.rs").contains(&"shell"));

        Ok(())
    }

    #[rstest]
    fn nul_byte_makes_a_file_binary() -> Result<(), TestError> {
        let dir = tempfile::TempDir::new()?;
        fs::write(dir.path().join("blob"), b"ab\0cd")?;

        let tags = tags_for(dir.path(), "blob");
        assert!(tags.contains(&"binary"));
        assert!(!tags.contains(&"text"));

        Ok(())
    }

    #[cfg(unix)]
    #[rstest]
    fn mode_bits_tag_executable() -> Result<(), TestError> {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::TempDir::new()?;
        let path = dir.path().join("run");
        fs::write(&path, "x")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;

        assert!(tags_for(dir.path(), "run").contains(&"executable"));

        Ok(())
    }

    #[rstest]
    #[case::from_extension("toml", true)]
    #[case::from_interpreter("perl", true)]
    #[case::generic("binary", true)]
    #[case::made_up("no-such-tag", false)]
    fn known_tags(#[case] tag: &str, #[case] expected: bool) {
        assert_eq!(is_known(tag), expected);
    }
}
