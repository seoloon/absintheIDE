mod language_name;
pub use gpui_base::input::{
    Diagnostic, DiagnosticEntry, DiagnosticRelatedInformation, DiagnosticSet, DiagnosticSeverity,
    DiagnosticSummary, DiagnosticTag, RelatedInformation,
};
pub(crate) use language_name::language_name;

mod diagnostic_styles;
pub(crate) use diagnostic_styles::*;

#[cfg(feature = "tree-sitter")]
mod input_adapter;
#[cfg(all(feature = "tree-sitter", not(feature = "syntect")))]
pub(crate) use input_adapter::input_highlighter_factory;

// The lighter highlighter, used when tree-sitter is not enabled.
#[cfg(feature = "syntect")]
mod syntect_backend;
#[cfg(feature = "syntect")]
pub use syntect_backend::register_syntax;
#[cfg(all(feature = "syntect", not(feature = "tree-sitter")))]
pub(crate) use syntect_backend::{highlight_code, input_highlighter_factory};

// Both: tree-sitter where the build has a grammar, syntect (the ~200 languages of bat, and the plugins' own) for the rest.
#[cfg(all(feature = "syntect", feature = "tree-sitter"))]
pub(crate) fn input_highlighter_factory() -> gpui_base::input::InputHighlighterFactory {
    let tree = input_adapter::input_highlighter_factory();
    let regex = syntect_backend::input_highlighter_factory();
    std::rc::Rc::new(move |language| tree(language).or_else(|| regex(language)))
}

#[cfg(not(any(feature = "tree-sitter", feature = "syntect")))]
pub(crate) fn input_highlighter_factory() -> gpui_base::input::InputHighlighterFactory {
    std::rc::Rc::new(|_| None)
}

// Native implementation with full tree-sitter support
#[cfg(feature = "tree-sitter")]
mod highlighter;
#[cfg(feature = "tree-sitter")]
mod languages;
#[cfg(feature = "tree-sitter")]
mod registry;

#[cfg(feature = "tree-sitter")]
pub(crate) use highlighter::parse_input_bytes;
#[cfg(feature = "tree-sitter")]
pub use highlighter::*;
#[cfg(feature = "tree-sitter")]
pub use languages::*;
#[cfg(feature = "tree-sitter")]
pub use registry::*;

// WASM stub implementation (no tree-sitter support or disabled)
#[cfg(not(feature = "tree-sitter"))]
mod wasm_stub;
#[cfg(not(feature = "tree-sitter"))]
pub use wasm_stub::*;
