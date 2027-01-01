fetchFor:
{ project, locked }:
let
  fetch = fetchFor { project = /. + project; };
  pin = builtins.fromJSON locked;
  isInStore = pin.fetch.kind != "path";
  fetchPatch = patch: fetch (patch // { kind = if patch ? url then "fetchurl" else "file"; });
in
{
  source = if isInStore then "${fetch pin.fetch}" else null;
  patches = map (patch: "${fetchPatch patch}") (pin.patches or [ ]);
}
