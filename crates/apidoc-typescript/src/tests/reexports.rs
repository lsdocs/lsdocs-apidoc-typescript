//! What modules export of each other.

use lsdocs_apidoc::{Item, Visibility};
use lsdocs_apidoc_plugin::Run;

use super::super::extract::{Entry, extract};
use super::site;

fn list(item: &Item, out: &mut Vec<String>) {
    if item.visibility != Visibility::Public {
        return;
    }
    let name = item.path.join(".");
    let text = item.signature.as_ref().and_then(|s| s.text.clone());
    let text = text.unwrap_or_default();
    out.push(match &item.reexport_of {
        Some(of) => format!("{name} -> {}: {text}", of.join(".")),
        None if text.is_empty() => name,
        None => format!("{name}: {text}"),
    });
    for member in &item.members {
        list(member, out);
    }
}

/// The public items of the modules `entries` (path and name) document, and
/// the source files read.
fn found(
    label: &str,
    entries: &[(&str, &str)],
    files: &[(&str, &str)],
) -> (Vec<String>, Vec<String>) {
    let dir = site(&format!("reexports-{label}"), files);
    let entries: Vec<Entry> = entries
        .iter()
        .map(|(path, module)| Entry::Named {
            path: (*path).to_owned(),
            module: Some((*module).to_owned()).filter(|m| !m.is_empty()),
        })
        .collect();
    let found = extract(&entries, &dir, &Run::detached()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let mut out = Vec::new();
    for item in &found.items {
        list(item, &mut out);
    }
    let mut files = found.files;
    files.retain(|f| !f.ends_with(".json"));
    files.sort();
    (out, files)
}

/// The entry of a package is enough: what it exports is read.
#[test]
fn an_entry_exports_other_files() {
    let (items, files) = found(
        "entry",
        &[("src/index.ts", "geo")],
        &[
            (
                "src/index.ts",
                "export { Circle, Square as Box } from \"./impl\";\nexport * from \"./shapes.js\";\n\
                 export * as tools from \"./tools\";\nexport { Component } from \"react\";\n\
                 export type { Opts } from \"../types\";\nimport { unused } from \"./unread\";\n\
                 export { default as Round } from \"./round\";\n",
            ),
            (
                "src/impl.ts",
                "export class Circle { area(): number {} }\nexport class Square {}\nexport class Left {}\n",
            ),
            (
                "src/shapes.ts",
                "export interface Point { x: number }\nexport default class {}\nexport * from \"./deep\";\n",
            ),
            (
                "src/deep/index.ts",
                "export const deep = 1;\n/** @internal */\nexport const hidden = 2;\n",
            ),
            (
                "src/tools.ts",
                "export namespace saw { export function cut(): void }\n",
            ),
            ("types.d.ts", "export interface Opts {}\n"),
            ("src/round.ts", "export default class Rnd {}\n"),
            ("src/unread.ts", "export const unused = 1;\n"),
        ],
    );
    assert_eq!(
        items,
        [
            "geo",
            "geo.Circle: class Circle",
            "geo.Circle.area: area(): number",
            "geo.Box: class Box",
            "geo.tools: namespace geo.tools",
            "geo.tools.saw: namespace geo.tools.saw",
            "geo.tools.saw.cut: function cut(): void",
            "geo.Component -> react.Component: export { Component } from \"react\"",
            "geo.Opts: interface Opts",
            "geo.Round: class Round",
            "geo.Point: interface Point",
            "geo.Point.x: x: number",
            "geo.deep: const deep = 1",
        ]
    );
    assert_eq!(
        files,
        [
            "src/deep/index.ts",
            "src/impl.ts",
            "src/index.ts",
            "src/round.ts",
            "src/shapes.ts",
            "src/tools.ts",
            "types.d.ts"
        ]
    );
}

/// Files that are modules of their own keep their items.
#[test]
fn documented_files_keep_their_items() {
    let (items, _) = found(
        "documented",
        &[("src", "geo"), ("test.d.ts", "@geo/test")],
        &[
            (
                "src/index.ts",
                "import { Square } from \"./shapes\";\nimport * as all from \"./shapes\";\nexport { Square, all };\nexport { Square as Box };\n",
            ),
            ("src/shapes.ts", "export class Square {}\n"),
            (
                "test.d.ts",
                "export { Square } from \"geo/shapes\";\nexport * from \"geo\";\n",
            ),
        ],
    );
    assert_eq!(
        items,
        [
            "geo",
            "geo.Square -> geo/shapes.Square: export { Square } from \"./shapes\"",
            "geo.all -> geo/shapes: export * as all from \"./shapes\"",
            "geo.Box -> geo/shapes.Square: export { Square as Box } from \"./shapes\"",
            "geo/shapes",
            "geo/shapes.Square: class Square",
            "@geo/test",
            "@geo/test.Square -> geo/shapes.Square: export { Square } from \"geo/shapes\"",
            "@geo/test.all -> geo/shapes: export { all } from \"geo\"",
            "@geo/test.Box -> geo/shapes.Square: export { Box } from \"geo\"",
        ]
    );
}

/// A name exported twice, a default by name, and `export =`.
#[test]
fn exports_of_local_names() {
    let (items, _) = found(
        "local",
        &[("a.ts", ""), ("b.d.ts", ""), ("c.ts", ""), ("d.ts", "")],
        &[
            (
                "a.ts",
                "class A {}\nexport { A, A as B };\nfunction f(): void {}\nexport default f;\n",
            ),
            (
                "b.d.ts",
                "declare function lib(): void;\ndeclare namespace lib { interface Opts {} }\ndeclare const hidden: number;\nexport = lib;\n",
            ),
            (
                "c.ts",
                "import lib from \"./b\";\nimport f from \"./a\";\nexport { lib };\nexport default f;\n",
            ),
            ("d.ts", "import lib = require(\"./b\");\nexport = lib;\n"),
        ],
    );
    assert_eq!(
        items,
        [
            "a",
            "a.A: class A",
            "a.default: function default(): void",
            "a.B -> a.A: export { A as B }",
            "b",
            "b.lib: function lib(): void",
            "b.lib: namespace b.lib",
            "b.lib.Opts: interface Opts",
            "c",
            "c.lib -> b.lib: export { default as lib } from \"./b\"",
            "c.default -> a.default: export { default } from \"./a\"",
            "d",
            "d.lib -> b.lib: export * as lib from \"./b\"",
        ]
    );
}

/// A specifier may name the source or the compiled file of a declaration.
#[test]
fn specifiers_name_declarations() {
    let (items, _) = found(
        "specifiers",
        &[("index.d.ts", "m")],
        &[
            (
                "index.d.ts",
                "export * from \"./a.ts\";\nexport * from \"./b.js\";\nexport * from \"./c.mjs\";\nexport * from \"./d.mts\";\nexport * from \"./e.min\";\n",
            ),
            ("a.d.ts", "export const a: 1;\n"),
            ("b.d.ts", "export const b: 1;\n"),
            ("c.d.mts", "export const c: 1;\n"),
            ("d.d.mts", "export const d: 1;\n"),
            ("e.min.d.ts", "export const e: 1;\n"),
        ],
    );
    assert_eq!(
        items,
        [
            "m",
            "m.a: const a: 1",
            "m.b: const b: 1",
            "m.c: const c: 1",
            "m.d: const d: 1",
            "m.e: const e: 1"
        ]
    );
}

/// An item exported by its name keeps it, whatever else it is exported as.
#[test]
fn items_keep_their_names() {
    let (items, _) = found(
        "names",
        &[
            ("a.ts", ""),
            ("b.ts", ""),
            ("c.ts", ""),
            ("index.ts", "geo"),
        ],
        &[
            ("a.ts", "export class Foo {}\nexport default Foo;\n"),
            ("b.ts", "class B {}\nexport default B;\nexport { B };\n"),
            (
                "c.ts",
                "export function g(): void {}\nexport const x = 1, y = 2;\nexport { g as h, x as default };\n",
            ),
            (
                "index.ts",
                "export { Sq, Sq as S2 } from \"./sq\";\nexport { default as Only } from \"./only\";\n",
            ),
            ("sq.ts", "export class Sq {}\nexport default Sq;\n"),
            ("only.ts", "const Inner = () => 1;\nexport default Inner;\n"),
        ],
    );
    assert_eq!(
        items,
        [
            "a",
            "a.Foo: class Foo",
            "a.default -> a.Foo: export { Foo as default }",
            "b",
            "b.B: class B",
            "b.default -> b.B: export { B as default }",
            "c",
            "c.g: function g(): void",
            "c.x: const x = 1",
            "c.y: const y = 2",
            "c.h -> c.g: export { g as h }",
            "c.default -> c.x: export { x as default }",
            "geo",
            "geo.Sq: class Sq",
            "geo.S2 -> geo.Sq: export { Sq as S2 } from \"./sq\"",
            "geo.Only: function Only()",
        ]
    );
}

/// All of a module that has `export =` is what it exports.
#[test]
fn require_takes_what_a_module_is() {
    let (items, _) = found(
        "require",
        &[("index.ts", "geo")],
        &[
            (
                "index.ts",
                "import g = require(\"./g\");\nimport * as h from \"./h\";\nexport { g, h };\n",
            ),
            (
                "g.d.ts",
                "declare function g(): void;\ndeclare namespace g { interface O {} }\nexport = g;\n",
            ),
            ("h.ts", "import g = require(\"./k\");\nexport = g;\n"),
            ("k.ts", "class K {}\nexport = K;\n"),
        ],
    );
    assert_eq!(
        items,
        [
            "geo",
            "geo.g: function g(): void",
            "geo.g: namespace geo.g",
            "geo.g.O: interface O",
            "geo.h: class h"
        ]
    );
}

/// A file that is not there may be later.
#[test]
fn missing_files_are_looked_for() {
    let (_, files) = found(
        "missing",
        &[("src/index.ts", "geo")],
        &[(
            "src/index.ts",
            "import css from \"./x.css\";\nexport * from \"../y\";\nexport { z } from \"z\";\n",
        )],
    );
    assert!(files.contains(&"y.ts".to_owned()), "{files:?}");
    assert!(files.contains(&"y/index.d.ts".to_owned()), "{files:?}");
    assert!(
        !files.iter().any(|f| f.contains('z') || f.contains("css")),
        "{files:?}"
    );
}
