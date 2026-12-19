# lsdocs-apidoc-typescript

Part of [lsdocs](https://github.com/lsdocs), a documentation processor
built on an LSP-style protocol, whose parsers, transformers and renderers
are plugins.

`crates/apidoc-typescript` (`lsdocs-apidoc-typescript`, builtin
`apidoc-typescript`): documents TypeScript (and JavaScript with JSDoc)
from source with the oxc parser, in the `ts` domain (`js` is another
name for it). Its MSRV is 1.97 (oxc's crates).

The plugin's settings and output are described in the lsdocs
documentation (https://lsdocs.github.io, "apidoc-typescript").

## The executable

lsdocs has the plugin built in. The `lsdocs-apidoc-typescript` executable is
the same plugin on its own, for a version other than the one built into
lsdocs: install it with `cargo binstall lsdocs-apidoc-typescript`,
`pip install lsdocs-apidoc-typescript` or
`npm install -g @lsdocs/apidoc-typescript`, then use it in place of the
built-in with

```toml
[[plugins]]
name = "apidoc-typescript"
command = ["lsdocs-apidoc-typescript", "run-plugin"]
```

It has no commands; `--version` prints the plugin's version and protocol
version. It needs nothing besides itself at run time.

## Known limitations

- Problems lsdocs finds in doc comments point into the source file only
  for lines the extractor passes on unchanged: a comment with a
  `{@link}` it rewrote is reported without a place.
- Re-exports (`export * from`, `export { x } from`) and `export =` are
  not followed.
- JSDoc type annotations in plain JavaScript (`@param {T}`) are kept as
  documented text, not as signatures.

## TODO

- [ ] Re-exports and `export =`.
- [ ] JSDoc types as signatures in plain JavaScript.
