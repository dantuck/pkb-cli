# How to work behind a TLS-inspecting proxy

Use this when `kb update`, memos sync or phone reminders fail with `CERTIFICATE_VERIFY_FAILED` on a
network that inspects HTTPS traffic, such as one using Zscaler.

The `system-certs` extra has your operating system verify certificates, so `kb` accepts what the rest
of the machine accepts. It needs Python 3.10 or later, and the proxy's root certificate must already
be trusted by the system (IT usually installs it).

## Install the extra

`kb update` cannot fetch it while the check is failing, so install it with the installer:

```bash
curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | PKB_CLI_SYSTEM_CERTS=1 bash
```

If you also use [search by meaning](search-by-meaning.md), add `PKB_CLI_SEMANTIC=1` so it is kept.

## Check it

```bash
kb update --check
```

Later updates keep the extra.
