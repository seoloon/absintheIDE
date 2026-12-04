//! The command line as the shell will split it: quotes and escapes (PowerShell's or POSIX's), and separators (`&&`,
//! `||`, `|`, `;`, `&`) after which only the last command counts.

use absinthe_core::terminal::launch::ShellKind;

/// The word being typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    /// As typed (quotes and escapes included): what a suggestion's `insert` replaces.
    pub raw: String,
    /// Its value, unquoted.
    pub text: String,
    /// The folder part of `text` (up to its last `/`, or `\` in PowerShell): the folder whose entries are listed.
    pub dir: String,
    /// The quote it was typed with (kept by the suggestions).
    pub quote: Option<char>,
}

/// The last command of the line, up to the cursor.
pub(crate) struct Line {
    /// Its words before the one being typed, unquoted (the command first).
    pub words: Vec<String>,
    /// Its text before the word being typed, as typed (from the command on): history lines extend it.
    pub before: String,
    pub word: Word,
}

fn escape_char(shell: ShellKind) -> char {
    if shell == ShellKind::PowerShell { '`' } else { '\\' }
}

/// `line` up to `cursor` (in characters).
pub(crate) fn parse(line: &str, cursor: usize, shell: ShellKind) -> Line {
    let chars: Vec<char> = line.chars().take(cursor).collect();
    let ps = shell == ShellKind::PowerShell;
    let esc = escape_char(shell);
    let mut words = Vec::new();
    let mut text = String::new();
    // Where the last command and the current word start (`None`: between words).
    let (mut command_at, mut word_at): (usize, Option<usize>) = (0, None);
    let mut quote: Option<char> = None;
    let mut first_quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match quote {
            Some('\'') => {
                if c == '\'' && ps && next == Some('\'') {
                    text.push('\'');
                    i += 1;
                } else if c == '\'' {
                    quote = None;
                } else {
                    text.push(c);
                }
            }
            Some(_) => {
                if c == '"' && ps && next == Some('"') {
                    text.push('"');
                    i += 1;
                } else if c == '"' {
                    quote = None;
                } else if c == esc && next.is_some() {
                    // POSIX: inside double quotes, `\` escapes only `$`, `` ` ``, `"` and `\`.
                    let n = next.unwrap_or_default();
                    if !ps && !matches!(n, '$' | '`' | '"' | '\\') {
                        text.push(c);
                    }
                    text.push(n);
                    i += 1;
                } else {
                    text.push(c);
                }
            }
            None => {
                if c.is_whitespace() {
                    if word_at.take().is_some() {
                        words.push(std::mem::take(&mut text));
                        first_quote = None;
                    }
                } else if matches!(c, ';' | '|' | '&') && !(c == '&' && i > 0 && matches!(chars[i - 1], '>' | '<')) {
                    // The next command starts after the separator (`&&` and `||` are two characters).
                    if matches!((c, next), ('&', Some('&')) | ('|', Some('|')) | ('|', Some('&'))) {
                        i += 1;
                    }
                    words.clear();
                    text.clear();
                    (word_at, first_quote) = (None, None);
                    command_at = i + 1;
                } else {
                    word_at.get_or_insert(i);
                    if c == esc {
                        if let Some(n) = next {
                            text.push(n);
                            i += 1;
                        }
                    } else if c == '\'' || c == '"' {
                        quote = Some(c);
                        first_quote.get_or_insert(c);
                    } else {
                        text.push(c);
                    }
                }
            }
        }
        i += 1;
    }
    let start = word_at.unwrap_or(chars.len());
    let raw: String = chars[start..].iter().collect();
    let before: String = chars[command_at..start].iter().collect::<String>().trim_start().to_string();
    let seps: &[char] = if ps { &['/', '\\'] } else { &['/'] };
    let dir = text.rfind(seps).map_or(String::new(), |at| text[..=at].to_string());
    Line { words, before, word: Word { raw, text, dir, quote: first_quote } }
}

