//! The names types are made of, and what they stand for.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use lsdocs_apidoc::Item;
use lsdocs_apidoc::marks::{linked, mark, plain};
use oxc_ast::ast::{
    BindingIdentifier, ClassHeritage, Expression, Program, TSMappedType, TSNamespaceDeclaration,
    TSTypeName, TSTypeParameter, TSTypeParameterDeclaration, TSTypeQuery, TSTypeQueryExprName,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::{ScopeFlags, ScopeId};

/// A name in a type.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Name {
    /// Its parts: `shapes.Circle`.
    parts: Vec<String>,
    /// The namespaces it is written in, the outermost first.
    within: Vec<String>,
    /// Whether it is that of a value (`typeof origin`).
    value: bool,
}

/// The names a module has.
#[derive(Debug, Default)]
pub(crate) struct Locals {
    /// What its items are documented as, by their names in it, if that is
    /// another one.
    pub documented: BTreeMap<String, String>,
    /// Those of its imports.
    pub imported: BTreeSet<String>,
}

/// The names in the types of a file that stand for something declared
/// outside of the type.
#[derive(Debug, Default)]
pub(crate) struct Names {
    all: Vec<Name>,
    /// Where they are (start and end) and which each is.
    places: BTreeMap<u32, (u32, usize)>,
}

impl Names {
    /// Those of `program`.
    pub fn read(program: &Program<'_>) -> Self {
        let mut reader = Reader::default();
        reader.visit_program(program);
        reader.names
    }

    /// The text of `span` in `source`, with the names in it marked.
    pub fn marked(&self, source: &str, span: Span) -> String {
        let mut out = String::new();
        let mut at = span.start;
        let text = |from: u32, to: u32| &source[from as usize..to as usize];
        for (&start, &(end, name)) in self.places.range(span.start..span.end) {
            if start < at || end > span.end {
                continue;
            }
            out.push_str(text(at, start));
            out.push_str(&mark(name, text(start, end)));
            at = end;
        }
        out.push_str(text(at, span.end));
        out
    }

    /// Makes the marked names in the signatures of `module` and all it holds
    /// links, and takes the marks off the rest.
    pub fn link(&self, module: &mut Item, locals: &Locals) {
        let mut paths = HashSet::new();
        for item in module.walk() {
            paths.insert(item.path.clone());
        }
        let base = module.path.clone();
        let targets: Vec<(Vec<String>, String)> = self
            .all
            .iter()
            .map(|name| {
                // `Kind.Circle` may be a member of an enum.
                let any = name.value || name.parts.len() > 1;
                let role = if any { "obj" } else { "type" };
                (path_of(name, &base, &paths, locals), role.to_owned())
            })
            .collect();
        settle(module, &targets);
    }
}

/// The path of what `name` stands for: of the innermost namespace around it
/// that has its first part, or as the module has it; else it is a global.
fn path_of(
    name: &Name,
    module: &[String],
    paths: &HashSet<Vec<String>>,
    locals: &Locals,
) -> Vec<String> {
    let of_module = |parts: &[String]| -> Vec<String> {
        let mut path = module.to_vec();
        path.extend_from_slice(parts);
        if let Some(first) = path.get_mut(module.len())
            && let Some(name) = locals.documented.get(first)
        {
            first.clone_from(name);
        }
        path
    };
    for depth in (1..=name.within.len()).rev() {
        let mut path = of_module(&name.within[..depth]);
        path.extend(name.parts.first().cloned());
        if paths.contains(&path) {
            path.extend(name.parts.iter().skip(1).cloned());
            return path;
        }
    }
    let path = of_module(&name.parts);
    let own = paths.contains(&path[..(module.len() + 1).min(path.len())]);
    if own
        || name
            .parts
            .first()
            .is_some_and(|n| locals.imported.contains(n))
    {
        path
    } else {
        name.parts.clone()
    }
}

/// Turns the marks in `item` and all it holds into links, whose targets are
/// those of the names.
fn settle(item: &mut Item, targets: &[(Vec<String>, String)]) {
    let clean = |text: &mut String| *text = plain(text);
    item.ty.iter_mut().for_each(clean);
    item.bases.iter_mut().for_each(clean);
    if let Some(signature) = &mut item.signature {
        signature.generics.iter_mut().for_each(clean);
        signature.returns.iter_mut().for_each(clean);
        for param in &mut signature.params {
            param.ty.iter_mut().for_each(clean);
        }
        if let Some(text) = &mut signature.text {
            let (shown, links) = linked(text, |id| targets.get(id.parse::<usize>().ok()?).cloned());
            *text = shown;
            signature.links = links;
        }
    }
    for one in item.overloads.iter_mut().chain(&mut item.members) {
        settle(one, targets);
    }
}

