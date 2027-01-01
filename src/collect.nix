{ file }:
let
  path = /. + file;
  imported = import path;
  stub = name: _: throw "a pin uses the module argument `${name}`";
  content =
    if builtins.isFunction imported then
      imported (builtins.mapAttrs stub (builtins.functionArgs imported))
    else
      imported;
  readable = builtins.tryEval (builtins.isAttrs content);

  pins = content.pins or { };
  lineOf =
    name: set:
    let
      position = builtins.unsafeGetAttrPos name set;
    in
    if position != null && position.file == toString path then position.line else null;

  # `mapAttrs` and `import` lose the line of a single pin, `pins` itself still has one.
  line =
    name:
    let
      ownLine = lineOf name pins;
    in
    if ownLine != null then ownLine else lineOf "pins" content;

  # Nix would copy a path into the store when writing it as JSON.
  pathsToText =
    value:
    {
      path = toString value;
      list = map pathsToText value;
      set = builtins.mapAttrs (_: pathsToText) value;
    }
    .${builtins.typeOf value} or value;
in
if readable.success && readable.value then
  builtins.mapAttrs (name: declaration: {
    line = line name;
    declaration = pathsToText declaration;
  }) pins
else
  null
