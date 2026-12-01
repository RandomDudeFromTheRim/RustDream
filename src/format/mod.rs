//! Binary-format discovery and structural parsing.

mod layout;
mod mmap;
mod tables;

pub(crate) use layout::*;
pub(crate) use mmap::MappedFile;
pub(crate) use tables::*;
pub(crate) mod resources;
#[cfg(test)]
mod corpus_tests;
