# How to work behind a TLS-inspecting proxy

Use this when `kb update`, memos sync or phone reminders fail with a certificate error on a network
that inspects HTTPS traffic, such as one using Zscaler.

There is nothing to switch on: `kb` has your operating system verify certificates, so it accepts what
the rest of the machine accepts. The proxy's root certificate must be trusted by the system (IT
usually installs it).

## Check it

```bash
kb update --check
```

If that reports a certificate error, check that the system itself trusts the proxy:

```bash
curl -sSI https://api.github.com
```

If `curl` fails too, the root certificate is missing from the system's trust store; ask IT for it.

`kb` also honours `HTTPS_PROXY`, if your network needs an explicit proxy.

## If this machine still runs the Python `kb`

The binary needs nothing more. An install that has not moved to it yet (`file "$(which kb)"` says a
script, not an executable) verifies with Python's own certificate check, which can reject a proxy's
root even when the system trusts it. On that install a failed `kb update --check` prints the fix:
the command that reinstalls kb with the `system-certs` extra (Python 3.10 or later), which has the
system verify instead. Run what it prints; with `uv` it starts with `env UV_NATIVE_TLS=1`, so `uv`
can download the extra through the proxy.

Once `kb update` can run, it moves the install to the binary and this section stops applying.
