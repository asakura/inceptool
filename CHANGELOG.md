# Changelog

All notable changes to this project will be documented in this file.

## [0.3.5] - 2026-12-21

### [ADD] Features

- *(cli)* Add statusline subcommand for Claude Code

- *(cli)* Rework the Claude Code status line

- *(cli)* Count status line changes from git

- *(cli)* Draw the context bar in one color

- *(cli)* Separate status line segments with ┃

- *(cli)* Run status line git calls with a deadline

- *(cli)* Back off from slow git calls in the status line

- *(cli)* Show the branch and its upstream distance in the status line

- *(cli)* Count untracked files in the status line

- *(cli)* Show a rebase or merge under way in the status line

- *(cli)* Wrap the status line at the tmux pane width

- *(cli)* Show the context size next to COMPACT NOW

- *(cli)* Count the status line's days to a reset in working days

- *(cli)* Make the status line's limits and colors configurable

- *(nix)* Add Home Manager modules with a stylix target for the status line

- *(nix)* Configure inceptool and its Claude Code wiring from Home Manager

- *(nix)* Chain extra commands and order the Claude Code hook groups


### [FIX] Bug Fixes

- *(nix)* Make nix flake check pass in the sandbox

- *(nix)* Name workspace-wide checks after the workspace

- *(nix)* Drop the ignored nixpkgs.config flake output

- *(cli)* Count every untracked file in the status line

- *(cli)* Count the lines of untracked files in the status line

- *(cli)* List untracked files after the other status line git calls

- *(cli)* Leave untracked lines out of the status line while git is slow

- *(cli)* Keep binary files out of the status line's read budget

- *(cli)* Count the lines of untracked files with non-UTF-8 names

- *(cli)* Limit the time the status line spends reading untracked files

- *(cli)* Keep logging alive when the cache dir or log file is unusable

- *(config)* Report and ignore [hooks.<name>] tables that name no stage

- *(config)* Make inceptool config fail on a config file that cannot load


### [MOD] Refactor

- *(cli)* Derive the status line's token count cell from the mark

- *(cli)* Separate config discovery and merged settings

- *(cli)* Name the magic literals in main, registry and output

- *(protocol)* Let each driver report its own name

- *(stages)* Export each stage's name as a constant the registry reuses

- *(cli)* Move the guard rules and repo root out of Config instead of cloning

- *(cli)* Replace the debug_assertions mock stage with a test-util feature

- *(cli)* Render hook output purely and return the exit code from main


### [DOC] Documentation

- Use valid cargo fmt invocation in CLAUDE.md workflow

- *(cli)* List only the binary modules that exist in main's module docs

- *(readme)* Rewrite around configuration, stages and Home Manager options

- Fix stale stage, matcher and config-output descriptions


### [CHK] Testing

- *(cli)* Nest the cli tests per behavior and add the Failure variant

- *(nix)* Cover the stylix target with stylix disabled


### [SYS] Miscellaneous Tasks

- *(setup)* Add shared setup-nix action

- *(cargo)* Update transitive dependencies in Cargo.lock

- Move inline logic into scripts

- *(dependabot)* Check cargo dependencies daily

- *(release)* Publish only after CI passes

- *(codeql)* Filter pushes and chain alerts

- Single lint definition and workflow linters

- Move SECURITY.md to .github

- Add CODEOWNERS

- Name the full version in every action pin comment

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(flake)* Bump rust-overlay

- *(deny)* Ignore heapless 0.8 unsound advisories pulled in via gix-hash

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(codeql)* Align init with analyze at v4.39.4 and group dependabot updates

- *(dependabot)* Wait 7 days before proposing a new release

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(flake)* Nix flake update

- *(cargo)* Cargo update

- Automerge safe dependabot updates behind bump-sentinel

- Run dependabot on mondays with a valid cooldown

- Bump bump-sentinel to v2.1.0

- Bump bump-sentinel to v2.1.1

- Bump bump-sentinel to v2.2.0

- Use the shared lock update workflows

- *(bump-sentinel)* Review the lock update app's pull requests


### Build

- *(nix)* Run the test suite when building the package

- *(deps)* Bump serde-saphyr from 2.0.0 to 2.1.0

- *(deps)* Bump syn from 3.0.9 to 3.0.10

- *(deps)* Bump smallvec from 1.16.4 to 1.16.5

- *(deps)* Bump toml from 1.1.8+spec-1.1.0 to 1.2.1+spec-1.1.0

- *(deps)* Bump serde-saphyr from 2.1.0 to 2.1.1

- *(deps)* Bump fancy-regex from 0.20.0 to 0.20.2

- *(deps)* Bump clap from 4.6.7 to 4.6.8

- *(deps)* Bump gix from 0.90.0 to 0.91.0

