---
id: 0003
title: "Verify TLS with the operating system (system-certs extra)"
status: done
created: "2026-12-10T09:49:06.725192-07:00"
updated: "2026-12-16T14:17:42.644283-07:00"
tags: [pkb-cli]
---

# Verify TLS with the operating system (system-certs extra)

## Problem

Behind a TLS-inspecting proxy such as Zscaler, `kb update` fails with `CERTIFICATE_VERIFY_FAILED`.
`kb` already adds the macOS keychain certificates, but Python 3.13 and later also apply a strict
X.509 check (`VERIFY_X509_STRICT`) that some proxy root certificates fail, even though the operating
system trusts them. Memos sync and phone reminders share the same TLS setup.

The reported error was cut off after `certificate verify failed`, so this cause is likely but not
confirmed.

## Goals

- `kb` works behind Zscaler by letting the operating system verify certificates.
- Nothing changes for anyone who does not ask for it.

## Non-goals

- Turning off, or relaxing, any verification check inside `kb`.
- A required runtime dependency.
- A config setting. Installing the extra is the opt-in.
- Rewriting `kb` in another language.

## Requirements

- R1: An optional `system-certs` extra installs `truststore` (Python 3.10 and later).
  - Accept: `pyproject.toml` lists it with that Python marker; a plain install pulls in nothing new.
- R2: With the extra installed, every HTTPS request `kb` makes is verified by `truststore`.
  - Accept: `pc.ssl_context()` returns a `truststore.SSLContext`, so updates, memos sync and phone
    reminders all use it. Without the extra it returns what it does today.
- R3: `kb update` keeps the extras an install already has.
  - Accept: with `semantic`, `system-certs`, both or neither installed, the reinstall command names
    exactly those.
- R4: A certificate failure says how to fix it.
  - Accept: when the update check fails with `CERTIFICATE_VERIFY_FAILED` and the extra is missing,
    the message gives the reinstall command. On Python 3.9 it says 3.10 or later is needed.
- R5: The installer can add the extra.
  - Accept: `PKB_CLI_SYSTEM_CERTS=1` installs it, alone or with `PKB_CLI_SEMANTIC=1`.
- R6: It works on the affected computer.
  - Accept: `kb update --check` succeeds on the work computer, on the Zscaler network.

## Design

- `pc.ssl_context()` stays the only place TLS is configured. It uses `truststore` when it can be
  imported, and otherwise does what it does today.
- The updater handles a list of extras where it now handles one.
- The first install on an affected computer cannot use `kb update`. It uses `uv` with
  `UV_NATIVE_TLS=1`, so the download of `truststore` goes through the system certificates too.
- Docs: a how-to for working behind an inspecting proxy.

Rejected:

- Clearing `VERIFY_X509_STRICT`: weakens a check, for every user if unconditional.
- Making `truststore` required: gives up having no runtime dependencies.
- Relying on an older Python: drops the same check without saying so.
- Asking IT to exempt the hosts from inspection: still the best outcome if they agree, but not
  something `kb` can depend on.

## Tasks

- [x] T1: Add the extra and use `truststore` in `pc.ssl_context()` (R1, R2) [bd:kb-2nv]
- [x] T2: Keep several extras across updates (R3) [bd:kb-qhk]
- [x] T3: Add the hint to the certificate error (R4) [bd:kb-983]
- [x] T4: Add `PKB_CLI_SYSTEM_CERTS` to `install.sh` (R5) [bd:kb-96b]
- [x] T5: Write the how-to (R5) [bd:kb-roh]
- [ ] T6: Check on the work computer (R6) [bd:kb-c0b]

## Since spec 0004

The native binary needs none of this: every HTTPS client in it (`update`, `sync`, `remind_push`,
`semantic`) sets `RootCerts::PlatformVerifier`, so the operating system verifies certificates and
there is no extra to install, and `install.sh` no longer has `PKB_CLI_SYSTEM_CERTS` (R5 was
superseded when it began to install the binary). The extra now matters only to an install still on Python. R6 is
settled by running the binary on the work computer: `kb update --check` on the Zscaler network. That
is not being done, by decision (spec 0004, T1): the spec is closed with R6 not verified on the Zscaler
network, and T6 left unticked. If the binary fails there, send the full error and reopen this.

## Open questions

- What is the full error on the work computer? If it is not a strictness failure, check the cause
  before building this.
- Is the work computer a Mac or Windows? `truststore` covers both.
