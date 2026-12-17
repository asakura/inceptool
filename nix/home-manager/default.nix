# Home Manager module for inceptool's user configuration layer. Installing the
# binary stays with the consumer.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.inceptool;
  toml = pkgs.formats.toml { };
in
{
  options.programs.inceptool.settings = lib.mkOption {
    inherit (toml) type;
    default = { };
    example = {
      statusline.workday.start = "08:30";
    };
    description = ''
      Settings written to {file}`$XDG_CONFIG_HOME/inceptool/inceptool.toml`.
      No file is written while this is empty.
    '';
  };

  config = lib.mkIf (cfg.settings != { }) {
    xdg.configFile."inceptool/inceptool.toml".source = toml.generate "inceptool.toml" cfg.settings;
  };
}
