# Written by pnix, changes are overwritten by `pnix init`.
{
  allFollows,
  fetch,
  lock,
  system,
}:
let
  # Without its own patches, or nixpkgs would need itself to be patched.
  nixpkgs =
    let
      followed = allFollows.nixpkgs or "nixpkgs";
    in
    if !builtins.isString followed then
      followed
    else if lock.pins ? ${followed} then
      fetch lock.pins.${followed}.locked.fetch
    else
      throw "pnix: patches are applied by nixpkgs, but there is no pin `${followed}`, set `allFollows.nixpkgs`";

  pkgs = import nixpkgs {
    inherit system;
    config = { };
    overlays = [ ];
  };

  fetchPatch = patch: fetch (patch // { kind = if patch ? url then "fetchurl" else "file"; });

  isNeeded = patch: !(patch.merged or false);

  patched =
    locked: source:
    (pkgs.applyPatches {
      name = "source";
      src = source;
      patches = map fetchPatch (builtins.filter isNeeded locked.patches);
      patchFlags = [
        "-p1"
        "--no-backup-if-mismatch"
      ];
      outputHashMode = "recursive";
      outputHashAlgo = "sha256";
      outputHash = locked.patchedHash;
    }).overrideAttrs
      (_: {
        allowSubstitutes = true;
      });
in
locked: source: if locked ? patchedHash then (patched locked source).outPath else source
