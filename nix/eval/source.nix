# Written by pnix, changes are overwritten by `pnix init`.
locked: outPath:
let
  toFlakeDate = import ./date.nix;

  onlyIf = condition: attributes: if condition then attributes else { };
  isFolder = locked.fetch.kind != "fetchurl";
in
{
  inherit outPath;
}
// onlyIf (locked ? commit) {
  rev = locked.commit;
  shortRev = builtins.substring 0 7 locked.commit;
}
// onlyIf (locked ? date) {
  lastModified = locked.date;
  lastModifiedDate = toFlakeDate locked.date;
}
// onlyIf (locked.fetch ? hash && isFolder) {
  narHash = locked.patchedHash or locked.fetch.hash;
}
// onlyIf (locked ? version) {
  inherit (locked) version;
}
