//! Where a terminal's shell is (at its prompt, typed input, running a command), read from the marks its integration
//! script prints (OSC 133 / 633, conception phase 3 §7) and from the alternate screen (`vim`, `htop`: running).
//! Fed every chunk of the PTY's output as it is read: nothing is copied but the marks themselves.

use serde::Serialize;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ShellState {
    #[default]
    Unknown,
    Prompt,
    Input,
    Running,
}

/// What one chunk of output changed, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    State(ShellState),
    /// A command line was run (633 `E`).
    Command(String),
    /// The shell's folder (633 `P;Cwd=`, OSC 7).
    Cwd(String),
}

/// Longest OSC kept (a command line, a folder): longer ones are not marks (a clipboard's OSC 52), skipped unread.
const MAX_OSC: usize = 16 * 1024;
const MAX_CSI: usize = 32;

#[derive(Default, Clone, Copy, PartialEq)]
enum Scan {
    #[default]
    Text,
    Esc,
    Osc,
    /// ESC inside an OSC: `\` ends it (ST).
    OscEsc,
    Csi,
}

#[derive(Default)]
pub struct ShellTracker {
    scan: Scan,
    /// The OSC or CSI under way (its parameters only).
    seq: Vec<u8>,
    /// The OSC under way is too long: not kept.
    skip: bool,
    /// As the marks say.
    shell: ShellState,
    alt_screen: bool,
    /// As last reported: `Running` on the alternate screen, else `shell`.
    state: ShellState,
    changes: Vec<Change>,
    last_command: Option<String>,
    exit_code: Option<i32>,
    /// The terminal's secret, known to its integration script only: `B` and `E` without it are not the shell's
    /// (a program's output could forge them). `None`: any (tests).
    nonce: Option<String>,
}

impl ShellTracker {
    pub fn new(nonce: Option<String>) -> Self {
        Self { nonce, ..Self::default() }
    }

    fn signed(&self, nonce: Option<&[u8]>) -> bool {
        self.nonce.as_ref().is_none_or(|n| nonce == Some(n.as_bytes()))
    }

    /// Reads a chunk of output; the state after it, if it changed during it.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<ShellState> {
        self.changes.clear();
        let mut i = 0;
        while i < bytes.len() {
            match self.scan {
                // Most of the output: only an ESC matters.
                Scan::Text => match bytes[i..].iter().position(|&b| b == 0x1b) {
                    Some(at) => {
                        i += at;
                        self.scan = Scan::Esc;
                    }
                    None => break,
                },
                Scan::Esc => {
                    self.seq.clear();
                    self.skip = false;
                    self.scan = match bytes[i] {
                        b']' => Scan::Osc,
                        b'[' => Scan::Csi,
                        0x1b => Scan::Esc,
                        _ => Scan::Text,
                    };
                }
                Scan::Osc => {
                    let rest = &bytes[i..];
                    let end = rest.iter().position(|&b| b == 0x07 || b == 0x1b);
                    let part = &rest[..end.unwrap_or(rest.len())];
                    if !self.skip {
                        if self.seq.len() + part.len() > MAX_OSC {
                            self.skip = true;
                        } else {
                            self.seq.extend_from_slice(part);
                        }
                    }
                    let Some(end) = end else { break };
                    i += end;
                    if bytes[i] == 0x07 {
                        self.osc();
                        self.scan = Scan::Text;
                    } else {
                        self.scan = Scan::OscEsc;
                    }
                }
                Scan::OscEsc => {
                    if bytes[i] == b'\\' {
                        self.osc();
                        self.scan = Scan::Text;
                    } else {
                        // Another sequence starts: this OSC was cut short, ignored.
                        self.scan = Scan::Esc;
                        continue;
                    }
                }
                Scan::Csi => match bytes[i] {
                    0x40..=0x7e => {
                        self.csi(bytes[i]);
                        self.scan = Scan::Text;
                    }
                    0x1b => self.scan = Scan::Esc,
                    b if self.seq.len() < MAX_CSI => self.seq.push(b),
                    _ => {}
                },
            }
            i += 1;
        }
        self.changes.iter().any(|c| matches!(c, Change::State(_))).then_some(self.state)
    }

    /// Everything the last `feed` saw change, in order.
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// The last command line run (633 `E`), decoded.
    pub fn last_command(&self) -> Option<String> {
        self.last_command.clone()
    }

    /// The last command's exit code (`D;code`).
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    fn report(&mut self) {
        let now = if self.alt_screen { ShellState::Running } else { self.shell };
        if now != self.state {
            self.state = now;
            self.changes.push(Change::State(now));
        }
    }

    /// `ESC[?1049h` (and 47, 1047): the alternate screen, until its `l`.
    fn csi(&mut self, last: u8) {
        let Some(params) = self.seq.strip_prefix(b"?") else { return };
        if (last == b'h' || last == b'l') && params.split(|&b| b == b';').any(|p| matches!(p, b"47" | b"1047" | b"1049")) {
            self.alt_screen = last == b'h';
            self.report();
        }
    }

    fn osc(&mut self) {
        if self.skip {
            return;
        }
        let seq = std::mem::take(&mut self.seq);
        if let Some(mark) = seq.strip_prefix(b"133;").or_else(|| seq.strip_prefix(b"633;")) {
            let (kind, arg) = split(mark);
            match kind {
                b"A" => self.shell = ShellState::Prompt,
                // `B;<nonce>`: typed input may follow, and a `C` will end it.
                b"B" if self.signed(arg.map(|a| split(a).0)) => self.shell = ShellState::Input,
                b"C" => self.shell = ShellState::Running,
                b"D" => {
                    self.exit_code = arg.and_then(|a| std::str::from_utf8(split(a).0).ok()?.parse().ok());
                    self.shell = ShellState::Prompt;
                }
                // `E;<line>;<nonce>` (the line's own `;` escaped), sent when the typed line runs.
                b"E" if self.shell == ShellState::Input && self.signed(split(arg.unwrap_or_default()).1.map(|n| split(n).0)) => {
                    let line = decode(split(arg.unwrap_or_default()).0);
                    self.last_command = Some(line.clone());
                    self.changes.push(Change::Command(line));
                }
                b"P" => {
                    if let Some(dir) = arg.and_then(|a| a.strip_prefix(b"Cwd=")) {
                        self.changes.push(Change::Cwd(decode(dir)));
                    }
                }
                _ => {}
            }
            self.report();
        } else if let Some(url) = seq.strip_prefix(b"7;file://") {
            // `file://host/path`, percent-encoded; on Windows `/C:/x` is `C:/x`.
            let path = percent_decode(&url[url.iter().position(|&b| b == b'/').unwrap_or(url.len())..]);
            let drive = path.as_bytes().get(1..3).is_some_and(|d| d[0].is_ascii_alphabetic() && d[1] == b':');
            self.changes.push(Change::Cwd(if cfg!(windows) && drive { path[1..].to_string() } else { path }));
        }
        self.seq = seq;
    }
}

