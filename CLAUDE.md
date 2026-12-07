# Absinthe

## Interface text is always English and French

Nothing the user reads is written in the code. Every message has its key in **both** `locales/en.json` and
`locales/fr.json`.

- UI: `tr("area.key", { name })`, `trn("area.key", count)` (`<key>_one` / `<key>_other`), from `ui/src/lib/i18n.ts`.
  Dates and numbers take its `language`, never a fixed locale.
- Rust: `absinthe_i18n::tr!("rs.crate.module.key", name = value)`. Never in a `const`.
- Checks: `pnpm -C ui typecheck` (a key missing from a language, or unknown in the UI) and
  `cargo test -p absinthe-i18n` (same keys and holes in every language, every Rust key exists).
- A new language: `locales/<id>.json`, one line in `CATALOGS` and `LANGUAGES` (`ui/src/lib/i18n.ts`), one in
  `LANGUAGES` (`crates/i18n/src/lib.rs`), and the installer (`src-tauri/tauri.conf.json`, `nsis/hooks.nsh`).
- The guide (`docs/book`) is in English only. Logs (`tracing::…`) are not translated.
