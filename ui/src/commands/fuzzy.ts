// `nucleo-matcher`'s fuzzy matching (the core ranks files with it, crates/search/src/files_index.rs), ported for the
// lists the interface filters itself: commands, scripts, recent projects. Same scores, so the same order: both are
// checked against crates/search/tests/fixtures/fuzzy-cases.json. Its default configuration (not the paths' one); words
// of the query matched separately and summed; smart case (an uppercase letter in a word makes it case-sensitive);
// accents of the text ignored when the word has none.

export interface FuzzyMatch { score: number; /** UTF-16 offsets of the matched letters, ascending. */ positions: number[] }

// Character classes, in nucleo's order (a word letter is any class above DELIMITER).
const WHITESPACE = 0, NON_WORD = 1, DELIMITER = 2, LOWER = 3, UPPER = 4, LETTER = 5, NUMBER = 6;
const SCORE_MATCH = 16, GAP_START = 3, GAP_EXTENSION = 1;
const BONUS_BOUNDARY = 8, BONUS_CAMEL123 = 5, BONUS_CONSECUTIVE = 4, BONUS_WHITE = 10, BONUS_DELIMITER = 9;
const DELIMITERS = "/,:;|";

function classOf(c: string): number {
  if (c.charCodeAt(0) < 128) {
    if (c >= "a" && c <= "z") return LOWER;
    if (c >= "A" && c <= "Z") return UPPER;
    if (c >= "0" && c <= "9") return NUMBER;
    if (" \t\n\f\r".includes(c)) return WHITESPACE;
    return DELIMITERS.includes(c) ? DELIMITER : NON_WORD;
  }
  if (/\p{Ll}/u.test(c)) return LOWER;
  if (c !== c.toLowerCase()) return UPPER;
  if (/\p{N}/u.test(c)) return NUMBER;
  if (/\p{L}/u.test(c)) return LETTER;
  return /\s/u.test(c) ? WHITESPACE : NON_WORD;
}

function bonusFor(prev: number, cls: number): number {
  if (cls > DELIMITER) {
    if (prev === WHITESPACE) return BONUS_WHITE;
    if (prev === DELIMITER) return BONUS_DELIMITER;
    if (prev === NON_WORD) return BONUS_BOUNDARY;
  }
  if ((prev === LOWER && cls === UPPER) || (prev !== NUMBER && cls === NUMBER)) return BONUS_CAMEL123;
  if (cls === WHITESPACE) return BONUS_WHITE;
  return cls === NON_WORD ? BONUS_BOUNDARY : 0;
}

/** « é » → « e »: a Latin letter without its accents (nucleo's normalization). */
function plain(c: string): string {
  const d = c.normalize("NFD");
  return d.length > 1 && /^[\x00-\x7f]\p{M}+$/u.test(d) ? d[0] : c;
}

/** One word of the query in `text` (code points): nucleo's optimal alignment (`fuzzy_optimal.rs`). */
function matchWord(word: string[], text: string[]): { score: number; positions: number[] } | null {
  const n = word.length, h = text.length;
  if (n > h) return null;
  const ignoreCase = word.every((c) => c === c.toLowerCase());
  const normalize = word.every((c) => plain(c) === c);
  const chars: string[] = [], bonus: number[] = [];
  let prev = WHITESPACE;
  for (const c of text) {
    const cls = classOf(c);
    bonus.push(bonusFor(prev, cls));
    prev = cls;
    let x = c;
    if (c.charCodeAt(0) >= 128 && normalize) x = plain(x);
    if (ignoreCase && (cls === UPPER || x !== c)) x = x.toLowerCase();
    chars.push(x);
  }
  // m: best score with word[i] at text[j] (-1: impossible); p: word[i] before j and text[j] skipped.
  const m = Array.from({ length: n }, () => new Array<number>(h).fill(-1));
  const p = Array.from({ length: n }, () => new Array<number>(h).fill(-1));
  const consecutive = Array.from({ length: n }, () => new Array<number>(h).fill(0));
  const fromDiagonal = Array.from({ length: n }, () => new Array<boolean>(h).fill(false));
  const pFromMatch = Array.from({ length: n }, () => new Array<boolean>(h).fill(false));
  for (let i = 0; i < n; i++) {
    for (let j = 0; j < h; j++) {
      if (j > 0) {
        const open = m[i][j - 1] >= 0 ? Math.max(0, m[i][j - 1] - GAP_START) : -1;
        const extend = p[i][j - 1] >= 0 ? Math.max(0, p[i][j - 1] - GAP_EXTENSION) : -1;
        p[i][j] = Math.max(open, extend);
        pFromMatch[i][j] = open > extend;
      }
      if (chars[j] !== word[i]) continue;
      const b = bonus[j];
      if (i === 0) {
        m[i][j] = SCORE_MATCH + b * 2;
        consecutive[i][j] = b;
        continue;
      }
      if (j === 0) continue;
      const diagonal = m[i - 1][j - 1], skip = p[i - 1][j - 1] >= 0 ? p[i - 1][j - 1] + b : -1;
      let c = -1, run = -1;
      if (diagonal >= 0) {
        c = Math.max(consecutive[i - 1][j - 1], BONUS_CONSECUTIVE);
        if (b >= BONUS_BOUNDARY && b > c) c = b;
        run = diagonal + Math.max(c, b);
      }
      if (run >= 0 && run > skip) {
        m[i][j] = run + SCORE_MATCH;
        consecutive[i][j] = c;
        fromDiagonal[i][j] = true;
      } else if (skip >= 0) {
        m[i][j] = skip + SCORE_MATCH;
        consecutive[i][j] = b;
      }
    }
  }
  // The best end: the first for one letter, the last of equal ones otherwise (as nucleo).
  let end = -1;
  for (let j = 0; j < h; j++) {
    const s = m[n - 1][j];
    if (s >= 0 && (end < 0 || s > m[n - 1][end] || (n > 1 && s === m[n - 1][end]))) end = j;
  }
  if (end < 0) return null;
  const positions = new Array<number>(n);
  positions[n - 1] = end;
  for (let i = n - 1, j = end; i > 0; i--) {
    if (fromDiagonal[i][j]) j -= 1;
    else {
      let k = j - 1;
      while (!pFromMatch[i - 1][k]) k--;
      j = k - 1;
    }
    positions[i - 1] = j;
  }
  return { score: m[n - 1][end], positions };
}

/** `query` in `text`, or `null`. An empty query matches everything with no score. */
export function fuzzyMatch(query: string, text: string): FuzzyMatch | null {
  const words = query.split(" ").filter(Boolean);
  if (!words.length) return { score: 0, positions: [] };
  const points = Array.from(text);
  let score = 0;
  const found = new Set<number>();
  for (const w of words) {
    const r = matchWord(Array.from(w), points);
    if (!r) return null;
    score += r.score;
    r.positions.forEach((i) => found.add(i));
  }
  // Code points → UTF-16 offsets (what the interface slices).
  const offsets: number[] = [];
  let at = 0;
  for (const c of points) { offsets.push(at); at += c.length; }
  return { score, positions: [...found].sort((a, b) => a - b).map((i) => offsets[i]) };
}

/** The items matching `query`, best first (equal scores keep their order). */
export function fuzzyFilter<T>(query: string, items: readonly T[], text: (item: T) => string): ({ item: T } & FuzzyMatch)[] {
  const out: ({ item: T } & FuzzyMatch)[] = [];
  for (const item of items) {
    const r = fuzzyMatch(query, text(item));
    if (r) out.push({ item, ...r });
  }
  return out.sort((a, b) => b.score - a.score);
}
