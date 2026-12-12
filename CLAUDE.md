# Absinthe

## Interface text is always English and French

Nothing the user reads is written in the code. Every message has its key in **both** `locales/en.json` and
`locales/fr.json`.

- `absinthe_i18n::tr!("area.key", name = value)`; a count: `trn!("area.key_one", "area.key_other", n)`. Never in a `const`.
  New keys of the app: `rs.app.<area>.<key>`. Dates and numbers follow the language, never a fixed locale.
- Check: `cargo test -p absinthe-i18n` (same keys and holes in every language, every key used exists).
- A new language: `locales/<id>.json`, one line in `LANGUAGES` (`crates/i18n/src/lib.rs`), and the installer
  (`crates/app/tauri.conf.json`, `crates/app/nsis/hooks.nsh`).
- The guide (`docs/book`) is in English only. Logs (`tracing::…`) are not translated.
