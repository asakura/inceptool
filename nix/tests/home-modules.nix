# Evaluates the home modules against stand-ins for home-manager and stylix, and
# compares the inceptool.toml they generate with the expected settings.
{ pkgs }:
let
  inherit (pkgs) lib;

  toml = pkgs.formats.toml { };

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

  generated =
    module:
    (lib.evalModules {
      specialArgs = { inherit pkgs; };
      modules = [
        stubs
        ../home-manager/stylix.nix
        module
      ];
    }).config.xdg.configFile;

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

  noFile = generated { } == { };
in
assert lib.assertMsg noFile "no inceptool.toml must be written without stylix or settings";
pkgs.runCommandLocal "inceptool-home-modules" { } ''
  ${lib.concatStrings (lib.mapAttrsToList compare cases)}
  touch $out
''
