{
  pins.nixpkgs = {
    source = "https://github.com/NixOS/nixpkgs";
    branch = "nixos-unstable";
    flake = false;
  };

  pins.fenix = {
    source = "https://github.com/nix-community/fenix";
    follows.nixpkgs = "nixpkgs";
  };
}
