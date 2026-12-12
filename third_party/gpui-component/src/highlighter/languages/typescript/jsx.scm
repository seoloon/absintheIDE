; JSX, appended to the JavaScript and TSX queries: a tag, a component (capitalised, as a type), an attribute, the braces.
(jsx_opening_element name: (identifier) @tag)
(jsx_closing_element name: (identifier) @tag)
(jsx_self_closing_element name: (identifier) @tag)

((jsx_opening_element name: (identifier) @type) (#match? @type "^[A-Z]"))
((jsx_closing_element name: (identifier) @type) (#match? @type "^[A-Z]"))
((jsx_self_closing_element name: (identifier) @type) (#match? @type "^[A-Z]"))

(jsx_opening_element name: (member_expression object: (identifier) @type property: (property_identifier) @type))
(jsx_closing_element name: (member_expression object: (identifier) @type property: (property_identifier) @type))
(jsx_self_closing_element name: (member_expression object: (identifier) @type property: (property_identifier) @type))

(jsx_attribute (property_identifier) @attribute)
(jsx_expression ["{" "}"] @punctuation.special)
(jsx_opening_element ["<" ">"] @punctuation.bracket)
(jsx_closing_element ["</" ">"] @punctuation.bracket)
(jsx_self_closing_element ["<" "/>"] @punctuation.bracket)