/// The word before `cursor` (in characters) of `line`.
pub fn current_word(line: &str, cursor: usize, shell: ShellKind) -> Word {
    parse(line, cursor, shell).word
}

/// `value` as one word of the line: bare when it can be, else in quotes — `quote` (the one the user typed), else
/// single quotes, in which nothing expands in either shell.
pub(crate) fn quote_word(value: &str, shell: ShellKind, quote: Option<char>) -> String {
    let ps = shell == ShellKind::PowerShell;
    // POSIX: `~/` expands only outside quotes.
    if !ps && let Some(rest) = value.strip_prefix("~/") {
        return if rest.is_empty() { "~/".into() } else { format!("~/{}", quote_word(rest, shell, quote)) };
    }
    let special: &[char] = if ps { &['\'', '"', '`', '$', '&', '|', ';', '<', '>', '(', ')', '{', '}', '@', '#', ','] } else { &['\'', '"', '\\', '`', '$', '&', '|', ';', '<', '>', '(', ')', '{', '}', '*', '?', '[', ']', '!', '#'] };
    let needs = value.is_empty() || value.chars().any(|c| c.is_whitespace() || special.contains(&c));
    if quote.is_none() && !needs {
        return value.to_string();
    }
    match (quote.unwrap_or('\''), ps) {
        ('"', true) => format!("\"{}\"", value.replace('`', "``").replace('"', "`\"").replace('$', "`$")),
        ('"', false) => format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('`', "\\`")),
        (_, true) => format!("'{}'", value.replace('\'', "''")),
        (_, false) => format!("'{}'", value.replace('\'', r"'\''")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(line: &str, shell: ShellKind) -> (Vec<String>, String, String, String) {
        let l = parse(line, line.chars().count(), shell);
        (l.words, l.before, l.word.raw, l.word.text)
    }

    #[test]
    fn splits_like_the_shell() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(p("git checkout ", ShellKind::Bash), (s(&["git", "checkout"]), "git checkout ".into(), "".into(), "".into()));
        assert_eq!(p("a && cd 'my dir'/x", ShellKind::Bash), (s(&["cd"]), "cd ".into(), "'my dir'/x".into(), "my dir/x".into()));
        assert_eq!(p(r#"cat "a\"b"#, ShellKind::Bash).3, "a\"b");
        assert_eq!(p(r"cat a\ b", ShellKind::Bash).3, "a b");
        assert_eq!(p(r"cat C:\x", ShellKind::PowerShell).3, r"C:\x");
        assert_eq!(p("cat 'it''s'", ShellKind::PowerShell).3, "it's");
        assert_eq!(p("cat a` b", ShellKind::PowerShell).3, "a b");
        assert_eq!(p("x | y; z ", ShellKind::PowerShell).0, s(&["z"]));
        assert_eq!(p("cd \"docs/", ShellKind::Bash).2, "\"docs/");
        assert_eq!(current_word("cd \"docs/", 9, ShellKind::Bash).dir, "docs/");
        assert_eq!(current_word(r"cd a\b", 6, ShellKind::PowerShell).dir, r"a\");
        // The cursor counts characters.
        assert_eq!(current_word("cd été/x", 7, ShellKind::Bash).text, "été/");
    }

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(quote_word("docs/", ShellKind::Bash, None), "docs/");
        assert_eq!(quote_word("a b", ShellKind::Bash, None), "'a b'");
        assert_eq!(quote_word("a $b", ShellKind::Bash, Some('"')), "\"a \\$b\"");
        assert_eq!(quote_word("a $b", ShellKind::PowerShell, Some('"')), "\"a `$b\"");
        assert_eq!(quote_word("x", ShellKind::PowerShell, Some('\'')), "'x'");
        assert_eq!(quote_word("~/my dir/", ShellKind::Bash, None), "~/'my dir/'");
        assert_eq!(quote_word("~/docs/", ShellKind::Bash, None), "~/docs/");
    }
}
