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
                    }
                } else if matches!(c, ';' | '|' | '&') && !(c == '&' && i > 0 && matches!(chars[i - 1], '>' | '<')) {
                    // The next command starts after the separator (`&&` and `||` are two characters).
                    if matches!((c, next), ('&', Some('&')) | ('|', Some('|')) | ('|', Some('&'))) {
                        i += 1;
                    }
                    words.clear();
                    text.clear();
                    word_at = None;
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
    Line { words, before, word: Word { raw, text, dir } }
}

/// The word before `cursor` (in characters) of `line`.
pub fn current_word(line: &str, cursor: usize, shell: ShellKind) -> Word {
    parse(line, cursor, shell).word
}

/// The commands of `line` joined by `&&`, `||`, `;`, `|` or `&` (each one's words, unquoted, as `shell` reads them);
/// `None` when the line does more than that: a substitution (`$(`, POSIX `` ` ``, also inside double quotes), a
/// redirection (`>`, `<`), a group (`(`, `)`, `{`, `}`), a newline or an unclosed quote.
pub fn commands(line: &str, shell: ShellKind) -> Option<Vec<Vec<String>>> {
    let (parts, simple) = split(line, shell);
    simple.then_some(parts)
}

/// Every command of `line`, those inside a substitution or a group included (cut where they start and end): what a
/// refusal is matched against when `commands` cannot read the line.
pub fn command_parts(line: &str, shell: ShellKind) -> Vec<Vec<String>> {
    split(line, shell).0
}

/// The parts of `line`, and whether it is only commands joined by separators.
fn split(line: &str, shell: ShellKind) -> (Vec<Vec<String>>, bool) {
    let chars: Vec<char> = line.chars().collect();
    let ps = shell == ShellKind::PowerShell;
    let esc = escape_char(shell);
    let mut parts: Vec<Vec<String>> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut in_word = false;
    let mut simple = true;
    let mut quote: Option<char> = None;
    // Substitutions opened inside double quotes: their closing character, after which the quotes go on.
    let mut inside: Vec<char> = Vec::new();
    let end_word = |words: &mut Vec<String>, text: &mut String, in_word: &mut bool| {
        if std::mem::take(in_word) {
            words.push(std::mem::take(text));
        }
    };
    let end_command = |parts: &mut Vec<Vec<String>>, words: &mut Vec<String>, text: &mut String, in_word: &mut bool| {
        end_word(words, text, in_word);
        if !words.is_empty() {
            parts.push(std::mem::take(words));
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        // Quoting this reader does not model, so the line cannot be read with certainty (review C1): PowerShell's
        // typographic quotes (U+2018–U+201F, they close `'` and `"` strings) and bash's `$'…'` (ANSI-C, `\'` inside)
        // and `$"…"` (translated), in either shell's reading.
        if ('\u{2018}'..='\u{201F}').contains(&c) || (quote.is_none() && c == '$' && matches!(next, Some('\'' | '"'))) {
            simple = false;
        }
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
                if (c == '$' && next == Some('(')) || (c == '`' && !ps) {
                    // A command inside the quotes: its words are a part of their own.
                    simple = false;
                    end_command(&mut parts, &mut words, &mut text, &mut in_word);
                    quote = None;
                    inside.push(if c == '$' { ')' } else { '`' });
                    i += usize::from(c == '$');
                } else if c == '"' && ps && next == Some('"') {
                    text.push('"');
                    i += 1;
                } else if c == '"' {
                    quote = None;
                } else if c == esc && next.is_some() {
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
                if c == '\n' || c == '\r' {
                    simple = false;
                    end_command(&mut parts, &mut words, &mut text, &mut in_word);
                } else if c.is_whitespace() {
                    end_word(&mut words, &mut text, &mut in_word);
                } else if matches!(c, ';' | '|' | '&') {
                    if matches!((c, next), ('&', Some('&')) | ('|', Some('|')) | ('|', Some('&'))) {
                        i += 1;
                    }
                    end_command(&mut parts, &mut words, &mut text, &mut in_word);
                } else if inside.last() == Some(&c) {
                    end_command(&mut parts, &mut words, &mut text, &mut in_word);
                    inside.pop();
                    quote = Some('"');
                    in_word = true;
                } else if matches!(c, '>' | '<' | '(' | ')' | '{' | '}') || (c == '$' && next == Some('(')) || (c == '`' && !ps) {
                    simple = false;
                    end_command(&mut parts, &mut words, &mut text, &mut in_word);
                    i += usize::from(c == '$');
                } else {
                    in_word = true;
                    if c == esc {
                        if let Some(n) = next {
                            // PowerShell: `` ` `` before a newline continues the line.
                            simple &= !(n == '\n' || n == '\r');
                            text.push(n);
                            i += 1;
                        }
                    } else if c == '\'' || c == '"' {
                        quote = Some(c);
                    } else {
                        text.push(c);
                    }
                }
            }
        }
        i += 1;
    }
    simple &= quote.is_none();
    end_command(&mut parts, &mut words, &mut text, &mut in_word);
    (parts, simple)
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
    fn commands_of_a_line() {
        let s = |v: &[&[&str]]| v.iter().map(|c| c.iter().map(|w| w.to_string()).collect::<Vec<_>>()).collect::<Vec<_>>();
        for shell in [ShellKind::Bash, ShellKind::PowerShell] {
            assert_eq!(commands("cargo check", shell), Some(s(&[&["cargo", "check"]])));
            assert_eq!(commands("a && b || c; d | e & f", shell), Some(s(&[&["a"], &["b"], &["c"], &["d"], &["e"], &["f"]])));
            assert_eq!(commands("echo 'a; b' \"c | d\"", shell), Some(s(&[&["echo", "a; b", "c | d"]])));
            for compound in ["a $(b)", "a > f", "a < f", "(a)", "{ a; }", "a
b", "a \"$(b)\"", "a 'open", r"a $'b\' ; c'", "a $\"b\"", "a 'b\u{2019}; c'", "a \u{201C}b\u{201D}"] {
                assert_eq!(commands(compound, shell), None, "{shell:?} {compound:?}");
            }
        }
        assert_eq!(commands("a `b`", ShellKind::Bash), None);
        assert_eq!(commands("a `b", ShellKind::PowerShell), Some(s(&[&["a", "b"]])), "PowerShell's escape");
        // The commands inside are parts of their own.
        assert_eq!(command_parts("echo \"a $(git push) b\" && x", ShellKind::Bash), s(&[&["echo", "a "], &["git", "push"], &[" b"], &["x"]]));
        assert_eq!(command_parts("echo `rm -rf ~`", ShellKind::Bash), s(&[&["echo"], &["rm", "-rf", "~"]]));
    }
}
