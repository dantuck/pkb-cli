# Changelog

## [0.32.1](https://github.com/dantuck/pkb-cli/compare/v0.32.0...v0.32.1) (2027-01-02)


### Documentation

* record spec 0008 progress and how SVG attachments open ([#119](https://github.com/dantuck/pkb-cli/issues/119)) ([11d16da](https://github.com/dantuck/pkb-cli/commit/11d16da5d826dc36b1952f0e556e5049492665d0))

## [0.32.0](https://github.com/dantuck/pkb-cli/compare/v0.31.4...v0.32.0) (2027-01-01)


### Features

* attach images and files to entries ([#118](https://github.com/dantuck/pkb-cli/issues/118)) ([be49688](https://github.com/dantuck/pkb-cli/commit/be49688aec0706bb63df7a5d94cc4c161118f75d))
* let install.sh set up kb without installing other tools ([#116](https://github.com/dantuck/pkb-cli/issues/116)) ([2c6c7b1](https://github.com/dantuck/pkb-cli/commit/2c6c7b131e89c87fc427607ac5bfe0cdb7ca265b))

## [0.31.4](https://github.com/dantuck/pkb-cli/compare/v0.31.3...v0.31.4) (2026-12-17)


### Bug Fixes

* correct the kb skill's notes on the picker, network use and kb edit ([#114](https://github.com/dantuck/pkb-cli/issues/114)) ([5d29b80](https://github.com/dantuck/pkb-cli/commit/5d29b809d4fbc7d468e113fb589ecc5fc8a2acda))

## [0.31.3](https://github.com/dantuck/pkb-cli/compare/v0.31.2...v0.31.3) (2026-12-17)


### Documentation

* link to decisions and specs on GitHub from published pages ([#111](https://github.com/dantuck/pkb-cli/issues/111)) ([530c2b5](https://github.com/dantuck/pkb-cli/commit/530c2b50fd0f95d378c71e4368aa1488ddf42080))

## [0.31.2](https://github.com/dantuck/pkb-cli/compare/v0.31.1...v0.31.2) (2026-12-17)


### Documentation

* say where the cursor starts on a new note (spec 0005) ([#109](https://github.com/dantuck/pkb-cli/issues/109)) ([f384040](https://github.com/dantuck/pkb-cli/commit/f384040fb579f29a82f734d11aafa915d0981294))

## [0.31.1](https://github.com/dantuck/pkb-cli/compare/v0.31.0...v0.31.1) (2026-12-17)


### Documentation

* spec 0005 is done ([#107](https://github.com/dantuck/pkb-cli/issues/107)) ([3d0e96a](https://github.com/dantuck/pkb-cli/commit/3d0e96a558f70c3740c676a2f43abec210de51a8))

## [0.31.0](https://github.com/dantuck/pkb-cli/compare/v0.30.1...v0.31.0) (2026-12-17)


### Features

* capture to the inbox, and keep a note without a type ([c872515](https://github.com/dantuck/pkb-cli/commit/c872515e9fe618cc9c98d86d9b1af4f59be6c83b))


### Documentation

* tick the Jotlet tasks of spec 0005 ([8230616](https://github.com/dantuck/pkb-cli/commit/8230616b011d0b48abb256c5c06e3cd08a44a806))

## [0.30.1](https://github.com/dantuck/pkb-cli/compare/v0.30.0...v0.30.1) (2026-12-16)


### Documentation

* spec 0003 is done, R6 not verified on the Zscaler network ([d3700f0](https://github.com/dantuck/pkb-cli/commit/d3700f0d5b56e1e8a845d2202833e02a11a7d0ac))
* spec 0004 is done, this Mac moved to the binary (T10) ([355de29](https://github.com/dantuck/pkb-cli/commit/355de299bb83c6eb4b14f723b19e2b85f5d72640))
* spec 0006 is done, a real beta was published and joined (T7) ([6cad5ff](https://github.com/dantuck/pkb-cli/commit/6cad5ff04ff65e40f19a4fadcf0790c15d510cf8))
* the binary needs no system-certs extra; say so in the proxy how-to and spec 0003 ([55c41f5](https://github.com/dantuck/pkb-cli/commit/55c41f56459c98a9a8c6b429a112c15efae2b739))

## [0.30.0](https://github.com/dantuck/pkb-cli/compare/v0.29.2...v0.30.0) (2026-12-15)


### Features

* install.sh --beta installs the newest beta and joins the channel (spec 0006 T5) ([5266887](https://github.com/dantuck/pkb-cli/commit/526688737f4a396da42e71d9245e25a4d9945fb6))
* kb config channel, to join or leave the beta channel (spec 0006 T2) ([908881c](https://github.com/dantuck/pkb-cli/commit/908881c2363aca6f74abbcbf8345ef84080d3c9a))
* move a Python install to the binary (spec 0004 T10) ([56177a3](https://github.com/dantuck/pkb-cli/commit/56177a332391adf97b15f383d49eb9d9f8602f7f))
* **rust:** build the picker into kb (spec 0004 R10) ([75a7d31](https://github.com/dantuck/pkb-cli/commit/75a7d31544501e754c016f875873c6114efd5abb))
* **rust:** install the binary, and fix the docs and messages to match (spec 0004 T12) ([7edc78a](https://github.com/dantuck/pkb-cli/commit/7edc78abd2b9415662200939adf440a380ee11f2))
* **rust:** kb update replaces the binary (spec 0004 T9) ([f1184dd](https://github.com/dantuck/pkb-cli/commit/f1184dd6ac7e3034f31b486741a4448c4534a7e7))
* **rust:** kb update takes the release for the channel, betas included on beta (spec 0006 T3) ([d619d2b](https://github.com/dantuck/pkb-cli/commit/d619d2bd7ab2f6f89ba72edfa7d2644309db0031))
* **rust:** order versions with pre-releases correctly in kb update (spec 0006 T1) ([ba87e5f](https://github.com/dantuck/pkb-cli/commit/ba87e5f6be56d3610d66de8dcf18a50c343c1d0a))
* **rust:** port added folders, and their pages in search and show ([7b5e0d5](https://github.com/dantuck/pkb-cli/commit/7b5e0d5082859aa8cacd676b3132960180b1c436))
* **rust:** port desktop reminders and their timer ([66ffc64](https://github.com/dantuck/pkb-cli/commit/66ffc64461c7e1fb5b50140dd77c53e6cffb8615))
* **rust:** port docs, agents and project ([59fe11c](https://github.com/dantuck/pkb-cli/commit/59fe11cecbb2ed25bd15566ee59bd5e01f1f0ad3))
* **rust:** port doctor and setup ([8977a8c](https://github.com/dantuck/pkb-cli/commit/8977a8c33721534eae9436c8e00697960a1f46ab))
* **rust:** port help, config, secrets and health ([ebe5875](https://github.com/dantuck/pkb-cli/commit/ebe5875051b5c4be47be69c285ed86a55bd347b5))
* **rust:** port journal and inbox ([b2e94d7](https://github.com/dantuck/pkb-cli/commit/b2e94d7840ab170c8335b062311968d074f00214))
* **rust:** port kb service install and refresh ([f26bbef](https://github.com/dantuck/pkb-cli/commit/f26bbef2c925fff44d951e461679f9854e8cc29e))
* **rust:** port mv and rm ([08bec27](https://github.com/dantuck/pkb-cli/commit/08bec27a06841087d06bc0ada40ae07ade2f35d6))
* **rust:** port new ([1532ad3](https://github.com/dantuck/pkb-cli/commit/1532ad3f1ad6b8da5632d57003dc04924369deca))
* **rust:** port spec and adr ([608ea7c](https://github.com/dantuck/pkb-cli/commit/608ea7ce01495a7135f34634be52838294c59cb3))
* **rust:** port sync and push ([f301a41](https://github.com/dantuck/pkb-cli/commit/f301a41b78f3a462a4a55b2ca3fd1de529f510e3))
* **rust:** port tag, link, links and edit ([99f13d3](https://github.com/dantuck/pkb-cli/commit/99f13d3fb82e635949436654235fb8ca135f46a3))
* **rust:** port the Manage panel and kb triage ([0810fb7](https://github.com/dantuck/pkb-cli/commit/0810fb773b6aefacfca13706f4e498b11aa63269))
* **rust:** port the phone push and Worker deploy ([af6866f](https://github.com/dantuck/pkb-cli/commit/af6866f5745080a9a226d5bf97d3a58b3a612ae3))
* **rust:** port the search index, search, recent and tags ([7f722e3](https://github.com/dantuck/pkb-cli/commit/7f722e3e6217e5e39d5b27c982629572c64fecfa))
* **rust:** port the sync timer, job status and job logs ([665968e](https://github.com/dantuck/pkb-cli/commit/665968ec9b3140d65effd8d5554a92b545a42c2c))
* **rust:** port todo and bd ([c2d8bf9](https://github.com/dantuck/pkb-cli/commit/c2d8bf9d8a627e2701d3e1f0492e84901aa0597c))
* **rust:** port validate and show ([ac44566](https://github.com/dantuck/pkb-cli/commit/ac4456686380d8c9908d7bb808505fb440daa255))
* **rust:** publish binaries and checksums with each release (spec 0004 T8) ([fda4865](https://github.com/dantuck/pkb-cli/commit/fda48651450b352baa37e069a1c3eee7b5940ca7))
* **rust:** refuse bad arguments the way Python kb does ([fac8b93](https://github.com/dantuck/pkb-cli/commit/fac8b9365b00f5777ef3042e95f824823f2c2a58))
* **rust:** save changes from the web app ([80c9eb4](https://github.com/dantuck/pkb-cli/commit/80c9eb43a3c7791c3da1f8102af650aadda8e485))
* **rust:** search by meaning (spec 0004 T7) ([2662854](https://github.com/dantuck/pkb-cli/commit/2662854e6142e37465b0ed8caecd10d81ef5e59c))
* **rust:** serve the web app and its read-only API ([75b0a4b](https://github.com/dantuck/pkb-cli/commit/75b0a4b3862338225a9c00d14f5c3090c56afd7d))
* **update:** verify TLS with the OS via an optional system-certs extra ([3ad0555](https://github.com/dantuck/pkb-cli/commit/3ad0555105c087bf8b37408b18bc8189e1ac6fdb))


### Bug Fixes

* CI on Windows, bare checkouts and slow runners ([e3c2484](https://github.com/dantuck/pkb-cli/commit/e3c2484ec431d970b3c48b8b8a8de498fd90282d))
* docs check lists folders in the same order on every filesystem; scenarios ignore the update line of doctor (spec 0004 T14) ([bb5d730](https://github.com/dantuck/pkb-cli/commit/bb5d730bf2bf55e714f2ee4d8f0ef5daa7226d55))
* **frontmatter:** keep accented characters and backslashes in titles ([72f6986](https://github.com/dantuck/pkb-cli/commit/72f6986db32d90f058c6b2952d81557a43e697c3))
* inbox on a time with no zone, and rm --force through a read-only stub (kb-ysy, kb-4bt) ([5a09825](https://github.com/dantuck/pkb-cli/commit/5a09825c5c6f97d2aa32f087c1775ffffda449ee))
* **rust:** kb bd --help shows kb's own help, and run every black-box test on the Rust binary ([9a7b7b0](https://github.com/dantuck/pkb-cli/commit/9a7b7b0fed5e203ace023ff614f79fb24f5113b4))
* **rust:** keep docs search ties in the order Python lists them ([fc98fb9](https://github.com/dantuck/pkb-cli/commit/fc98fb973ede77cc93db759305df1e1f2d44f139))
* **rust:** say outright that the picker ignores the todo verb's exit code ([2155a69](https://github.com/dantuck/pkb-cli/commit/2155a69056862039850f5d0eab61bc535f4da1b2))


### Documentation

* accept the trial binary on the development machine, Zscaler untested by decision (spec 0004 T1) ([90e0fa0](https://github.com/dantuck/pkb-cli/commit/90e0fa00f0ecc9ff52c1220424a81799866dad33))
* add T14 to spec 0004, and a script that lists what the black-box suite never compares ([7ef382c](https://github.com/dantuck/pkb-cli/commit/7ef382cb6b2718f0bc491b0cffc7d616b48a322f))
* correct the numbers in the parity section (spec 0004) ([a5a8fac](https://github.com/dantuck/pkb-cli/commit/a5a8fac5af89ca9fd6fee1f8f218bb182a312ede))
* draft spec 0006, a beta channel for kb releases ([b64fde8](https://github.com/dantuck/pkb-cli/commit/b64fde8fa3034d73283be519959c51a0629c6d2b))
* how the merge to main and the cutover release go (spec 0004 T10) ([09629bc](https://github.com/dantuck/pkb-cli/commit/09629bcd7d0560922428290e89b303b7870fc7b4))
* how to join and publish a beta, and the channel setting (spec 0006 T6) ([88c905e](https://github.com/dantuck/pkb-cli/commit/88c905e4fc8f5984f8b721a36a9784970f7689a7))
* plan a picker built into kb (spec 0004 R10, ADR 0003) ([0394fb9](https://github.com/dantuck/pkb-cli/commit/0394fb9676185a53ce71298a960675a493635984))
* spec 0006 T7 waits for the merge to main ([2d16f97](https://github.com/dantuck/pkb-cli/commit/2d16f97177b2f3ce9b763ed731f7b417a08696df))
* **specs:** require the Rust port to be built test-first ([7a65ffb](https://github.com/dantuck/pkb-cli/commit/7a65ffb06383d7a44070b4e0afc10ee7cf6f687f))
* tick spec 0004 T6 ([a0b3661](https://github.com/dantuck/pkb-cli/commit/a0b3661b644cab9f7b4441c63ce4a93bbfbb1e2c))
* tick T11, upgrade tests pass on Linux and macOS (spec 0004) ([4ee8b55](https://github.com/dantuck/pkb-cli/commit/4ee8b55d32bc1b977d9dc33f28252e34414b1537))
* tick T14, every behaviour of the Python kb is compared or named (spec 0004) ([cc075ce](https://github.com/dantuck/pkb-cli/commit/cc075ced07cce8c8d78bba8fd16df57d7aeea6bf))

## [0.29.2](https://github.com/dantuck/pkb-cli/compare/v0.29.1...v0.29.2) (2026-12-10)


### Bug Fixes

* **health:** don't call a kb web error a failing job that never succeeded ([a173c4a](https://github.com/dantuck/pkb-cli/commit/a173c4af0673e21fd3ddc8edb07da53bae1a3835))


### Documentation

* **specs:** mark the specs spec done ([064d680](https://github.com/dantuck/pkb-cli/commit/064d6802e8d6e9bf5329c7f34611ba66e7335755))

## [0.29.1](https://github.com/dantuck/pkb-cli/compare/v0.29.0...v0.29.1) (2026-12-10)


### Documentation

* **specs:** require that Jotlet's warning explains itself ([3cb5bdd](https://github.com/dantuck/pkb-cli/commit/3cb5bdddb23790e9f79295ab35655d6d70e423b1))

## [0.29.0](https://github.com/dantuck/pkb-cli/compare/v0.28.1...v0.29.0) (2026-12-10)


### Features

* **spec:** list specs across folders, approve only what was read and take a problem for new specs ([7cd48bd](https://github.com/dantuck/pkb-cli/commit/7cd48bd9bb256f200c14230c185546b0ef405037))


### Bug Fixes

* **spec:** list specs from where spec commands look in each folder ([7de87b6](https://github.com/dantuck/pkb-cli/commit/7de87b65c7554396de39004b258825bd1bf88d62))


### Documentation

* **specs:** mark the health spec done ([c629368](https://github.com/dantuck/pkb-cli/commit/c629368552d54cf5b79909abc3c3749e2f7bb0f7))
* **specs:** tick the Jotlet tasks of the specs spec ([ba8dc87](https://github.com/dantuck/pkb-cli/commit/ba8dc8746175642f17efa0c3d28c6009bcfc09e0))

## [0.28.1](https://github.com/dantuck/pkb-cli/compare/v0.28.0...v0.28.1) (2026-12-10)


### Bug Fixes

* **update:** keep the semantic extra when kb update reinstalls ([8a55e8f](https://github.com/dantuck/pkb-cli/commit/8a55e8f962b5a5b164f7384a68c61e4f32c8e1d7))


### Documentation

* **agents:** use the task section kb now writes ([05134af](https://github.com/dantuck/pkb-cli/commit/05134affe97d4cc2857d6cec10da6d1c8a30dac5))
* **specs:** tick the Jotlet tasks of the health spec ([6aa6788](https://github.com/dantuck/pkb-cli/commit/6aa67883c82793131a1a17da52f9fa094f29268e))

## [0.28.0](https://github.com/dantuck/pkb-cli/compare/v0.27.0...v0.28.0) (2026-12-10)


### Features

* **agents:** add TODO tracking to the managed AGENTS.md block ([b9fecd7](https://github.com/dantuck/pkb-cli/commit/b9fecd7e48c0490144ced618135e25b23a645947))


### Bug Fixes

* **spec:** keep spec TODOs in the kb data repo when a project has no beads store ([8762997](https://github.com/dantuck/pkb-cli/commit/87629972eae3c0e1eaebc8fe417323285093aa8f))
* **sync:** skip unconfigured sources in kb sync all ([a8677e5](https://github.com/dantuck/pkb-cli/commit/a8677e55c6a1333e4ff0054b0b70e448422a4ced))


### Documentation

* **agents:** track spec work in kb TODOs ([e09031c](https://github.com/dantuck/pkb-cli/commit/e09031c61cc62a23b5f71128b8b6a2f769722eb5))
* **specs:** add health and error tracking spec ([02ac1e8](https://github.com/dantuck/pkb-cli/commit/02ac1e8da4e91dfa064b1c791aaeb4b20d073c2f))

## [0.27.0](https://github.com/dantuck/pkb-cli/compare/v0.26.1...v0.27.0) (2026-12-10)


### Features

* **remind:** filter the phone page by tag ([76a78c6](https://github.com/dantuck/pkb-cli/commit/76a78c600bb0ffa78ac099daaae57df74e560e59))
* **remind:** list every open TODO on the phone page ([34eaa2f](https://github.com/dantuck/pkb-cli/commit/34eaa2fe1e4a649e3e55c029d2e7c2dd971fa531))
* **remind:** move the tag filter into the phone page's header ([1f5c620](https://github.com/dantuck/pkb-cli/commit/1f5c6203860e535efeb6db32a2da189f82af03be))
* **remind:** pick the phone page's tag filter from a bottom sheet ([9a4c890](https://github.com/dantuck/pkb-cli/commit/9a4c8903c0b30c053a172b142243988bc6fae65c))
* **remind:** pin the phone page's filters and animate refresh ([76c6616](https://github.com/dantuck/pkb-cli/commit/76c66162128f71a2e90a8978df50295ac4b93e25))
* **remind:** spin on refresh and offer new versions of the phone page ([e629229](https://github.com/dantuck/pkb-cli/commit/e6292297d53e5dee92a5824249d320d5e9a4fae9))
* **remind:** undo on Done, visible messages and a quieter phone page ([dcd302f](https://github.com/dantuck/pkb-cli/commit/dcd302f7feee51a0faee6c538c667df268ed7125))


### Bug Fixes

* **remind:** stop the phone page's refresh icon wobbling ([701f55f](https://github.com/dantuck/pkb-cli/commit/701f55fb57f03d012873412b098452e22fa0d2ab))
* **service:** stop launchd rerunning scheduled kb commands ([b4dc573](https://github.com/dantuck/pkb-cli/commit/b4dc573a5d4fe9781711ebf10a2b901bb84ca0f6))

## [0.26.1](https://github.com/dantuck/pkb-cli/compare/v0.26.0...v0.26.1) (2026-12-10)


### Documentation

* link to Jotlet and its in-browser demo ([e83100c](https://github.com/dantuck/pkb-cli/commit/e83100cc8d31f75dbd5bbbc4eeff3a156a672291))

## [0.26.0](https://github.com/dantuck/pkb-cli/compare/v0.25.0...v0.26.0) (2026-12-08)


### Features

* **tags:** list every tag in use with kb tags ([3efa88a](https://github.com/dantuck/pkb-cli/commit/3efa88a180188d96d4d5474e2bcb0e6e4fed147f))

## [0.25.0](https://github.com/dantuck/pkb-cli/compare/v0.24.1...v0.25.0) (2026-12-08)


### Features

* **setup:** add --no-install to skip Homebrew installs ([03d7183](https://github.com/dantuck/pkb-cli/commit/03d7183f9bc6e5ec77db11bf8208a91546f13906))

## [0.24.1](https://github.com/dantuck/pkb-cli/compare/v0.24.0...v0.24.1) (2026-12-07)


### Bug Fixes

* **search:** match --tag against whole tags ([6cc1a55](https://github.com/dantuck/pkb-cli/commit/6cc1a5538600b6b1af6db76fdc495616d64d71bf))

## [0.24.0](https://github.com/dantuck/pkb-cli/compare/v0.23.0...v0.24.0) (2026-12-07)


### Features

* **folders:** list a folder's pages with kb folders pages ([c11ce5b](https://github.com/dantuck/pkb-cli/commit/c11ce5b7c99c8b727be6bcf4127940af490fcaa6))

## [0.23.0](https://github.com/dantuck/pkb-cli/compare/v0.22.0...v0.23.0) (2026-12-04)


### Features

* **journal:** list past entries with kb journal list ([dcd34b4](https://github.com/dantuck/pkb-cli/commit/dcd34b489b8579a0b65340d2a749064c4173bad4))

## [0.22.0](https://github.com/dantuck/pkb-cli/compare/v0.21.0...v0.22.0) (2026-12-04)


### Features

* **journal:** print a day's entry with --json without creating it ([7bc9b2d](https://github.com/dantuck/pkb-cli/commit/7bc9b2d025a6a72be5e8b127c50a08b2e61f849b))

## [0.21.0](https://github.com/dantuck/pkb-cli/compare/v0.20.0...v0.21.0) (2026-12-04)


### Features

* **cli:** add search excerpts, kb recent and kb edit ([cc921ac](https://github.com/dantuck/pkb-cli/commit/cc921ac55cafaf8d4961c86d1a0dddbc9593f21b))

## [0.20.0](https://github.com/dantuck/pkb-cli/compare/v0.19.0...v0.20.0) (2026-11-30)


### Features

* **web:** scan for and manage documentation folders ([5f35419](https://github.com/dantuck/pkb-cli/commit/5f35419d7f3dee4d8a35d2c35ee065993ecf938b))


### Bug Fixes

* **web:** open project docs again ([31ddaec](https://github.com/dantuck/pkb-cli/commit/31ddaecc297ee75190dc8df167a2b74a9be5abda))

## [0.19.0](https://github.com/dantuck/pkb-cli/compare/v0.18.0...v0.19.0) (2026-11-28)


### Features

* **web:** edit entries in place and save on click away ([d1a0ef6](https://github.com/dantuck/pkb-cli/commit/d1a0ef6089326e6450e7a0bd0ae2cc50c110e810))

## [0.18.0](https://github.com/dantuck/pkb-cli/compare/v0.17.0...v0.18.0) (2026-11-28)


### Features

* **cli:** make setup, doctor and check output easier to scan ([8858ef4](https://github.com/dantuck/pkb-cli/commit/8858ef44c65582c5b90d6ad98746766db368f29a))

## [0.17.0](https://github.com/dantuck/pkb-cli/compare/v0.16.0...v0.17.0) (2026-11-28)


### Features

* **folders:** ignore folders in scans and mark new additions ([1741bff](https://github.com/dantuck/pkb-cli/commit/1741bff2c9abf70fa33d562bf4b18ee3187279b7))

## [0.16.0](https://github.com/dantuck/pkb-cli/compare/v0.15.0...v0.16.0) (2026-11-28)


### Features

* browse and search documentation in other folders ([92dfc02](https://github.com/dantuck/pkb-cli/commit/92dfc02b0c3e4a0ec9b8efb50e248e98021cd81c))
* **remind:** match kb web colours and add a tomorrow snooze ([d6200f9](https://github.com/dantuck/pkb-cli/commit/d6200f946f4ae9ce298bc8cd12e8fd4762fc187f))
* **web:** render tables and task lists, tidy the feed, add shortcuts ([3e15bfc](https://github.com/dantuck/pkb-cli/commit/3e15bfc02869b97739f561129a21d9032c63690b))


### Bug Fixes

* **web:** drop the live-update stream while a tab is hidden ([e66b33b](https://github.com/dantuck/pkb-cli/commit/e66b33b761608542f1e17c69a7274d5ddb7c61dc))
* **web:** keep wrapped list items together and render dividers ([fa10793](https://github.com/dantuck/pkb-cli/commit/fa10793f73a6c41e722dbc8c133a61f59b1b56c5))
* **web:** open the linked entry when a link chip is clicked ([3e15bfc](https://github.com/dantuck/pkb-cli/commit/3e15bfc02869b97739f561129a21d9032c63690b))
* **web:** refuse requests made under another host name ([31ac56c](https://github.com/dantuck/pkb-cli/commit/31ac56ca1745c36ff560678492adf9480731a1c7))
* **web:** start the app once and drop duplicated state ([5c5f525](https://github.com/dantuck/pkb-cli/commit/5c5f525bfdb0faf210d9a3cba83777ba406cf646))
* **web:** stop the editor's ⌘K link shortcut also opening search ([3e15bfc](https://github.com/dantuck/pkb-cli/commit/3e15bfc02869b97739f561129a21d9032c63690b))


### Performance Improvements

* **folders:** resolve only linked files when listing pages ([ba9608a](https://github.com/dantuck/pkb-cli/commit/ba9608a854817509c467064059d7fd0f5e4ed74e))


### Documentation

* cover the new web UI and correct what notifications show ([e510a0d](https://github.com/dantuck/pkb-cli/commit/e510a0dff0fe71caf2bc02e0dc2bf1f372dd7176))

## [0.15.0](https://github.com/dantuck/pkb-cli/compare/v0.14.0...v0.15.0) (2026-11-15)


### Features

* show a Linked from list under each entry in kb web ([8506ff3](https://github.com/dantuck/pkb-cli/commit/8506ff3b420de2c82d9e8a4055fb5ed408fdc783))

## [0.14.0](https://github.com/dantuck/pkb-cli/compare/v0.13.1...v0.14.0) (2026-11-15)


### Features

* filter the web todo drawer by created/updated/closed date range ([7a65cd3](https://github.com/dantuck/pkb-cli/commit/7a65cd371705932806430eb96798093fe8b660d2))

## [0.13.1](https://github.com/dantuck/pkb-cli/compare/v0.13.0...v0.13.1) (2026-11-15)


### Bug Fixes

* release the admin lock before sending the response ([2ae7044](https://github.com/dantuck/pkb-cli/commit/2ae70442bf617ce135c7e410a42792656a73b91c))
* write journal rollups to journal/summaries as journal entries ([ff6ba32](https://github.com/dantuck/pkb-cli/commit/ff6ba3295f6ae4b578f30aee71d105eec4b23372))


### Performance Improvements

* index in-process, defer network imports, batch update_status git calls ([8f5b705](https://github.com/dantuck/pkb-cli/commit/8f5b705297c7c60eafa1172fa8c6ec6315b7943c))
* list sync sources without importing them ([36e9e58](https://github.com/dantuck/pkb-cli/commit/36e9e58c652bb1bbb5cdd2c8f487f87cc731fd81))

## [0.13.0](https://github.com/dantuck/pkb-cli/compare/v0.12.0...v0.13.0) (2026-11-15)


### Features

* add spec-driven project workflow ([7e0eb4b](https://github.com/dantuck/pkb-cli/commit/7e0eb4b24133228ec170b887a741f0be76b3450e))


### Bug Fixes

* **search:** fall back to plain terms on invalid queries ([f7a4761](https://github.com/dantuck/pkb-cli/commit/f7a4761ff8716f0f72dec7845ee148587d263900))


### Documentation

* document project specs, docs and agent files ([a13e41e](https://github.com/dantuck/pkb-cli/commit/a13e41e38f67d58419b03e5532f748a4631555f9))

## [0.12.0](https://github.com/dantuck/pkb-cli/compare/v0.11.0...v0.12.0) (2026-10-30)


### Features

* **web:** make the phone page an app with a settings shelf, grouped TODOs and offline use ([8a615dc](https://github.com/dantuck/pkb-cli/commit/8a615dc1d897ce75e2f776de7a6e8226ca92ffd8))

## [0.11.0](https://github.com/dantuck/pkb-cli/compare/v0.10.0...v0.11.0) (2026-10-29)


### Features

* **remind:** show TODO titles in the phone notification ([2be8a54](https://github.com/dantuck/pkb-cli/commit/2be8a5442986176b535378b31304764b654d9960))

## [0.10.0](https://github.com/dantuck/pkb-cli/compare/v0.9.1...v0.10.0) (2026-10-29)


### Features

* **remind:** manage todos from the phone, devices from the computer ([6f5e7f3](https://github.com/dantuck/pkb-cli/commit/6f5e7f313fffb522e19a8bc52318c819356c4620))


### Bug Fixes

* **web:** make the todo panel scroll and set an exact due time ([fdf8681](https://github.com/dantuck/pkb-cli/commit/fdf8681d5ffd76982352e8e87d684cd296e358f8))

## [0.9.1](https://github.com/dantuck/pkb-cli/compare/v0.9.0...v0.9.1) (2026-10-29)


### Bug Fixes

* **remind:** prune stale files when refreshing the copied-out Worker ([902c86f](https://github.com/dantuck/pkb-cli/commit/902c86f0f269868c1dde85c4c7bdec7ebb2972b4))

## [0.9.0](https://github.com/dantuck/pkb-cli/compare/v0.8.0...v0.9.0) (2026-10-29)


### Features

* **remind:** proper notification icon and badge on the phone ([d4b14bd](https://github.com/dantuck/pkb-cli/commit/d4b14bd85b9434a5109530a8d881f37e61b7411e))

## [0.8.0](https://github.com/dantuck/pkb-cli/compare/v0.7.0...v0.8.0) (2026-10-28)


### Features

* **remind:** deploy and update the Worker from kb ([c8bb316](https://github.com/dantuck/pkb-cli/commit/c8bb3160caf1a70c54b4d9783addee0d248aa23d))
* **remind:** ship the Worker in the package; add kb remind push init ([128c336](https://github.com/dantuck/pkb-cli/commit/128c3360924b3208fe914fa7fe107b04b69ceb8e))


### Bug Fixes

* **remind:** reject --ask outside kb remind push deploy ([c31feec](https://github.com/dantuck/pkb-cli/commit/c31feec59b20f80d4487c2019b8fa20f9a8dd1ee))


### Documentation

* deploy and upgrade the phone-reminder Worker from the package ([8ef19bc](https://github.com/dantuck/pkb-cli/commit/8ef19bca2ee2792e873c42fe0561d919831f075d))
* document deploying and updating the Worker with kb ([3ce21eb](https://github.com/dantuck/pkb-cli/commit/3ce21eb963c824e5b8ebb6c92d4f879a672994cf))

## [0.7.0](https://github.com/dantuck/pkb-cli/compare/v0.6.1...v0.7.0) (2026-10-28)


### Features

* **remind:** push due TODOs to your phone via a Cloudflare Worker ([040da12](https://github.com/dantuck/pkb-cli/commit/040da1281580ebbce061d77e6ab7b60f7ea27f37))
* **web:** sort todos by due date within each priority ([f71ce59](https://github.com/dantuck/pkb-cli/commit/f71ce5952a3aa1271b32c94fd67d2024df1b35fe))


### Documentation

* document phone reminders ([df0a762](https://github.com/dantuck/pkb-cli/commit/df0a7622b7897b58d8da5ac30e62589ed3a76dae))

## [0.6.1](https://github.com/dantuck/pkb-cli/compare/v0.6.0...v0.6.1) (2026-10-21)


### Bug Fixes

* **web:** size and wrap setup output in Manage panel ([4a35237](https://github.com/dantuck/pkb-cli/commit/4a3523737af0f09869ce5d906a79c17d2a86fe61))

## [0.6.0](https://github.com/dantuck/pkb-cli/compare/v0.5.0...v0.6.0) (2026-10-21)


### Features

* **search:** add optional semantic search and --json output ([5c0ea1b](https://github.com/dantuck/pkb-cli/commit/5c0ea1b997c27393295e341d6eb11e32e3d575ae))

## [0.5.0](https://github.com/dantuck/pkb-cli/compare/v0.4.0...v0.5.0) (2026-10-21)


### Features

* **web:** confirm before closing a todo from its row X ([5d3e97b](https://github.com/dantuck/pkb-cli/commit/5d3e97b445c12f4f2b03de8a2d01c86253fe80ae))

## [0.4.0](https://github.com/dantuck/pkb-cli/compare/v0.3.0...v0.4.0) (2026-10-21)


### Features

* **remind:** show reminders with kb's own icon and guide permission ([c61a92d](https://github.com/dantuck/pkb-cli/commit/c61a92d15cf83e00a9c1bd9d600504fcbd625e7b))
* **todo:** add due dates, snooze and desktop reminders ([4ee765f](https://github.com/dantuck/pkb-cli/commit/4ee765fa433b1f118208e86bbbefd782f5e463a4))
* **web:** add reminder and snooze controls to the todo panel ([f2cde84](https://github.com/dantuck/pkb-cli/commit/f2cde84bb2f63255dd29408798ba756098624eba))
* **web:** add Reminders card, Manage rename and loading spinner ([c74ac37](https://github.com/dantuck/pkb-cli/commit/c74ac3749db596f0148f37bd7924215d7c356a2e))


### Bug Fixes

* **service:** retry launchd bootstrap after bootout ([3bc737d](https://github.com/dantuck/pkb-cli/commit/3bc737de8a4456515a44848a73c6e633589ebcb1))

## [0.3.0](https://github.com/dantuck/pkb-cli/compare/v0.2.0...v0.3.0) (2026-10-03)


### Features

* **web:** rebuild admin panel to manage kb end to end ([b70f880](https://github.com/dantuck/pkb-cli/commit/b70f880171430dec7f37b374fc0dbb3be5765a93))

## [0.2.0](https://github.com/dantuck/pkb-cli/compare/v0.1.2...v0.2.0) (2026-10-03)


### Features

* **update:** refresh installed services after a reinstall ([5cc5cbe](https://github.com/dantuck/pkb-cli/commit/5cc5cbe8b6abcf87e84fd7e5cd8c505dfccd12bc))

## [0.1.2](https://github.com/dantuck/pkb-cli/compare/v0.1.1...v0.1.2) (2026-10-03)


### Bug Fixes

* **update:** reinstall by tag instead of running upgrade ([05de5f1](https://github.com/dantuck/pkb-cli/commit/05de5f18ccec6dfde248f5bae5af5bbab129422c))

## [0.1.1](https://github.com/dantuck/pkb-cli/compare/v0.1.0...v0.1.1) (2026-10-03)


### Bug Fixes

* drop component prefix from release tags ([3c21c95](https://github.com/dantuck/pkb-cli/commit/3c21c95a9c356f2a157d92e6cc6a103f7ff8974e))

## 0.1.0 (2026-10-03)


### Features

* **doctor:** flag promoted entries stale relative to their source ([56f3197](https://github.com/dantuck/pkb-cli/commit/56f3197cfc417ba9033f98e281dbd231bb118691))
* **doctor:** validate config.yml keys and value types ([8708c20](https://github.com/dantuck/pkb-cli/commit/8708c2025eaace6ecd2300b42749fdee3ffb65a6))
* install and update pkb-cli without requiring git ([fe0f44d](https://github.com/dantuck/pkb-cli/commit/fe0f44d8c542b2af785890bbadb8bd3dccb98d12))
* **journal:** add on-this-day surfacing, monthly rollups, and tag browsing ([ab92f75](https://github.com/dantuck/pkb-cli/commit/ab92f75acc4821631b2a43cafeee89d858f66fc7))
* **kb:** add interactive picker and quick-add to `kb journal` ([ac0a4a7](https://github.com/dantuck/pkb-cli/commit/ac0a4a733dd1432ed0921cdfbe9d59bcb937c7af))
* **kb:** add kb rm and kb mv commands ([b947e4d](https://github.com/dantuck/pkb-cli/commit/b947e4dc7ee8b5a4a2a9daf0a3c67aa17a4551b6))
* **kb:** add tag/link/show commands and json output modes ([27d6bbc](https://github.com/dantuck/pkb-cli/commit/27d6bbc5043988b28459a67feb6d2a6ec0f62c90))
* **kb:** add todo update, delete, and dependency management ([4b27f8d](https://github.com/dantuck/pkb-cli/commit/4b27f8dba339b224596b644ac0c1a519b2686cc7))
* **kb:** auto-commit, admin health checks, and a push flow ([d0dc671](https://github.com/dantuck/pkb-cli/commit/d0dc67131010fb1eac82a041a5eb577163c161c4))
* **kb:** let kb remember a preferred editor via `kb config editor` ([f40b08a](https://github.com/dantuck/pkb-cli/commit/f40b08a375b1e954d40a655d6681731e5178156f))
* **kb:** mark synced source mirrors read-only ([4b229bf](https://github.com/dantuck/pkb-cli/commit/4b229bf0cb13e97f5016bda31cadd830bfeaa4cd))
* **kb:** resolve inbox items non-interactively, add json to triage ([f5cf70d](https://github.com/dantuck/pkb-cli/commit/f5cf70d45af15b93f5a44a032c425accb00acb84))
* **kb:** share entry creation between CLI and web API ([0915362](https://github.com/dantuck/pkb-cli/commit/0915362fd045e2747e6965a8ffa3ec4ccdf8c7de))
* **kb:** support editing entry title/body with safe concurrent writes ([1ac0a8b](https://github.com/dantuck/pkb-cli/commit/1ac0a8b029d29eb1a19a68ed56439a333deba372))
* **search:** auto-prefix bare words in kb search queries ([619f3f9](https://github.com/dantuck/pkb-cli/commit/619f3f93c0eb594d17116bea939f1d6f47b869f2))
* **setup:** add --install-deps, fix stale index after sync, fix service PATH ([3548670](https://github.com/dantuck/pkb-cli/commit/3548670b581107164e891f953bbd7cdc084d344a))
* **setup:** bootstrap ~/.pkb and make setup a guided flow ([f8834a5](https://github.com/dantuck/pkb-cli/commit/f8834a5cf5285bd318a4821de2d5fd4d15f81c95))
* ship kb as an installable package ([a61beb5](https://github.com/dantuck/pkb-cli/commit/a61beb5f1b548e38655bc0910deda261520a930d))
* **skill:** bundle a Claude Code skill and an installer for it ([3f9d880](https://github.com/dantuck/pkb-cli/commit/3f9d880b771caeb62af96dd89d9dcc9846b97641))
* **sync:** add GitHub issue sync, auto-discover pluggable sync sources ([ac969a9](https://github.com/dantuck/pkb-cli/commit/ac969a9585f5be641a925914f898ed24d712752d))
* **sync:** add kb sync-service for recurring sync via launchd/systemd ([f2aa135](https://github.com/dantuck/pkb-cli/commit/f2aa135b6354669115001931d4b63ea71a84597b))
* **sync:** download usememos attachments and render them in kb web ([a001b9d](https://github.com/dantuck/pkb-cli/commit/a001b9d51e85668300ed6dcd7084ceb8cf1291c1))
* **web:** add 'kb open' alias for 'kb web' ([c51da44](https://github.com/dantuck/pkb-cli/commit/c51da448632801748b81314d9da82ea35f847d09))
* **web:** add `kb service` to run the web UI as a login service ([6134b00](https://github.com/dantuck/pkb-cli/commit/6134b00acf681990e46468177a4d2b71f0967722))
* **web:** add kb web -- local browser UI for feed, capture, and triage ([5088646](https://github.com/dantuck/pkb-cli/commit/5088646cfbdccf4a7ac413d08331bae7ec214787))
* **web:** add lightbox for post images and videos ([16e41d6](https://github.com/dantuck/pkb-cli/commit/16e41d6f3c813fbbc6b14ebc9c363e320869c384))
* **web:** add new entry form to the web ui ([902f48a](https://github.com/dantuck/pkb-cli/commit/902f48a8ac29552f504aafd819eaeaf4df191553))
* **web:** collapse capture box on scroll and refresh styling ([f705e60](https://github.com/dantuck/pkb-cli/commit/f705e6084723de15ef5845e99518b09a6561c93a))
* **web:** open entries in a standalone modal for viewing and editing ([cb2be08](https://github.com/dantuck/pkb-cli/commit/cb2be0823973722e2478ff4ba514c2668a9acc3d))
* **web:** open the running instance when the port is already in use ([e377cfc](https://github.com/dantuck/pkb-cli/commit/e377cfc08e0f084a7974db5f4857a31bf17e0d14))
* **web:** pin drawer headers while their lists scroll ([0cf204d](https://github.com/dantuck/pkb-cli/commit/0cf204d8f016bef0d369bf259155c4b770e7ef17))
* **web:** pin the header so content scrolls beneath it ([1d90af3](https://github.com/dantuck/pkb-cli/commit/1d90af3a26852cb7d78dc64b709062806cef5007))
* **web:** play synced videos inline and grid multi-media posts ([0b6b097](https://github.com/dantuck/pkb-cli/commit/0b6b097bae34a05082dbf4fbf77dd511c32ad8d5))
* **web:** push live updates to open tabs via SSE ([4efe0e9](https://github.com/dantuck/pkb-cli/commit/4efe0e9f383aa55521754a85400497ec96902f1c))
* **web:** rewrite kb web ui with alpine.js ([b70c336](https://github.com/dantuck/pkb-cli/commit/b70c33607852fb26beb248ec9ad4043bc71e9e19))


### Bug Fixes

* clear lint errors from the package move ([16635dd](https://github.com/dantuck/pkb-cli/commit/16635dd60b4a8b964d7c6e4668a4c4f068a97f68))
* **config:** merge partial config.yml overrides instead of replacing defaults ([e9dd6a9](https://github.com/dantuck/pkb-cli/commit/e9dd6a992629f5de0a7dd4b3a9e5d87db8a199ab))
* harden the tarball install/update path against corruption and reduce duplication ([334502b](https://github.com/dantuck/pkb-cli/commit/334502bfbdb3da6367bd65efa59c3f2d870f39a7))
* **journal:** auto-reindex after appending a note ([10ee7dc](https://github.com/dantuck/pkb-cli/commit/10ee7dc641e69b04585af00840a0c3d2218bee99))
* kb setup --install and kb doctor required a data repo unnecessarily ([7e713b4](https://github.com/dantuck/pkb-cli/commit/7e713b40adca4f4bfc53c4089236ca7f86b99cef))
* **kb:** give unknown command a readable error with a suggestion ([21e8a23](https://github.com/dantuck/pkb-cli/commit/21e8a23e3a438e7e13d5d74498df2c93829422b6))
* **kb:** rebuild memo mirror body when rendered content changes ([2937cb1](https://github.com/dantuck/pkb-cli/commit/2937cb154f99c2aa32ec2a6f8f60834fadd19c18))
* **kb:** stop entry_update_content silently discarding new body ([7daa1cd](https://github.com/dantuck/pkb-cli/commit/7daa1cd9ae00a1d74a9cf5e4d7639029ca42a2c7))
* **new:** auto-index entries created by kb new ([3ceafbc](https://github.com/dantuck/pkb-cli/commit/3ceafbc67af934074a637f9fd6c0cea1dc97646f))
* **sync:** allow disabling the memos inbox stub entirely ([a906459](https://github.com/dantuck/pkb-cli/commit/a9064592e769e314efb650374e7f6d2ff59ecf4c))
* **sync:** let memo mirrors hit the unchanged fast path ([b456052](https://github.com/dantuck/pkb-cli/commit/b456052e46437aafcfeb4e7a7d3b73be64271eda))
* **sync:** stop beads sync from flooding the inbox by default ([6e251c3](https://github.com/dantuck/pkb-cli/commit/6e251c325acddd599fe197301c9ef8273f9aa4af))
* **test:** pin the test repo's branch name in push flow tests ([5c0109b](https://github.com/dantuck/pkb-cli/commit/5c0109b1a3ebc83c2a7c1f0d50c23ffe04f86832))
* **web:** exclude beads items from the feed ([f0ed8b0](https://github.com/dantuck/pkb-cli/commit/f0ed8b0b0407af1cf226d39d699f65494cb39fe9))
* **web:** normalize request path before content-dir check ([df62fa0](https://github.com/dantuck/pkb-cli/commit/df62fa0e9992ee6c9736763f16cf630819879bdf))
* **web:** surface kb index/validate/sync output in the web UI ([4ceddb5](https://github.com/dantuck/pkb-cli/commit/4ceddb5c341c08890b255207f51c27afd075e5f9))


### Documentation

* add config reference, document read-only mirrors and web media ([65f49ef](https://github.com/dantuck/pkb-cli/commit/65f49ef7afa0ceb77a88536b4fd8324ea95aae0a))
* clarify --install target dir and document from-scratch data repo setup ([a2b24ea](https://github.com/dantuck/pkb-cli/commit/a2b24eabdb76c725f1428fcb54d522bffa2e2b33))
* document new kb commands in README and the bundled skill ([00498f9](https://github.com/dantuck/pkb-cli/commit/00498f917526d418bbb417cfc53b75d76f195504))
* document the package install and release flow ([ddb9c53](https://github.com/dantuck/pkb-cli/commit/ddb9c5309e171acd1ffaa85cd8e38f5e09b15d21))
* note that pkb-cli's own notes/todos live in the kb CLI ([34d6878](https://github.com/dantuck/pkb-cli/commit/34d6878b1f045e19785be2d171bfee73d6e05e94))
* restructure docs into diataxis tutorials/how-to/reference/explanation ([a69930a](https://github.com/dantuck/pkb-cli/commit/a69930ad88bd89be8151468ce37d6ecbbb9a25e2))
* **scripts:** repoint sync_memos ingestion contract link to new docs ([94e87ed](https://github.com/dantuck/pkb-cli/commit/94e87ed1ba6bce79a50d38415edb64336c950db6))
* **skill:** clarify which kb commands auto-reindex ([ce7c54f](https://github.com/dantuck/pkb-cli/commit/ce7c54f120d557b016e783c96f227ea99585e01e))
* **web:** document `kb service` install/uninstall/status ([2765d96](https://github.com/dantuck/pkb-cli/commit/2765d96a24a1b6d83a86e9d73e9e94e162f7e13c))
