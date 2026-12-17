# How to publish a beta

Use this when you want people on the [beta channel](join-the-beta-channel.md) to try a change before a
stable release. A beta is cut by hand, from any branch or commit. It does not touch `main`, the
changelog or release-please.

## Publish it

Choose the version this is a beta of. It must be newer than the last stable release: a beta sorts
before its own release, so a beta of a version that is already out would never be offered.

```bash
gh workflow run beta.yml -f base=0.31.0                       # the branch you are on
gh workflow run beta.yml -f base=0.31.0 -f ref=my-branch      # or a branch, tag or commit
```

The same form is on the repository's Actions tab. The workflow:

1. reads the repository's tags and picks the next number, such as `0.31.0-beta.3`;
2. builds the binary for each platform as that version, so `kb --version` says `kb 0.31.0-beta.3`;
3. checks each one runs and reports that version;
4. creates the pre-release `v0.31.0-beta.3` with the binaries and their checksums, and a warning in its notes.

Nothing is committed. Stable users are not affected: `kb update` and `install.sh` ask GitHub for the
*latest* release, which is never a pre-release.

## Check it

```bash
gh release view v0.31.0-beta.3
KB_CONFIG_DIR=$(mktemp -d) PKB_CLI_CHANNEL=beta kb update --check
```

After the first beta, look at the open release PR too: it should still propose the version the
commits call for, and not be thrown off by the beta tags.

## Take a bad one back

```bash
gh release delete v0.31.0-beta.3 --cleanup-tag --yes
```

People who already updated keep it. Publish `beta.4` with the fix, and they move on at their next
`kb update`.

## Ship the stable release

Merge the release-please PR as usual. The final `0.31.0` is newer than every `0.31.0-beta.N`, so beta
users are moved to it, and stable users get it too.

See [spec 0006](https://github.com/dantuck/pkb-cli/blob/main/docs/specs/0006-a-beta-channel-for-kb-releases.md) for why it works this way.
