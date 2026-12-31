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

  load = pin: toSource pin.locked (applyPatches pin.locked (fetch pin.locked.fetch));
in
builtins.mapAttrs (_: load) lock.pins