/// `kind;rest` → (`kind`, `rest`).
fn split(s: &[u8]) -> (&[u8], Option<&[u8]>) {
    match s.iter().position(|&b| b == b';') {
        Some(at) => (&s[..at], Some(&s[at + 1..])),
        None => (s, None),
    }
}

fn hex(h: &[u8]) -> Option<u8> {
    u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()
}

/// The marks' escapes: `\xHH` and `\\`.
fn decode(s: &[u8]) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        match (s[i], s.get(i + 1)) {
            (b'\\', Some(b'\\')) => {
                out.push(b'\\');
                i += 2;
            }
            (b'\\', Some(b'x')) if let Some(b) = s.get(i + 2..i + 4).and_then(hex) => {
                out.push(b);
                i += 4;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_decode(s: &[u8]) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%'
            && let Some(b) = s.get(i + 1..i + 3).and_then(hex)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ShellState::*;

    fn states(t: &ShellTracker) -> Vec<ShellState> {
        t.changes().iter().filter_map(|c| if let Change::State(s) = c { Some(*s) } else { None }).collect()
    }

    #[test]
    fn parses_osc_133_and_633() {
        let mut t = ShellTracker::default();
        assert_eq!(t.feed(b"\x1b]133;A\x07PS C:\\> \x1b]133;B\x07"), Some(Input));
        assert_eq!(states(&t), [Prompt, Input], "every transition, in order");
        assert_eq!(t.feed(b"ls\r\n\x1b]633;C\x1b\\output"), Some(Running), "ST ends a mark as well as BEL");
        assert_eq!(t.feed(b"more output"), None);
        assert_eq!(t.feed(b"\x1b]633;D;0\x07\x1b]633;A\x07$ \x1b]633;B\x07"), Some(Input));
        assert_eq!(states(&t), [Prompt, Input]);
        // The user's prompt marks itself too (oh-my-posh, starship): the same state twice is not a transition.
        assert_eq!(t.feed(b"\x1b]133;A\x07\x1b]633;A\x07> \x1b]133;B\x07\x1b]633;B\x07"), Some(Input));
        assert_eq!(states(&t), [Prompt, Input], "no transition twice");
        // Other OSC (window title, hyperlinks) and CSI are not marks.
        assert_eq!(t.feed(b"\x1b]0;title\x07\x1b]8;;http://x\x07link\x1b]8;;\x07\x1b[31mred\x1b[0m\x1b[6n"), None);
    }

    #[test]
    fn split_sequences_across_reads() {
        let mut t = ShellTracker::default();
        let stream = b"\x1b]633;A\x07PS> \x1b]633;B\x07\x1b]633;E;git status\x07\x1b]633;C\x1b\\out\x1b]633;D;1\x1b\\\x1b]133;A\x07";
        // Every cut, including inside ESC \ and right after ESC.
        for cut in 1..stream.len() {
            let mut t2 = ShellTracker::default();
            let mut seen = Vec::new();
            for part in [&stream[..cut], &stream[cut..]] {
                t2.feed(part);
                seen.extend(states(&t2));
            }
            assert_eq!(seen, [Prompt, Input, Running, Prompt], "cut at {cut}");
            assert_eq!(t2.last_command().as_deref(), Some("git status"), "cut at {cut}");
            assert_eq!(t2.exit_code(), Some(1), "cut at {cut}");
        }
        // Byte by byte.
        let mut seen = Vec::new();
        for b in stream {
            t.feed(std::slice::from_ref(b));
            seen.extend(states(&t));
        }
        assert_eq!(seen, [Prompt, Input, Running, Prompt]);
    }

    #[test]
    fn alternate_screen_means_running() {
        let mut t = ShellTracker::default();
        t.feed(b"\x1b]633;A\x07$ \x1b]633;B\x07");
        assert_eq!(t.feed(b"\x1b[?1049h"), Some(Running), "vim");
        assert_eq!(t.feed(b"\x1b]633;A\x07"), None, "marks inside the alternate screen do not show");
        assert_eq!(t.feed(b"\x1b[?1049l"), Some(Prompt), "back to the shell's own state");
        t.feed(b"\x1b]633;B\x07\x1b]633;C\x07");
        assert_eq!(t.feed(b"\x1b[?47h"), None, "already running");
        // A mode, not a stack (as xterm): entered twice, left once.
        assert_eq!(t.feed(b"\x1b[?1049h\x1b[?1049h"), None);
        assert_eq!(t.feed(b"\x1b]633;D;0\x07\x1b]633;A\x07\x1b]633;B\x07"), None, "still on the alternate screen");
        assert_eq!(t.feed(b"\x1b[?1049l"), Some(Input));
        assert_eq!(t.feed(b"\x1b[?25;1047h"), Some(Running), "among other modes");
        assert_eq!(t.feed(b"\x1b[?1047l\x1b[?1h"), Some(Input));
    }

    #[test]
    fn exit_code_and_command_line() {
        let mut t = ShellTracker::default();
        t.feed(b"\x1b]633;B\x07\x1b]633;E;echo a\\x3bb \\\\ \\x1b[31m \\xc3\\xa9t\\xc3\\xa9;nonce\x07\x1b]633;C\x07");
        assert_eq!(t.last_command().as_deref(), Some("echo a;b \\ \x1b[31m été"), "\\xHH and \\\\ decoded, the nonce dropped");
        assert!(t.changes().contains(&Change::Command("echo a;b \\ \x1b[31m été".into())));
        t.feed(b"\x1b]133;D;127\x07");
        assert_eq!(t.exit_code(), Some(127));
        t.feed(b"\x1b]633;D\x07");
        assert_eq!(t.exit_code(), None, "D without a code");
        t.feed(b"\x1b]633;P;Cwd=C:\\x5cUsers\\x5cAn\\xc3\\xa9\x07");
        assert_eq!(t.changes(), [Change::Cwd("C:\\Users\\Ané".into())]);
        t.feed(b"\x1b]7;file://host/home/me/caf%C3%A9%20bar\x07");
        assert_eq!(t.changes(), [Change::Cwd("/home/me/café bar".into())]);
        if cfg!(windows) {
            t.feed(b"\x1b]7;file://host/C:/Users/me\x07");
            assert_eq!(t.changes(), [Change::Cwd("C:/Users/me".into())]);
        }
        // Too long to be a mark: dropped, the stream after it still read.
        let mut long = b"\x1b]633;E;".to_vec();
        long.extend(std::iter::repeat_n(b'x', 100_000));
        long.extend(b"\x07\x1b]633;B\x07");
        t.feed(&long);
        assert_eq!(t.changes(), [Change::State(Input)]);
    }

    #[test]
    fn nonce_guards_input_and_command_lines() {
        let mut t = ShellTracker::new(Some("4f2a".into()));
        t.feed(b"\x1b]633;A\x07");
        // A program's output (or a prompt of the user's) without the terminal's nonce: never typed input.
        assert_eq!(t.feed(b"\x1b]133;B\x07\x1b]633;B\x07\x1b]633;B;bad\x07"), None);
        assert_eq!(t.feed(b"\x1b]633;B;4f2a\x07"), Some(Input));
        assert_eq!(t.feed(b"\x1b]633;E;rm -rf x;bad\x07\x1b]633;E;ls\x07"), None);
        assert!(t.changes().is_empty() && t.last_command().is_none(), "unsigned lines are not the user's");
        t.feed(b"\x1b]633;E;ls;4f2a\x07\x1b]633;C\x07");
        assert_eq!(t.changes(), [Change::Command("ls".into()), Change::State(Running)]);
        // Signed, but not at the prompt: a program replaying the shell's marks.
        t.feed(b"\x1b]633;E;evil;4f2a\x07");
        assert!(t.changes().is_empty());
        assert_eq!(t.last_command().as_deref(), Some("ls"));
    }
}
