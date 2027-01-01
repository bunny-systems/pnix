# Written by pnix, changes are overwritten by `pnix init`.
{
  name,
  folder,
  follows,
  system,
}:
let
  itsPnix = folder + "/.pnix";
  load = import itsPnix;
  fits = builtins.isFunction load && builtins.functionArgs load ? replace;

  inherit (builtins.fromJSON (builtins.readFile (itsPnix + "/pins.lock.json"))) pins;
in
if !builtins.pathExists itsPnix then
  throw "pnix: `${name}` has no `.pnix`, so it has no `sources`"
else if !fits then
  throw "pnix: `${name}` uses another version of pnix, run `pnix init` and `pnix update` there"
else
  load {
    replace = builtins.intersectAttrs pins follows;
    allFollows = follows;
    readOverrides = false;
    inherit system;
  }
