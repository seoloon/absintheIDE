# Next.js routes

Absinthe's Routes panel rebuilt as an extension (plugin API 1.8): a tool bar icon, a left column panel with a heading
button, rows with right-click menus, clipboard, reveal, and a reload when files change.

```sh
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/next_routes.wasm plugin.wasm
```

The routes are read by the IDE's own `crates/project/src/next_routes.rs`, compiled into the plugin.
