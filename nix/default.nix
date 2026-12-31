# Written by pnix, changes are overwritten by `pnix init`.
{
  allFollows ? { },
  system ? builtins.currentSystem or "x86_64-linux",
}:
let
  lock = import ./eval/lock.nix ./pins.lock.json;
  fetch = import ./eval/fetch.nix { project = ../.; };
  applyPatches = import ./eval/patch.nix {
    inherit
      allFollows
      fetch
      lock
      system
      ;
  };
  toSource = import ./eval/source.nix;
  overrides = import ./eval/override.nix lock.pins;
  loadFlake = import ./eval/flake-lock.nix { inherit fetch; };
  followsOf = import ./eval/follows.nix { inherit allFollows sources; };

  load =
    name:
    { declaration, locked }:
    let
      source = overrides.${name} or (toSource locked (applyPatches locked (fetch locked.fetch)));
      folder = if declaration ? dir then source.outPath + "/${declaration.dir}" else source.outPath;
      isFlake = declaration.flake or (builtins.pathExists (folder + "/flake.nix"));
    in
    if isFlake then
      loadFlake {
        inherit name source folder;
        follows = followsOf declaration;
      }
    else
      source;

  sources = builtins.mapAttrs load lock.pins;
in
sources
