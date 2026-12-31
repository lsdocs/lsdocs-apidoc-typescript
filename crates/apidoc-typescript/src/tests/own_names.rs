//! An item's own name in its signature.

#![allow(clippy::unwrap_used, clippy::panic)]

use lsdocs_apidoc::Item;
use lsdocs_apidoc_plugin::{Language, Run};

use super::super::TypeScript;
use super::super::extract::{Entry, extract};
use super::site;

/// Each item with its signature, the name marked in it as `[name]`.
fn marked(items: &[Item]) -> Vec<String> {
    let all = items.iter().flat_map(Item::walk);
    all.map(|item| {
        let mut text = TypeScript.signature(item);
        for [start, end] in TypeScript.signature_names(item).into_iter().rev() {
            text.insert(end as usize, ']');
            text.insert(start as usize, '[');
        }
        text
    })
    .collect()
}

const SHAPES: &str = r#"
/** A. */
export class Circle extends Base<Circle> {
  /** B. */
  constructor(Circle: Circle) { super(); }
  /** C. */
  static of(of: Circle): Circle;
  /** D. */
  get area(): number { return 0; }
  /** E. */
  $size?: number;
  /** R. */
  readonly readonly: boolean;
  /** S. */
  static static(): void;
}
/** F. */
export interface Options {
  /** G. */
  "a-key": Options;
  /** H. */
  readonly [key: string]: unknown;
  /** I. */
  (call: number): void;
  /** J. */
  new (x: number): Options;
}
/** K. */
export type Pair<A> = [A, Pair<A>];
/** L. */
export enum Color { /** M. */ Red = 1 }
/** N. */
export const limit = 3;
/** O. */
export async function load<T>(load: T): Promise<T>;
/** P. */
export namespace util { /** Q. */ export function up(): void; }
"#;

#[test]
fn the_own_name_is_marked() {
    let root = site("own-names", &[("src/shapes.ts", SHAPES)]);
    let found = extract(&[Entry::Path("src".into())], &root, &Run::detached()).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(
        marked(&found.items),
        [
            "module [shapes]",
            "class [Circle] extends Base<Circle>",
            "[constructor](Circle: Circle)",
            "static [of](of: Circle): Circle",
            "get [area](): number",
            "[$size]?: number",
            "readonly [readonly]: boolean",
            "static [static](): void",
            "interface [Options]",
            "[a-key]: Options",
            "readonly [key: string]: unknown",
            "(call: number): void",
            "[new] (x: number): Options",
            "type [Pair]<A> = [A, Pair<A>]",
            "enum [Color]",
            "[Red] = 1",
            "const [limit] = 3",
            "async function [load]<T>(load: T): Promise<T>",
            "namespace shapes.[util]",
            "function [up](): void",
        ]
    );
}
