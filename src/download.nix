{ kind, arguments }:
let
  given = builtins.fromJSON arguments;
  sourceOf = source: {
    path = source.outPath;
    hash = source.narHash;
    date = source.lastModified or null;
  };
in
{
  fetchTarball = sourceOf (builtins.fetchTree (given // { type = "tarball"; }));
  fetchGit = sourceOf (builtins.fetchGit given);
  fetchurl = rec {
    path = builtins.fetchurl given.url;
    hash = builtins.convertHash {
      hash = builtins.hashFile "sha256" path;
      hashAlgo = "sha256";
      toHashFormat = "sri";
    };
    date = null;
  };
}
.${kind}
