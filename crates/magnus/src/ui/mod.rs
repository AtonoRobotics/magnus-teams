//! Rich answers. Most turns are text. Anything richer is a short line-based
//! spec, written in a fenced block of the answer, that the client compiles
//! against a versioned catalog of elements and draws with its own code.
//! Unknown elements are refused, not guessed.
pub mod app_calls;
pub mod apps;
pub mod assets;
pub mod catalog;
pub mod deck;
pub mod docs;
pub mod frames;
pub mod images;
pub mod routes;
pub mod spec;
pub mod view_host;
pub mod view_policy;
