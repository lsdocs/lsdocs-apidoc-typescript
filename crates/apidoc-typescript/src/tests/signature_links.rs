//! The links of the types that signatures name.

#![allow(clippy::unwrap_used, clippy::panic)]

use lsdocs_apidoc::{Item, Signature};
use lsdocs_apidoc_plugin::Run;
use lsdocs_plugin_sdk::doctree::{Node, plain_text};

use super::super::extract::{Entry, extract};
use serde_json::json;

use super::site;

/// The items of the modules of `files`, all of `src`.
fn items(label: &str, files: &[(&str, &str)]) -> Vec<Item> {
    let root = site(label, files);
    let found = extract(&[Entry::Path("src".into())], &root, &Run::detached()).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    found.items
}

fn shown(signature: &Signature) -> Vec<String> {
    let text = signature.text.as_deref().unwrap();
    let link = |l: &lsdocs_apidoc::SignatureLink| {
        let name = &text[l.at[0] as usize..l.at[1] as usize];
        format!("{name}: {} {}", l.role, l.target.join("."))
    };
    signature.links.iter().map(link).collect()
}

fn find<'i>(items: &'i [Item], path: &str) -> &'i Item {
    items
        .iter()
        .flat_map(Item::walk)
        .find(|i| i.path.join(".") == path)
        .unwrap_or_else(|| panic!("no {path}"))
}

/// The links in the signature of the item at `path`: names and targets.
fn links(items: &[Item], path: &str) -> Vec<String> {
    shown(find(items, path).signature.as_ref().unwrap())
}

const SHAPES: &str = r#"
export interface Point { x: number }
export interface Base<T> { of: T }
export interface Other { y: number }
export type Pair<A, B = Point> = [A, B, Pair<A, B>];
export class Circle<T extends Point> extends Shape<T> implements Base<T>, Other {
  center: Point = { x: 1 } as Point;
  constructor(at: Point) { super() }
  get where(): Point { return this.center }
  move<Point>(by: Point): Circle<T> { return this }
  static make(p?: Point, ...rest: Other[]): Promise<Circle<Point>> { return null! }
}
declare class Shape<T> { t: T }
export function area(this: Point, s: Circle<Point>, p: typeof s, q: typeof origin): asserts s is Circle<Point> {}
export const origin: Point = { x: 0 } as Point;
export const scale = async (p: Point, by = 2 as Other): Promise<Point> => p;
export type Keys<K> = { [P in keyof K]: P extends Point ? Base<infer> : never };
export type Unpacked<T> = T extends Base<infer Point> ? Point : Other;
export type Fn = <Other>(a: Other, b: Point) => void;
export interface Calls extends Base<Point>, Other {
  (p: Point): Other;
  new (p: Point): Calls;
  readonly [key: string]: Point | Other;
  prop?: Point;
  set s(v: Point);
}
"#;

#[test]
fn types_in_signatures_are_links() {
    let source = SHAPES.replace("Base<infer>", "Base<P>");
    let items = items("sl-types", &[("src/shapes.ts", &source)]);
    let links = |path: &str| links(&items, &format!("shapes.{path}"));
    let point = "Point: type shapes.Point";
    let other = "Other: type shapes.Other";
    let base = "Base: type shapes.Base";
    let circle = "Circle: type shapes.Circle";
    assert_eq!(links("Pair"), [point, "Pair: type shapes.Pair"]);
    assert_eq!(
        links("Circle"),
        [point, "Shape: type shapes.Shape", base, other]
    );
    assert_eq!(links("Circle.center"), [point]);
    assert_eq!(links("Circle.constructor"), [point]);
    assert_eq!(links("Circle.where"), [point]);
    // Its own type parameter hides the interface.
    assert_eq!(links("Circle.move"), [circle]);
    let promise = "Promise: type Promise";
    assert_eq!(links("Circle.make"), [point, other, promise, circle, point]);
    assert_eq!(
        links("area"),
        [circle, point, "origin: obj shapes.origin", circle, point]
    );
    assert_eq!(links("origin"), [point]);
    assert_eq!(links("scale"), [point, promise, point]);
    assert_eq!(links("Keys"), [point, base]);
    assert_eq!(links("Unpacked"), [base, other]);
    assert_eq!(links("Fn"), [point]);
    assert_eq!(links("Calls"), [base, point, other]);
    assert_eq!(links("Calls.(call)"), [point, other]);
    assert_eq!(links("Calls.new"), [point, "Calls: type shapes.Calls"]);
    assert_eq!(links("Calls.[index]"), [point, other]);
    assert_eq!(links("Calls.prop"), [point]);
    assert_eq!(links("Calls.s"), [point]);
    // Nothing else tells of them.
    let all = serde_json::to_string(&items).unwrap();
    assert!(!all.contains(['\u{fdd0}', '\u{fdd1}', '\u{fdd2}']));
    assert_eq!(find(&items, "shapes.Calls").bases, ["Base<Point>", "Other"]);
}

