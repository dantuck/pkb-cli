# How to join the beta channel

Use this when you want to try a new `kb` before everyone gets it, or you were asked to test a fix.
Betas are for the `kb` binary. A Python install (`uv` or `pipx`) never takes one.

## Join

On a machine that already has `kb`:

```bash
kb config channel beta
kb update
```

On a new machine, install the newest beta and join in one step:

```bash
curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | bash -s -- --beta
```

From then on, `kb update` takes the newest release by version, betas included. A beta of `0.31.0` is
older than `0.31.0` itself, so when the final release comes out `kb update` moves you to it.

## Check where you are

```bash
kb config channel     # channel: beta  (saved in ~/.config/kb/config.json)
kb --version          # kb 0.31.0-beta.2
kb update --check     # what a newer release would be
```

If no beta is newer than the latest stable release, `kb update` says so and takes the stable one.

## Leave

```bash
kb config channel stable
```

Nothing is downgraded. `kb` stays on the beta you have until a stable release is newer, and `kb update`
says so. To go back to the stable release you had, install it by hand:
`curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | PKB_CLI_REF=v0.30.0 bash`.

## Before you try one

A beta may write something in your data repo that the stable `kb` does not read. Commit and push your
data repo first, so you can go back to it.

`$PKB_CLI_CHANNEL` (`beta` or `stable`) overrides the saved choice for one command, which is useful
for trying `kb update --check` without changing anything.

See [reference: config](../reference/config.md#machine-local-preferences) for the setting, and
[how to publish a beta](publish-a-beta.md) if you are the one making them.
