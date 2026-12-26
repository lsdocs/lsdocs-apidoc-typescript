//! First-party plugin documenting TypeScript (and JavaScript) APIs from
//! their source code.
//!
//! Reads `.ts`, `.tsx`, `.d.ts` (and `.mts`, `.cts`, `.js`, `.mjs`, ...)
//! files statically, with the oxc parser: types as written, no type
//! checker, nothing run. Documents them with the API framework
//! (`lsdocs-apidoc-plugin`): the `ts` domain's directives and roles, with
//! the items placed in pages by `ts:auto-*` directives.
//!
//! ```toml
//! [[plugins]]
//! name = "typescript"
//! builtin = "apidoc-typescript"
//! ```
//!
//! with its settings in `.config/lsdocs/typescript/settings.toml`:
//!
//! ```toml
//! paths = [{ path = "src/index.ts", module = "my-package" }, "src/util"]
//! ```
//!
//! - **Paths** (relative to the site directory): a file is a module, named
//!   after the file (or its directory, for `index`); a directory is every
//!   module below it (named by their paths in it; `node_modules`, hidden
//!   files and `*.test.*` / `*.spec.*` skipped). `{ path, module }` names
//!   a file's module (or prefixes a directory's), e.g. after its npm
//!   package, and a file named so is that module only (`src/index.ts` is
//!   `my-package`, not `index`, even with `src` in `paths`). An entry
//!   inside another, without `module`, documents nothing new: it only
//!   sets `doc_format` and `doc_style` for its files, which any entry may
//!   do.
//! - **What is documented:** what a module exports (`export` declarations,
//!   `export { a, b }`, `export default`, `export =`); in a file without exports
//!   (a script, or a `.d.ts` of globals), everything. Functions (and
//!   `const f = (...) => ...`), classes with their constructors, methods,
//!   accessors and fields, interfaces with their members, type aliases,
//!   enums, constants and variables, namespaces. An interface, namespace
//!   or enum declared several times in a file is one item with the members
//!   of all, documented by the first comment that is not internal.
//!   Overloads of a function, method or constructor are one item with the
//!   signature and the comment of each; their implementation is left out,
//!   but for its comment if they have none.
//!   `private` and `#private` members are private, `protected` ones
//!   protected; items whose doc comments are tagged `@internal`,
//!   `@private`, `@hidden` or `@ignore` are private too.
//! - **Re-exports** (`export { x } from "./x"`, `export * from`,
//!   `export * as ns from`, `import` and then `export`): the entry file of
//!   a package is enough, as the files it exports from are read too. A
//!   specifier is a relative one, or an alias: of `paths` or `baseUrl` in
//!   the nearest `tsconfig.json` (or `jsconfig.json`), those it extends or
//!   refers to, or of `imports` in the nearest `package.json`. What
//!   they define has the name it is exported as (`my-package.Square`).
//!   What a module exports by several names is documented by its own if
//!   that is one of them; what it only exports as its default is `default`.
//!   An
//!   item of a file that is a module of its own (`paths` has it) is
//!   documented there (`shapes.Square`), and both names lead to it.
//! - **Doc comments** (`/** ... */`) are JSDoc's and TSDoc's
//!   (`doc_style = "jsdoc"`): Markdown, with `@param`, `@returns`,
//!   `@throws`, `@example`, `@deprecated` and the like as sections, and
//!   the inline tags `{@code x}` and `{@literal x}`, which parser-myst
//!   reads. An `@example` without a code fence is code. `{@link Name}`
//!   becomes a reference (a link, for a URL). A file's first comment
//!   documents the module if it has `@packageDocumentation` or `@module`.
//!   `{@inheritDoc Name}` puts in the documentation of another item, and
//!   `{@inheritDoc}` that of the class, interface or member an item
//!   extends, implements or overrides.
//! - **Groups:** `@group name` (or `@ingroup a b`) on a line of its own in a
//!   doc comment puts the item in a group, which `ts:auto-group` places.
//! - **The `ts` domain:** each construct has a describe directive
//!   (`ts:<construct>`) and an auto directive (`ts:auto-<construct>`, the
//!   generated documentation of the item it names): `module` and
//!   `namespace` (scopes), `class`, `interface`, `function`, `method`,
//!   `property`, `variable`, `type-alias`, `enum`. A `const` is a
//!   variable, a class field a property, a constructor a method.
//!   `ts:current-module` sets the current module. Roles: `ts:func`
//!   (functions and classes), `ts:meth`, `ts:class`, `ts:interface`,
//!   `ts:type` (type aliases, classes, interfaces, enums), `ts:enum`,
//!   `ts:attr` (properties, fields, enum members), `ts:data` (variables),
//!   `ts:mod` (modules and namespaces), `ts:obj` (anything). Directive
//!   aliases: `ts:currentmodule` (`ts:current-module`), `ts:data`
//!   (`ts:variable`) and `ts:attribute` (`ts:property`).
//! - **`js`** is another name for the domain: `js:` directives and roles
//!   are `ts`'s. A `js` reference left to the site's resolver searches
//!   `ts`, then `js`, so Sphinx JavaScript inventories stay reachable.
//!
//! Settings: `paths` and those of the framework (`private`, `doc_format`,
//! `doc_style`, `primary`, `groups`, `auto_directive_defaults`).

