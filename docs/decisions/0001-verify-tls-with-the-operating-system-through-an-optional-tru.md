---
id: 0001
title: "Verify TLS with the operating system through an optional truststore extra"
status: accepted
created: "2026-12-10T09:49:23.184982-07:00"
updated: "2026-12-10T09:49:23.184982-07:00"
tags: [pkb-cli]
---

# Verify TLS with the operating system through an optional truststore extra

## Context

TLS-inspecting proxies such as Zscaler re-sign traffic with their own root certificate. Python's
verification can reject that certificate when the operating system accepts it. `kb` has no required
runtime dependencies. See [spec 0003](../specs/0003-verify-tls-with-the-operating-system-system-certs-extra.md).

## Decision

Offer an optional `system-certs` extra that verifies certificates through the operating system with
`truststore`. Do not relax any check in `kb`'s own TLS setup.

## Consequences

- Affected users install one extra; everyone else is unaffected.
- With the extra, the operating system's rules decide what is trusted.
- Two verification paths to maintain, and the updater must keep more than one extra.
- Python 3.9 cannot use it.

## Alternatives considered

- Clear `VERIFY_X509_STRICT`: no dependency, but weakens a check.
- Require `truststore`: simpler code, but adds a runtime dependency.
- Rewrite in Rust: far more work, and still needs operating system verification chosen explicitly.
