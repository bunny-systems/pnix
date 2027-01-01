{
  sources ? import ./.pnix { },
  pkgs ? import sources.nixpkgs {
    config = { };
    overlays = [ ];
  },
}:
pkgs.callPackage ./package.nix { }
