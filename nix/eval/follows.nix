# Written by pnix, changes are overwritten by `pnix init`.
{ allFollows, sources }:
declaration:
let
  toSource =
    setting: input: target:
    if builtins.isString target then
      sources.${target} or (throw "pnix: `${setting}.${input}` names `${target}`, which is not a pin")
    else
      target;

  forAll = builtins.mapAttrs (toSource "allFollows") allFollows;
  forPin = builtins.mapAttrs (toSource "follows") (declaration.follows or { });
in
removeAttrs forAll (declaration.excludeFollows or [ ]) // forPin
