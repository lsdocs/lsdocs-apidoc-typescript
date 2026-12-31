#![allow(clippy::unwrap_used, clippy::panic)]

mod aliases;
mod own_names;
mod reexports;
mod signature_links;

use std::path::PathBuf;

use lsdocs_apidoc::{DocNode, Item, ItemKind, Visibility, placeholder};
use lsdocs_apidoc_plugin::{Language, Run, default_signature};
use lsdocs_plugin_sdk::doctree::{Node, plain_text};
use lsdocs_plugin_sdk::protocol::{InitializeParams, ProjectInfo};
use lsdocs_plugin_sdk::testing::{context_with_parsers, run, run_hooks_in};
use serde_json::json;

use super::extract::extract as extract_entries;
use super::extract::{Entry, Found, doc_of};
use super::{TypeScript, plugin};

fn site(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lsdocs-ts-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

const INDEX: &str = r#"/**
 * The *shapes* package.
 * @packageDocumentation
 */

/** A point. */
export interface Point {
  /** Across. */
  readonly x: number;
  y?: number;
  /** Moves it. */
  move(dx: number, dy?: number): Point;
  [key: string]: unknown;
}

/** Kinds of shapes. */
export enum Kind {
  /** Round. */
  Circle = "circle",
  Square = "square",
}

/** Anything with an area, see {@link area}. */
export type Shape<T = number> = { area(): T };

/**
 * A circle.
 * @deprecated Use {@link Disk | disks}.
 */
export class Circle<T> extends Base<T> implements Shape {
  /** How many were made. */
  static count = 0;
  #secret = 1;
  private hidden: string;
  protected shared = true;

  /**
   * Makes one.
   * @param radius - How big.
   */
  constructor(public radius: number) {
    super();
  }

  /** Twice the radius. */
  get diameter(): number {
    return 2 * this.radius;
  }
  set diameter(d: number) {}

  /**
   * Grows it.
   * @param by - How much.
   * @returns The new radius.
   * @throws {RangeError} If negative.
   */
  async grow(by: number, ...more: number[]): Promise<number> {
    return this.radius;
  }
}

/**
 * The area of a shape.
 * @param shape - The shape.
 * @example
 * ```ts
 * area(new Circle(1))
 * ```
 */
export function area(shape: Shape): number;
export function area(shape: unknown): number {
  return 0;
}

/** Doubles. */
export const double = (x: number): number => 2 * x;

/** The origin. */
export const ORIGIN: Point = { x: 0, y: 0 };

/** @internal */
export function internal(): void {}

function helper(): void {}

export { helper as default2 };

/** Geometry helpers. */
export namespace geo {
  /** Distance. */
  export function dist(a: Point, b: Point): number {
    return 0;
  }
  function hidden(): void {}
}
"#;

fn extract(entries: &[Entry], root: &std::path::Path) -> Found {
    extract_entries(entries, root, &Run::detached()).unwrap()
}

fn find<'a>(items: &'a [Item], path: &str) -> &'a Item {
    items
        .iter()
        .flat_map(Item::walk)
        .find(|i| i.qualified(".") == path)
        .unwrap_or_else(|| panic!("no {path}"))
}

/// The signature and doc comment of each overload of `item`.
fn overloads(item: &Item) -> Vec<(&str, Option<&str>)> {
    let signature = |o: &'_ Item| -> Option<String> { o.signature.as_ref()?.text.clone() };
    assert!(item.overloads.is_empty() || signature(item).is_none());
    item.overloads
        .iter()
        .map(|o| {
            let text = o.signature.as_ref().and_then(|s| s.text.as_deref());
            (text.unwrap(), o.docs.as_deref())
        })
        .collect()
}

/// The implementation is no overload; its comment is shown if there is no
/// other.
#[test]
fn overloads_have_their_signatures_and_comments() {
    let head = |first: &str| {
        format!(
            "{first}export function f(a: number): void;\n/** String. */\nexport function f(a: string): void;\n"
        )
    };
    let implementation = "/** Any. */\nexport function f(a: unknown): void {}\n";
    let each = [
        ("function f(a: number): void", None),
        ("function f(a: string): void", Some("String.")),
    ];
    let items = module("overloads", &format!("{}{implementation}", head("")));
    let f = find(&items, "m.f");
    assert_eq!(overloads(f), each);
    assert_eq!(
        (f.docs.as_deref(), &f.merged_docs),
        (None, &vec!["Any.".to_owned()])
    );
    let items = module("overloads-declared", &head("/** Number. */\n"));
    let f = find(&items, "m.f");
    assert_eq!(overloads(f)[0].1, Some("Number."));
    let bare = "export function f(a: number): void;\nexport function f(a: string): void;\n";
    let items = module("overloads-bare", &format!("{bare}{implementation}"));
    let f = find(&items, "m.f");
    assert_eq!(f.docs.as_deref(), Some("Any."));
    assert!(!f.docs_map.is_empty());
    assert_eq!(overloads(f).len(), 2);
    // Only one: the item itself.
    let one = format!("export function f(a: number): void;\n{implementation}");
    let items = module("overloads-one", &one);
    let f = find(&items, "m.f");
    assert_eq!(f.docs.as_deref(), Some("Any."));
    assert_eq!(sig(f), "function f(a: number): void");
    assert!(f.overloads.is_empty());
}

#[test]
fn overloaded_members_are_one_item() {
    let items = module(
        "overloaded-members",
        "export class K {\n  /** Makes. */\n  constructor(a: number);\n  constructor(a: string);\n  constructor(a: any) {}\n  /** One. */\n  f(a: number): void;\n  /** Two. */\n  f(a: string): void;\n  /** @internal */\n  f(a: null): void;\n  f(a: any): void {}\n  static f(): void {}\n  get g(): number { return 1 }\n  set g(v: number) {}\n}\n\
         export interface I {\n  (a: number): void;\n  /** Call. */\n  (a: string): void;\n  new (a: number): I;\n  new (a: string): I;\n  f(a: number): void;\n  /** Two. */\n  f?(a: string): void;\n  [k: string]: any;\n  [k: number]: any;\n}\n",
    );
    let names = |path| -> Vec<&str> { find(&items, path).members.iter().map(Item::name).collect() };
    assert_eq!(names("m.K"), ["constructor", "f", "f", "g"]);
    assert_eq!(
        overloads(find(&items, "m.K.constructor")),
        [
            ("constructor(a: number)", Some("Makes.")),
            ("constructor(a: string)", None)
        ]
    );
    let f = find(&items, "m.K.f");
    assert_eq!(
        overloads(f)[..2],
        [
            ("f(a: number): void", Some("One.")),
            ("f(a: string): void", Some("Two."))
        ]
    );
    let seen: Vec<_> = f.overloads.iter().map(|o| o.visibility).collect();
    assert_eq!(
        seen,
        [Visibility::Public, Visibility::Public, Visibility::Private]
    );
    assert_eq!(names("m.I"), ["(call)", "new", "f", "[index]", "[index]"]);
    assert_eq!(
        overloads(find(&items, "m.I.(call)")),
        [
            ("(a: number): void", None),
            ("(a: string): void", Some("Call."))
        ]
    );
    assert_eq!(overloads(find(&items, "m.I.f"))[1].0, "f?(a: string): void");
    let call = &find(&items, "m.I.(call)").overloads[1].signature;
    assert_eq!(
        call.as_ref().unwrap().params[0].ty.as_deref(),
        Some("string")
    );
}

