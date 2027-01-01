{
  description = "Pins for Nix, declared in Nix";

  outputs =
    _:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forEachSystem =
        build:
        builtins.listToAttrs (
          map (system: {
            name = system;
            value = build system (import ./.pnix { inherit system; });
          }) systems
        );
      pkgsFor =
        system: sources:
        import sources.nixpkgs {
          inherit system;
          config = { };
          overlays = [ ];
        };
    in
    {
      packages = forEachSystem (
        system: sources: {
          default = import ./default.nix { pkgs = pkgsFor system sources; };
        }
      );
      devShells = forEachSystem (
        system: sources: {
          default = import ./shell.nix {
            inherit sources system;
            pkgs = pkgsFor system sources;
          };
        }
      );
    };
}
