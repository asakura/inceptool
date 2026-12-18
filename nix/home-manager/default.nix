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

  # One hook group per event: inceptool's command, then `extra.${event}`.
  hooksFor =
    driver: events: extra:
    lib.genAttrs events (event: [
      {
        matcher = "";
        hooks =
          map
            (command: {
              type = "command";
              inherit command;
            })
            (
              [
                (command [
                  driver
                  event
                ])
              ]
              ++ extra.${event} or [ ]
            );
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
        the built-in rules and your overrides; untouched statusline settings
        are not printed.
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

      extraCommands = lib.mkOption {
        type = lib.types.attrsOf (lib.types.listOf lib.types.str);
        default = { };
        example = {
          Notification = [ "notify-send 'Claude Code'" ];
        };
        description = ''
          Commands run after inceptool in the same hook group, by event. Each
          event must be listed in {option}`events`.
        '';
      };

      order = lib.mkOption {
        type = lib.types.int;
        default = lib.modules.defaultOrderPriority;
        defaultText = lib.literalExpression "lib.modules.defaultOrderPriority";
        example = lib.literalExpression "lib.mkBefore 0";
        description = ''
          Order of inceptool's hook groups among the others defined for the
          same event, as with {function}`lib.mkOrder`: lower runs first. Use
          500 to run before groups defined with the default order.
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
      ] { };
    }

    (lib.mkIf cfg.enable {
      home.packages = lib.optional (cfg.package != null) cfg.package;
    })

    (lib.mkIf (cfg.enable && cfg.settings != { }) {
      xdg.configFile."inceptool/inceptool.toml".source = toml.generate "inceptool.toml" cfg.settings;
    })

    (lib.mkIf (cfg.enable && claudeCode.enable && claudeCode.events != [ ]) {
      assertions = [
        {
          assertion = lib.all (event: lib.elem event claudeCode.events) (
            lib.attrNames claudeCode.extraCommands
          );
          message = "programs.inceptool.claudeCode.extraCommands has events missing from programs.inceptool.claudeCode.events";
        }
      ];

      programs.claude-code.settings.hooks = lib.mapAttrs (_: lib.mkOrder claudeCode.order) (
        hooksFor "claude" claudeCode.events claudeCode.extraCommands
      );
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