mod aliases;
mod extract;
mod imports;
mod names;
#[cfg(test)]
mod tests;

use std::path::Path;

use lsdocs_apidoc::{DocStyle, ItemKind};
use lsdocs_apidoc_plugin::{
    Alias, Construct, Extracted, Language, RoleDecl, Run, ScopeKind, Vocabulary,
};
use lsdocs_plugin_sdk::Plugin;
use serde_json::Value;

/// The plugin, as registered with the host.
pub fn plugin() -> Plugin {
    lsdocs_apidoc_plugin::plugin(TypeScript, env!("CARGO_PKG_VERSION"))
}

/// TypeScript and JavaScript.
#[derive(Debug, Clone, Copy, Default)]
pub struct TypeScript;

impl Language for TypeScript {
    fn domain(&self) -> &str {
        "ts"
    }

    fn name(&self) -> &str {
        "TypeScript"
    }

    fn code_language(&self) -> &str {
        "typescript"
    }

    fn settings(&self) -> &[(&str, lsdocs_plugin_sdk::config::Kind)] {
        use lsdocs_plugin_sdk::config::Kind;
        &[("paths", Kind::Array)]
    }

    fn doc_format(&self) -> &str {
        "md"
    }

    fn doc_style(&self) -> DocStyle {
        DocStyle::Jsdoc
    }

    fn extract(&self, options: &Value, root: &Path, run: &Run) -> Result<Extracted, String> {
        let entries: Vec<extract::Entry> = match options.get("paths") {
            Some(paths) => serde_json::from_value(paths.clone()).map_err(|e| {
                format!("`paths` must be a list of paths or {{ path, module, doc_format, doc_style }} tables: {e}")
            })?,
            None => return Err("the `paths` option is missing".into()),
        };
        let found = extract::extract(&entries, root, run)?;
        Ok(Extracted {
            items: found.items,
            files: [found.files, found.looked_for].concat(),
            diagnostics: found.diagnostics,
            ..Extracted::default()
        })
    }

    fn cache_key(&self) -> String {
        "1".to_owned()
    }

    fn reexports_are_names(&self) -> bool {
        true
    }

    fn vocabulary(&self) -> Vocabulary {
        use ItemKind::*;
        let construct =
            |name: &str, kind: ItemKind, object_type: &str| Construct::new(name, kind, object_type);
        Vocabulary {
            constructs: vec![
                construct("module", Module, "module").scope(ScopeKind::Names),
                construct("namespace", Namespace, "namespace").scope(ScopeKind::Names),
                construct("class", Class, "class"),
                construct("interface", Interface, "interface"),
                construct("function", Function, "function"),
                construct("method", Method, "method"),
                construct("property", Property, "attribute"),
                construct("variable", Variable, "data"),
                construct("type-alias", TypeAlias, "type"),
                construct("enum", Enum, "enum"),
            ],
            scope_directive: Some("current-module".into()),
            roles: vec![
                RoleDecl::new("func", &["function", "class"]),
                RoleDecl::new("meth", &["method"]),
                RoleDecl::new("class", &["class"]),
                RoleDecl::new("interface", &["interface"]),
                RoleDecl::new("type", &["type", "class", "interface", "enum"]),
                RoleDecl::new("enum", &["enum"]),
                RoleDecl::new("attr", &["attribute"]),
                RoleDecl::new("data", &["data"]),
                RoleDecl::new("mod", &["module", "namespace"]),
                RoleDecl::new("obj", &[]),
            ],
            aliases: vec![
                Alias::directive("currentmodule", "current-module"),
                Alias::directive("data", "variable"),
                Alias::directive("attribute", "property"),
            ],
            domain_alias: Some("js".into()),
            fallback: Vec::new(),
        }
    }
}