- *(deps)* Bump peter-evans/create-pull-request from 8.1.1 to 8.1.3

- *(deps)* Bump github/codeql-action/init from 4.39.1 to 4.39.3

- *(deps)* Bump github/codeql-action/analyze from 4.39.1 to 4.39.4

- *(deps)* Bump serde_json from 1.0.154 to 1.0.157

- *(deps)* Bump cachix/cachix-action in /.github/actions/setup-nix

- *(deps)* Replace yanked serde and pin-project-lite releases

- *(stages)* Drop the unused regex dependency

- *(parable)* Drop dependencies nothing on main uses yet

- Switch release profile to thin LTO

- *(deps)* Bump jiff from 1.0.3 to 1.1.1

- *(deps)* Bump rstest from 0.29.0 to 0.29.1

- *(deps)* Bump fancy-regex from 0.20.2 to 0.21.0

- *(deps)* Bump release-plz/action from 0.5.148 to 0.5.149

- *(deps)* Bump the codeql-action group across 1 directory with 2 updates


### Flake.lock

- Update

- Update


<!-- generated by git-cliff -->

## [0.3.4] - 2026-11-02

### [DOC] Documentation

- Add SECURITY.md and AI-generation notice to README


### [SYS] Miscellaneous Tasks

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(cargo)* Update transitive dependencies in Cargo.lock

- Pin GitHub Actions to full commit SHAs

- Tighten workflow checks and permissions

- Add gitleaks and trufflehog secret scanning

- Open an issue when the scheduled secret scan fails

- Add CodeQL static analysis for Rust

- *(codeql)* Cache cargo registry and add job timeout

- *(codeql)* Run the security-extended suite via a config file

- *(codeql)* Open an issue for open code scanning alerts

- *(codeql)* Skip analysis on PRs with no Rust-relevant changes

- *(release)* Attach a CycloneDX SBOM to each release

- *(release)* Build release assets from the release-plz workflow

- *(release)* Attest build provenance for binaries and SBOM


### Build

- *(deps)* Bump fancy-regex from 0.19.2 to 0.20.0

- *(deps)* Bump gix from 0.89.0 to 0.90.0

- *(deps)* Bump rstest from 0.27.0 to 0.28.0

- *(nix)* Skip cargo-llvm-cov checks and allow rtk unfree package


### Flake.lock

- Update

- Update


<!-- generated by git-cliff -->

## [0.3.3] - 2026-10-14

### [MOD] Refactor

- *(config)* Move RawConfig out of raw_config module root

- *(config)* Move Config out of config module root


### [DOC] Documentation

- Fix stale file references and broken intra-doc links


### [SYS] Miscellaneous Tasks

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(lint)* Expect rest_pattern_accessible_field in tests

- *(flake)* Update flake.lock

- *(deny)* Skip duplicate syn versions, drop unused getrandom skip


### Cargo.lock

- Update


### Build

- *(deps)* Bump rstest from 0.26.1 to 0.27.0

- *(deps)* Bump fancy-regex from 0.19.0 to 0.19.1

- *(deps)* Bump syn from 3.0.4 to 3.0.5

- *(deps)* Bump DeterminateSystems/nix-installer-action from 22 to 23

- *(deps)* Bump DeterminateSystems/update-flake-lock from 28 to 29

- *(deps)* Bump gix to 0.87 and refresh Cargo.lock

- *(deps)* Bump gix from 0.87.1 to 0.88.0

- *(deps)* Bump thiserror from 2.0.20 to 2.0.21

- *(deps)* Bump smallvec from 1.16.1 to 1.16.2

- *(deps)* Bump insta from 1.48.0 to 1.49.0


### Flake.lock

- Update

- Update


<!-- generated by git-cliff -->

## [0.3.2] - 2026-08-19

### [SYS] Miscellaneous Tasks

- Update Cargo.lock dependencies


<!-- generated by git-cliff -->

## [0.3.1] - 2026-08-19

### [ADD] Features

- *(stages)* Add pre-commit config parser; build(nix): hermetic cargo hooks

- *(stages)* Add and register PreCommitRunnerStage

- *(config)* Make read-write-guard rules configurable via inceptool.toml

- *(config)* Expand read-write-guard built-in rules

- *(read-write-guard)* Support glob/path patterns in guarded-file rules

- *(config)* Add remaining glob/path-based read-write-guard rules

- *(cli)* Add `inceptool config` subcommand and anchor read-write-guard path globs to the repo root

- *(corpus-parser)* Add inceptool-corpus-parser crate for parsing .tests corpus files

- *(parable)* Add inceptool-parable crate, a taint-aware shell command parser

- *(parable)* Add case/elif support and make compound-command parsing strict

- *(risk-data)* Add inceptool-risk-data crate


### [FIX] Bug Fixes

- *(nix)* Remove --offline from clippy git hook

