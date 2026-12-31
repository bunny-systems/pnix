# Written by pnix, changes are overwritten by `pnix init`.
let
  lock = import ./eval/lock.nix ./pins.lock.json;
  fetch = import ./eval/fetch.nix { project = ../.; };
  toSource = import ./eval/source.nix;

  load = pin: toSource pin.locked (fetch pin.locked.fetch);
in
builtins.mapAttrs (_: load) lock.pins
