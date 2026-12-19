//! A static document engine, not a standards-complete browser.
pub mod css;
pub mod dom;
pub mod font;
pub mod layout;
pub mod paint;
pub mod remote_projection;
pub mod resource;

pub mod view;

mod selector;

mod css_rules;

mod box_model;

mod font_fallback;

mod flex;

mod assets_cache;

mod bidi;

mod table;

mod find;
pub use find::Match as TextMatch;

mod paint_bands;

mod grid;

mod text_selection;
pub use text_selection::{TextPoint, TextSelection};

mod color;

mod semantics;
pub use semantics::Heading;

pub mod controls;

mod palette_vars;

mod text_word;

mod responsive_image;

pub mod tictactoe;

pub mod web_document;
mod web_style_import;