/// What a scope declares.
#[derive(Debug, Default)]
struct Scope {
    /// Whether a module or a namespace is it: its names are items.
    items: bool,
    types: BTreeSet<String>,
    values: BTreeSet<String>,
}

#[derive(Debug, Default)]
struct Reader {
    names: Names,
    known: BTreeMap<Name, usize>,
    within: Vec<String>,
    scopes: Vec<Scope>,
}

impl Reader {
    /// Notes the name `parts` at `span`, unless it is of a type parameter or
    /// a parameter.
    fn add(&mut self, parts: Vec<String>, span: Span, value: bool) {
        let Some(first) = parts.first() else {
            return;
        };
        let hidden = |s: &Scope| match value {
            true => !s.items && s.values.contains(first),
            false => s.types.contains(first),
        };
        if self.scopes.iter().any(hidden) {
            return;
        }
        let name = Name {
            parts,
            within: self.within.clone(),
            value,
        };
        let all = &mut self.names.all;
        let number = *self.known.entry(name).or_insert_with_key(|name| {
            all.push(name.clone());
            all.len() - 1
        });
        self.names.places.insert(span.start, (span.end, number));
    }

    fn add_type(&mut self, name: &TSTypeName<'_>, value: bool) {
        let mut parts = Vec::new();
        let mut left = name;
        loop {
            match left {
                TSTypeName::IdentifierReference(i) => {
                    parts.push(i.name.to_string());
                    break;
                }
                TSTypeName::QualifiedName(q) => {
                    parts.push(q.right.name.to_string());
                    left = &q.left;
                }
                TSTypeName::ThisExpression(_) => return,
            }
        }
        parts.reverse();
        self.add(parts, name.span(), value);
    }
}

impl<'a> Visit<'a> for Reader {
    fn enter_scope(&mut self, flags: ScopeFlags, _: &std::cell::Cell<Option<ScopeId>>) {
        self.scopes.push(Scope {
            items: flags.intersects(ScopeFlags::Top | ScopeFlags::TsModuleBlock),
            ..Scope::default()
        });
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.values.insert(it.name.to_string());
        }
    }

    fn visit_ts_type_parameter_declaration(&mut self, it: &TSTypeParameterDeclaration<'a>) {
        // Each may name those after it.
        if let Some(scope) = self.scopes.last_mut() {
            let names = it.params.iter().map(|p| p.name.name.to_string());
            scope.types.extend(names);
        }
        walk::walk_ts_type_parameter_declaration(self, it);
    }

    fn visit_ts_type_parameter(&mut self, it: &TSTypeParameter<'a>) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.types.insert(it.name.name.to_string());
        }
        walk::walk_ts_type_parameter(self, it);
    }

    fn visit_ts_mapped_type(&mut self, it: &TSMappedType<'a>) {
        self.scopes.push(Scope::default());
        if let Some(scope) = self.scopes.last_mut() {
            scope.types.insert(it.key.name.to_string());
        }
        walk::walk_ts_mapped_type(self, it);
        self.scopes.pop();
    }

    fn visit_ts_namespace_declaration(&mut self, it: &TSNamespaceDeclaration<'a>) {
        self.within.push(it.id.name.to_string());
        walk::walk_ts_namespace_declaration(self, it);
        self.within.pop();
    }

    fn visit_ts_type_name(&mut self, it: &TSTypeName<'a>) {
        self.add_type(it, false);
    }

    fn visit_ts_type_query(&mut self, it: &TSTypeQuery<'a>) {
        match &it.expr_name {
            TSTypeQueryExprName::TSImportType(_) => {}
            name => self.add_type(name.to_ts_type_name(), true),
        }
        if let Some(arguments) = &it.type_arguments {
            self.visit_ts_type_parameter_instantiation(arguments);
        }
    }

    fn visit_class_heritage(&mut self, it: &ClassHeritage<'a>) {
        let mut parts = Vec::new();
        let mut left = &it.expression;
        loop {
            match left {
                Expression::Identifier(i) => {
                    parts.push(i.name.to_string());
                    parts.reverse();
                    self.add(parts, it.expression.span(), false);
                    break;
                }
                Expression::StaticMemberExpression(m) => {
                    parts.push(m.property.name.to_string());
                    left = &m.object;
                }
                _ => {
                    walk::walk_expression(self, &it.expression);
                    break;
                }
            }
        }
        if let Some(arguments) = &it.type_arguments {
            self.visit_ts_type_parameter_instantiation(arguments);
        }
    }
}
