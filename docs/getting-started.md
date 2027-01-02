# Get started

This guide sets up pnix in a project and pins nixpkgs. You need Nix 2.19 or
newer, or Lix 2.95 or newer.

## 1. Add the Nix files

In the folder of your project, run:

```sh
nix run github:bunny-systems/pnix -- init
```

If flakes are turned off in Nix, download pnix first. Then use `./result/bin/pnix` instead of
`nix run github:bunny-systems/pnix --` in this guide:

```sh
nix-build https://github.com/bunny-systems/pnix/archive/main.tar.gz
./result/bin/pnix init
```

This creates the folder `.pnix`. It contains the Nix files that load your pins. pnix never changes any
of your other files.

## 2. Declare your pins

Create `pins.nix`:

```nix
{
  pins.nixpkgs = {
    source = "https://github.com/NixOS/nixpkgs";
    branch = "nixos-unstable";
  };

  pins.pnix = {
    source = "https://github.com/bunny-systems/pnix";
    flake = false;
  };
}
```

The name of the file does not matter. You can also put a pin into any other Nix file of your project,
next to the code that uses it.

## 3. Lock them

```sh
nix run github:bunny-systems/pnix -- update
```

pnix looks up the newest commit of each pin and writes it to `.pnix/pins.lock.json`. This file is the
lock. Your project uses exactly these commits until you update again.

Commit `pins.nix` and the whole folder `.pnix`. Your project then builds on other machines, even if
pnix is not installed there.

## 4. Use them

`import ./.pnix { }` gives you all pins by name. This `shell.nix` uses both of them and adds pnix to
your development shell:

```nix
let
  sources = import ./.pnix { };
  pkgs = import sources.nixpkgs { };
in
pkgs.mkShell {
  packages = [ (pkgs.callPackage "${sources.pnix}/package.nix" { }) ];
}
```

Run `nix-shell`. From now on, you can use the short form, such as `pnix update`. If you have a `result`
link from step 1, you can delete it.

## Next steps

- [Declare more pins](pins.md)
- [Update them](updating.md)
- [Use flakes as pins](flakes.md)
