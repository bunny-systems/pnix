# Written by pnix, changes are overwritten by `pnix init`.
{
  name,
  source,
  folder,
  inputs,
  follows,
}:
let
  file = folder + "/flake.nix";
  flake =
    if builtins.pathExists file then import file else throw "pnix: `${name}` has no `flake.nix`";

  declared = removeAttrs (builtins.functionArgs flake.outputs // flake.inputs or { }) [ "self" ];
  missing =
    input: _:
    follows.${input}
      or (throw "pnix: the input `${input}` of `${name}` is not in its `flake.lock`, set it with `follows`");
  allInputs = builtins.mapAttrs missing declared // inputs;

  outputs = flake.outputs (allInputs // { self = result; });

  # Only the version of the flake itself wins over ours, like Nix does it.
  result =
    source
    // outputs
    // removeAttrs source [ "version" ]
    // {
      outPath = folder;
      inputs = allInputs;
      sourceInfo = source;
      inherit outputs;
      _type = "flake";
    };
in
result
