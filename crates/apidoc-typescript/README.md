# lsdocs-apidoc-typescript

First-party plugin documenting TypeScript APIs from their source code. A plugin of [lsdocs](https://lsdocs.github.io), the documentation processor: what it does and its settings are in [Built-in plugins](https://lsdocs.github.io/plugins/#apidoc-typescript).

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

Source: https://github.com/lsdocs/lsdocs-apidoc-typescript. License: Apache-2.0 OR MIT.
