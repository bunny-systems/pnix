# Patch a pin

This guide shows how to add changes to a pin, such as a pull request that is not merged yet.

```nix
pins.hyprland = {
  source = "https://github.com/hyprwm/Hyprland";
  patches = [
    "https://github.com/hyprwm/Hyprland/pull/123.diff"
    ./my-fix.patch
  ];
};
```

pnix applies the patches in this order. The patched pin works like any other, also if it is a flake.

- [Get the url of a patch](#get-the-url-of-a-patch)
- [Use your own changes](#use-your-own-changes)
- [What happens on update](#what-happens-on-update)
- [Fix a patch that fails](#fix-a-patch-that-fails)
- [What patches need](#what-patches-need)

## Get the url of a patch

Open the change in your browser and change the end of the url:

| I want | GitHub | Codeberg, Forgejo | GitLab |
|---|---|---|---|
| a pull request | `/pull/12.diff` | `/pulls/12.diff` | `/-/merge_requests/12.diff` |
| one commit | `/commit/<commit>.diff` | `/commit/<commit>.diff` | `/-/commit/<commit>.diff` |
| a branch | `/compare/main...my-fix.diff` | `/compare/main...my-fix.diff` | `/-/compare/main...my-fix?format=diff` |

- **Tangled:** use `/pulls/12/latest.patch` for a pull request.
- **SourceHut:** use `/commit/<commit>.patch`. It only has single commits.

The patch can come from a different server than the pin.

## Use your own changes

To patch a pin with a local change, save the change as a file:

```sh
git diff main...my-fix > my-fix.patch
```

Then add it as a path, without quotes: `patches = [ ./my-fix.patch ];`.

After you edit the file, run `pnix update --stay`. Until then, Nix shows an error.

## What happens on update

`pnix update` downloads the patches again together with the source. A pull request with new commits is then
updated too.

In the lock, pnix stores a url that always gives the same content. Your project therefore still builds after
somebody changes the pull request. If the server has no such url, pnix warns you. Your project then can't be
built on a new machine once the pull request changes.

To use a pull request exactly as it is now, use the url of its commits instead:
`/compare/<commit before the first>...<last commit>.diff`. Write both commits with all 40 characters.

## Remove a merged patch

Once the change is merged, the pin no longer needs the patch. pnix then updates the pin without it and
reminds you to remove it:

```
Updated 1
  hyprland   5e21432 → 9c0f1ab   +3 days
               warning: patch 1 is already in the source, remove it: ./my-fix.patch
```

## Fix a patch that fails

If a patch fails, the pin stays at its old version, and pnix shows the reason:

| message | what to do |
|---|---|
| `does not fit` | The source changed in the same place. Look for a newer version of the patch, or [hold the pin](updating.md#hold-a-pin). |
| `is not a diff` | The url leads to a web page. Check [the end of the url](#get-the-url-of-a-patch). |
| `is empty` | The branch or pull request contains no changes. |

## What patches need

Nix applies the patches with tools from nixpkgs. You therefore need a pin called `nixpkgs`. If yours has
another name, set `allFollows.nixpkgs` to it:

```nix
sources = import ./.pnix { allFollows.nixpkgs = "nixpkgs-unstable"; };
```

To read a patched flake, Nix first has to build the patched source. This makes the first evaluation slower.