- *(deps)* Update memmap2 to 0.9.11 (RUSTSEC-2026-0186)

- *(ci)* Correct assignee name in cargo-lock-update workflow


### [MOD] Refactor

- *(protocol)* Use AsRef<str> in Driver trait and HookKind::parse

- *(parsers)* Extract flake_lock and pre_commit decoders into inceptool-parsers


### [DOC] Documentation

- Expand CLAUDE.md into full structured rulebook

- Rewrite CLAUDE.md as compact TOML rulebook

- Fix broken intra-doc links

- *(claude)* Document impl_trait_in_params and inline_trait_bounds rules

- *(claude)* Document parser/stage boundary for inceptool-parsers

- List the parable, parsers, and corpus-parser crates


### [SYS] Miscellaneous Tasks

- Enable overflow-checks and deny format_collect in workspace

- Add stale-marker check and cargo doc gate

- Replace cargo-sort with taplo sorting

- *(protocol)* Remove zerovec; replace with Vec<Cow> and Vec<&RawValue>

- *(nix)* Add .pre-commit-config.yaml to .gitignore

- Remove unused flash dependency

- *(parable)* Declare the optional "miette" feature

- Bump miette and regex workspace dependency versions

- *(cargo-lock-update)* Revert only direct-dep updates instead of skipping PR

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(cargo)* Lock new dependencies for risk-data integration

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(cargo)* Update transitive dependencies in Cargo.lock

- *(cargo)* Update transitive dependencies in Cargo.lock


### Build

- *(nix)* Integrate git-hooks.nix and configure pre-commit hooks

- *(deps)* Bump serde-saphyr from 0.0.27 to 0.0.28

- *(deps)* Bump actions/upload-pages-artifact from 3 to 5

- *(deps)* Bump peter-evans/create-pull-request from 6 to 8

- *(deps)* Bump actions/deploy-pages from 4 to 5

- *(deps)* Bump actions/checkout from 6 to 7

- *(deps)* Bump actions/configure-pages from 5 to 6

- *(deps)* Bump syn from 2.0.117 to 2.0.118

- *(deps)* Bump quote from 1.0.45 to 1.0.46

- *(deps)* Bump gix from 0.84.0 to 0.85.0

- *(deps)* Bump serde-saphyr from 0.0.28 to 0.0.29

- *(deps)* Bump regex from 1.12.4 to 1.13.0

- *(deps)* Bump clap from 4.6.1 to 4.6.4

- *(deps)* Bump serde_json from 1.0.150 to 1.0.151

- *(deps)* Bump toml from 1.1.2+spec-1.1.0 to 1.1.3+spec-1.1.0

- *(deps)* Bump winnow from 1.0.3 to 1.0.4

- *(deps)* Bump syn from 2.0.118 to 3.0.3

- *(deps)* Bump thiserror from 2.0.18 to 2.0.19

- *(deps)* Bump glob from 0.3.3 to 0.3.4

- *(deps)* Bump toml from 1.1.3+spec-1.1.0 to 1.1.4+spec-1.1.0

- *(deps)* Bump regex from 1.13.0 to 1.13.1

- *(deps)* Bump proc-macro2 from 1.0.106 to 1.0.107

- *(deps)* Bump quote from 1.0.46 to 1.0.47

- *(deps)* Bump clap from 4.6.4 to 4.6.5

- *(deps)* Bump serde-saphyr from 0.0.29 to 1.0.1

- *(deps)* Bump fancy-regex from 0.18.0 to 0.19.0

- *(deps)* Bump thiserror from 2.0.19 to 2.0.20


### Flake.lock

- Update

- Update

- Update

- Update

- Update

- Update

- Update


<!-- generated by git-cliff -->

## [0.1.2] - 2026-06-15

### [FIX] Bug Fixes

- Register FlakeLockSummarizationStage in the engine pipeline

- *(stages)* Treat rtk rewrite exit 3 as a valid compound rewrite


### [MOD] Refactor

- Extract inceptool package definition to package.nix


### [DOC] Documentation

- Add NixOS/Home Manager installation instruction and meta.mainProgram


### [SYS] Miscellaneous Tasks

- Add clippy.toml with complexity thresholds and doc-valid-idents

- *(ci)* Add dynamic cargo-deny badge generation

- Update cargo-deny configuration

- Bump inceptool-stages version to 0.2.0


### Build

- *(stages)* Add dependencies for flake_lock stage

- Optimize cargo profiles

- Slim dependencies and centralize workspace packages

- Enable serde_json std feature


### Flake.lock

- Update


<!-- generated by git-cliff -->

## [0.1.1] - 2026-06-14

### [SYS] Miscellaneous Tasks

- Only create a GitHub release/tag for the inceptool binary


<!-- generated by git-cliff -->
