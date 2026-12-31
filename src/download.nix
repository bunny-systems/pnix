{ fetcher }:
let
  inherit (builtins.fromJSON fetcher) kind;
  arguments = removeAttrs (builtins.fromJSON fetcher) [ "kind" ];
  sourceOf = source: {
    path = source.outPath;
    hash = source.narHash;
    date = source.lastModified or null;
  };
in
{
  fetchTarball = sourceOf (builtins.fetchTree (arguments // { type = "tarball"; }));
  fetchGit = sourceOf (builtins.fetchGit arguments);
  fetchurl = rec {
    path = builtins.fetchurl arguments.url;
    hash = builtins.convertHash {
      hash = builtins.hashFile "sha256" path;
      hashAlgo = "sha256";
      toHashFormat = "sri";
    };
    date = null;
  };
}
.${kind}