#[test]
fn names_are_looked_up_where_they_are_written() {
    let items = items(
        "sl-scopes",
        &[
            (
                "src/a.ts",
                r#"
import type { Id as Key, Hidden } from "./b";
import Main, * as b from "./b";
import { z } from "zod";
import { Lost } from "./missing";
export interface X { a: 1 }
export namespace N {
  export interface X { b: 1 }
  export type T = X;
  export namespace Inner { export type U = X | T | Key }
  export namespace P.Q { export type V = Q.V | P.Q.V }
}
export namespace N { export type Again = T }
export type Uses = [X, N.X, Key, Main, b.Id, z.ZodType, Lost, Hidden];
interface Local { c: 1 }
export { Local as Shown };
export type OfLocal = Local;
"#,
            ),
            (
                "src/b.ts",
                "export type Id = string;\ntype Hidden = 1;\nexport default class Named { own(): Named }\n",
            ),
        ],
    );
    let links = |path: &str| links(&items, path);
    assert_eq!(links("a.N.T"), ["X: type a.N.X"]);
    assert_eq!(
        links("a.N.Inner.U"),
        ["X: type a.N.X", "T: type a.N.T", "Key: type b.Id"]
    );
    assert_eq!(
        links("a.N.P.Q.V"),
        ["Q.V: obj a.N.P.Q.V", "P.Q.V: obj a.N.P.Q.V"]
    );
    assert_eq!(links("a.N.Again"), ["T: type a.N.T"]);
    assert_eq!(
        links("a.Uses"),
        [
            "X: type a.X",
            "N.X: obj a.N.X",
            "Key: type b.Id",
            "Main: type b.default",
            "b.Id: obj b.Id",
            "z.ZodType: obj zod.z.ZodType",
            "Hidden: type b.Hidden",
        ]
    );
    assert_eq!(links("a.OfLocal"), ["Local: type a.Shown"]);
    assert_eq!(links("b.default.own"), ["Named: type b.default"]);
}

/// The names of what is put together from several declarations, renamed, or
/// shown over lines are where they are written.
#[test]
fn links_stay_at_their_names() {
    let long = "a".repeat(90);
    let items = items(
        "sl-merged",
        &[(
            "src/m.ts",
            &format!(
                r#"
export interface A {{}}
export interface B {{}}
export class C extends A {{}}
export interface C extends B, A {{}}
export interface D extends A {{}}
export interface D extends B, A {{}}
export function over(a: A): A;
export function over(b: B): void;
export function over(x: any) {{}}
function plain(plain: A): B;
export {{ plain as renamed }};
export type Long = {{
  {long}: A;
  // of é
  other: B;
}};
"#
            ),
        )],
    );
    let (a, b) = ("A: type m.A", "B: type m.B");
    let links = |path: &str| links(&items, path);
    assert_eq!(links("m.C"), [a, b]);
    assert_eq!(links("m.D"), [a, b]);
    let over = items[0]
        .members
        .iter()
        .find(|i| i.name() == "over")
        .unwrap();
    let texts: Vec<Vec<String>> = over
        .declarations()
        .filter_map(|o| o.signature.as_ref())
        .map(shown)
        .collect();
    assert_eq!(texts, [vec![a, a], vec![b]]);
    assert_eq!(links("m.renamed"), [a, b]);
    let renamed = find(&items, "m.renamed").signature.as_ref().unwrap();
    assert_eq!(
        renamed.text.as_deref(),
        Some("function renamed(plain: A): B")
    );
    let long = find(&items, "m.Long").signature.as_ref().unwrap();
    assert!(long.text.as_ref().unwrap().contains('\n'));
    assert_eq!(shown(long), [a, b]);
}

