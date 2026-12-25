//! What a module imports, and which of it it exports.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lsdocs_apidoc::{Item, ItemKind, Visibility};
use lsdocs_apidoc_plugin::reexports::{Import, Reexports};
use oxc_ast::ast::{
    Declaration, ExportDefaultDeclarationKind, Expression, ImportDeclarationSpecifier, Statement,
    StringLiteral, TSModuleReference,
};
use oxc_span::Span;

use crate::extract::{Cx, binding_name, export_name, namespace_signature, normalise, root_of};
use crate::names::Locals;

/// How a module exports something it declares.
pub(crate) struct Exported {
    /// The name it is documented as: its own if it is exported by it, else
    /// the first, but rather another than `default`.
    pub name: String,
    /// Whether an `export` apart from its declaration names it. Else only
    /// the declaration with `export` is exported, not others of its name.
    pub apart: bool,
}

/// What `body`, a module's, exports of what it declares, by local name.
pub(crate) fn exported_names(body: &[Statement<'_>]) -> BTreeMap<String, Exported> {
    let mut out: BTreeMap<String, Exported> = BTreeMap::new();
    let mut add = |local: String, name: String, apart: bool| match out.get_mut(&local) {
        Some(known) => {
            known.apart |= apart;
            if name == local || (known.name == "default" && known.name != local) {
                known.name = name;
            }
        }
        None => {
            out.insert(local, Exported { name, apart });
        }
    };
    for statement in body {
        match statement {
            Statement::ExportDeclaration(e) => {
                for name in declared_names(&e.declaration) {
                    add(name.clone(), name, false);
                }
            }
            Statement::ExportNamedDeclaration(e) => {
                for spec in &e.specifiers {
                    add(export_name(&spec.local), export_name(&spec.exported), true);
                }
            }
            Statement::ExportDefaultDeclaration(e) => {
                if let ExportDefaultDeclarationKind::Identifier(i) = &e.declaration {
                    add(i.name.to_string(), "default".to_owned(), true);
                }
            }
            // `export = x` is `x` to its importers.
            Statement::TSExportAssignment(e) => {
                if let Expression::Identifier(i) = &e.expression {
                    add(i.name.to_string(), i.name.to_string(), true);
                }
            }
            _ => {}
        }
    }
    out
}

/// The names `body`, a module's, has.
pub(crate) fn locals(body: &[Statement<'_>]) -> Locals {
    let mut out = Locals {
        documented: exported_names(body)
            .into_iter()
            .map(|(local, how)| (local, how.name))
            .collect(),
        ..Locals::default()
    };
    for statement in body {
        match statement {
            Statement::ExportDefaultDeclaration(e) => {
                let id = match &e.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(f) => &f.id,
                    ExportDefaultDeclarationKind::ClassDeclaration(c) => &c.id,
                    _ => continue,
                };
                if let Some(id) = id {
                    out.documented
                        .entry(id.name.to_string())
                        .or_insert_with(|| "default".to_owned());
                }
            }
            Statement::ImportDeclaration(i) => {
                let names = i.specifiers.iter().flatten().map(|s| match s {
                    ImportDeclarationSpecifier::ImportSpecifier(s) => &s.local,
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => &s.local,
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => &s.local,
                });
                out.imported.extend(names.map(|n| n.name.to_string()));
            }
            Statement::TSImportEqualsDeclaration(i) => {
                out.imported.insert(i.id.name.to_string());
            }
            _ => {}
        }
    }
    // What is imported and exported by another name.
    let imported = &out.imported;
    out.documented
        .retain(|local, name| local != name && !imported.contains(local));
    out
}

/// The names `declaration` declares.
fn declared_names(declaration: &Declaration<'_>) -> Vec<String> {
    let name = match declaration {
        Declaration::VariableDeclaration(v) => {
            return v
                .declarations
                .iter()
                .filter_map(|d| binding_name(&d.id).map(str::to_owned))
                .collect();
        }
        Declaration::FunctionDeclaration(f) => f.id.as_ref().map(|id| &id.name),
        Declaration::ClassDeclaration(c) => c.id.as_ref().map(|id| &id.name),
        Declaration::TSInterfaceDeclaration(i) => Some(&i.id.name),
        Declaration::TSTypeAliasDeclaration(t) => Some(&t.id.name),
        Declaration::TSEnumDeclaration(e) => Some(&e.id.name),
        Declaration::TSNamespaceDeclaration(n) => Some(&n.id.name),
        _ => None,
    };
    name.map(ToString::to_string).into_iter().collect()
}

/// The item `export =` says the module `body` is.
pub(crate) fn whole(body: &[Statement<'_>]) -> Option<String> {
    body.iter().find_map(|statement| match statement {
        Statement::TSExportAssignment(e) => match &e.expression {
            Expression::Identifier(i) => Some(i.name.to_string()),
            _ => None,
        },
        _ => None,
    })
}

/// What `body`, of the module `module`, takes from other modules. `resolve`
/// finds the path of the one a specifier names, and `declares` tells what
/// the module declares itself, by the name it exports it as.
pub(crate) fn read(
    cx: &Cx<'_>,
    body: &[Statement<'_>],
    module: &str,
    resolve: &dyn Fn(&str) -> String,
    declares: &dyn Fn(&str) -> bool,
) -> Vec<Import> {
    let mut out: Vec<Import> = Vec::new();
    let make =
        |name: Option<String>, source: &str, item: Option<String>, exported, span: Span| Import {
            name,
            from: vec![resolve(source)],
            written: source.to_owned(),
            item,
            exported,
            location: cx.location(span),
        };
    for statement in body {
        match statement {
            Statement::ImportDeclaration(i) => {
                for spec in i.specifiers.iter().flatten() {
                    let (local, item) = match spec {
                        ImportDeclarationSpecifier::ImportSpecifier(s) => {
                            (&s.local, Some(export_name(&s.imported)))
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => {
                            (&s.local, Some("default".to_owned()))
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => (&s.local, None),
                    };
                    let name = Some(local.name.to_string());
                    out.push(make(name, specifier(&i.source), item, false, i.span));
                }
            }
            Statement::TSImportEqualsDeclaration(i) => {
                if let TSModuleReference::ExternalModuleReference(m) = &i.module_reference {
                    let name = Some(i.id.name.to_string());
                    out.push(make(name, specifier(&m.expression), None, false, i.span));
                }
            }
            Statement::ExportFromDeclaration(e) => {
                for spec in &e.specifiers {
                    let name = Some(export_name(&spec.exported));
                    let item = Some(export_name(&spec.local));
                    out.push(make(name, specifier(&e.source), item, true, e.span));
                }
            }
            Statement::ExportAllDeclaration(e) => {
                let name = e.exported.as_ref().map(export_name);
                out.push(make(name, specifier(&e.source), None, true, e.span));
            }
            _ => {}
        }
    }
    // `import { x } from "./x"; export { x as y };`, and what is declared
    // here and exported again by another name.
    let first = exported_names(body);
    let mut again: Vec<Import> = Vec::new();
    let export = |local: String, name: String, span: Span| {
        let (import, item) = match out.iter().find(|i| i.name.as_ref() == Some(&local)) {
            Some(import) => (import.clone(), import.item.clone()),
            None => {
                let own = &first.get(&local)?.name;
                if *own == name || !declares(own) {
                    return None;
                }
                (default_of(module, own), Some(own.clone()))
            }
        };
        Some(Import {
            name: Some(name),
            item,
            exported: true,
            location: cx.location(span),
            ..import
        })
    };
    for statement in body {
        match statement {
            Statement::ExportNamedDeclaration(e) => {
                again.extend(e.specifiers.iter().filter_map(|spec| {
                    let (local, name) = (export_name(&spec.local), export_name(&spec.exported));
                    export(local, name, e.span)
                }));
            }
            Statement::ExportDefaultDeclaration(e) => match &e.declaration {
                ExportDefaultDeclarationKind::Identifier(i) => {
                    again.extend(export(i.name.to_string(), "default".to_owned(), e.span));
                }
                // Documented by its own name.
                ExportDefaultDeclarationKind::TSInterfaceDeclaration(i) => {
                    again.push(default_of(module, i.id.name.as_str()));
                }
                _ => {}
            },
            Statement::TSExportAssignment(e) => {
                if let Expression::Identifier(i) = &e.expression {
                    again.extend(export(i.name.to_string(), i.name.to_string(), e.span));
                    again.push(default_of(module, i.name.as_str()));
                }
            }
            _ => {}
        }
    }
    // What a name is exported as hides what is only used by it.
    out.retain(|i| i.exported || !again.iter().any(|a| a.name == i.name));
    out.extend(again);
    out
}

/// The specifier `source` is.
fn specifier<'a>(source: &'a StringLiteral<'_>) -> &'a str {
    source.value.as_str().unwrap_or_default()
}

/// `name` of `module` as its default export, which others may import.
fn default_of(module: &str, name: &str) -> Import {
    Import {
        name: Some("default".to_owned()),
        from: vec![module.to_owned()],
        written: String::new(),
        item: Some(name.to_owned()),
        exported: false,
        location: None,
    }
}

/// Whether `specifier` is a path from the file it is written in.
pub(crate) fn is_relative(specifier: &str) -> bool {
    specifier == "."
        || specifier == ".."
        || specifier.starts_with("./")
        || specifier.starts_with("../")
}

/// `path` with `/` separators and without `.` and `..` segments.
pub(crate) fn absolute(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    format!("{}{}", root_of(&path), normalise(&path))
}

/// The source files `path`, as a specifier has it, may be, the first of
/// which there is being the one.
pub(crate) fn sources(path: &Path) -> Vec<PathBuf> {
    let path = absolute(path);
    // `./shapes.js` is `shapes.ts` before it is compiled, and `./shapes.ts`
    // is `shapes.d.ts` where only that is left.
    let sources: &[(&str, &[&str])] = &[
        (".d.ts", &[".d.ts"]),
        (".d.mts", &[".d.mts"]),
        (".d.cts", &[".d.cts"]),
        (".ts", &[".ts", ".d.ts"]),
        (".tsx", &[".tsx", ".d.ts"]),
        (".mts", &[".mts", ".d.mts"]),
        (".cts", &[".cts", ".d.cts"]),
        (".js", &[".ts", ".tsx", ".d.ts", ".js", ".jsx"]),
        (".jsx", &[".tsx", ".d.ts", ".jsx"]),
        (".mjs", &[".mts", ".d.mts", ".mjs"]),
        (".cjs", &[".cts", ".d.cts", ".cjs"]),
    ];
    let compiled = sources
        .iter()
        .find_map(|(ext, sources)| Some((path.strip_suffix(ext)?, *sources)));
    let of_compiled = compiled
        .into_iter()
        .flat_map(|(stem, sources)| sources.iter().map(move |ext| format!("{stem}{ext}")));
    let by_stem = |stem: String| ORDER.iter().map(move |ext| format!("{stem}{ext}"));
    of_compiled
        .chain(by_stem(path.clone()))
        .chain(by_stem(format!("{path}/index")))
        .map(PathBuf::from)
        .collect()
}

/// The extensions a specifier without one stands for, in TypeScript's order.
const ORDER: [&str; 11] = [
    ".ts", ".tsx", ".d.ts", ".mts", ".cts", ".d.mts", ".d.cts", ".js", ".jsx", ".mjs", ".cjs",
];

/// How TypeScript writes and names re-exports.
pub(crate) struct TypeScript;

impl Reexports for TypeScript {
    fn text(&self, name: &str, module: &str, item: Option<&str>) -> String {
        let what = match item {
            Some(item) if item == name => format!("{{ {name} }}"),
            Some(item) => format!("{{ {item} as {name} }}"),
            None => format!("* as {name}"),
        };
        if module.is_empty() {
            format!("export {what}")
        } else {
            format!("export {what} from \"{module}\"")
        }
    }

    fn rename(&self, item: &mut Item, name: &str) {
        crate::extract::rename(item, name);
    }

    fn moved(&self, item: &mut Item) {
        if item.kind.is_module() {
            item.kind = ItemKind::Namespace;
        }
        if item.kind == ItemKind::Namespace {
            item.signature = Some(namespace_signature(item));
        }
        for member in &mut item.members {
            self.moved(member);
        }
    }

    /// Its tags say so, wherever it is exported.
    fn visibility(&self, item: &Item, _name: &str) -> Visibility {
        item.visibility
    }

    fn in_all(&self, name: &str) -> bool {
        name != "default"
    }
}
