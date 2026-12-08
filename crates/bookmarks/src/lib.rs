//! Bookmarks module: user bookmarks per document. Not implemented yet.
//!
//! Same shape as `library` and `viewer`: private layers, public facade.
//! Suggested next step: define the domain types and a port in `application`,
//! then add this crate to the root `[workspace.dependencies]` and to `app`.

mod application;
mod domain;
mod infrastructure;
mod ui;
