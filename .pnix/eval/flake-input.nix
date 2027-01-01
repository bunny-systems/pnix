# Written by pnix, changes are overwritten by `pnix init`.
name: locked:
let
  archive = url: {
    kind = "fetchTarball";
    inherit url;
  };
  toFetch = {
    github =
      {
        owner,
        repo,
        rev,
        host ? "github.com",
        ...
      }:
      archive "https://${host}/${owner}/${repo}/archive/${rev}.tar.gz";

    gitlab =
      {
        owner,
        repo,
        rev,
        host ? "gitlab.com",
        ...
      }:
      let
        group = builtins.replaceStrings [ "%2F" "%2f" ] [ "/" "/" ] owner;
      in
      archive "https://${host}/${group}/${repo}/-/archive/${rev}/${repo}-${rev}.tar.gz";

    sourcehut =
      {
        owner,
        repo,
        rev,
        host ? "git.sr.ht",
        ...
      }:
      archive "https://${host}/${owner}/${repo}/archive/${rev}.tar.gz";

    tarball = { url, ... }: archive url;

    file = { url, ... }: {
      kind = "fetchFile";
      inherit url;
    };

    git =
      {
        url,
        rev,
        submodules ? false,
        exportIgnore ? false,
        ...
      }:
      {
        kind = "fetchGit";
        inherit
          url
          rev
          submodules
          exportIgnore
          ;
      };

    path = { path, ... }: {
      kind = "path";
      inherit path;
    };
  };

  unknown = throw "pnix: `${name}` has the type `${locked.type}`, which pnix cannot fetch";
in
{
  fetch = (toFetch.${locked.type} or unknown) locked // {
    hash = locked.narHash;
  };
}
// (if locked ? rev then { commit = locked.rev; } else { })
// (if locked ? lastModified then { date = locked.lastModified; } else { })
