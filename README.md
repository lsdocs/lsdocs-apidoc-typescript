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

## Groups

A line of its own in a doc comment tags the item with a group (`@ingroup a b`
with several):

```ts
/**
 * Converts to pixels.
 * @group helpers
 */
export function toPx(mm: number): number;
```

`ts:auto-group` places the items of a group on a page. In a module's own
doc comment it places those among the module's members, so the comment can
lay them out under its headings; members it places are not listed again.
The setting `groups` gives items without a tag their groups, by pattern:

```toml
groups = { helpers = ["shapes.to*"] }
```

## Options of the auto directives

```markdown
:::{ts:auto-class} shapes.Square
:with-summary:
:dialect-preset: doxygen
:::
```

- `:with-summary:` puts tables of the members, or of a group's items, before
  them: each name with a link and the first paragraph of its doc comment.
  With `:no-members:`, only the tables are shown.
- `:dialect-preset:` says how the doc comments shown are read, whatever the
  settings say: `plain`, `google`, `numpy`, `sphinx`, `doxygen` or `jsdoc`.
  `sphinx` is written in reStructuredText, `doxygen` and `jsdoc` in
  Markdown, and the others in the markup set.

The setting `auto_directive_defaults` gives them another default:

```toml
[auto_directive_defaults]
with-summary = true
dialect-preset = "doxygen"
```

`:no-summary:` and `:with-members:` deviate from it on one directive.

## Documentation from elsewhere

`{@inheritDoc Name}` in a doc comment puts in the documentation of another
item, and `{@inheritDoc}` (or a line `@inheritDoc`) that of what the item
extends, implements or overrides:

```ts
export class Circle extends Shape {
  /** {@inheritDoc} */
  area(): number;
}
```

It takes the text, `@remarks`, the parameters and the return value. What
the comment says itself of a parameter or the return value stands.

## Generated pages

With the setting `pages`, the plugin makes the pages of the API:

```toml
paths = ["src"]

[pages]
root = "api"             # required: the directory of the pages
split = "class"          # a page per module (default), class or item
markup = "md"            # of the built-in templates, or "rst"
# templates = "templates"  # a directory of your own Jinja templates
exclude = ["internal/*"]
```

The module `io/read` is on `api/io/read/index`, and with `split = "class"`
its class `Reader` on `api/io/read/Reader`.

A template places items with the auto directives, `{{ auto(item) }}`; yours
are files named for what a page is about, such as `module.md.jinja`,
`class.md.jinja` or `item.md.jinja`. A pattern in `exclude` that fits a
module leaves out the pages below it too.

A page you write at the path of a generated one takes its place, and links
to an item go to the written page that places it.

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

## Types in signatures

The types a signature names (and the values after `typeof`) are links to
where they are documented, by whatever name a module imports them. A type
that is not documented stays text, unless an inventory ext-ref reads has it.

## Known limitations

- A directory in `paths` must not hold the output directory (as `"."` does):
  the scripts of the site would be documented too.
- Re-exports are followed through relative specifiers (`./shapes`), `paths`
  and `baseUrl` of a `tsconfig.json`, and `imports` of a `package.json`, not
  through packages. One of the same repository is followed if `paths` names
  its source files, not its directory.
- Of a `tsconfig.json`, `include`, `rootDirs` and `outDir` are not read, nor
  is one it extends from a package. An entry of `imports` that leads to
  compiled files (`./dist/shapes.js`) finds those, not their source.
- JSDoc type annotations in plain JavaScript (`@param {T}`) are kept as
  documented text, not as signatures.

## TODO

- [ ] JSDoc types as signatures in plain JavaScript.