/// `export ... from` gives a module no name of its own.
#[test]
fn reexports_are_no_local_names() {
    let items = items(
        "sl-from",
        &[
            (
                "src/a.ts",
                "export { Event } from \"./b\";\nexport * from \"./b\";\nexport function on(e: Event, d: Date): void {}\n",
            ),
            ("src/b.ts", "export class Event {}\nexport class Date {}\n"),
        ],
    );
    assert_eq!(
        links(&items, "a.on"),
        ["Event: type Event", "Date: type Date"]
    );
}

/// What an index re-exports of files that are not documented.
#[test]
fn links_follow_reexports() {
    let root = site(
        "sl-reexports",
        &[
            (
                "lib.ts",
                "export { Shown } from \"./impl/barrel\";\nexport { use } from \"./impl/use\";\n",
            ),
            ("impl/barrel.ts", "export * from \"./shown\";\n"),
            (
                "impl/shown.ts",
                "export interface Shown {}\nexport interface Unseen {}\n",
            ),
            (
                "impl/use.ts",
                "import { Shown, Unseen } from \"./barrel\";\nimport { Gone } from \"./gone\";\ninterface Own {}\nexport function use(a: Shown, b: Unseen, c: Own, d: Gone, e: Date): void {}\n",
            ),
        ],
    );
    let found = extract(&[Entry::Path("lib.ts".into())], &root, &Run::detached()).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        links(&found.items, "lib.use"),
        ["Shown: type lib.Shown", "Date: type Date"]
    );
}

