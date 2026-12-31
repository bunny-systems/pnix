# Written by pnix, changes are overwritten by `pnix init`.
{ fetch }:
{
  name,
  source,
  folder,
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
    if builtins.isList input then
      builtins.foldl' (node: next: nodeOf lock.nodes.${node}.inputs.${next}) lock.root input
    else
      input;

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
      parent = nodes.${nodeOf (node.parent or [ ])};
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
      flake = callFlake {
        name = if nodeName == lock.root then name else "${name}/${nodeName}";
        inherit (placed) source folder;
        inputs = builtins.mapAttrs (_: input: nodes.${nodeOf input}.result) (node.inputs or { });
      };
      plain = placed.source // {
        outPath = placed.folder;
        sourceInfo = placed.source;
      };
    in
    placed // { result = if node.flake or true then flake else plain; };

  nodes = builtins.mapAttrs load lock.nodes;
in
nodes.${lock.root}.result
