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

  isLix = builtins.match ".*-lix.*" builtins.nixVersion != null;

  # `builtins.fetchurl` never asks the server again in Lix 2.96, and `fetchTree` fails for empty files in
  # Nix 2.34.
  fetchFile =
    if isLix then
      { url, name }:
      builtins.path {
        inherit name;
        path =
          (builtins.fetchTree {
            type = "file";
            inherit url;
          }).outPath;
        recursive = false;
      }
    else
      builtins.fetchurl; # nib: ignore[unpinned-fetch]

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
  fetchurl = {
    path = fetchFile {
      inherit (arguments) url;
      name = fileName arguments.url;
    };
    hash = null;
    date = null;
  };
}
.${kind}
