# Inceptool

[![CI](https://github.com/asakura/inceptool/actions/workflows/ci.yml/badge.svg)](https://github.com/asakura/inceptool/actions/workflows/ci.yml)
[![Coverage](https://img.shields.io/endpoint?url=https://asakura.github.io/inceptool/coverage.json)](https://asakura.github.io/inceptool/)
[![cargo-deny](https://img.shields.io/endpoint?url=https://asakura.github.io/inceptool/cargo-deny.json)](https://asakura.github.io/inceptool/)

`inceptool` is a hook processor for AI coding agents ([Claude Code] and
[Gemini CLI]). The agent runs it on every tool call; it can allow the call,
rewrite it, block it with an explanation, or add context to the result.

What the built-in stages do:

- **`read-write-guard`** blocks reads and writes of files an agent should not
  touch by hand (lockfiles, generated code, build caches, VCS internals, keys)
  and points it at the right command instead.
- **`flake-lock-summarization`** replaces a read of `flake.lock` with a
  per-input summary of what changed against `HEAD`.
- **`pre-commit-runner`** runs the matching [pre-commit] hooks on a file right
  after the agent writes it and reports what they changed or complained about.
- **`rtk`** rewrites shell commands through the external `rtk` binary (in
  nixpkgs as `rtk`).

It also renders a Claude Code [status line](#status-line).

[Claude Code]: https://code.claude.com
[Gemini CLI]: https://github.com/google-gemini/gemini-cli
[pre-commit]: https://pre-commit.com

## Contents

- [Installation](#installation)
- [Quick start](#quick-start)
- [Stages](#stages)
- [Configuration](#configuration)
- [Status line](#status-line)
- [Nix and Home Manager](#nix-and-home-manager)
- [How it works](#how-it-works)
- [Development](#development)
- [Workspace layout](#workspace-layout)

## Installation

Download a prebuilt static Linux binary (`x86_64` or `aarch64`) from
[GitHub Releases](https://github.com/asakura/inceptool/releases), or build from
crates.io:

```sh
cargo install inceptool
```

On Nix, see [Nix and Home Manager](#nix-and-home-manager).

Some stages call external tools, and a stage whose tool is missing does
nothing: `rtk` needs the `rtk` binary, and `pre-commit-runner` runs whatever
`entry` binaries your `.pre-commit-config.yaml` names.

## Quick start

Tell your agent to run `inceptool` as a command hook. The last argument is the
agent's own name for the hook event.

**Claude Code**, in `~/.claude/settings.json` or `.claude/settings.json`:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "",
        "hooks": [{ "type": "command", "command": "inceptool claude PreToolUse" }]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "",
        "hooks": [{ "type": "command", "command": "inceptool claude PostToolUse" }]
      }
    ]
  }
}
```

**Gemini CLI** uses the same shape with its own event names, in
`~/.gemini/settings.json`:

```json
{
  "hooks": {
    "BeforeTool": [
      {
        "matcher": "",
        "hooks": [{ "type": "command", "command": "inceptool gemini BeforeTool" }]
      }
    ],
    "AfterTool": [
      {
        "matcher": "",
        "hooks": [{ "type": "command", "command": "inceptool gemini AfterTool" }]
      }
    ]
  }
}
```

The empty `matcher` sends every tool call to `inceptool`, which ignores the
ones no stage cares about. A narrower matcher also works, but a stage only
sees the tools your matcher lets through (`read-write-guard` needs `Read`,
`Write`, `Edit` and `MultiEdit`).

Then check what is active:

```sh
inceptool config
```

### Commands

```
inceptool [-v...] <command>
```

| Command | What it does |
| --- | --- |
| `inceptool claude <event>` | Process one Claude Code hook event: JSON on stdin, JSON on stdout. |
| `inceptool gemini <event>` | The same for Gemini CLI. |
| `inceptool config` | Print the merged configuration as TOML (built-in rules plus your overrides; untouched statusline settings are omitted). |
| `inceptool statusline [--cost] [--model-version]` | Render the Claude Code [status line](#status-line). |

`-v` raises the verbosity of the log file at `<cache_dir>/inceptool.log`
(default: errors only; `-v` warn, `-vv` info, `-vvv` debug, `-vvvv` trace;
`RUST_LOG` overrides the flag). Errors always go to stderr as well, because
the agent reads them from there.

## Stages

A stage looks at one kind of hook event for a set of tools and either passes
(the next stage runs) or acts, which ends the pipeline for that event. Stages
run in the order below. Each one can be turned off, see
[Hooks](#hooks-turn-stages-on-and-off).

| Stage | Event | Tools | Default | Behavior |
| --- | --- | --- | --- | --- |
| `rtk` | before tool | `Bash`, `run_shell_command` | on | Passes the command to `rtk rewrite` and runs the rewritten command instead. |
| `flake-lock-summarization` | before tool | `Read`, `view_file`, `cat` | on | Blocks a read of `flake.lock` and returns a summary of its inputs and their changes against `HEAD`. |
| `read-write-guard` | before tool | `Write`, `Edit`, `MultiEdit`, `write_file`, `replace`, `Read`, `view_file`, `cat` | on | Blocks access to files matching a [rule](#read-write-guard-rules). Over 100 patterns ship built in. |
| `pre-commit-runner` | after tool | `Write`, `Edit`, `MultiEdit`, `write_file`, `replace` | on | Runs the `.pre-commit-config.yaml` hooks that match the edited file and reports the resulting diff and failures. |

Behavior worth knowing:

- **`rtk`** rewrites only when `rtk` prints a different, non-empty command. If
  `rtk` is missing or fails, the original command runs unchanged.
- **`flake-lock-summarization`** runs before `read-write-guard`, so it wins for
  `flake.lock`. If the file can't be summarized (invalid JSON, no `nodes`), the
  read falls through to `read-write-guard`, which blocks it with a generic
  message.
- **`read-write-guard`** replies to a blocked write with the command to use
  instead (for example `cargo update`) and what that command affects. A
  blocked read gets a short note suggesting `git diff`.
- **`pre-commit-runner`** runs each hook's `entry` directly, without the
  `pre-commit` CLI. A hook with an invalid `files` or `exclude` regex is
  logged and skipped.

Per-stage detail is in [`crates/stages`](crates/stages/README.md).

## Configuration

`inceptool` works without a config file. To change anything, create an
`inceptool.toml`. `inceptool config` prints the merged result: the built-in
rules and every setting you changed. Statusline settings you left alone are not
printed, see [Status line settings](#status-line-settings) for their defaults.

### Where config is read from

Built-in defaults come first. Then up to three files are merged over them,
each overriding the one before:

1. User config: `$XDG_CONFIG_HOME/inceptool/inceptool.toml`
   (`~/.config/inceptool/inceptool.toml` on Linux).
2. `inceptool.toml` at the root of the enclosing git repository.
3. `inceptool.toml` in the current directory, when that isn't the repository
   root.

A missing file is skipped. A file that can't be read, isn't valid TOML or has
an unknown key (including a misspelled one) is **ignored as a whole**: the
error is logged to stderr and the rest of that file, including any valid
settings in it, does not apply. Hooks stay fail-open so a typo can't break every tool call;
`inceptool config` instead exits non-zero and names the broken file, so run it
after editing.

How layers combine depends on the section: `[hooks]` and `[statusline]` merge
key by key, and `[[read-write-guard.rules]]` merges by `filename` (see below).

### Hooks: turn stages on and off

```toml
[hooks.rtk]
enabled = false

[hooks.pre-commit-runner]
enabled = false
```

| Key | Type | Default |
| --- | --- | --- |
| `hooks.<stage>.enabled` | bool | `true` |

`<stage>` is one of `rtk`, `flake-lock-summarization`, `read-write-guard`,
`pre-commit-runner`. Any other name is logged as an error on stderr and
ignored; the rest of the file still applies.

### Read-write guard rules

`[[read-write-guard.rules]]` adds guarded files or replaces a built-in one. A
rule with the same `filename` string as a built-in replaces it; any other
`filename` is added.

```toml
# Replace the built-in Cargo.lock rule.
[[read-write-guard.rules]]
filename = "Cargo.lock"
[read-write-guard.rules.access.deny_all]
hint = "Run `cargo update`, then review the diff before committing."
note = "(NOTE: this updates ALL Rust dependencies)"

# Guard a file nothing built-in covers.
[[read-write-guard.rules]]
filename = "my-tool.lock"
[read-write-guard.rules.access.deny_all]
hint = "Run `my-tool lock` to update it."
note = "(NOTE: this updates ALL my-tool dependencies)"

# Block reads only, with no hint to write.
[[read-write-guard.rules]]
filename = "**/fixtures/huge/**"
access = "deny_read"
```

**`filename`** is matched against the path in the tool call, in this order:

1. No `/` and no glob characters: an exact file name in any directory
   (`Cargo.lock`).
2. No `/`, with `*`, `?` or `[`: a glob against the file name (`*.pb.go`).
3. Contains `/`: a glob against the full path. A leading `**/` matches at any
   depth, as in `.gitignore` (`**/node_modules/**`).

**`access`** says what is blocked:

| Variant | Reads | Writes | Needs |
| --- | --- | --- | --- |
| `deny_all` | blocked | blocked | `hint`, `note` |
| `deny_write` | allowed | blocked | `hint`, `note` |
| `deny_read` | blocked | allowed | nothing; write as `access = "deny_read"` |
| `deny_all_with_diff` | blocked | blocked | `hint`, `note`; reserved, behaves like `deny_all` today |

`hint` is the command to suggest when a write is blocked. `note` is a caveat
about its scope, shown after the hint.

The built-in rules cover lockfiles for the common ecosystems, generated code
(`*.pb.go`, `*_pb2.py`), build and tool caches (`node_modules`, `.next`,
`__pycache__`, `.gradle`), VCS internals (`.git`, `.hg`, `.svn`), IDE state,
private keys, and binary and data files. The full list is in
[`src/config/base.toml`](src/config/base.toml); `inceptool config` prints it
after your overrides are applied.

### Status line settings

Everything under `[statusline]` is optional and merges key by key across the
layers. The values shown are the defaults, except the commented-out `size`
(unset by default) and the `[statusline.workday]` table, which has its own
defaults of 09:00 and 19:00.

```toml
[statusline.workday]
# Local-time working hours. Used to count days until a rate limit resets.
start = "09:00"
end = "19:00"

[statusline.context]
# Tokens the full bar stands for. Unset means the model's context window.
# size = 200_000
compact = 100_000     # shows the `compact` label
compact_now = 150_000 # shows `COMPACT NOW` and turns the rest of the bar red

[statusline.limits.five_hour]
show_from = 20 # percent used from which the limit is shown

[statusline.limits.week]
show_from = 40

[statusline.colors]
warn = 70     # percent used from which a limit turns yellow
critical = 90 # and from which it turns red

[statusline.palette]  # Catppuccin Frappé
blue = "#8caaee"        # model, agent label
mauve = "#ca9ee6"       # branch, vim mode
green = "#a6d189"       # context bar, lines added, low usage
yellow = "#e5c890"      # medium usage, slow git
red = "#e78284"         # context bar past `compact_now`, lines removed, high usage
teal = "#81c8be"        # ahead/behind, worktree label
overlay = "#838ba7"     # countdowns, session id, cost, untracked files
base = "#303446"        # text on the filled part of the bar
green_muted = "#51596d" # empty part of the bar
red_muted = "#674b59"   # empty part of the bar once it is red
```

A value that is out of range is logged and replaced by its default. That
applies to the three `context` keys together unless
`compact < compact_now <= size`, and to the two `colors` levels unless
`warn < critical`.

## Status line

`inceptool statusline` renders Claude Code's
[status line](https://code.claude.com/docs/en/statusline). Enable it in
`settings.json`:

```json
{
  "statusLine": {
    "type": "command",
    "command": "inceptool statusline",
    "refreshInterval": 1
  }
}
```

First line:

- the model name (`--model-version` keeps its version);
- a context bar, labelled `compact` at 100k tokens and marked `┃` at 150k
  (`COMPACT NOW`, shown in red together with the token count once reached);
- five-hour usage, once 20% or more is used, and weekly usage, once 40% or
  more is used, each with the time until it resets. Once that is a day or
  more, it is counted in working days (see `[statusline.workday]`): a date
  counts when at least half of its working hours are still ahead of you and
  before the reset, and weekends count like any other day;
- a git summary: the branch (unless it is the default one), commits ahead of
  and behind the upstream, a rebase or merge under way with its conflicted
  files, uncommitted lines added and removed (untracked files included), and
  the number of untracked files;
- the session id, and with `--cost` the session cost.

Second line, when present: vim mode, agent and worktree.

When git is too slow to ask on every refresh, the git summary is marked `⧗`
and leaves out the untracked-file lines.

All thresholds and colors above are configurable, see
[Status line settings](#status-line-settings).

## Nix and Home Manager

The flake provides the package and two Home Manager modules.

```nix
# flake.nix
{
  inputs.inceptool.url = "github:asakura/inceptool";
}
```

`inputs.inceptool.packages.<system>.default` is the package. It takes two
arguments you can override:

```nix
inputs.inceptool.packages.${system}.default.override {
  # Build with nixpkgs' own rustc/cargo instead of rust-overlay:
  rustToolchain = null;
  # Or pin a toolchain:
  # rustToolchain = pkgs.rust-bin.nightly.latest.default;
  # Or bring your own crane:
  # craneLib = myCustomCraneLib;
}
```

### Home Manager modules

- `homeModules.default` adds `programs.inceptool`.
- `homeModules.stylix` imports it and adds `stylix.targets.inceptool`, which
  fills `[statusline.palette]` from the stylix color scheme. It requires
  stylix's Home Manager module.

| Option under `programs.inceptool` | Default | Description |
| --- | --- | --- |
| `enable` | `false` | Turns on everything below. |
| `package` | `pkgs.inceptool` | Package to install and run. `null` installs nothing and runs `inceptool` from `PATH`. The package is not in nixpkgs: set it from this flake or an overlay. |
| `verbosity` | `0` | Log file verbosity, `0` to `4` (`-v` to `-vvvv`). |
| `settings` | `{ }` | Written to `~/.config/inceptool/inceptool.toml`; takes any key of that file. No file is written while empty. |
| `claudeCode.enable` | `false` | Adds inceptool's hooks to `programs.claude-code.settings`, next to your own. |
| `claudeCode.events` | `[ "PreToolUse" "PostToolUse" ]` | Hook events sent to inceptool. |
| `claudeCode.extraCommands` | `{ }` | Commands run after inceptool in the same hook group, by event. Each event must be in `events`. |
| `claudeCode.order` | default order priority | Order of inceptool's hook groups among the others for the same event, as with `lib.mkOrder`: lower runs first. |
| `claudeCode.statusLine.enable` | `false` | Sets inceptool as Claude Code's status line. Needs `claudeCode.enable`. |
| `claudeCode.statusLine.cost` | `false` | Passes `--cost`. |
| `claudeCode.statusLine.modelVersion` | `false` | Passes `--model-version`. |
| `claudeCode.statusLine.inputCommand` | `null` | Command piped in front of the status line; it must pass Claude Code's JSON through to stdout. |
| `geminiCli.hooks` | read-only | The `hooks` value for Gemini CLI. Nothing applies it for you: assign it to the settings of the module that manages Gemini CLI. |

```nix
# In a Home Manager configuration that already imports stylix
{ pkgs, inputs, ... }:
{
  imports = [ inputs.inceptool.homeModules.stylix ];

  programs.claude-code.enable = true;

  programs.inceptool = {
    enable = true;
    package = inputs.inceptool.packages.${pkgs.stdenv.hostPlatform.system}.default;
    verbosity = 2;

    claudeCode = {
      enable = true;
      statusLine.enable = true;
    };

    settings = {
      hooks.pre-commit-runner.enabled = false;
      statusline.workday = {
        start = "08:30";
        end = "17:30";
      };

      # A color set here wins over the one from stylix.
      statusline.palette.blue = "#ff0000";
    };
  };
}
```

## How it works

`inceptool <driver> <event>` reads one JSON hook payload from stdin, has the
driver normalize it into a protocol-level `Conn`, runs it through the stages
registered for that event, and writes the JSON response to stdout. When a
stage blocks the call, the response is a `block` decision with the reason, and
the process still exits `0`.

- **Stages are plugins.** Each is a struct implementing the `Stage` trait,
  declaring the event and tool names it handles. The engine runs them in
  registration order and stops at the first one that acts.
- **Drivers translate.** Claude's and Gemini's wire formats are adapted into
  one normalized protocol, so stages never see provider quirks.
- **Dispatch follows the command line.** The event name you pass picks the
  pipeline, not anything inside the payload.
- **Files are parsed, not pattern-matched.** `flake.lock` and
  `.pre-commit-config.yaml` are decoded by dedicated parsers.

Each crate's README covers its part, see [Workspace layout](#workspace-layout).

## Development

The Nix dev shell provides the pinned Rust toolchain and every external tool
the stages use (`git`, `pre-commit`, `nixfmt`, `shfmt`, `shellcheck`,
`cargo-nextest`, `cargo-deny`):

```sh
nix develop
```

Without Nix, install the toolchain from `rust-toolchain.toml` with `rustup`.
Everything works except the stages that depend on Nix-provided tools.

The checks CI and the project expect:

```sh
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets
cargo test --workspace --features test-util
cargo deny check
```

`cargo nextest run` is a faster alternative to `cargo test`, and
`cargo llvm-cov nextest --workspace --open` produces an HTML coverage report.

`nix flake check` is CI's merge gate: it runs `fmt`, `clippy`, the git hooks
(including the `actionlint` and `zizmor` workflow linters) and builds the SBOM
and the static musl release binaries. It does not run the tests. To build the
release binaries locally:

```sh
nix build .#inceptool-x86_64-linux-musl
nix build .#inceptool-aarch64-linux-musl
```

Releases and crates.io publishing are automated by
[release-plz](https://release-plz.dev), driven by conventional commits on
`main`. All code in this repository is AI-generated, human-directed and
reviewed.

## Workspace layout

- [`crates/protocol`](crates/protocol/README.md) (`inceptool-protocol`): the
  zero-copy wire protocol (`Conn`, `HookEvent` and friends) shared by
  everything else.
- [`crates/engine`](crates/engine/README.md) (`inceptool-engine`): the `Stage`
  trait and the `Registry` that dispatches hook events to stages.
- [`crates/driver-claude`](crates/driver-claude/README.md)
  (`inceptool-driver-claude`): maps Claude Code payloads to and from the
  protocol.
- [`crates/driver-gemini`](crates/driver-gemini/README.md)
  (`inceptool-driver-gemini`): the same for Gemini CLI.
- [`crates/parsers`](crates/parsers/README.md) (`inceptool-parsers`): zero-copy
  parsers for `flake.lock` and `.pre-commit-config.yaml`.
- [`crates/stages`](crates/stages/README.md) (`inceptool-stages`): the
  built-in stages.
- [`crates/parable`](crates/parable/README.md) (`inceptool-parable`): a
  zero-copy, context-aware Bash parser with a taint-tracking rule engine, for
  spotting shell-injection-shaped patterns. Not yet wired into
  `inceptool-stages`.
- [`crates/risk-data`](crates/risk-data/README.md) (`inceptool-risk-data`):
  validates and code-generates the command-risk lookup table `parable`'s build
  script reads. Build-time only.
- [`crates/corpus-parser`](crates/corpus-parser/README.md)
  (`inceptool-corpus-parser`): parses the `.tests` corpus format `parable`'s
  `build.rs` uses to generate its tests. Build-time only.
