//! A small highlighter for the snippets agents write. It knows strings,
//! comments, numbers and common keywords. A full grammar engine would add
//! several megabytes to a portable app.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Plain,
    Comment,
    Keyword,
    String,
    Number,
    Name,
    Added,
    Removed,
}

struct Rules {
    comment: &'static [&'static str],
    block: bool,
    quotes: &'static str,
    /// Quotes that can continue on the next line.
    multiline: &'static str,
    escape: Option<char>,
    keywords: &'static str,
    shell: bool,
}
const CODE: Rules = Rules {
    comment: &["//"],
    block: true,
    quotes: "\"'`",
    multiline: "`",
    escape: Some('\\'),
    keywords: " abstract as async await base bool boolean break case catch char class const continue crate default defer do double dyn else enum export extends extern false final finally float fn for foreach from func function get go if impl implements import in instanceof int interface internal is let long loop match mod move mut namespace new nil null number of override package private protected pub public readonly ref return sealed self Self set static string struct super switch this throw trait true try type typeof undefined unsafe use using var virtual void where while with yield ",
    shell: false,
};
const PYTHON: Rules = Rules {
    comment: &["#"],
    block: false,
    quotes: "\"'",
    multiline: "",
    keywords: " and as assert async await break class continue def del elif else end except False finally for from global if import in is lambda module None nonlocal not or pass raise require return self then True try unless while with yield ",
    ..CODE
};
const DATA: Rules = Rules {
    keywords: " true false null yes no on off ",
    ..PYTHON
};
const SQL: Rules = Rules {
    comment: &["--"],
    quotes: "\"'",
    multiline: "'",
    escape: None,
    keywords: " add alter and as asc begin by case commit constraint create cross default delete desc distinct drop else end exists foreign from full group having if in index inner insert into is join key left like limit not null offset on or order outer primary references returning right rollback select set table then union unique update values view when where with ",
    ..CODE
};
const SHELL: Rules = Rules {
    comment: &["#"],
    block: false,
    quotes: "\"'",
    multiline: "\"'",
    keywords: " case do done elif else esac fi for foreach function if in param return then try catch while ",
    shell: true,
    ..CODE
};
const POWERSHELL: Rules = Rules {
    escape: Some('`'),
    ..SHELL
};
const BATCH: Rules = Rules {
    comment: &["REM ", "rem ", "::"],
    quotes: "\"",
    multiline: "",
    escape: None,
    ..SHELL
};

fn rules(language: &str) -> Option<&'static Rules> {
    Some(match language {
        "rust" | "rs" | "js" | "jsx" | "javascript" | "mjs" | "ts" | "tsx" | "typescript" | "c"
        | "h" | "cpp" | "c++" | "cc" | "cs" | "csharp" | "c#" | "java" | "kotlin" | "kt"
        | "swift" | "go" | "php" | "dart" | "scala" | "css" | "scss" | "less" | "jsonc"
        | "json5" | "json" | "groovy" | "proto" | "wgsl" | "glsl" | "hlsl" => &CODE,
        "python" | "py" | "ruby" | "rb" => &PYTHON,
        "yaml" | "yml" | "toml" | "ini" | "env" | "dockerfile" | "docker" | "properties" => &DATA,
        "sql" | "postgres" | "postgresql" | "tsql" | "mysql" | "sqlite" => &SQL,
        "sh" | "bash" | "zsh" | "fish" | "shell" | "console" => &SHELL,
        "powershell" | "pwsh" | "ps1" => &POWERSHELL,
        "bat" | "batch" | "cmd" => &BATCH,
        _ => return None,
    })
}

struct Output(Vec<(Token, String)>);
impl Output {
    fn push(&mut self, token: Token, text: &str) {
        match self.0.last_mut() {
            Some((last, body)) if *last == token => body.push_str(text),
            _ if text.is_empty() => {}
            _ => self.0.push((token, text.into())),
        }
    }
}

