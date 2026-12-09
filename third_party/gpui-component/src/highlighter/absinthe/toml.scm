; Absinthe: the colours of CodeMirror's legacy TOML mode (the Tauri app): a `[table]` header is one atom (orange), keys
; and their dots are properties, `=`, `,`, `{` and `}` are plain text, an array's brackets are brackets.

(table ["[" "]"] @number)
(table (bare_key) @number)
(table (dotted_key (bare_key) @number))
(table (dotted_key "." @number))
(table (quoted_key) @number)
(table_array_element ["[[" "]]"] @number)
(table_array_element (bare_key) @number)
(table_array_element (dotted_key (bare_key) @number))
(table_array_element (dotted_key "." @number))

(pair (bare_key) @type)
(pair (dotted_key (bare_key) @type))
(pair (dotted_key "." @type))
(pair (quoted_key) @type)
(inline_table (pair (bare_key) @type))

(boolean) @number
(comment) @comment
(string) @string
[(integer) (float)] @number
[(offset_date_time) (local_date_time) (local_date) (local_time)] @number

(array ["[" "]"] @punctuation.bracket)
