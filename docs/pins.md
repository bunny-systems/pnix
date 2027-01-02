# Declare pins

This guide shows how to declare a pin and lists every field.

- [Choose a version](#choose-a-version)
- [Pin a file or an archive](#pin-a-file-or-an-archive)
- [Where you can declare pins](#where-you-can-declare-pins)
- [Use a pin in Nix](#use-a-pin-in-nix)
- [All fields](#all-fields)
- [Types](#types)

A pin needs a name and a `source`. Everything else is optional:

```nix
pins.hjem.source = "https://github.com/feel-co/hjem";
```

After you change a declaration, run `pnix update` or [`pnix update --stay`](updating.md#apply-changes-without-updating).

## Choose a version

Without any of these fields, a pin follows the default branch of the repo. Use at most one of them:

| field | the pin uses |
|---|---|
| `branch = "main"` | the newest commit of this branch |
| `version = "^1.2"` | the newest version in this range |
| `tag = "v1.2.0"` | exactly this tag |
| `commit = "0a961f2b…"` | exactly this commit, written with all 40 characters |

### Version ranges

| range | allows |
|---|---|
| `*` | every version |
| `^1.2` | 1.2 and newer, but below 2.0 |
| `^0.2.3` | 0.2.3 and newer, but below 0.3.0 |
| `~1.2` | 1.2 and newer, but below 1.3 |
| `>=1.2`, `>1.2`, `<=1.2`, `<1.2` | what the sign says |

pnix reads versions from the tags of the repo. It only counts tags such as `1.2.0` and `v1.2.0`. For
other tags, such as `foot-1.2.0`, use `tag`.

`version` skips prereleases such as `1.3.0-rc1` and tells you if there is a newer one. To allow them, set
`prerelease = true`. pnix only recognises a prerelease by its tag, not by a mark on the release page.

## Pin a file or an archive

The source can also be the url of an archive:

```nix
pins.nixpkgs.source = "https://channels.nixos.org/nixos-unstable/nixexprs.tar.xz";
```

The example is a Nix channel. pnix doesn't know the commit of an archive. If you build a NixOS system with
`sources.nixpkgs.lib.nixosSystem`, its version therefore ends in `dirty`, and its date is the day on which
the channel was uploaded. To see the commit there, pin the branch with the same name instead:

```nix
pins.nixpkgs = {
  source = "https://github.com/NixOS/nixpkgs";
  branch = "nixos-unstable";
};
```

For a single file, set `type = "file"`:

```nix
pins.wallpaper = {
  source = "https://example.org/wallpaper.png";
  type = "file";
};
```

### Follow the releases of a file

If the file belongs to a release on GitHub, GitLab or Forgejo, write `{version}` where the version is in
the url:

```nix
pins.unzip = {
  source = "https://github.com/opencloud-eu/web-extensions/releases/download/unzip-v{version}/unzip-{version}.zip";
  version = "^2";
};
```

`pnix update` then finds the newest version and fills it in.

## Where you can declare pins

pnix reads every `.nix` file in your project that sets `pins`. It skips hidden folders and folders
that have a `.pnix` of their own.

A file can be a plain set or a function, such as a NixOS module. The pins themselves must not use the
arguments of that function, because pnix reads them without `pkgs`, `lib` or `config`:

```nix
{ pkgs, ... }:
{
  pins.foot.source = "https://codeberg.org/dnkl/foot";   # works
  environment.systemPackages = [ pkgs.foot ];            # can use `pkgs`
}
```

Two files can declare the same pin if both declarations are identical. Otherwise pnix shows an error.

### Inside a NixOS module

NixOS reports an error for options it does not know. To declare pins in NixOS modules, add this module
once:

```nix
{ lib, ... }:
{
  options.pins = lib.mkOption {
    type = lib.types.attrsOf lib.types.unspecified;
    default = { };
    internal = true;
  };
}
```

You can't declare pins in `flake.nix`, because Nix does not allow other attributes there.

### Generate several pins

You can use all of Nix's `builtins`:

```nix
{
  pins = builtins.mapAttrs (name: version: {
    source = "https://github.com/opencloud-eu/web-extensions/releases/download/${name}-v{version}/${name}-{version}.zip";
    inherit version;
  }) {
    unzip = "^2";
    draw-io = "^2";
  };
}
```

## Use a pin in Nix

```nix
let
  sources = import ./.pnix { };
in
…
```

| the pin has | use |
|---|---|
| a `flake.nix` | its outputs, such as `sources.hjem.nixosModules.default` |
| a `default.nix` | `import sources.foo { }` |
| other files | `"${sources.foo}/some/file"`, or `src = sources.foo;` in a package |

A pin also has `version`, if you set `version` or `tag`, and `rev`, if it is a git repo:

```nix
pkgs.foot.overrideAttrs {
  inherit (sources.foot) version;
  src = sources.foot;
}
```

## All fields

| field | meaning | `git` | `archive` | `file` | `path` |
|---|---|---|---|---|---|
| `source` | url or path, required | yes | yes | yes | yes |
| `type` | see [Types](#types) | yes | yes | yes | yes |
| `branch`, `tag`, `commit` | see [Choose a version](#choose-a-version) | yes | – | – | – |
| `version`, `prerelease` | see [Version ranges](#version-ranges) | yes | with `{version}` | with `{version}` | – |
| `submodules` | `true` also downloads git submodules | yes | – | – | – |
| `patches` | see [Patch a pin](patches.md) | yes | yes | – | – |
| `frozen` | see [Hold a pin](updating.md#hold-a-pin) | yes | yes | yes | – |
| `groups` | see [Update groups](updating.md#update-groups) | yes | yes | yes | yes |
| `flake` | `false` ignores its `flake.nix` | yes | yes | – | yes |
| `dir` | the folder in the source to use | yes | yes | – | yes |
| `follows`, `excludeFollows` | see [Use flakes](flakes.md#replace-inputs) | yes | yes | – | yes |

If a field has no effect for a type, pnix shows an error.

## Types

pnix usually finds the type by itself. If it can't, it asks you to set `type`.

| type | source | found automatically |
|---|---|---|
| `git` | a git repo | GitHub, GitLab, Codeberg, SourceHut, Tangled, urls that end in `.git`, and ssh |
| `archive` | a tar or zip file | urls that end in `.tar.gz`, `.tar.xz`, `.zip` and similar |
| `file` | any other file | never, always set `type` |
| `path` | a folder on your machine | every path |

For a git repo on another server, set `type = "git"`:

```nix
pins.foo = {
  source = "https://git.example.org/me/foo";
  type = "git";
};
```

### Private repos

Use the ssh url, such as `git@github.com:me/private.git`. pnix never asks for a password. Your key has to
be in your ssh agent, and ssh has to know the server.

### Local folders

Write a path without quotes: `source = ../foo;`. Nix uses the folder as it is, so the lock holds no
version for it. If the folder is a git repo and you want its last commit instead, set `type = "git"`.
