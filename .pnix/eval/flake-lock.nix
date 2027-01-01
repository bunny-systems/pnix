# Written by pnix, changes are overwritten by `pnix init`.
{ fetch }:
{
  name,
  source,
  folder,
  follows,
}:
let
  callFlake = import ./flake.nix;
  toLocked = import ./flake-input.nix;
  toSource = import ./source.nix;

  file = folder + "/flake.lock";
  withoutInputs = {
    root = "root";
    nodes.root = { };
  };
  lock =
    if builtins.pathExists file then builtins.fromJSON (builtins.readFile file) else withoutInputs;

  # An input is the name of a node, or the path to it from the root, if it follows another input.
  nodeOf =
    input:
    if builtins.isList input then builtins.foldl' step nodes.${lock.root} input else nodes.${input};
  step =
    node: input:
    node.inputs.${input}
      or (throw "pnix: an input of `${name}` follows `${input}`, which does not exist, set it with `follows`");

  # What is followed is a finished source, but another input can follow the inputs in it.
  asNode = result: {
    inherit result;
    inputs = builtins.mapAttrs (_: asNode) (result.inputs or { });
  };
  followed = builtins.mapAttrs (_: asNode) follows;

  fetchInput =
    inputName: original:
    let
      locked = toLocked inputName original;
    in
    toSource locked (fetch locked.fetch) // builtins.intersectAttrs { revCount = null; } original;

  isInParent = locked: locked.type == "path" && builtins.substring 0 1 locked.path != "/";
  within = parent: path: if path == "" then parent else parent + "/${path}";

  place =
    nodeName: node:
    let
      # Older versions of Nix wrote the date and the hash to `info`.
      locked = node.info or { } // node.locked;
      parent = nodeOf (node.parent or [ ]);
      fetched = fetchInput "${name}/${nodeName}" locked;
    in
    if nodeName == lock.root then
      { inherit source folder; }
    else if isInParent locked then
      {
        inherit (parent) source;
        folder = within parent.folder locked.path;
      }
    else
      {
        source = fetched;
        folder = within fetched.outPath (locked.dir or "");
      };

  load =
    nodeName: node:
    let
      placed = place nodeName node;
      inputs = builtins.mapAttrs (input: target: followed.${input} or (nodeOf target)) (
        node.inputs or { }
      );
      flake = callFlake {
        name = if nodeName == lock.root then name else "${name}/${nodeName}";
        inherit (placed) source folder;
        inherit follows;
        inputs = builtins.mapAttrs (_: input: input.result) inputs;
      };
      plain = placed.source // {
        outPath = placed.folder;
        sourceInfo = placed.source;
      };
    in
    placed
    // {
      inherit inputs;
      result = if node.flake or true then flake else plain;
    };

  nodes = builtins.mapAttrs load lock.nodes;
in
nodes.${lock.root}.result
