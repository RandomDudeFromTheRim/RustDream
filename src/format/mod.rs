//! Binary-format discovery and structural parsing.

mod layout;
mod tables;

pub(crate) use layout::*;
pub(crate) use tables::*;
pub(crate) mod resources;
#[cfg(test)]
mod corpus_tests;