/// What is exported by another name has it in each signature.
#[test]
fn renamed_overloads() {
    let items = module(
        "renamed-overloads",
        "function f(a: number): void;\nfunction f(a: string): void;\nfunction f(a: any): void {}\nexport { f as g };\n",
    );
    let shown: Vec<_> = overloads(find(&items, "m.g")).iter().map(|o| o.0).collect();
    assert_eq!(
        shown,
        ["function g(a: number): void", "function g(a: string): void"]
    );
}

/// The overloads of a declaration that is not shown are not either.
#[test]
fn overloads_of_a_hidden_declaration_are_hidden() {
    let items = module(
        "hidden-overloads",
        "export interface I { f(a: number): void }\n/** @internal */\nexport interface I { f(a: string): void; f(a: null): void }\n",
    );
    let f = find(&items, "m.I.f");
    assert_eq!(f.visibility, Visibility::Public);
    let seen: Vec<_> = f.overloads.iter().map(|o| o.visibility).collect();
    let hidden = Visibility::Private;
    assert_eq!(seen, [Visibility::Public, hidden, hidden]);
}

/// The items of the module `m`, whose source is `text`.
fn module(name: &str, text: &str) -> Vec<Item> {
    let dir = site(name, &[("m.ts", text)]);
    let found = extract(&[Entry::Path("m.ts".into())], &dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    found.items
}

/// The names of the members of the item at `path`, with their visibility.
fn members(items: &[Item], path: &str) -> Vec<(String, Visibility)> {
    find(items, path)
        .members
        .iter()
        .map(|m| (m.name().to_owned(), m.visibility))
        .collect()
}

fn public(names: &[&str]) -> Vec<(String, Visibility)> {
    names
        .iter()
        .map(|n| ((*n).to_owned(), Visibility::Public))
        .collect()
}

#[test]
fn an_interface_declared_again_is_one_item() {
    let items = module(
        "merged-interface",
        "export interface I<T> extends A { a: T; same: number; f(x: number): void }\n/**\n * Documented.\n * @group g\n */\nexport interface I<T> extends B, A {\n  b: T;\n  /** The same. */\n  same: number;\n  f(x: string): void;\n}\n/** Third. */\nexport interface I<T> { c: T }\n",
    );
    assert_eq!(items[0].members.len(), 1);
    let i = find(&items, "m.I");
    assert_eq!(
        members(&items, "m.I"),
        public(&["a", "same", "f", "b", "c"])
    );
    assert_eq!(i.docs.as_deref(), Some("Documented.\n@group g"));
    assert_eq!(i.merged_docs, ["Third."]);
    assert_eq!(i.bases, ["A", "B"]);
    assert_eq!(sig(i), "interface I<T> extends A, B");
    assert_eq!(find(&items, "m.I.same").docs.as_deref(), Some("The same."));
}

#[test]
fn namespaces_and_enums_declared_again_are_one_item() {
    let items = module(
        "merged-namespace",
        "/** N. */\nexport namespace N {\n  export interface I { a: number }\n  export function f(): void;\n}\nexport namespace N {\n  export interface I { b: number }\n  export function g(): void;\n}\nexport enum E { A }\nexport enum E { B = 1 }\n",
    );
    assert_eq!(members(&items, "m.N"), public(&["I", "f", "g"]));
    assert_eq!(members(&items, "m.N.I"), public(&["a", "b"]));
    assert_eq!(members(&items, "m.E"), public(&["A", "B"]));
}

/// `export { S as R }`: everything of the item has the exported name.
#[test]
fn a_renamed_export_has_one_name() {
    let items = module(
        "renamed",
        "interface S<T> { other: number; get(): S<T> }\nenum type { S }\nabstract class C { m(): void {} }\nconst enum E { A }\nconst v = 1;\nexport { S as R, type as Kind, C as D, E as F, v as w };\n",
    );
    for (path, expected) in [
        ("m.R", "interface R<T>"),
        ("m.R.other", "other: number"),
        ("m.Kind", "enum Kind"),
        ("m.D", "abstract class D"),
        ("m.F", "const enum F"),
        ("m.w", "const w = 1"),
    ] {
        assert_eq!(sig(find(&items, path)), expected);
    }
    for path in ["m.R.get", "m.Kind.S", "m.D.m", "m.F.A"] {
        find(&items, path);
    }
}

/// A class and an interface of one name are one type.
#[test]
fn a_class_and_its_interface_are_one_item() {
    let interface = "/** The interface. */\nexport interface P<T> extends Emitter, Base { y: number; x(a: string): void }\n";
    let class = "/** The class. */\nexport class P<T> extends Base { x(): void {} }\n";
    for text in [format!("{class}{interface}"), format!("{interface}{class}")] {
        let items = module("merged-class", &text);
        assert_eq!(items[0].members.len(), 1);
        let p = find(&items, "m.P");
        assert_eq!(p.kind, ItemKind::Class);
        assert_eq!(p.docs.as_deref(), Some("The class."));
        assert_eq!(sig(p), "class P<T> extends Base implements Emitter");
        assert_eq!(p.bases, ["Base", "Emitter"]);
        let mut names: Vec<&str> = p.members.iter().map(Item::name).collect();
        names.sort_unstable();
        assert_eq!(names, ["x", "y"]);
        assert_eq!(find(&items, "m.P.x").overloads.len(), 2);
    }
    // A static method is another one; a property of both is one.
    let interface = "export interface P { on(e: 'a'): this; on(e: 'b'): this; [k: string]: any; [k: number]: any; /** Z. */ z: number }\n";
    let class = "export class P { static on(): void {} on(e: any): void {} z = 1 }\n";
    for text in [format!("{class}{interface}"), format!("{interface}{class}")] {
        let items = module("merged-class-overloads", &text);
        let count = |name| {
            let p = find(&items, "m.P");
            p.members.iter().filter(|m| m.name() == name).count()
        };
        assert_eq!((count("on"), count("[index]"), count("z")), (2, 2, 1));
        assert_eq!(find(&items, "m.P.z").docs.as_deref(), Some("Z."));
        assert_eq!(sig(find(&items, "m.P.z")), "z = 1");
    }
    // The interface's comment, if the class has none.
    let items = module(
        "merged-class-docs",
        "export class P {}\n/** The interface. */\nexport interface P { y: number }\n",
    );
    let p = find(&items, "m.P");
    assert_eq!(p.docs.as_deref(), Some("The interface."));
    assert_eq!(p.kind, ItemKind::Class);
    // What is not exported stays apart from what is shown.
    let items = module(
        "merged-class-private",
        "export class P {}\ninterface P { y: number }\n",
    );
    assert_eq!(find(&items, "m.P").visibility, Visibility::Public);
    assert_eq!(find(&items, "m.P.y").visibility, Visibility::Private);
}

/// `namespace a.b` is `b` in `a`.
#[test]
fn a_dotted_namespace_is_nested() {
    let items = module(
        "dotted",
        "/** Dotted. */\nexport namespace a.b { export const one = 1; }\nexport namespace a { export namespace b { export const two = 2; } export const c = 3; }\n",
    );
    assert_eq!(items[0].members.len(), 1);
    assert_eq!(find(&items, "m.a").docs, None);
    assert_eq!(members(&items, "m.a"), public(&["b", "c"]));
    assert_eq!(find(&items, "m.a.b").docs.as_deref(), Some("Dotted."));
    assert_eq!(members(&items, "m.a.b"), public(&["one", "two"]));
}

/// An internal dotted namespace leaves no empty one around it.
#[test]
fn an_internal_dotted_namespace_is_hidden_whole() {
    let items = module(
        "dotted-internal",
        "/** @internal */\nexport namespace a.b.c { export const one = 1; }\n",
    );
    for path in ["m.a", "m.a.b", "m.a.b.c"] {
        assert_eq!(find(&items, path).visibility, Visibility::Private, "{path}");
    }
}

/// A link's text may start on the next line, or go on there.
#[test]
fn links_across_lines() {
    for body in [
        "X\n * the text",
        "X the\n * text",
        "X |\n * the text",
        "\n * X the text",
    ] {
        let source = format!("/** See {{@link {body}}}. */");
        let doc = doc_of(&source, 0, source.len(), |_| false);
        assert_eq!(doc.nodes.len(), 1, "{body}");
        assert_eq!(
            doc.nodes[0].node,
            DocNode::Role {
                domain: "ts".into(),
                role: "obj".into(),
                target: "X".into(),
                title: Some("the text".into()),
            },
            "{body}"
        );
    }
}

#[test]
fn members_of_an_internal_declaration_stay_internal() {
    let hidden = "/** Hidden. @internal */\nexport interface I { a: number }\n";
    let shown = "/** Shown. */\nexport interface I { b: number }\n";
    let (a, b) = (
        ("a".to_owned(), Visibility::Private),
        ("b".to_owned(), Visibility::Public),
    );
    for (name, text, expected) in [
        (
            "internal-first",
            format!("{hidden}{shown}"),
            [a.clone(), b.clone()],
        ),
        ("internal-last", format!("{shown}{hidden}"), [b, a]),
    ] {
        let items = module(name, &text);
        let i = find(&items, "m.I");
        assert_eq!(i.visibility, Visibility::Public);
        assert_eq!(i.docs.as_deref(), Some("Shown."));
        assert_eq!(members(&items, "m.I"), expected);
    }
}

#[test]
fn the_most_visible_declaration_of_a_name_is_shown() {
    let hidden = "/** H. @internal */\nexport interface I extends Secret {\n  /** Hidden. */\n  x: number;\n}\n";
    let shown = "/** S. */\nexport interface I extends A { x: number }\n";
    let third = "export interface I extends B { y: number }\n";
    for (name, text, names) in [
        (
            "visible-last",
            format!("{hidden}{shown}{third}"),
            ["x", "y"],
        ),
        (
            "visible-first",
            format!("{shown}{third}{hidden}"),
            ["x", "y"],
        ),
        (
            "visible-around",
            format!("{third}{hidden}{shown}"),
            ["y", "x"],
        ),
    ] {
        let items = module(name, &text);
        assert_eq!(members(&items, "m.I"), public(&names), "{name}");
        // A hidden declaration's bases are hidden too.
        assert!(!sig(find(&items, "m.I")).contains("Secret"), "{name}");
    }
    let items = module(
        "visible-function",
        "/** H. @internal */\nexport function f(a: number): void;\nexport function f(a: string): void;\nexport namespace N { /** Local. */ function g(): void {} export const a = 1 }\nexport namespace N { export function g(): void {} }\n",
    );
    let f = find(&items, "m.f");
    assert_eq!(f.visibility, Visibility::Public);
    let seen: Vec<_> = f.overloads.iter().map(|o| o.visibility).collect();
    assert_eq!(seen, [Visibility::Private, Visibility::Public]);
    assert_eq!(members(&items, "m.N"), public(&["g", "a"]));
}

#[test]
fn index_signatures_of_merged_interfaces_are_all_kept() {
    let items = module(
        "merged-index",
        "export interface I { [k: string]: unknown }\nexport interface I { [n: number]: string }\n",
    );
    let sigs: Vec<String> = find(&items, "m.I").members.iter().map(sig).collect();
    assert_eq!(sigs.len(), 2, "{sigs:?}");
    assert!(
        sigs[0].contains("string") && sigs[1].contains("number"),
        "{sigs:?}"
    );
}

fn sig(item: &Item) -> String {
    default_signature(item, ".")
}

#[test]
fn extracts_exports() {
    let dir = site(
        "x",
        &[
            ("src/index.ts", INDEX),
            (
                "src/util/strings.ts",
                "/** Upper. */\nexport function up(s: string): string { return s; }\n",
            ),
            ("src/util/strings.test.ts", "export function test() {}\n"),
            (
                "types/globals.d.ts",
                "/** A global. */\ndeclare function glob(x: number): void;\n",
            ),
            ("bad.ts", "export function (\n"),
        ],
    );
    let found = extract(
        &[
            Entry::Named {
                path: "src".into(),
                module: Some("shapes".into()),
            },
            Entry::Path("types/globals.d.ts".into()),
            Entry::Path("bad.ts".into()),
        ],
        &dir,
    );
    let _ = std::fs::remove_dir_all(&dir);
    let modules: Vec<String> = found.items.iter().map(|i| i.qualified(".")).collect();
    assert_eq!(modules, ["shapes", "shapes/util/strings", "globals"]);
    assert_eq!(found.diagnostics.len(), 1, "{:?}", found.diagnostics);
    assert!(
        found.diagnostics[0]
            .message
            .starts_with("bad.ts:1: syntax error"),
        "{:?}",
        found.diagnostics
    );
    let items = &found.items;
    assert_eq!(items[0].docs.as_deref(), Some("The *shapes* package."));
    let point = find(items, "shapes.Point");
    assert_eq!(sig(point), "interface Point");
    let members: Vec<String> = point.members.iter().map(sig).collect();
    assert_eq!(
        members,
        [
            "readonly x: number",
            "y?: number",
            "move(dx: number, dy?: number): Point",
            "[key: string]: unknown"
        ]
    );
    assert_eq!(
        find(items, "shapes.Point.x").docs.as_deref(),
        Some("Across.")
    );
    assert_eq!(sig(find(items, "shapes.Kind")), "enum Kind");
    assert_eq!(
        find(items, "shapes.Kind.Circle").value.as_deref(),
        Some("\"circle\"")
    );
    assert_eq!(
        find(items, "shapes.Kind.Circle").docs.as_deref(),
        Some("Round.")
    );
    let shape = find(items, "shapes.Shape");
    assert_eq!(sig(shape), "type Shape<T = number> = { area(): T }");
    assert_eq!(
        shape.docs.as_deref(),
        Some("Anything with an area, see \u{E000}0\u{E001}.")
    );
    let circle = find(items, "shapes.Circle");
    assert_eq!(
        sig(circle),
        "class Circle<T> extends Base<T> implements Shape"
    );
    assert!(
        circle
            .docs
            .as_deref()
            .unwrap()
            .contains("@deprecated Use \u{E000}0\u{E001}.")
    );
    let members: Vec<(String, Visibility)> = circle
        .members
        .iter()
        .map(|m| (sig(m), m.visibility))
        .collect();
    assert_eq!(
        members,
        [
            ("static count = 0".to_owned(), Visibility::Public),
            ("#secret = 1".to_owned(), Visibility::Private),
            ("hidden: string".to_owned(), Visibility::Private),
            ("shared = true".to_owned(), Visibility::Protected),
            ("constructor(radius: number)".to_owned(), Visibility::Public),
            ("get diameter(): number".to_owned(), Visibility::Public),
            (
                "async grow(by: number, ...more: number[]): Promise<number>".to_owned(),
                Visibility::Public
            ),
        ]
    );
    assert_eq!(
        find(items, "shapes.Circle.constructor").kind,
        ItemKind::Constructor
    );
    // Overloads: the documented first one.
    let area = find(items, "shapes.area");
    assert_eq!(sig(area), "function area(shape: Shape): number");
    assert!(
        area.docs
            .as_deref()
            .unwrap()
            .starts_with("The area of a shape.")
    );
    assert_eq!(
        sig(find(items, "shapes.double")),
        "function double(x: number): number"
    );
    assert_eq!(
        sig(find(items, "shapes.ORIGIN")),
        "const ORIGIN: Point = { x: 0, y: 0 }"
    );
    // Constructs finer than their kinds, for the auto directives.
    for (path, construct) in [
        ("shapes.ORIGIN", Some("variable")),
        ("shapes.Circle.count", Some("property")),
        ("shapes.Circle.constructor", Some("method")),
        ("shapes.Circle.grow", None),
    ] {
        assert_eq!(find(items, path).construct.as_deref(), construct, "{path}");
    }
    assert_eq!(
        find(items, "shapes.internal").visibility,
        Visibility::Private
    );
    // Exported under another name: documented under that name.
    assert_eq!(
        find(items, "shapes.default2").visibility,
        Visibility::Public
    );
    let geo = find(items, "shapes.geo");
    assert_eq!(geo.kind, ItemKind::Namespace);
    assert_eq!(
        find(items, "shapes.geo.hidden").visibility,
        Visibility::Private
    );
    assert_eq!(
        find(items, "shapes/util/strings.up").docs.as_deref(),
        Some("Upper.")
    );
    // No exports: a `.d.ts` of globals documents everything.
    assert_eq!(find(items, "globals.glob").visibility, Visibility::Public);
}

#[test]
fn doc_comments_are_cleaned() {
    let comment =
        "/**\n * One {@link Foo#bar}.\n *\n *   Indented {@link https://x.test | site}.\n */";
    let doc = doc_of(comment, 0, comment.len(), |_| false);
    assert_eq!(
        doc.text,
        format!("One {}.\n\n  Indented {}.", placeholder(0), placeholder(1))
    );
    assert_eq!(
        doc.nodes[0].node,
        DocNode::Role {
            domain: "ts".into(),
            role: "obj".into(),
            target: "Foo.bar".into(),
            title: None
        }
    );
    assert_eq!(
        doc.nodes[1].node,
        DocNode::Link {
            url: "https://x.test".into(),
            title: Some("site".into())
        }
    );
}

#[test]
fn index_ts_is_named_once() {
    let dir = site(
        "index",
        &[
            ("src/index.ts", "/** The package. */\nexport const A = 1;\n"),
            ("src/b.ts", "export const B = 1;\n"),
        ],
    );
    let entries: Vec<Entry> = serde_json::from_value(json!([
        "src",
        { "path": "src/index.ts", "module": "my-pkg" }
    ]))
    .unwrap();
    let found = extract(&entries, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    let modules: Vec<String> = found.items.iter().map(|i| i.qualified(".")).collect();
    assert_eq!(modules, ["b", "my-pkg"]);
}

#[test]
fn nested_entry_without_a_module_adds_nothing() {
    let dir = site(
        "nested",
        &[
            ("src/a.ts", "export const A = 1;\n"),
            ("src/legacy/b.ts", "export const B = 1;\n"),
        ],
    );
    let entries: Vec<Entry> = serde_json::from_value(json!([
        "src",
        { "path": "src/legacy", "doc_style": "numpy" }
    ]))
    .unwrap();
    let found = extract(&entries, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    let mut modules: Vec<String> = found.items.iter().map(|i| i.qualified(".")).collect();
    modules.sort();
    assert_eq!(modules, ["a", "legacy/b"]);
}

#[test]
fn link_becomes_a_role_node() {
    let source = "/** See {@link Foo}. */\nexport const X = 1;\n";
    let dir = site("link", &[("m.ts", source)]);
    let found = extract(&[Entry::Path("m.ts".into())], &dir);
    let _ = std::fs::remove_dir_all(&dir);
    let item = find(&found.items, "m.X");
    assert_eq!(
        item.docs.as_deref(),
        Some(format!("See {}.", placeholder(0)).as_str())
    );
    assert_eq!(item.docs_nodes.len(), 1);
    assert_eq!(
        item.docs_nodes[0].node,
        DocNode::Role {
            domain: "ts".into(),
            role: "obj".into(),
            target: "Foo".into(),
            title: None
        }
    );
    assert_eq!(item.docs_nodes[0].original, "{@link Foo}");
    let token = item
        .docs_map
        .iter()
        .find(|s| s.text[1] - s.text[0] == placeholder(0).len() as u32)
        .unwrap();
    assert_eq!(
        &source[token.source[0] as usize..token.source[1] as usize],
        "{@link Foo}"
    );
    assert_eq!(token.source[1] - token.source[0], 11);
}

#[test]
fn linkplain_with_label_keeps_the_title() {
    let source = "/** {@linkplain Foo.bar | the bar} and {@linkcode Baz} */\nexport const X = 1;\n";
    let dir = site("plain", &[("m.ts", source)]);
    let found = extract(&[Entry::Path("m.ts".into())], &dir);
    let _ = std::fs::remove_dir_all(&dir);
    let nodes: Vec<&DocNode> = find(&found.items, "m.X")
        .docs_nodes
        .iter()
        .map(|n| &n.node)
        .collect();
    assert_eq!(
        nodes,
        [
            &DocNode::Role {
                domain: "ts".into(),
                role: "obj".into(),
                target: "Foo.bar".into(),
                title: Some("the bar".into())
            },
            &DocNode::Role {
                domain: "ts".into(),
                role: "obj".into(),
                target: "Baz".into(),
                title: None
            }
        ]
    );
}

#[tokio::test]
async fn documents_a_package_with_references() {
    let dir = site("plugin", &[("src/index.ts", INDEX)]);
    let page = "```{ts:current-module} shapes\n```\n\nSee {ts:func}`area` and {ts:class}`~shapes.Circle`.\n\n```{ts:auto-function} area\n```\n\n```{ts:auto-type-alias} Shape\n```\n\n```{ts:auto-class} Circle\n```\n\n```{ts:auto-function} double\n```\n\n```{ts:auto-variable} ORIGIN\n```\n\n```{ts:auto-property} Circle.count\n```\n\n```{ts:auto-method} Circle.constructor\n```\n";
    let plugin = plugin();
    let init = lsdocs_plugin_sdk::Setup::with_settings(
        InitializeParams {
            project: ProjectInfo {
                root: Some(dir.to_string_lossy().into_owned()),
                ..ProjectInfo::default()
            },
            ..InitializeParams::default()
        },
        json!({"paths": [{"path": "src/index.ts", "module": "shapes"}]}),
    );
    let declared = declared_syntax(&plugin, &init);
    let (guide, diagnostics) =
        lsdocs_parser_markdown::myst::parse_with_syntax("guide.md", page, &declared);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let ctx = context_with_parsers(
        &plugin,
        &init,
        vec![
            lsdocs_parser_markdown::myst::plugin(),
            lsdocs_parser_rst::plugin(),
        ],
    );
    let out = run_hooks_in(&plugin, &ctx, vec![guide]).await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    for (doc, diagnostics) in &out {
        assert!(diagnostics.is_empty(), "{}: {diagnostics:?}", doc.source);
    }
    // No page is generated.
    let sources: Vec<&str> = out.iter().map(|(d, _)| d.source.as_str()).collect();
    assert_eq!(sources, ["guide.md"]);
    let links = |nodes: &[Node]| -> Vec<String> {
        nodes
            .iter()
            .flat_map(Node::descendants)
            .filter_map(|n| match n {
                Node::Link(l) => Some(format!("{} -> {}", plain_text(&l.children), l.url)),
                _ => None,
            })
            .collect()
    };
    let (guide, _) = &out[0];
    // `func` takes classes too: a function shows `()`, a class does not.
    let all = links(&guide.children);
    for expected in ["area() -> #ts.shapes.area", "Circle -> #ts.shapes.Circle"] {
        assert!(
            all.contains(&expected.to_owned()),
            "no {expected:?} in {all:?}"
        );
    }
    // Each auto directive places its item: a constant is a variable, a
    // field a property, a constructor a method.
    for signature in [
        "function double(x: number): number",
        "const ORIGIN: Point = { x: 0, y: 0 }",
        "static count = 0",
        "constructor(radius: number)",
    ] {
        assert!(
            guide
                .descendants()
                .any(|n| matches!(n, Node::CodeBlock(c) if c.value == signature)),
            "no {signature:?}"
        );
    }
    let shapes = guide;
    // `{@link}` in doc comments resolve; Markdown is parsed; tags are
    // sections.
    assert!(
        all.contains(&"area -> #ts.shapes.area".to_owned()),
        "{all:?}"
    );
    let text = plain_text(&shapes.children);
    for expected in ["How big.", "The new radius.", "If negative.", "Use disks."] {
        assert!(text.contains(expected), "no {expected:?} in {text}");
    }
    assert!(
        shapes
            .descendants()
            .any(|n| matches!(n, Node::Admonition(a) if a.kind == "deprecated"))
    );
    assert!(
        shapes
            .descendants()
            .any(|n| matches!(n, Node::CodeBlock(c) if c.value.trim() == "area(new Circle(1))"))
    );
    assert!(!shapes.descendants().any(
        |n| matches!(n, Node::Section(s) if s.id.as_deref() == Some("ts.shapes.Circle.hidden"))
    ));
    assert_eq!(TypeScript.domain(), "ts");
}

/// The directives and roles `plugin` defines for `init`, as the parsers
/// take them.
fn declared_syntax(
    plugin: &lsdocs_plugin_sdk::Plugin,
    init: &lsdocs_plugin_sdk::Setup,
) -> lsdocs_plugin_sdk::protocol::Syntax {
    let defines = serde_json::to_value(plugin.capabilities_for(init).defines).unwrap();
    let declared = |key: &str| defines.get(key).cloned().unwrap_or_else(|| json!([]));
    serde_json::from_value(json!({
        "directives": declared("directives"),
        "roles": declared("roles"),
    }))
    .unwrap()
}

#[test]
fn declares_the_ts_vocabulary() {
    assert_eq!(TypeScript.vocabulary().problems(), Vec::<String>::new());
    let plugin = plugin();
    let setup = lsdocs_plugin_sdk::testing::setup(&plugin, InitializeParams::default());
    let syntax = declared_syntax(&plugin, &setup);
    let constructs = [
        "module",
        "namespace",
        "class",
        "interface",
        "function",
        "method",
        "property",
        "variable",
        "type-alias",
        "enum",
    ];
    let mut expected: Vec<String> = constructs
        .iter()
        .flat_map(|c| [(*c).to_owned(), format!("auto-{c}")])
        .chain(
            [
                "auto-group",
                "current-module",
                "currentmodule",
                "data",
                "attribute",
            ]
            .map(str::to_owned),
        )
        .flat_map(|d| [format!("ts:{d}"), format!("js:{d}")])
        .collect();
    expected.sort();
    let mut directives: Vec<String> = syntax.directives.iter().map(|d| d.name.clone()).collect();
    directives.sort();
    assert_eq!(directives, expected);
    let roles = [
        "func",
        "meth",
        "class",
        "interface",
        "type",
        "enum",
        "attr",
        "data",
        "mod",
        "obj",
    ];
    let mut expected: Vec<String> = roles
        .iter()
        .flat_map(|r| [format!("ts:{r}"), format!("js:{r}")])
        .collect();
    expected.sort();
    let mut declared: Vec<String> = syntax.roles.iter().map(|r| r.name.clone()).collect();
    declared.sort();
    assert_eq!(declared, expected);
    // The plugin and its collections are named after the `ts` domain.
    let hooks = serde_json::to_string(&plugin.capabilities_for(&setup).hooks).unwrap();
    assert!(hooks.contains("\"apidoc-ts-index\""), "{hooks}");
}

/// Runs the plugin over the Markdown `pages`.
async fn build(pages: &[(&str, &str)]) -> lsdocs_plugin_sdk::testing::TestRun {
    build_in(None, json!({"paths": []}), pages).await
}

/// Runs the plugin with `settings` in the project `root` over the MyST
/// `pages`.
async fn build_in(
    root: Option<&std::path::Path>,
    settings: serde_json::Value,
    pages: &[(&str, &str)],
) -> lsdocs_plugin_sdk::testing::TestRun {
    let plugin = plugin();
    let init = lsdocs_plugin_sdk::Setup::with_settings(
        InitializeParams {
            project: ProjectInfo {
                root: root.map(|r| r.to_string_lossy().into_owned()),
                ..ProjectInfo::default()
            },
            ..InitializeParams::default()
        },
        settings,
    );
    let syntax = declared_syntax(&plugin, &init);
    let documents = pages
        .iter()
        .map(|(source, text)| {
            let (doc, diagnostics) =
                lsdocs_parser_markdown::myst::parse_with_syntax(source, text, &syntax);
            assert!(diagnostics.is_empty(), "{source}: {diagnostics:?}");
            doc
        })
        .collect();
    let ctx = context_with_parsers(
        &plugin,
        &init,
        vec![
            lsdocs_parser_markdown::myst::plugin(),
            lsdocs_parser_rst::plugin(),
        ],
    );
    run(&plugin, &ctx, documents).await.unwrap()
}

#[tokio::test]
async fn js_prefix_describes_ts_items() {
    let out = build(&[(
        "a.md",
        "```{js:function} f()\n```\n\n```{js:currentmodule} m\n```\n\n```{js:data} x\n```\n",
    )])
    .await;
    let (doc, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let targets: Vec<(String, String)> = doc
        .descendants()
        .filter_map(|n| match n {
            Node::ObjectTarget(t) => Some((t.id.clone(), t.kind.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        targets,
        [
            ("ts.f".to_owned(), "function".to_owned()),
            ("ts.m.x".to_owned(), "data".to_owned())
        ]
    );
}

#[tokio::test]
async fn link_roles_for_js_search_ts_then_js() {
    let out = build(&[]).await;
    let entries: Vec<serde_json::Value> = out
        .entries("link-roles")
        .into_iter()
        .map(|e| e.value)
        .collect();
    for (domain, domains) in [("ts", json!(["ts"])), ("js", json!(["ts", "js"]))] {
        let entry = json!({
            "domain": domain,
            "role": "func",
            "kinds": ["function", "class"],
            "domains": domains
        });
        assert!(entries.contains(&entry), "no {entry} in {entries:#?}");
    }
    assert_eq!(entries.len(), 20);
}

#[test]
fn docs_map_points_at_the_source() {
    let source = "/**\n * The module.\n * @packageDocumentation\n */\n\n/**\n * Adds.\n *\n *   Indented.\n */\nexport function add(): void {}\n\n/** One line. */\nexport const ONE = 1;\n\n/** See {@link add}. */\nexport const TWO = 2;\n";
    let dir = site("lines", &[("m.ts", source)]);
    let found = extract(&[Entry::Path("m.ts".into())], &dir);
    let _ = std::fs::remove_dir_all(&dir);
    let spans = |path: &str| {
        let item = find(&found.items, path);
        let docs = item.docs.as_deref().unwrap();
        for span in &item.docs_map {
            let text = &docs[span.text[0] as usize..span.text[1] as usize];
            let from = &source[span.source[0] as usize..span.source[1] as usize];
            // A placeholder stands for the whole construct.
            if text.starts_with('\u{E000}') {
                assert!(from.starts_with("{@link"), "{path}: {from:?}");
            } else {
                assert_eq!(text, from, "{path}");
            }
        }
        item.docs_map.len()
    };
    assert_eq!(spans("m"), 1);
    assert_eq!(spans("m.add"), 2);
    assert_eq!(spans("m.ONE"), 1);
    // `See `, the link, `.`.
    assert_eq!(spans("m.TWO"), 3);
}

#[tokio::test]
async fn group_tag_is_read_and_removed() {
    let source = "/**\n * Scales it.\n * @group Unit helpers\n * @param x - The x.\n */\nexport function scale(x: number): number { return x }\n\n/** Another. */\nexport function other(): void {}\n";
    let root = site("group-tag", &[("src/m.ts", source)]);
    let out = build_in(
        Some(&root),
        json!({"paths": ["src/m.ts"], "groups": {"rest": ["m.oth*"]}}),
        &[(
            "a.md",
            "```{ts:auto-group} Unit helpers\n```\n\nBy pattern:\n\n```{ts:auto-group} rest\n```\n",
        )],
    )
    .await;
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        out.project_diagnostics.is_empty(),
        "{:?}",
        out.project_diagnostics
    );
    let (doc, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let text = plain_text(&doc.children);
    assert!(
        text.contains("Scales it.") && text.contains("The x."),
        "{text}"
    );
    assert!(!text.contains("group") && !text.contains("Unit"), "{text}");
    let (tagged, by_pattern) = text.split_once("By pattern:").unwrap();
    assert!(!tagged.contains("Another."), "{text}");
    assert!(by_pattern.contains("Another."), "{text}");
    assert!(!by_pattern.contains("Scales it."), "{text}");
}

/// Doc comments are JSDoc's by default, from the source to the page.
#[tokio::test]
async fn jsdoc_comments_reach_a_page() {
    assert_eq!(TypeScript.doc_style(), lsdocs_apidoc::DocStyle::Jsdoc);
    let source = "/**
 * Uses {@code a<b>}.
 *
 * @param {string} [name=me] - Who.
 *
 * More of who.
 * @throws {@link Oops} Never.
 * @defaultValue 3
 * @beta
 * @example
 * f('x');
 */
export function f(name?: string): void {}
export class Oops {}
";
    let dir = site("jsdoc", &[("m.ts", source)]);
    let page = "```{ts:auto-function} m.f\n```\n\n```{ts:auto-class} m.Oops\n```\n";
    let out = build_in(Some(&dir), json!({"paths": ["m.ts"]}), &[("a.md", page)]).await;
    let _ = std::fs::remove_dir_all(&dir);
    let (doc, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let has = |found: &dyn Fn(&Node) -> bool| doc.descendants().any(found);
    assert!(has(
        &|n| matches!(n, Node::InlineCode(c) if c.value == "a<b>")
    ));
    assert!(has(
        &|n| matches!(n, Node::CodeBlock(c) if c.value == "f('x');" && c.language.as_deref() == Some("typescript"))
    ));
    assert!(has(
        &|n| matches!(n, Node::Link(l) if l.url == "#ts.m.Oops")
    ));
    let text = plain_text(&doc.children);
    for expected in [
        "name (string, optional, default: me)",
        "Who.",
        "More of who.",
        "Default: 3",
    ] {
        assert!(text.contains(expected), "no {expected:?} in {text}");
    }
    assert!(
        !text.contains("beta") && !text.contains('\u{E000}'),
        "{text}"
    );
}

#[test]
fn indentation_is_kept_without_stars() {
    for (comment, expected) in [
        // The first line's text is not the others' margin.
        (
            "/** Sums:\n    - one\n      - two\n\n    ```\n    if (a) {\n        b();\n    }\n    ``` */",
            "Sums:\n- one\n  - two\n\n```\nif (a) {\n    b();\n}\n```",
        ),
        // Its stars are the text's.
        (
            "/**\n  Sums:\n  * one\n    * two\n  **Bold**\n*/",
            "Sums:\n* one\n  * two\n**Bold**",
        ),
        ("/**\n  **Bold**\n  * one\n*/", "**Bold**\n* one"),
        // With stars, a line that lacks one is placed by its column.
        (
            "/**\n * Sums:\n   ```\n     x\n   ```\n */",
            "Sums:\n```\n  x\n```",
        ),
        ("/** One.\n * Two.\n *   - a\n */", "One.\nTwo.\n  - a"),
        ("/**\r\n  One.\r\n    two\r\n*/", "One.\n  two"),
        // More stars may close it.
        ("/**\n    One.\n\n    Two.\n**/", "One.\n\nTwo."),
        ("/**\n * One.\n **/", "One."),
        ("/** One. **/", "One."),
        ("/** One **two***/", "One **two**"),
    ] {
        let source = format!("{comment}\nexport const X = 1;\n");
        let dir = site("indent", &[("m.ts", &source)]);
        let found = extract(&[Entry::Path("m.ts".into())], &dir);
        let _ = std::fs::remove_dir_all(&dir);
        let item = find(&found.items, "m.X");
        let docs = item.docs.as_deref().unwrap();
        assert_eq!(docs, expected);
        for span in &item.docs_map {
            assert_eq!(
                &docs[span.text[0] as usize..span.text[1] as usize],
                &source[span.source[0] as usize..span.source[1] as usize]
            );
        }
    }
}

#[test]
fn only_the_whole_tag_makes_private() {
    for (docs, visibility) in [
        ("A.\n@privateRemarks Slow.", Visibility::Public),
        ("A.\n@internals", Visibility::Public),
        ("A.\n@private", Visibility::Private),
        ("A. @internal", Visibility::Private),
        ("A.\n@private {number}", Visibility::Private),
        ("A.\n@privateRemarks Slow.\n@private", Visibility::Private),
        // One in code is mentioned, as is one in a word or a tag's braces.
        ("Reads `@internal` tags.", Visibility::Public),
        ("Reads ``a ` @internal`` tags.", Visibility::Public),
        ("A.\n```ts\n// @internal\n```", Visibility::Public),
        ("A.\n- ~~~\n  @internal\n  ~~~", Visibility::Public),
        ("Mail me@private.org, {@internal x}.", Visibility::Public),
        ("Re-exports from @internal/utils.", Visibility::Public),
        ("A `b` @internal", Visibility::Private),
        ("\u{5185}\u{90e8}@internal", Visibility::Private),
        ("A ` b @internal", Visibility::Private),
        ("A.\n```\n@x\n```\n@internal", Visibility::Private),
    ] {
        let source = format!("/** {docs} */\nexport const X = 1;\n");
        let dir = site("private", &[("m.ts", &source)]);
        let found = extract(&[Entry::Path("m.ts".into())], &dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(find(&found.items, "m.X").visibility, visibility, "{docs}");
    }
}

/// `{@inheritDoc}` shows the documentation of another item, or of the
/// member an item overrides.
#[tokio::test]
async fn inherited_docs_reach_a_page() {
    let source = "export class Base {
  /**
   * Runs it.
   * @param n - How often.
   */
  run(n: number): void {}
}
export class Sub extends Base {
  /** {@inheritDoc} */
  run(n: number): void {}
  /** {@inheritDoc Base.run} */
  go(n: number): void {}
  /** {@inheritDoc Nope} */
  no(): void {}
}
";
    let dir = site("inherit", &[("m.ts", source)]);
    let page = |name| format!("```{{ts:auto-method}} m.Sub.{name}\n```\n");
    let (run, go, no) = (page("run"), page("go"), page("no"));
    let pages = [("run.md", &*run), ("go.md", &*go), ("no.md", &*no)];
    let out = build_in(Some(&dir), json!({"paths": ["m.ts"]}), &pages).await;
    let _ = std::fs::remove_dir_all(&dir);
    for (doc, diagnostics) in &out.documents[..2] {
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let text = plain_text(&doc.children);
        assert!(text.contains("Runs it."), "{text}");
        assert!(text.contains("How often."), "{text}");
        assert!(!text.contains("inheritDoc"), "{text}");
    }
    let said = format!("{:?}", out.project_diagnostics);
    assert!(said.contains("Nope"), "{said}");
}

/// What a new module would change.
#[test]
fn looks_for_new_files() {
    let dir = site(
        "looks",
        &[
            ("src/index.ts", ""),
            ("src/io/deep/read.ts", ""),
            ("src/node_modules/x/index.ts", ""),
        ],
    );
    let entries: Vec<Entry> = serde_json::from_value(json!(["src", "later"])).unwrap();
    let mut found = extract(&entries, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    found.looked_for.sort();
    assert_eq!(found.looked_for, ["later", "src", "src/io", "src/io/deep"]);
}

/// What would be read in place of a file that is only read for others is
/// seen in the list of its directory.
#[test]
fn looks_for_better_sources() {
    let dir = site(
        "better",
        &[
            (
                "src/index.ts",
                "export * from \"../lib/x\";\nexport * from \"../lib/y\";\nexport * from \"./z\";\n",
            ),
            ("lib/x.js", "export class A {}"),
            ("lib/y/index.ts", "export class B {}"),
            ("src/z.js", "export class C {}"),
        ],
    );
    let entries: Vec<Entry> = serde_json::from_value(json!(["src"])).unwrap();
    let found = extract(&entries, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    let all = [found.files, found.looked_for].concat();
    let mut all = all;
    all.sort();
    assert_eq!(
        all,
        [
            "lib",
            "lib/x.js",
            "lib/y/index.ts",
            "src",
            "src/index.ts",
            "src/z.js"
        ]
    );
}

/// A network share keeps its two slashes.
#[cfg(windows)]
#[test]
fn file_on_a_share() {
    let file = std::path::Path::new(r"\\server\share\src\a.ts");
    let found = super::aliases::Specifiers::default().candidates(file, "./b");
    assert_eq!(found[0].to_str(), Some("//server/share/src/b.ts"));
}

/// A file is one module, however an import writes its path.
#[test]
fn file_by_another_spelling() {
    let dir = site(
        "spelling",
        &[
            (
                "src/index.ts",
                "export { C } from \"./Case\";\nexport { P } from \"../lib/In\";\nexport { Q } from \"../lib/in\";\n",
            ),
            ("src/case.ts", "/** One. */\nexport class C {}"),
            ("lib/in.ts", "export class P {}\nexport class Q {}"),
        ],
    );
    if !dir.join("src/Case.ts").is_file() {
        let _ = std::fs::remove_dir_all(&dir);
        return; // Two files, where case counts.
    }
    let entries: Vec<Entry> = serde_json::from_value(json!(["src"])).unwrap();
    let found = extract(&entries, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    let index = found.items.iter().find(|i| i.path == ["index"]).unwrap();
    let c = index.members.iter().find(|m| m.name() == "C").unwrap();
    assert!(c.reexport_of.is_some(), "{c:?}");
    let read = found
        .files
        .iter()
        .filter(|f| f.to_lowercase() == "lib/in.ts");
    assert_eq!(read.count(), 1, "{:?}", found.files);
}

#[tokio::test]
async fn generates_pages() {
    let dir = site(
        "pages",
        &[
            (
                "src/shapes.ts",
                "/** A circle, see {@link area}. */\nexport class Circle {}\n/** Its area. */\nexport function area(): void {}\n",
            ),
            (
                "src/io/read.ts",
                "/** Reads. */\nexport function read(): void {}\n",
            ),
        ],
    );
    let settings = json!({"paths": ["src"], "pages": {"root": "api", "split": "class"}});
    let out = build_in(Some(&dir), settings, &[]).await;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.project_diagnostics.is_empty(),
        "{:?}",
        out.project_diagnostics
    );
    let mut sources: Vec<&str> = Vec::new();
    for (doc, diagnostics) in &out.documents {
        assert!(diagnostics.is_empty(), "{}: {diagnostics:?}", doc.source);
        sources.push(&doc.source);
    }
    assert_eq!(
        sources,
        [
            "api/index.md",
            "api/io/read/index.md",
            "api/shapes/index.md",
            "api/shapes/Circle.md",
        ]
    );
    let links: Vec<&str> = out.documents[3]
        .0
        .descendants()
        .filter_map(|n| match n {
            Node::Link(l) => Some(l.url.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(links, ["index.md#ts.shapes.area"]);
}

/// The comment of an overload that is not shown is none.
#[test]
fn an_implementation_beside_a_hidden_comment() {
    let items = module(
        "implementation-hidden",
        "export function f(a: number): void;\n/** Hidden. @internal */\nexport function f(a: null): void;\n/** Shown. */\nexport function f(a: any): void {}\n",
    );
    let f = find(&items, "m.f");
    assert_eq!((f.docs.as_deref(), f.overloads.len()), (Some("Shown."), 2));
}

/// A function defined twice is no overload: the later one counts.
#[test]
fn functions_defined_twice() {
    let text = |first: &str, second: &str| {
        format!(
            "{first}function f(a) {{}}\n{second}function f(a, b) {{}}\nclass K {{ {first}f(a) {{}} {second}f(a, b) {{}} }}\n"
        )
    };
    for (first, second, signature, docs) in [
        ("", "/** Second. */ ", "f(a, b)", "Second."),
        ("/** First. */ ", "/** Second. */ ", "f(a, b)", "Second."),
        ("/** First. */ ", "", "f(a)", "First."),
    ] {
        let items = module("defined-twice", &text(first, second));
        for path in ["m.f", "m.K.f"] {
            let f = find(&items, path);
            assert!(sig(f).ends_with(signature), "{}", sig(f));
            assert_eq!(f.docs.as_deref(), Some(docs));
            assert!(f.overloads.is_empty());
        }
    }
}

/// An interface's getter and setter are one property, as a class's are.
#[test]
fn accessors_of_an_interface() {
    let items = module(
        "interface-accessors",
        "export interface I { /** X. */ get x(): number; set x(v: number) }\n",
    );
    let x = find(&items, "m.I.x");
    assert_eq!(find(&items, "m.I").members.len(), 1);
    assert_eq!(
        (&x.kind, x.docs.as_deref()),
        (&ItemKind::Property, Some("X."))
    );
    assert_eq!(sig(x), "get x(): number");
    assert_eq!(x.ty.as_deref(), Some("number"));
}

/// The getter is what a property with both is, with either's comment.
#[test]
fn accessors_in_any_order() {
    for (name, open) in [
        ("class", "export class K {"),
        ("interface", "export interface K {"),
    ] {
        let end = if name == "class" { " {}" } else { ";" };
        let text = format!(
            "{open} get x(): number{end} /** S. */ set x(v: number){end} set y(v: string){end} /** Y. */ get y(): string{end} }}\n"
        );
        let items = module(&format!("accessors-{name}"), &text);
        assert_eq!(find(&items, "m.K").members.len(), 2);
        for (path, signature, docs) in [
            ("m.K.x", "get x(): number", "S."),
            ("m.K.y", "get y(): string", "Y."),
        ] {
            let item = find(&items, path);
            assert_eq!(sig(item), signature);
            assert_eq!(item.docs.as_deref(), Some(docs));
            assert!(item.ty.is_some());
        }
    }
}
