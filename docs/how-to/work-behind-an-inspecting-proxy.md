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
