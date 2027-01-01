# Written by pnix, changes are overwritten by `pnix init`.
{ project }:
let
  isRelative = path: builtins.substring 0 1 path == ".";
  localPath = path: if isRelative path then project + "/${path}" else /. + path;
  localUrl = url: if isRelative url then toString (localPath url) else url;

  # Before 2.20, Nix only finds commits of the default branch. Lix calls itself 2.18.
  isBefore220 = builtins.compareVersions builtins.nixVersion "2.20" < 0;

  fileName =
    url:
    let
      parts = builtins.split "[^a-zA-Z0-9+._?=-]+" (baseNameOf url);
    in
    builtins.concatStringsSep "-" (builtins.filter builtins.isString parts);

  fetchers = {
    fetchTarball =
      { url, hash, ... }:
      builtins.fetchTarball {
        inherit url;
        sha256 = hash;
      };

    fetchurl =
      { url, hash, ... }:
      builtins.fetchurl {
        inherit url;
        name = fileName url;
        sha256 = hash;
      };

    fetchGit =
      {
        url,
        rev,
        submodules,
        hash,
        ...
      }@fetch:
      (builtins.fetchGit (
        {
          inherit rev submodules;
          url = localUrl url;
          narHash = hash;
          allRefs = isBefore220;
          # Has to be the same as in `src/download.nix`, or Nix downloads the repo again.
          shallow = !isBefore220;
          # Otherwise Nix asks the server for the default branch every time.
          ref = "HEAD";
        }
        // (if isBefore220 then { } else builtins.intersectAttrs { exportIgnore = null; } fetch)
      )).outPath;

    # The hash of a file as a store path, which `builtins.fetchurl` does not accept.
    fetchFile =
      { url, hash, ... }:
      (derivation {
        name = "source";
        system = "builtin";
        builder = "builtin:fetchurl";
        inherit url;
        urls = [ url ];
        executable = false;
        unpack = false;
        preferLocalBuild = true;
        outputHashMode = "recursive";
        outputHashAlgo = "sha256";
        outputHash = hash;
      }).outPath;

    path = { path, ... }: localPath path;

    file =
      { path, hash, ... }:
      let
        file = localPath path;
      in
      if "sha256:${builtins.hashFile "sha256" file}" != hash then
        throw "pnix: `${path}` was changed, run `pnix update`"
      else
        builtins.path {
          path = file;
          name = fileName path;
        };
  };
in
fetch: fetchers.${fetch.kind} fetch
