{ fetcher }:
let
  inherit (builtins.fromJSON fetcher) kind;
  arguments = removeAttrs (builtins.fromJSON fetcher) [ "kind" ];

  # The same name as in `nix/eval/fetch.nix`, or Nix downloads the file again.
  fileName =
    url:
    let
      parts = builtins.split "[^a-zA-Z0-9+._?=-]+" (baseNameOf url);
    in
    builtins.concatStringsSep "-" (builtins.filter builtins.isString parts);

  sourceOf = source: {
    path = source.outPath;
    hash = source.narHash;
    date = source.lastModified or null;
  };
in
{
  fetchTarball = sourceOf (builtins.fetchTree (arguments // { type = "tarball"; }));
  # Without `ref`, Nix asks the server for the default branch.
  fetchGit = sourceOf (
    builtins.fetchGit (
      arguments
      // {
        ref = "HEAD";
        # The same as in `nix/eval/fetch.nix`, or Nix downloads the repo again.
        shallow = builtins.compareVersions builtins.nixVersion "2.20" >= 0;
      }
    )
  );
  fetchurl = rec {
    path = builtins.fetchurl { # nib: ignore[unpinned-fetch]
      inherit (arguments) url;
      name = fileName arguments.url;
    };
    hash = builtins.convertHash {
      hash = builtins.hashFile "sha256" path;
      hashAlgo = "sha256";
      toHashFormat = "sri";
    };
    date = null;
  };
}
.${kind}
