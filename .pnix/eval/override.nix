# Written by pnix, changes are overwritten by `pnix init`.
pins:
let
  startsWith = start: text: builtins.substring 0 (builtins.stringLength start) text == start;
  matches = pattern: text: builtins.match pattern text != null;
  list = builtins.concatStringsSep ", ";
  known = [
    "outPath"
    "rev"
    "shortRev"
    "lastModified"
    "lastModifiedDate"
    "narHash"
  ];

  fail = message: throw "pnix: `PNIX_OVERRIDES`: ${message}";

  fromFolder =
    path:
    if builtins.pathExists path then { outPath = /. + path; } else fail "`${path}` does not exist";

  # Everything after `#` is a branch or a full commit.
  fromRepo =
    text:
    let
      parts = builtins.match "([^#]*)#?(.*)" text;
      reference = builtins.elemAt parts 1;
      repo = builtins.fetchGit (
        {
          url = builtins.head parts;
        }
        // (
          if reference == "" then
            { }
          else if matches "[0-9a-f]{40}" reference then
            {
              rev = reference;
              allRefs = true;
            }
          else
            { ref = reference; }
        )
      );
    in
    removeAttrs repo (builtins.filter (field: !builtins.elem field known) (builtins.attrNames repo));

  toSource =
    text:
    if startsWith "/" text then
      fromFolder text
    else if startsWith "~/" text then
      fromFolder (builtins.getEnv "HOME" + builtins.substring 1 (-1) text)
    else if matches "[^/]+:.*" text then
      fromRepo text
    else
      fail "`${text}` has to be a folder that starts with `/` or `~/`, or the url of a repo";

  readEntry =
    entry:
    let
      parts = builtins.match "([^=]+)=(.+)" entry;
      name = builtins.head parts;
      written = builtins.elemAt parts 1;
    in
    if parts == null then
      fail "`${entry}` has to look like `pin=folder`"
    else if !pins ? ${name} then
      fail "`${name}` is not a pin, the pins are: ${list (builtins.attrNames pins)}"
    else
      {
        inherit name written;
        value = toSource written;
      };

  entries = map readEntry (
    builtins.filter (entry: builtins.isString entry && entry != "") (
      builtins.split "[[:space:]]*,[[:space:]]*" (builtins.getEnv "PNIX_OVERRIDES")
    )
  );

  # Fails before the message if the folder or the repo does not exist.
  announce =
    {
      name,
      value,
      written,
    }:
    let
      isApplied = patch: !(patch.merged or false);
      count = builtins.length (builtins.filter isApplied (pins.${name}.locked.patches or [ ]));
      patches =
        if count == 0 then
          ""
        else if count == 1 then
          ", its patch is not applied"
        else
          ", its ${toString count} patches are not applied";
    in
    builtins.seq value builtins.trace
      "pnix: `${name}` is overridden for this run: ${written}${patches}";
in
if builtins.getEnv "PNIX_OVERRIDE" != "" then
  throw "pnix: `PNIX_OVERRIDE` is set, but pnix reads `PNIX_OVERRIDES`"
else
  builtins.foldl' (overrides: entry: announce entry overrides) (builtins.listToAttrs entries) entries
