//! Platform-aware user configuration: which stages are enabled, and
//! stage-specific overrides, loaded from `inceptool.toml`.
//!
//! Loading happens in three steps: `sources` locates the layer files,
//! `raw_config` parses each one, and `settings` merges them on top of the
//! embedded defaults. [`Config`] is the merged settings plus the repository
//! they were located for, ready for [`crate::registry::build_registry`].

mod error;
mod raw_config;
mod resolved;
mod settings;
mod sources;

pub use error::ConfigError;
pub use resolved::{Config, project_dirs, statusline_workday};
