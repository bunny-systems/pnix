# Written by pnix, changes are overwritten by `pnix init`.
{
  allFollows ? { },
  replace ? { },
  readOverrides ? true,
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
  overrides = if readOverrides then import ./eval/override.nix lock.pins else { };
  followsOf = import ./eval/follows.nix { inherit allFollows sources; };
  loadFlake = import ./eval/flake-lock.nix { inherit fetch; };
  loadProject = import ./eval/project.nix;

  load =
    name:
    { declaration, locked }:
    let
      source = overrides.${name} or (toSource locked (applyPatches locked (fetch locked.fetch)));
      folder = if declaration ? dir then source.outPath + "/${declaration.dir}" else source.outPath;
      follows = followsOf declaration;
      isFlake = declaration.flake or (builtins.pathExists (folder + "/flake.nix"));
    in
    if isFlake then
      loadFlake {
        inherit
          name
          source
          folder
          follows
          ;
      }
    else
      source
      // {
        outPath = folder;
        sources = loadProject {
          inherit
            name
            folder
            follows
            system
            ;
        };
      };

  sources = builtins.mapAttrs (name: pin: replace.${name} or (load name pin)) lock.pins;
  notPins = builtins.attrNames (removeAttrs replace (builtins.attrNames lock.pins));
in
if notPins == [ ] then sources else throw "pnix: `replace.${builtins.head notPins}` is not a pin"
