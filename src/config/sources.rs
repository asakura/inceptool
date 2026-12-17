//! Locates the `inceptool.toml` files that apply to a directory.

use std::path::{Path, PathBuf};

/// The file name of every configuration layer.
const FILE_NAME: &str = "inceptool.toml";

/// Where configuration comes from for one working directory.
#[derive(Debug)]
pub(super) struct Sources {
    files: Vec<PathBuf>,
    repo_root: Option<PathBuf>,
}

impl Sources {
    /// Lists the layers from least to most specific: `user_dir`, the root of
    /// the git repository enclosing `cwd`, then `cwd` itself unless it is that
    /// root. The files need not exist.
    #[must_use = "returns the located layers; nothing is read yet"]
    pub(super) fn discover(user_dir: Option<&Path>, cwd: Option<&Path>) -> Self {
        let repo_root = cwd.and_then(git_root);
        let project = cwd.filter(|&cwd| repo_root.as_deref() != Some(cwd));
        let files = [user_dir, repo_root.as_deref(), project]
            .into_iter()
            .flatten()
            .map(|dir| dir.join(FILE_NAME))
            .collect();

        Self { files, repo_root }
    }

    /// The layer files, least specific first.
    #[must_use = "returns the layer files; has no side effects"]
    pub(super) fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Gives up the discovered repository root.
    #[must_use = "returns the discovered repo root"]
    pub(super) fn into_repo_root(self) -> Option<PathBuf> {
        self.repo_root
    }
}

/// Returns the working directory of the git repository enclosing `start`, or
/// `None` outside a repository and in a bare one.
#[must_use = "returns the discovered root; has no side effects"]
fn git_root(start: &Path) -> Option<PathBuf> {
    gix::discover(start).ok()?.workdir().map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;

    use std::{fs, io};

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// Makes `dir` look enough like a git repository to be discovered.
    fn make_repo(dir: &Path) -> Result<(), TestError> {
        let git = dir.join(".git");

        fs::create_dir_all(git.join("objects"))?;
        fs::create_dir_all(git.join("refs"))?;
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n")?;

        Ok(())
    }

    mod discover {
        use super::*;

        #[rstest]
        fn without_cwd_only_the_user_layer_applies() {
            let sources = Sources::discover(Some(Path::new("/user")), None);

            assert_eq!(sources.files(), [Path::new("/user/inceptool.toml")]);
        }

        #[rstest]
        fn repo_root_is_listed_once() -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;
            make_repo(dir.path())?;

            let sources = Sources::discover(None, Some(dir.path()));

            assert_eq!(sources.files(), [dir.path().join(FILE_NAME)]);
            Ok(())
        }

        #[rstest]
        fn layers_go_from_user_to_root_to_cwd() -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;
            make_repo(dir.path())?;
            let cwd = dir.path().join("nested");
            fs::create_dir_all(&cwd)?;

            let sources = Sources::discover(Some(Path::new("/user")), Some(&cwd));

            assert_eq!(
                sources.files(),
                [
                    PathBuf::from("/user/inceptool.toml"),
                    dir.path().join(FILE_NAME),
                    cwd.join(FILE_NAME),
                ]
            );
            Ok(())
        }

        #[rstest]
        fn repo_root_is_reported() -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;
            make_repo(dir.path())?;

            let root = Sources::discover(None, Some(dir.path()))
                .into_repo_root()
                .ok_or_else(|| TestError::Failure("no repo root".to_owned()))?;

            assert_eq!(root, dir.path());
            Ok(())
        }
    }
}
