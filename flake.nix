{
  description = "inceptool: an extensible LLM agent hook architecture";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";

    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    crane.url = "github:ipetkov/crane";

    git-hooks = {
      url = "github:cachix/git-hooks.nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      nixpkgs,
      flake-utils,
      rust-overlay,
      crane,
      git-hooks,
      ...
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
        };

        rustToolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
        craneLib = (crane.mkLib pkgs).overrideToolchain (_: rustToolchain);

        # parable's build.rs generates its tests from corpus/*.tests, which the
        # default cargo-sources filter drops (yielding zero generated tests).
        src = pkgs.lib.cleanSourceWith {
          src = ./.;
          filter = path: type: (craneLib.filterCargoSources path type) || (pkgs.lib.hasSuffix ".tests" path);
          name = "source";
        };

        commonArgs = {
          inherit src;
          strictDeps = true;
        };

        # Workspace-wide derivations (deps cache, fmt, clippy) cover every crate, so
        # they must not inherit the root crate's name and version from Cargo.toml.
        workspaceArgs = commonArgs // {
          pname = "inceptool-workspace";
          version = "0.0.0";
        };

        cargoArtifacts = craneLib.buildDepsOnly workspaceArgs;

        inceptool = pkgs.callPackage ./package.nix { inherit crane; };

        # cargo-cyclonedx emits one BOM per workspace member; only the root
        # `inceptool` one describes the shipped binary, so it alone is installed.
        inceptool-sbom = craneLib.mkCargoDerivation (
          commonArgs
          // {
            inherit cargoArtifacts;
            pname = "inceptool-sbom";
            nativeBuildInputs = [ pkgs.cargo-cyclonedx ];
            buildPhaseCargoCommand = "cargo cyclonedx --format json --spec-version 1.5 --override-filename inceptool.cdx";
            installPhaseCommand = "install -Dm444 inceptool.cdx.json $out/inceptool.cdx.json";
            doInstallCargoArtifacts = false;
          }
        );

        # Env prefix that prevents ~/.cargo/config.toml from leaking into hook
        # invocations. CARGO_ENCODED_RUSTFLAGS (tier 1 in cargo's 3-tier
        # precedence) beats config-level [target.xxx].rustflags (tier 3),
        # neutralising nightly-only -Z flags.  The explicit linker overrides
        # the config-level [target.xxx].linker, avoiding pinned store paths or
        # absent system binaries.
        cargoHookEnv = "CARGO_ENCODED_RUSTFLAGS='' CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=${pkgs.stdenv.cc}/bin/cc";

        gitHooks = {
          cargo-check = {
            enable = true;
            entry = "env ${cargoHookEnv} ${rustToolchain}/bin/cargo check";
            pass_filenames = false;
          };

          clippy = {
            enable = true;
            entry = "env ${cargoHookEnv} ${rustToolchain}/bin/cargo clippy --";
            pass_filenames = false;
          };

          rustfmt.enable = true;
          taplo.enable = true;
          gitleaks.enable = true;
          nixfmt.enable = true;
          shfmt.enable = true;
          shellcheck.enable = true;
          actionlint.enable = true;

          # The built-in `files` only covers workflows; local actions live under
          # .github/actions/ and need auditing too, as does the Dependabot config.
          zizmor = {
            enable = true;
            entry = "${pkgs.zizmor}/bin/zizmor --offline";
            files = "^\\.github/(workflows/|actions/|dependabot\\.yml$)";
          };

          cargo-deny = {
            enable = true;
            entry = "${pkgs.cargo-deny}/bin/cargo-deny check";
            files = "(Cargo\\.lock|deny\\.toml)$";
            pass_filenames = false;
          };
        };

        runGitHooks =
          hooks:
          git-hooks.lib.${system}.run {
            src = ./.;
            package = pkgs.prek;
            inherit hooks;
          };

        # Developer-facing hooks: the full set, installed by the devShell.
        gitHooksCheck = runGitHooks gitHooks;

        # The Nix sandbox has no network, so hooks that fetch from crates.io or
        # the advisory DB cannot run there. clippy is covered by `checks.clippy`
        # (vendored deps); cargo-deny runs as a separate CI step.
        gitHooksSandboxCheck = runGitHooks (
          gitHooks
          // {
            cargo-check.enable = false;
            clippy.enable = false;
            cargo-deny.enable = false;
          }
        );

        # Static, fully self-contained Linux binaries for release artifacts.
        # The *build* platform stays the normal glibc x86_64-linux toolchain;
        # only the final crate output is cross-compiled to a musl target,
        # statically linked, via the matching `pkgsCross` C toolchain as
        # the linker. This avoids `pkgsStatic`, which would also make rustc
        # itself a static-musl binary - that combination crashes proc-macro
        # build scripts.
        mkMuslPackage =
          crossPkgs: targetTriple:
          let
            targetEnvVar = pkgs.lib.toUpper (builtins.replaceStrings [ "-" ] [ "_" ] targetTriple);
            crossCC = "${crossPkgs.stdenv.cc.targetPrefix}cc";

            muslArgs = commonArgs // {
              pname = "inceptool";
              doCheck = false;
              CARGO_BUILD_TARGET = targetTriple;
              "CARGO_TARGET_${targetEnvVar}_LINKER" = crossCC;
              "CC_${builtins.replaceStrings [ "-" ] [ "_" ] targetTriple}" = crossCC;
              RUSTFLAGS = "-C target-feature=+crt-static";
              depsBuildBuild = [ crossPkgs.stdenv.cc ];
            };

            muslCargoArtifacts = craneLib.buildDepsOnly muslArgs;
          in
          craneLib.buildPackage (muslArgs // { cargoArtifacts = muslCargoArtifacts; });

        muslPackages = pkgs.lib.optionalAttrs (system == "x86_64-linux") {
          inceptool-x86_64-linux-musl = mkMuslPackage pkgs.pkgsCross.musl64 "x86_64-unknown-linux-musl";
          inceptool-aarch64-linux-musl = mkMuslPackage pkgs.pkgsCross.aarch64-multiplatform-musl "aarch64-unknown-linux-musl";
        };
      in
      {
        packages = {
          inherit inceptool inceptool-sbom;
          default = inceptool;
        }
        // muslPackages;

        # `nix flake check` builds `checks` but only evaluates `packages`, so the
        # shipped artifacts that do not run tests are listed here: a musl break
        # would otherwise first surface in release-assets, after the crates.io
        # publish. `inceptool` itself is left out on purpose: its build runs the
        # test suite, which CI runs separately.
        checks = {
          inherit inceptool-sbom;

          fmt = craneLib.cargoFmt { inherit (workspaceArgs) src pname version; };

          clippy = craneLib.cargoClippy (
            workspaceArgs
            // {
              inherit cargoArtifacts;
              cargoClippyExtraArgs = "--workspace --all-targets -- -D warnings";
            }
          );

          git-hooks = gitHooksSandboxCheck;

          home-modules = import ./nix/tests/home-modules.nix { inherit pkgs; };
        }
        // muslPackages;

        devShells.default = pkgs.mkShell {
          inputsFrom = [ inceptool ];
          RUSTFLAGS = "";

          shellHook = ''
            ${gitHooksCheck.shellHook}
          '';

          packages = with pkgs; [
            rustToolchain
            git
            cargo-deny
            # Upstream test suite SIGSEGVs in the sandbox with the current toolchain.
            (cargo-llvm-cov.overrideAttrs { doCheck = false; })
            cargo-nextest
            git-cliff
            nixfmt
            shfmt
            shellcheck
            actionlint
            zizmor
            rtk
          ];
        };

        formatter = pkgs.nixfmt-tree;
      }
    )
    // {
      homeModules = {
        default = ./nix/home-manager/default.nix;
        stylix = ./nix/home-manager/stylix.nix;
      };
    };
}
