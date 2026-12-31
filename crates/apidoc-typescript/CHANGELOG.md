# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0](https://github.com/lsdocs/lsdocs-apidoc-typescript/compare/lsdocs-apidoc-typescript/v0.1.0...lsdocs-apidoc-typescript/v0.2.0) - 2026-12-31

### Added

- mark the parts of an API item ([#63](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/63))
- types in signatures are links ([#57](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/57))
- images in doc comments, and warnings at their place ([#56](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/56))
- follow re-exports through path aliases ([#55](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/55))
- show the comment of every overload ([#54](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/54))
- generate API pages and notice new files ([#51](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/51))
- follow re-exports ([#49](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/49))
- read `{@inheritDoc}` ([#46](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/46))
- [**breaking**] read doc comments as JSDoc ([#40](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/40))
- groups ([#37](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/37))
- [**breaking**] syntax keys on paths; links become role nodes ([#36](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/36))
- [**breaking**] typescript vocabulary and the ts domain ([#33](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/33))
- the lsdocs-apidoc-typescript executable ([#29](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/29))
- record where doc comment lines are ([#28](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/28))

### Fixed

- notice better sources; one module for each file ([#52](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/52))
- document merged and renamed declarations as one ([#45](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/45))
- a mentioned tag does not hide an item ([#44](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/44))
- keep indentation in comments without leading stars ([#41](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/41))
- merge the declarations of an interface, namespace or enum ([#39](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/39))
- count the group tags of every overload ([#38](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/38))
- a README for the PyPI package ([#32](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/32))

### Other

- bump lsdocs-apidoc ([#62](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/62))
- bump lsdocs-apidoc and document the directive options ([#50](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/50))
- apidoc's hooks in the generate stage, with priorities ([#27](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/27))
- apidoc's stages ([#26](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/26))
- [**breaking**] collections and typed syntax items ([#25](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/25))
- build on the hook API ([#23](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/23))
- *(apidoc-typescript)* protocol 1.0-rc.1, project root in tests ([#19](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/19))
- parse with lsdocs-parser-markdown's myst dialect ([#18](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/18))
- *(deps)* update rust dependencies to v0.159.0 ([#14](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/14))

## [0.1.0](https://github.com/lsdocs/lsdocs-apidoc-typescript/releases/tag/lsdocs-apidoc-typescript/v0.1.0) - 2026-11-23

### Added

- release automation ([#3](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/3))
- *(apidoc-plugin)* reject unknown settings
- *(host)* plugin settings in .config/ (Phase 13)
- *(apidoc-typescript)* TypeScript API documentation (Phase 12c)

### Fixed

- settings of the wrong kind are errors; stale options wording

### Other

- plugin settings in .config/
- per-crate MSRV
