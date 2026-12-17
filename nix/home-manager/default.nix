# Home Manager module for inceptool: installs the binary, writes the user
# configuration layer and wires inceptool into Claude Code.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.inceptool;
  inherit (cfg) claudeCode;
  toml = pkgs.formats.toml { };
  json = pkgs.formats.json { };

  executable = if cfg.package == null then "inceptool" else lib.getExe cfg.package;

  # The shell command that runs inceptool with `args`.
  command =
    args:
    lib.concatStringsSep " " (
      [ executable ]
      ++ lib.optional (cfg.verbosity > 0) "-${lib.strings.replicate cfg.verbosity "v"}"
      ++ args
    );

  hooksFor =
    driver: events:
    lib.genAttrs events (event: [
      {
        matcher = "";
        hooks = [
          {
            type = "command";
            command = command [
              driver
              event
            ];
          }
        ];
      }
    ]);
in
{
  options.programs.inceptool = {
    enable = lib.mkEnableOption "inceptool";

    package = lib.mkPackageOption pkgs "inceptool" {
      nullable = true;
      extraDescription = ''
        It is not in nixpkgs: add it with an overlay, or set it to the package
        from the inceptool flake. When null, nothing is installed and the
        generated commands look up `inceptool` in `PATH`.
      '';
    };

    verbosity = lib.mkOption {
      type = lib.types.ints.between 0 4;
      default = 0;
      description = ''
        Verbosity of inceptool's log file in the generated commands: 1 logs
        warnings, 2 info, 3 debug and 4 trace.
      '';
    };

    settings = lib.mkOption {
      inherit (toml) type;
      default = { };
      example = {
        hooks.rtk.enabled = false;
        statusline.workday = {
          start = "08:30";
          end = "17:30";
        };
      };
      description = ''
        Settings written to {file}`$XDG_CONFIG_HOME/inceptool/inceptool.toml`.
        No file is written while this is empty. Run `inceptool config` to see
        every key and its current value.
      '';
    };

    claudeCode = {
      enable = lib.mkEnableOption "inceptool's hooks in {option}`programs.claude-code.settings`";

      events = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [
          "PreToolUse"
          "PostToolUse"
        ];
        description = ''
          Claude Code hook events sent to inceptool. The default covers the
          events its built-in stages act on.
        '';
      };

      statusLine = {
        enable = lib.mkEnableOption "inceptool as Claude Code's status line";

        cost = lib.mkEnableOption "the estimated session cost in the status line";

        modelVersion = lib.mkEnableOption "the version in the status line's model name";

        inputCommand = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = null;
          example = "tee /tmp/claude-statusline.json";
          description = ''
            Command placed in front of the status line in a pipe. It receives
            Claude Code's JSON on stdin and must pass it on to stdout.
          '';
        };
      };
    };

    geminiCli.hooks = lib.mkOption {
      inherit (json) type;
      readOnly = true;
      description = ''
        The `hooks` value that sends Gemini CLI's tool events to inceptool. It
        is not applied anywhere by itself: assign it to the settings of the
        module that manages your Gemini CLI.
      '';
    };
  };

  config = lib.mkMerge [
    {
      programs.inceptool.geminiCli.hooks = hooksFor "gemini" [
        "BeforeTool"
        "AfterTool"
      ];
    }

    (lib.mkIf cfg.enable {
      home.packages = lib.optional (cfg.package != null) cfg.package;
    })

    (lib.mkIf (cfg.enable && cfg.settings != { }) {
      xdg.configFile."inceptool/inceptool.toml".source = toml.generate "inceptool.toml" cfg.settings;
    })

    (lib.mkIf (cfg.enable && claudeCode.enable && claudeCode.events != [ ]) {
      programs.claude-code.settings.hooks = hooksFor "claude" claudeCode.events;
    })

    (lib.mkIf (cfg.enable && claudeCode.enable && claudeCode.statusLine.enable) {
      programs.claude-code.settings.statusLine = {
        type = "command";
        command =
          lib.optionalString (claudeCode.statusLine.inputCommand != null) (
            claudeCode.statusLine.inputCommand + " | "
          )
          + command (
            [ "statusline" ]
            ++ lib.optional claudeCode.statusLine.cost "--cost"
            ++ lib.optional claudeCode.statusLine.modelVersion "--model-version"
          );
      };
    })
  ];
}