pub(super) fn highlight(language: &str, text: &str) -> Vec<(Token, String)> {
    let text = text.replace("\r\n", "\n").replace('\t', "    ");
    let mut out = Output(vec![]);
    if matches!(language, "diff" | "patch") {
        for line in text.split_inclusive('\n') {
            let token = match line.as_bytes() {
                [b'+', b'+', b'+', ..] | [b'-', b'-', b'-', ..] => Token::Comment,
                [b'+', ..] => Token::Added,
                [b'-', ..] => Token::Removed,
                [b'@', b'@', ..] => Token::Name,
                _ => Token::Plain,
            };
            out.push(token, line);
        }
        return out.0;
    }
    let Some(rules) = rules(language) else {
        out.push(Token::Plain, &text);
        return out.0;
    };
    let mut rest = text.as_str();
    let mut before = '\n';
    // A shell colors the word that starts a command.
    let mut command = rules.shell;
    while let Some(c) = rest.chars().next() {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let boundary = !word(before);
        let (token, len) = if (before.is_whitespace() || !rules.shell)
            && rules.comment.iter().any(|s| rest.starts_with(s))
        {
            (Token::Comment, rest.find('\n').unwrap_or(rest.len()))
        } else if rules.block && rest.starts_with("/*") {
            let end = rest[2..].find("*/").map_or(rest.len(), |n| n + 4);
            (Token::Comment, end)
        } else if rules.quotes.contains(c) && !lifetime(language, rest) {
            let len = quoted(rest, c, rules);
            let key = rest[len..].trim_start_matches(' ').starts_with(':');
            let json = language.starts_with("json");
            (
                if json && key {
                    Token::Name
                } else {
                    Token::String
                },
                len,
            )
        } else if rules.shell && c == '$' {
            let braces = rest.starts_with("${");
            let end = if braces {
                rest.find('}').map(|n| n + 1)
            } else {
                rest[1..].find(|c| !word(c) && c != ':').map(|n| n + 1)
            };
            (Token::Number, end.unwrap_or(rest.len()))
        } else if boundary && c.is_ascii_digit() && !command {
            let end = rest.find(|c| !word(c) && c != '.').unwrap_or(rest.len());
            (Token::Number, end)
        } else if boundary && (word(c) || command && !c.is_whitespace() && !";|&(){}".contains(c)) {
            let end = rest
                .find(|c: char| {
                    if rules.shell {
                        c.is_whitespace() || ";|&(){}\"'$=,".contains(c)
                    } else {
                        !word(c)
                    }
                })
                .unwrap_or(rest.len())
                .max(c.len_utf8());
            let text = &rest[..end];
            let lower = text.to_lowercase();
            let known = |s: &str| !s.contains(' ') && rules.keywords.contains(&format!(" {s} "));
            let sql = std::ptr::eq(rules, &SQL);
            let token = if known(text) || sql && known(&lower) || command {
                Token::Keyword
            } else if !rules.shell && rest[end..].starts_with('(') {
                Token::Name
            } else {
                Token::Plain
            };
            (token, end)
        } else {
            (Token::Plain, c.len_utf8())
        };
        let (part, next) = rest.split_at(len);
        out.push(token, part);
        if rules.shell {
            if part.ends_with(['\n', ';', '|', '&', '(', '{']) && token == Token::Plain {
                command = true;
            } else if !part.trim().is_empty() {
                command = false;
            }
        }
        before = part.chars().next_back().unwrap_or(before);
        rest = next;
    }
    out.0
}

/// `'a` in Rust is a lifetime, while `'a'` is a character.
fn lifetime(language: &str, text: &str) -> bool {
    matches!(language, "rust" | "rs")
        && text.starts_with('\'')
        && !text.starts_with("'\\")
        && text.chars().nth(2) != Some('\'')
}

/// The length of the string literal at the start of `text`.
fn quoted(text: &str, quote: char, rules: &Rules) -> usize {
    let triple: String = [quote; 3].iter().collect();
    if std::ptr::eq(rules, &PYTHON) && text.starts_with(&triple) {
        return text[3..].find(&triple).map_or(text.len(), |n| n + 6);
    }
    let mut chars = text.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        if rules.escape == Some(c) {
            chars.next();
        } else if c == quote {
            return i + c.len_utf8();
        } else if c == '\n' && !rules.multiline.contains(quote) {
            return i;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Token::*;

    fn find(language: &str, text: &str, part: &str) -> Token {
        let tokens = highlight(language, text);
        let joined = tokens
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<std::string::String>();
        assert_eq!(joined, text, "Highlighting must keep the text");
        tokens
            .iter()
            .find(|(_, s)| s.contains(part))
            .unwrap_or_else(|| panic!("{part} in {tokens:?}"))
            .0
    }
    #[test]
    fn shell_commands_strings_and_variables_stand_out() {
        let line = r#"cmd /c "rmdir /s /q C:\cia-v" | Out-Null # done"#;
        assert_eq!(find("powershell", line, "cmd"), Keyword);
        assert_eq!(find("powershell", line, "/c"), Plain);
        assert_eq!(find("powershell", line, "rmdir"), String);
        assert_eq!(find("powershell", line, "Out-Null"), Keyword);
        assert_eq!(find("powershell", line, "done"), Comment);
        assert_eq!(find("bash", "ls $HOME/x", "$HOME"), Number);
    }
    #[test]
    fn code_and_diffs_are_colored() {
        let line = "fn a<'x>(s: &'x str) { call(\"hi // no\", 'c', 12) } // end";
        assert_eq!(find("rust", line, "fn"), Keyword);
        assert_eq!(find("rust", line, "x str"), Plain);
        assert_eq!(find("rust", line, "call"), Name);
        assert_eq!(find("rust", line, "hi // no"), String);
        assert_eq!(find("rust", line, "12"), Number);
        assert_eq!(find("rust", line, "end"), Comment);
        assert_eq!(find("json", "{\"a\": \"b\"}", "a"), Name);
        assert_eq!(find("sql", "SELECT x FROM y", "SELECT"), Keyword);
        assert_eq!(find("diff", "+new\n-old", "old"), Removed);
        assert_eq!(find("text", "let 1", "let 1"), Plain);
    }
    #[test]
    fn any_input_ends_and_survives() {
        for text in [
            "\"open\n'",
            "`",
            "é'é",
            "/* é",
            "${",
            "$",
            "'''é",
            "\"\\",
            "=\"a",
            ",=",
            "日本('",
        ] {
            for language in [
                "rust",
                "js",
                "python",
                "bash",
                "powershell",
                "cmd",
                "sql",
                "yaml",
            ] {
                find(language, text, "");
            }
        }
    }
}
