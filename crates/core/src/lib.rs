//! Branchwork core: everything that does not need a window.
//!
//! - [`model`]: documents, sheets and the topic tree
//! - [`commands`]: the editor with undo/redo
//! - [`layout`]: positions topics for the three layouts
//! - [`theme`]: built-in themes
//! - [`scene`]: turns a laid-out sheet into drawing primitives shared by
//!   the canvas and every image exporter
//! - [`io`]: file formats (import and export)
//! - [`export`]: SVG, PNG and PDF

pub mod automation;
pub mod commands;
pub mod export;
pub mod io;
pub mod layout;
pub mod model;
pub mod richtext;
pub mod scene;
pub mod theme;
pub mod vault;

pub use commands::Editor;
pub use model::{BubbleShape, Color, Document, EdgeStyle, LayoutKind, Sheet, TextAlign, Topic, TopicId, TopicStyle};
