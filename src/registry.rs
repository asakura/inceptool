//! Builds the stage [`Registry`] from user configuration.

use crate::config::Config;
#[cfg(feature = "test-util")]
use crate::mock_stage;

use inceptool_engine::Registry;
use inceptool_stages::{
    FlakeLockSummarizationStage, PreCommitRunnerStage, ReadWriteGuardStage, RtkStage,
};

/// Registers the standard stages enabled by `config`.
pub fn build_registry(mut config: Config) -> Registry {
    tracing::debug!(?config, "building registry from configuration");
    let mut registry = Registry::new();

    macro_rules! register_stages {
        ($($name:expr => $stage:expr),* $(,)?) => {
            $(
                if config.is_hook_enabled($name) {
                    registry.register($stage);
                }
            )*
        };
    }

    register_stages!(
        RtkStage::NAME => RtkStage,
        FlakeLockSummarizationStage::NAME => FlakeLockSummarizationStage,
        ReadWriteGuardStage::NAME => ReadWriteGuardStage::new(
            config.take_read_write_guard_rules(),
            config.take_repo_root(),
        ),
        PreCommitRunnerStage::NAME => PreCommitRunnerStage,
    );

    #[cfg(feature = "test-util")]
    mock_stage::register(&mut registry);

    registry
}