#[tokio::test]
async fn placed_types_are_links() {
    let source = "export enum Kind { Round }\nexport interface Point {}\n/** Moves. */\nexport function move(p: Point, k: Kind.Round): Promise<Kind> {}\n";
    let root = site("sl-placed", &[("shapes.ts", source)]);
    let page = "```{ts:auto-module} shapes\n```\n";
    let paths = json!({"paths": ["shapes.ts"]});
    let out = super::build_in(Some(&root), paths, &[("guide.md", page)]).await;
    let _ = std::fs::remove_dir_all(&root);
    let (doc, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let block = doc
        .descendants()
        .find_map(|n| match n {
            Node::CodeBlock(c) if c.value.contains("move(") => Some(c),
            _ => None,
        })
        .unwrap();
    let children: Vec<String> = block
        .children
        .iter()
        .map(|n| match n {
            Node::Link(l) => format!("{} -> {}", plain_text(&l.children), l.url),
            Node::PendingReference(p) => {
                format!("{} ?> {} {}", plain_text(&p.children), p.target, p.optional)
            }
            other => plain_text(std::slice::from_ref(other)),
        })
        .collect();
    assert_eq!(
        children,
        [
            "function move(p: ",
            "Point -> #ts.shapes.Point",
            ", k: ",
            "Kind.Round -> #ts.shapes.Kind.Round",
            "): ",
            "Promise ?> Promise true",
            "<",
            "Kind -> #ts.shapes.Kind",
            ">"
        ]
    );
}

/// The names of a type that are its own are no links, wherever they are.
#[test]
fn own_names_of_types_are_no_links() {
    let source = r#"
export interface P {}
export const b = 1;
export type Params<T> = T extends (...args: infer P) => any ? P : never;
export type New<T> = T extends new () => infer P ? P : P;
export type Method<T> = T extends { m(a: infer P): void } ? P : never;
export type Mapped<T> = T extends { [K in keyof T]: infer P } ? P : never;
export function f(a: typeof b, b: P): typeof b {}
export function g(a: typeof b, w: typeof window): void {}
"#;
    let items = items("sl-own", &[("src/a.ts", source)]);
    let links = |path: &str| links(&items, path);
    let p = "P: type a.P";
    for name in ["Params", "Method", "Mapped"] {
        assert_eq!(links(&format!("a.{name}")), [""; 0], "{name}");
    }
    // Not inferred in the last branch.
    assert_eq!(links("a.New"), [p]);
    assert_eq!(links("a.f"), [p]);
    assert_eq!(links("a.g"), ["b: obj a.b", "window: obj window"]);
}

/// A name is what the source declares by it, not what is documented by it.
#[test]
fn names_are_those_of_the_source() {
    let items = items(
        "sl-source",
        &[
            (
                "src/a.ts",
                r#"
interface MyDate {}
export { MyDate as Date };
export function f(d: Date, m: MyDate): Promise<void> {}
export interface X {}
export namespace N {
  interface X {}
  interface Z {}
  export { X as Y, Z as W };
  export type T = X | Z;
}
export class Shape { Point: string }
export interface Point {}
export namespace Shape { export type T = Point }
export const Event = 1;
export function on(e: Event): void {}
export namespace Q { export interface R {} }
import QR = Q.R;
import Q2 = Q;
import Loop = Loop2;
import Loop2 = Loop;
export type Aliased = QR | Q2.R | Loop;
"#,
            ),
            (
                "src/Window.ts",
                "export function on(e: Window, t: typeof Window): void {}\n",
            ),
        ],
    );
    let links = |path: &str| links(&items, path);
    assert_eq!(
        links("a.f"),
        [
            "Date: type Date",
            "MyDate: type a.Date",
            "Promise: type Promise"
        ]
    );
    assert_eq!(links("a.N.T"), ["X: type a.N.Y", "Z: type a.N.W"]);
    assert_eq!(links("a.Shape.T"), ["Point: type a.Point"]);
    assert_eq!(links("a.on"), ["Event: type Event"]);
    assert_eq!(links("a.Aliased"), ["QR: type a.Q.R", "Q2.R: obj a.Q.R"]);
    // The role takes no module.
    assert_eq!(links("Window.on"), ["Window: type Window"]);
}

/// What a module only passes on has no name in it.
#[test]
fn names_passed_on_are_not_the_modules() {
    let items = items(
        "sl-passed",
        &[
            (
                "src/a.ts",
                "interface P {}\nexport { P as Q } from './b';\nexport { P };\nexport function f(p: P, q: Q): void {}\n",
            ),
            ("src/b.ts", "export interface P {}\n"),
        ],
    );
    assert_eq!(links(&items, "a.f"), ["P: type a.P", "Q: type Q"]);
}

/// A default function and a type may have one name.
#[test]
fn default_functions_do_not_hide_types() {
    let source = "export interface Button {}\nexport default function Button(p: Button): void {}\nexport function use(b: typeof Button): void {}\n";
    let items = items("sl-default", &[("src/a.ts", source)]);
    assert_eq!(links(&items, "a.default"), ["Button: type a.Button"]);
    assert_eq!(links(&items, "a.use"), ["Button: obj a.default"]);
}

#[test]
fn exported_aliases_and_other_modules_bodies() {
    let source = r#"
export interface X {}
export interface E {}
export namespace N { export interface X {} }
export namespace M { export import X = N.X; export type U = X }
export namespace J { export type T = E }
declare module "x" { namespace J { interface E {} } }
declare global { namespace J { interface E {} } }
export function f(a: typeof c, { c }: E): void {}
export const c = 1;
"#;
    let items = items("sl-bodies", &[("src/a.ts", source)]);
    assert_eq!(links(&items, "a.M.U"), ["X: type a.N.X"]);
    assert_eq!(links(&items, "a.J.T"), ["E: type a.E"]);
    assert_eq!(links(&items, "a.f"), ["E: type a.E"]);
}
