# Use flakes

This guide shows how to use flakes as pins and how to replace their inputs. It also covers projects that
are flakes themselves. To use a flake as a pin, you don't have to turn on flakes in Nix.

- [Use the outputs of a flake](#use-the-outputs-of-a-flake)
- [Replace inputs](#replace-inputs)
- [Use pnix in your own flake](#use-pnix-in-your-own-flake)
- [Projects with other pinning tools](#projects-with-other-pinning-tools)

## Use the outputs of a flake

Declare it like any other pin:

```nix
pins.hjem.source = "https://github.com/feel-co/hjem";
```

If the source has a `flake.nix`, the pin has the outputs of the flake:

```nix
sources.hjem.nixosModules.default
```

The inputs of the flake come from its own `flake.lock`.

- To get only the files, set `flake = false`.
- If `flake.nix` is in a subfolder, set `dir = "the/folder"`.

## Replace inputs

Most flakes bring their own nixpkgs. To make all of them use yours, set `allFollows`:

```nix
sources = import ./.pnix {
  allFollows.nixpkgs = "nixpkgs";
};
```

On the left is the name of the input, on the right the name of your pin. This also replaces the input in
the inputs of a flake, and in their inputs.

### For a single pin

`follows` replaces an input for one pin. It is stronger than `allFollows`:

```nix
pins.hyprland = {
  source = "https://github.com/hyprwm/Hyprland";
  follows.nixpkgs = "nixpkgs-stable";
};
```

`excludeFollows` keeps the input that the flake brings, for example to use its binary cache:

```nix
pins.hyprland = {
  source = "https://github.com/hyprwm/Hyprland";
  excludeFollows = [ "nixpkgs" ];
};
```

Run `pnix update --stay` after you change these fields.

### With the input of another pin

Some flakes belong together and should use the same version of an input. For example, hypridle can use the
hyprlang that Hyprland brings:

```nix
sources = import ./.pnix {
  allFollows = {
    nixpkgs = "nixpkgs";
    hyprlang = sources.hyprland.inputs.hyprlang;
  };
};
```

Hyprland has to keep its own hyprlang. Otherwise the input would replace itself, and Nix stops with
`infinite recursion encountered`:

```nix
pins.hyprland = {
  source = "https://github.com/hyprwm/Hyprland";
  excludeFollows = [ "hyprlang" ];
};
```

`sources` has to be defined in a `let`, because it refers to itself here.

## Use pnix in your own flake

Your `flake.nix` can load the pins and needs no inputs of its own:

```nix
{
  outputs =
    { self }:
    let
      system = "x86_64-linux";
      sources = import ./.pnix { inherit system; };
      pkgs = import sources.nixpkgs { inherit system; };
    in
    {
      packages.${system}.default = pkgs.hello;
    };
}
```

Add `.pnix` to git, because flakes only see files that git knows.

If your flake already has an input, you can use it instead of a pin:

```nix
outputs = { self, nixpkgs }:
  let
    sources = import ./.pnix { allFollows.nixpkgs = nixpkgs; };
  in
  …
```

## Projects with other pinning tools

If a pinned project uses pnix itself and is not a flake, its pins are in `sources.foo.sources`. `follows` and
`allFollows` apply to them. Pass them on if the project accepts them as an argument:

```nix
import sources.foo { inherit (sources.foo) sources; }
```

For projects that use another tool, such as npins, replace the pins by hand:

```nix
import sources.foo {
  sources = import "${sources.foo}/npins" // { inherit (sources) nixpkgs; };
}
```

Both only work if the project accepts `sources` as an argument. Otherwise it keeps its own versions.
