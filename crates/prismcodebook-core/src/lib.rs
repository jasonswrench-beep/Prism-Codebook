//! The Prism Codebook engine. It explains how a raw survey response became a value in an analysis, and reruns those
//! same decisions on the next wave of data.
//!
//! - [`model`]: variables with stable IDs, missing-value kinds, columnar data.
//! - [`table`]: raw tables from readers, import settings, the first dataset version.
//! - [`steps`]: cleaning and scoring steps and the schema each expects.
//! - [`recipe`]: the versioned recipe, running and replaying it.
//! - [`formula`]: the formula language for computed variables and flag rules.

pub mod adopt;
pub mod codebook;
pub mod export;
pub mod formula;
pub mod identify;
pub mod pdf;
pub mod profile;
pub mod pscale;
pub mod rcode;
pub mod share;
pub mod report;
pub mod model;
pub mod recipe;
pub mod reshape;
pub mod revise;
pub mod steps;
pub mod table;
pub mod template;
pub mod waves;

pub use model::*;
