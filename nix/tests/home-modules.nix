# Evaluates the home modules against stand-ins for home-manager and stylix, and
# compares what they generate with the expected files, packages and settings.
{ pkgs }:
let
  inherit (pkgs) lib;

  toml = pkgs.formats.toml { };
  json = pkgs.formats.json { };

  package = pkgs.writeShellScriptBin "inceptool" "";
  exe = lib.getExe package;

  # Catppuccin Frappé, as `config.lib.stylix.colors` exposes it.
  colors = {
    base00 = "303446";
    base03 = "51576d";
    base04 = "626880";
    base05 = "c6d0f5";
    base08 = "e78284";
    base0A = "e5c890";
    base0B = "a6d189";
    base0C = "81c8be";
    base0D = "8caaee";
    base0E = "ca9ee6";
  };

  # inceptool's built-in palette, except `green_muted`, which is base03.
  palette = {
    blue = "#8caaee";
    mauve = "#ca9ee6";
    green = "#a6d189";
    yellow = "#e5c890";
    red = "#e78284";
    teal = "#81c8be";
    overlay = "#838ba7";
    base = "#303446";
    green_muted = "#51576d";
    red_muted = "#674b59";
  };

  stubs =
    { config, ... }:
    {
      options = {
        xdg.configFile = lib.mkOption {
          type = lib.types.attrsOf (
            lib.types.submodule { options.source = lib.mkOption { type = lib.types.path; }; }
          );
          default = { };
        };
        home.packages = lib.mkOption {
          type = lib.types.listOf lib.types.package;
          default = [ ];
        };
        programs.claude-code.settings = lib.mkOption {
          inherit (json) type;
          default = { };
        };
        assertions = lib.mkOption {
          type = lib.types.listOf lib.types.unspecified;
          default = [ ];
        };
        lib = lib.mkOption { type = lib.types.attrsOf lib.types.attrs; };
        stylix.enable = lib.mkEnableOption "stylix";
      };

      config.lib.stylix = {
        inherit colors;
        mkEnableTarget =
          name: default:
          lib.mkOption {
            inherit default;
            type = lib.types.bool;
            description = "Whether to enable theming for ${name}.";
          };
      };
    };

  evaluate =
    module:
    (lib.evalModules {
      specialArgs = { inherit pkgs; };
      modules = [
        stubs
        ../home-manager/stylix.nix
        { programs.inceptool.package = package; }
        module
      ];
    }).config;

  generated =
    module:
    (evaluate {
      imports = [ module ];
      programs.inceptool.enable = true;
    }).xdg.configFile;

  hook = command: {
    matcher = "";
    hooks = [
      {
        type = "command";
        inherit command;
      }
    ];
  };

  claude =
    inceptool:
    (evaluate {
      programs.inceptool = {
        enable = true;
      }
      // inceptool;
    }).programs.claude-code.settings;

  assertions = {
    "nothing is configured while disabled" =
      let
        config = evaluate {
          programs.inceptool = {
            settings.hooks.rtk.enabled = false;
            claudeCode = {
              enable = true;
              statusLine.enable = true;
            };
          };
        };
      in
      config.xdg.configFile == { }
      && config.home.packages == [ ]
      && config.programs.claude-code.settings == { };

    "enable installs the package" =
      (evaluate { programs.inceptool.enable = true; }).home.packages == [ package ];

    "a null package installs nothing" =
      (evaluate {
        programs.inceptool = {
          enable = true;
          package = lib.mkForce null;
        };
      }).home.packages == [ ];

    "no inceptool.toml without stylix or settings" = generated { } == { };

    "Claude Code is untouched by default" = claude { } == { };

    "Claude Code hooks" =
      claude { claudeCode.enable = true; } == {
        hooks = {
          PreToolUse = [ (hook "${exe} claude PreToolUse") ];
          PostToolUse = [ (hook "${exe} claude PostToolUse") ];
        };
      };

    "Claude Code events and verbosity" =
      claude {
        verbosity = 4;
        claudeCode = {
          enable = true;
          events = [ "Notification" ];
        };
      } == {
        hooks.Notification = [ (hook "${exe} -vvvv claude Notification") ];
      };

    "hooks merge with the user's own" =
      let
        settings =
          (evaluate {
            programs.inceptool = {
              enable = true;
              claudeCode.enable = true;
            };
            programs.claude-code.settings.hooks.PreToolUse = [ (hook "mine") ];
          }).programs.claude-code.settings;
      in
      lib.sort (a: b: builtins.toJSON a < builtins.toJSON b) settings.hooks.PreToolUse
      == lib.sort (a: b: builtins.toJSON a < builtins.toJSON b) [
        (hook "mine")
        (hook "${exe} claude PreToolUse")
      ];

    "extra commands share the hook group" =
      claude {
        claudeCode = {
          enable = true;
          events = [ "Notification" ];
          extraCommands.Notification = [ "notify" ];
        };
      } == {
        hooks.Notification = [
          {
            matcher = "";
            hooks = [
              {
                type = "command";
                command = "${exe} claude Notification";
              }
              {
                type = "command";
                command = "notify";
              }
            ];
          }
        ];
      };

    "extra commands for an unlisted event fail an assertion" =
      let
        config = evaluate {
          programs.inceptool = {
            enable = true;
            claudeCode = {
              enable = true;
              extraCommands.Stop = [ "x" ];
            };
          };
        };
      in
      lib.any (a: !a.assertion) config.assertions;

    "hook order places the groups among the user's own" =
      let
        settings =
          (evaluate {
            programs.inceptool = {
              enable = true;
              claudeCode = {
                enable = true;
                order = 500;
              };
            };
            programs.claude-code.settings.hooks.PreToolUse = [ (hook "mine") ];
          }).programs.claude-code.settings;
      in
      settings.hooks.PreToolUse == [
        (hook "${exe} claude PreToolUse")
        (hook "mine")
      ];

    "status line" =
      claude {
        claudeCode = {
          enable = true;
          events = [ ];
          statusLine.enable = true;
        };
      } == {
        statusLine = {
          type = "command";
          command = "${exe} statusline";
        };
      };

    "status line with flags and an input command" =
      claude {
        verbosity = 2;
        claudeCode = {
          enable = true;
          events = [ ];
          statusLine = {
            enable = true;
            cost = true;
            modelVersion = true;
            inputCommand = "tee-somewhere";
          };
        };
      } == {
        statusLine = {
          type = "command";
          command = "tee-somewhere | ${exe} -vv statusline --cost --model-version";
        };
      };

    "Gemini CLI hooks" =
      (evaluate {
        programs.inceptool = {
          enable = true;
          verbosity = 1;
        };
      }).programs.inceptool.geminiCli.hooks == {
        BeforeTool = [ (hook "${exe} -v gemini BeforeTool") ];
        AfterTool = [ (hook "${exe} -v gemini AfterTool") ];
      };
  };

  failed = lib.attrNames (lib.filterAttrs (_: passed: !passed) assertions);

  cases = {
    themed = {
      module.stylix.enable = true;
      expected.statusline.palette = palette;
    };

    merged = {
      module = {
        stylix.enable = true;
        programs.inceptool.settings = {
          hooks.pre-commit-runner.enabled = false;
          statusline.palette.blue = "#ff0000";
        };
      };
      expected = {
        hooks.pre-commit-runner.enabled = false;
        statusline.palette = palette // {
          blue = "#ff0000";
        };
      };
    };

    stylix-disabled = {
      module.programs.inceptool.settings.statusline.colors.warn = 60;
      expected.statusline.colors.warn = 60;
    };

    target-disabled = {
      module = {
        stylix = {
          enable = true;
          targets.inceptool.enable = false;
        };
        programs.inceptool.settings.statusline.colors.warn = 60;
      };
      expected.statusline.colors.warn = 60;
    };
  };

  compare =
    name:
    { module, expected }:
    ''
      diff -u ${toml.generate "${name}-expected.toml" expected} \
        ${(generated module)."inceptool/inceptool.toml".source}
    '';
in
assert lib.assertMsg (failed == [ ]) "failed: ${lib.concatStringsSep "; " failed}";
pkgs.runCommandLocal "inceptool-home-modules" { } ''
  ${lib.concatStrings (lib.mapAttrsToList compare cases)}
  touch $out
''
