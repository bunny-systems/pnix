# Update pins

This guide shows how to update pins, hold them and replace them for a test.

- [Update](#update)
- [See what is new](#see-what-is-new)
- [Update groups](#update-groups)
- [Apply changes without updating](#apply-changes-without-updating)
- [Hold a pin](#hold-a-pin)
- [Try another version](#try-another-version)
- [If a server is down](#if-a-server-is-down)
- [Update pnix itself](#update-pnix-itself)

## Update

```sh
pnix update                       # all pins
pnix update nixpkgs hjem          # only these
pnix update --exclude hyprland    # all but this one
pnix update --links               # also show links to the changes
```

If one pin fails, it keeps its old version. pnix still updates the others and ends with exit code 1.

If a declaration contains a mistake, pnix lists all mistakes and changes nothing.

`pnix update` also protects your sources from Nix's garbage collection.

If you stop an update with Ctrl-C while it looks up or downloads pins, the lock stays as it was.

In bash, fish, zsh and Nushell, the Tab key completes the names of pins and groups that are in the lock.
zsh and Nushell only do this if pnix is installed for your user or system. They don't see it if direnv loads
pnix from a dev shell.

Every command also has a manual page, for example `man pnix-update`.

## See what is new

```sh
pnix look
```

`pnix look` shows what `pnix update` would change. It changes nothing. It takes the same names and
`--exclude`. The exit code is 0 even if there are updates.

## Update groups

Give pins a group to update them together:

```nix
pins.opencloud-unzip.groups = [ "opencloud" ];
pins.opencloud-draw-io.groups = [ "opencloud" ];
```

```sh
pnix update opencloud
```

A group can't have the same name as a pin.

## Apply changes without updating

Changes to a declaration only take effect once they are in the lock. To apply them without updating your
pins, run:

```sh
pnix update --stay
```

Only new pins and pins with a different source or version are looked up. If you changed the patches of a
pin, its source stays and all its patches are downloaded again.

`pnix update` without `--stay` applies changes to `follows`, `excludeFollows`, `flake`, `dir`, `groups` and
`frozen` too, even for pins that you did not name.

## Hold a pin

```nix
pins.hyprland = {
  source = "https://github.com/hyprwm/Hyprland";
  frozen = true;
};
```

A frozen pin stays as it is in the lock, including its patches. To update it anyway, run:

```sh
pnix update hyprland --force
```

The pin is then frozen at the new version. If you change the source or the patches of a frozen pin, pnix
shows an error until you undo the change or use `--force`.

`--force` also follows a `tag` that was moved to another commit. Without it, the pin stays and pnix warns
you.

## Try another version

To use a different source for one build, set `PNIX_OVERRIDES`. Nothing is saved.

```sh
PNIX_OVERRIDES=hyprland=~/Projects/hyprland nix-build
PNIX_OVERRIDES=hyprland=https://github.com/me/Hyprland#my-branch nix-build
```

The value is a folder that starts with `/` or `~/`, or the url of a repo. After `#`, you can add a branch or
a full commit. Separate several pins with commas.

Nix prints this line when an override is active:

```
trace: pnix: `hyprland` is overridden for this run: ~/Projects/hyprland
```

If the line is missing, the override is not active. There are two common causes:

- **Flakes ignore environment variables.** Add `--impure`.
- **`sudo` and `doas` remove environment variables.** Set the variable after them:
  `sudo env PNIX_OVERRIDES=… nixos-rebuild switch`.

The patches of the pin are not applied to an override.

## If a server is down

If another server has the same commit, you can download the pin from there:

```sh
pnix download river --from https://github.com/riverwm/river
```

pnix checks that the content is the same as in the lock. Your files and the lock do not change. This only
helps the machine you run it on, and it only works for pins that are downloaded as an archive. Pins with
ssh urls, `submodules` or an unknown server are not.

## Update pnix itself

After you install a new version of pnix, run:

```sh
pnix init
```

This updates the files in `.pnix`. `pnix update` tells you if it is necessary.
