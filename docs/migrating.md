# Migrate to pnix

- [From the Python version](#from-the-python-version)
- [From another tool](#from-another-tool)

## From the Python version

The Rust version has new names for many fields and a new lock. You have to change your declarations once.

**Your pins move to their newest version**, because the new version can't read the old lock. To keep a pin
at its commit, copy the commit from the old lock and set `commit`.

1. Change your declarations, as shown in the tables below.
2. Change `import ./.pnix { … }` in your Nix files.
3. Replace the files and the lock:

   ```sh
   rm .pnix/pins.lock.json
   pnix init
   pnix update
   ```

pnix reports old names as errors and tells you the new ones, so you can also start with step 3.

### Fields

| old | new |
|---|---|
| `url = "…"` | `source = "…"` |
| `ref = "main"` | `branch = "main"` |
| `rev = "…"` | `commit = "…"` |
| `ref` together with `rev` | `branch`, and `frozen = true` once it is locked |
| `release = "^1.2"` | `version = "^1.2"` |
| `release = "1.2.3"` | `tag = "v1.2.3"`, exactly as the tag is written |
| `group = "…"` | `groups = [ "…" ]` |
| `excludeFollow` | `excludeFollows` |
| `shallow`, `lfs`, `exportIgnore` | not available |

### Types

| old | new |
|---|---|
| `github`, `gitlab`, `sourcehut`, `forgejo`, `gitea` | `git`, or leave it out for [known servers](pins.md#types) |
| `tarball` | `archive` |
| `type = "channel"; channel = "nixos-unstable";` | `source = "https://channels.nixos.org/nixos-unstable/nixexprs.tar.xz";` |
| `type = "path"; path = "/foo";` | `source = /foo;` |

### Patches

A patch is now a url or a path:

| old | new |
|---|---|
| `{ pr = 12; }` | `"https://github.com/o/r/pull/12.diff"` |
| `{ commit = "…"; }` | `"https://github.com/o/r/commit/….diff"` |
| `{ url = "…"; }` | `"…"` |
| `./fix.diff` | `./fix.diff` |

See [Get the url of a patch](patches.md#get-the-url-of-a-patch) for other servers.

### In Nix

| old | new |
|---|---|
| `allFollow` | `allFollows` |
| `overrides` | `replace` |
| `overrideVar = null` | `readOverrides = false` |
| `nixpkgsPin = "foo"` | `allFollows.nixpkgs = "foo"` |
| `PNIX_OVERRIDE` | `PNIX_OVERRIDES` |

### Commands

The commands `init`, `update` and `look` stay. Of the old options, only `--exclude` is left. If a script uses
`pnix look --exit-code`, note that `pnix look` now always ends with 0 unless a pin fails.

## From another tool

Keep the old tool until you have compared the results.

1. Run `pnix init` and declare your pins. For the comparison, set `commit` to the commit from the old lock.
2. Run `pnix update`.
3. Load the pins with `import ./.pnix { }` instead of the old tool. Remember `flake.nix` and `shell.nix`.
4. Compare the result of both. For a NixOS system in `default.nix`:

   ```sh
   nix-instantiate -A nixosConfigurations.my-host.config.system.build.toplevel
   ```

   If both versions print the same path, the systems are identical.
5. Replace `commit` with what the pin should follow, such as `branch`. Then delete the old tool.
