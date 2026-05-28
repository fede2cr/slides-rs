//! Supported languages for `slides` code-block execution.
//!
//! Mirrors `slides/internal/code/languages.go`. The placeholders
//! `<file>`, `<name>`, and `<path>` are substituted by the executor in
//! Step 6.

use std::collections::HashMap;
use std::sync::OnceLock;

/// A runnable language entry: file extension plus the command
/// pipeline used to execute it.
#[derive(Debug, Clone)]
pub struct Language {
    pub extension: &'static str,
    /// One or more commands. Each inner `Vec` is `[program, args...]`.
    pub commands: Vec<Vec<&'static str>>,
}

/// Lookup table of supported language identifiers to runnable [`Language`]s.
pub fn languages() -> &'static HashMap<&'static str, Language> {
    static MAP: OnceLock<HashMap<&'static str, Language>> = OnceLock::new();
    MAP.get_or_init(build)
}

fn build() -> HashMap<&'static str, Language> {
    use Language as L;
    let mut m: HashMap<&'static str, Language> = HashMap::new();

    let single = |program: &'static str| -> Vec<Vec<&'static str>> {
        vec![vec![program, "<file>"]]
    };

    m.insert("bash", L { extension: "sh", commands: single("bash") });
    m.insert("zsh", L { extension: "zsh", commands: single("zsh") });
    m.insert("fish", L { extension: "fish", commands: single("fish") });
    m.insert("elixir", L { extension: "exs", commands: single("elixir") });
    m.insert("go", L { extension: "go", commands: vec![vec!["go", "run", "<file>"]] });
    m.insert("javascript", L { extension: "js", commands: single("node") });
    m.insert("lua", L { extension: "lua", commands: single("lua") });
    m.insert("ruby", L { extension: "rb", commands: single("ruby") });
    m.insert("ocaml", L { extension: "ml", commands: single("ocaml") });
    m.insert("python", L { extension: "py", commands: single("python") });
    m.insert("perl", L { extension: "pl", commands: single("perl") });
    m.insert(
        "rust",
        L {
            extension: "rs",
            commands: vec![
                vec!["rustc", "<file>", "-o", "<path>/<name>.run"],
                vec!["<path>/<name>.run"],
            ],
        },
    );
    m.insert("java", L { extension: "java", commands: single("java") });
    m.insert("julia", L { extension: "jl", commands: single("julia") });
    m.insert(
        "cpp",
        L {
            extension: "cpp",
            commands: vec![
                vec!["g++", "-std=c++20", "-o", "<path>/<name>.run", "<file>"],
                vec!["<path>/<name>.run"],
            ],
        },
    );
    m.insert("swift", L { extension: "swift", commands: single("swift") });
    m.insert("dart", L { extension: "dart", commands: single("dart") });
    m.insert("v", L { extension: "v", commands: vec![vec!["v", "run", "<file>"]] });
    m.insert(
        "scala",
        L { extension: "sc", commands: vec![vec!["scala-cli", "run", "<file>"]] },
    );
    m.insert("haskell", L { extension: "hs", commands: single("runghc") });

    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_languages_present() {
        let map = languages();
        // Spot-check entries that have non-trivial command pipelines.
        let go = map.get("go").expect("go");
        assert_eq!(go.extension, "go");
        assert_eq!(go.commands, vec![vec!["go", "run", "<file>"]]);

        let rust = map.get("rust").expect("rust");
        assert_eq!(rust.extension, "rs");
        assert_eq!(rust.commands.len(), 2);
        assert_eq!(rust.commands[0][0], "rustc");
        assert_eq!(rust.commands[1], vec!["<path>/<name>.run"]);

        let cpp = map.get("cpp").expect("cpp");
        assert_eq!(cpp.extension, "cpp");
        assert!(cpp.commands[0].contains(&"-std=c++20"));
    }

    #[test]
    fn unknown_language_returns_none() {
        assert!(languages().get("brainfuck").is_none());
    }
}
