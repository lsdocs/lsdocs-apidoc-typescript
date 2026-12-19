# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0](https://github.com/lsdocs/lsdocs-apidoc-typescript/compare/lsdocs-apidoc-typescript/v0.1.0...lsdocs-apidoc-typescript/v0.2.0) - 2026-12-19

### Added

- [**breaking**] typescript vocabulary and the ts domain ([#33](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/33))
- the lsdocs-apidoc-typescript executable ([#29](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/29))
- record where doc comment lines are ([#28](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/28))

### Fixed

- a README for the PyPI package ([#32](https://github.com/lsdocs/lsdocs-apidoc-typescript/pull/32))

### Other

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
