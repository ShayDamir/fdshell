{ config, lib, pkgs, ... }:

let
  cfg = config.programs.fdshell;
in
{
  options.programs.fdshell = {
    enable = lib.mkEnableOption "fdshell";

    package = lib.mkPackageOption pkgs "fdshell" { };

    extraConfig = lib.mkOption {
      type = lib.types.lines;
      default = "";
      description = ''
        Extra configuration to write to
        $XDG_CONFIG_HOME/fdshell/config.fdshell, in fdshell syntax.
        It is written before the starship init, when enabled, so a
        PROMPT_COMMAND set here is preserved by the starship init.
      '';
    };

    enableStarship = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Source the fdshell starship init script from
        $XDG_CONFIG_HOME/fdshell/config.fdshell and install starship
        alongside fdshell. The init is fdshell-specific; upstream
        starship has no fdshell arm, so this module owns it. Disable
        to manage the init script yourself.
      '';
    };

    starshipPackage = lib.mkPackageOption pkgs "starship" { };
  };

  config = lib.mkIf cfg.enable {
    home.packages =
      [ cfg.package ]
      ++ lib.optionals cfg.enableStarship [ cfg.starshipPackage ];

    xdg.configFile."fdshell/config.fdshell".text = ''
      # $XDG_CONFIG_HOME/fdshell/config.fdshell: DO NOT EDIT -- this file
      # has been generated automatically by home-manager.
      ${cfg.extraConfig}

      ${lib.optionalString cfg.enableStarship ''
        source ${cfg.package}/share/fdshell/starship.fdshell''}
    '';
  };
}
