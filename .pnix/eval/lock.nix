# Written by pnix, changes are overwritten by `pnix init`.
file:
let
  lock = builtins.fromJSON (builtins.readFile file);
in
if !builtins.pathExists file then
  throw "pnix: there is no `${toString file}` yet, run `pnix update`"
else if lock.format or null != 1 then
  throw "pnix: `${toString file}` does not fit the files next to it, run `pnix init` and `pnix update`"
else
  lock
