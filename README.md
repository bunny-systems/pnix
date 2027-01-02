# pnix

[Another competing standard](https://xkcd.com/927/) for pinning your Nix inputs without flakes or experimental features.

**[Get started](docs/getting-started.md)** · **[All guides](#guides)** · **[Coming from the Python version?](docs/migrating.md)**

A pin is an outside source, such as nixpkgs, that your project uses at a fixed version. With pnix,
you declare each pin in the Nix file that uses it:

```nix
# terminal.nix
{
  pins.foot = {
    source = "https://codeberg.org/dnkl/foot";
    version = "^1.20";
  };
}
```

Then you update all pins with one command:

```
$ pnix update
Updated 1
  nixpkgs   23bf328 → 0a961f2   +13 days

New 1
  foot      1.29.0              2026-12-19

2 pins in 4.0s
```

And you use them in Nix:

```nix
let
  sources = import ./.pnix { };
  pkgs = import sources.nixpkgs { };
in
…
```

- **Pins live next to your code.** If you delete a file, its pins are gone too.
- **Flakes work as pins.** You can use their outputs and replace their inputs, even if flakes are
  turned off in Nix.
- **Patches are built in.** Add the url of a pull request to a pin, and `pnix update` keeps the patch
  up to date.
- **Your project builds without pnix.** You need pnix only to change or update pins. Other people
  and machines need only Nix.

> [!WARNING]
> pnix is at version 0.1. Options and the format of the lock can still change.

## Install

To try pnix once, without installing it:

```sh
nix run github:bunny-systems/pnix -- --help
```

If flakes are turned off in Nix, use this instead:

```sh
nix-build https://github.com/bunny-systems/pnix/archive/main.tar.gz
./result/bin/pnix --help
```

To add pnix to your project, follow [Get started](docs/getting-started.md).

`pnix update` needs Nix 2.19 or newer, or Lix 2.95 or newer. pnix has not been tested on macOS or ARM Linux.

## Guides

| I want to | Guide |
|---|---|
| set up pnix in a project | [Get started](docs/getting-started.md) |
| declare a pin, or look up a field | [Declare pins](docs/pins.md) |
| update, hold or temporarily replace a pin | [Update pins](docs/updating.md) |
| use a flake, or replace its inputs | [Use flakes](docs/flakes.md) |
| add a pull request or my own change to a pin | [Patch a pin](docs/patches.md) |
| move from the Python version or another tool | [Migrate to pnix](docs/migrating.md) |

## Is pnix the right tool?

pnix is useful if you want pins next to the code that uses them, flake inputs without flakes, or
patches. Otherwise, one of these tools may suit you better:

- [npins](https://github.com/andir/npins) keeps all pins in one file and is more mature. Choose it if
  you don't need flake outputs or patches.
- [nixtamal](https://nixtamal.toast.al/) also supports patches. pnix's patches are modelled on it.
- [tack](https://github.com/manic-systems/tack) is the closest relative. The idea of replacing an
  input everywhere with one setting comes from tack.
- [with-inputs](https://github.com/denful/with-inputs) evaluates flakes without experimental features
  and works with many pinning tools.

## Work on pnix

```sh
nix-shell
cargo test
```

The main repo is [on GitHub](https://github.com/bunny-systems/pnix). Copies elsewhere, such as [on Tangled](https://tangled.org/nimeses.dev/pnix),
are mirrors. Please report bugs and ideas in the [issues on GitHub](https://github.com/bunny-systems/pnix/issues),
and open pull requests there too.

## License

pnix is licensed under the [EUPL-1.2](LICENSE). This includes the files that `pnix init` copies into
your project.
