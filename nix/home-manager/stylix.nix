# Stylix target for inceptool: fills the status line's palette from the base16
# scheme. Requires stylix's Home Manager module.
{ config, lib, ... }:
let
  inherit (config.lib.stylix) colors;

  channels =
    color:
    map (offset: lib.fromHexString (builtins.substring offset 2 color)) [
      0
      2
      4
    ];

  # The color `numerator / denominator` of the way from `from` to `to`, for the
  # shades base16 has no slot for. Rounds each channel to the nearest value.
  mix =
    numerator: denominator: from: to:
    lib.concatStrings (
      lib.zipListsWith (
        a: b:
        lib.toLower (
          lib.fixedWidthString 2 "0" (
            lib.toHexString ((a * (denominator - numerator) + b * numerator + denominator / 2) / denominator)
          )
        )
      ) (channels from) (channels to)
    );

  palette = {
    blue = colors.base0D;
    mauve = colors.base0E;
    green = colors.base0B;
    yellow = colors.base0A;
    red = colors.base08;
    teal = colors.base0C;
    # Secondary text: base04 alone is a surface color in many schemes.
    overlay = mix 1 3 colors.base04 colors.base05;
    base = colors.base00;
    green_muted = colors.base03;
    red_muted = mix 3 10 colors.base00 colors.base08;
  };
in
{
  imports = [ ./default.nix ];

  options.stylix.targets.inceptool.enable = config.lib.stylix.mkEnableTarget "inceptool" true;

  config = lib.mkIf (config.stylix.enable && config.stylix.targets.inceptool.enable) {
    programs.inceptool.settings.statusline.palette = lib.mapAttrs (
      _: color: lib.mkDefault "#${color}"
    ) palette;
  };
}
