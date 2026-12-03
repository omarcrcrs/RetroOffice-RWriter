//! Core of Retro Office: what a document is and how it is laid out on paper.
//!
//! Nothing in this crate touches the terminal, so everything here can be
//! checked with plain unit tests (`cargo test`).

pub mod document;
pub mod files;
pub mod history;
pub mod layout;
pub mod page;
pub mod picture;
