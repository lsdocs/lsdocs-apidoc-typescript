//! The names types are made of, and what they stand for.

use std::collections::{BTreeMap, BTreeSet};

use lsdocs_apidoc::Item;
use lsdocs_apidoc::marks::{linked, mark, plain};
use oxc_ast::ast::{
    BindingIdentifier, ClassHeritage, Declaration, ExportDefaultDeclarationKind, Expression,
    FormalParameters, ImportDeclarationSpecifier, Program, Statement, TSExternalModuleDeclaration,
    TSGlobalDeclaration, TSImportEqualsDeclaration, TSInferType, TSMappedType, TSModuleReference,
    TSNamespaceDeclaration, TSNamespaceDeclarationBody, TSTypeName, TSTypeParameterDeclaration,
    TSTypeQuery, TSTypeQueryExprName,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::{ScopeFlags, ScopeId};

use crate::imports::{declared_names, exported_names};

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

/// What a module or a namespace declares, by the names it has there.
#[derive(Debug, Default)]
struct Level {
    /// Types, values and what holds names (`N` in `N.X`), and those of its
    /// imports, which may be any.
    types: BTreeSet<String>,
    values: BTreeSet<String>,
    spaces: BTreeSet<String>,
    imported: BTreeSet<String>,
    /// What stands for something else: `import X = N.X`.
    aliases: BTreeMap<String, Vec<String>>,
    /// The names its items are documented by, if they are others.
    documented: BTreeMap<String, String>,
    /// The function documented as `default`: a type may have its name too.
    default_function: Option<String>,
}

impl Level {
    /// Adds what `body` declares.
    fn read(&mut self, body: &[Statement<'_>]) {
        let exported = exported_names(body);
        for (local, how) in &exported {
            if *local != how.name {
                self.documented.insert(local.clone(), how.name.clone());
            }
        }
        for statement in body {
            match statement {
                Statement::ExportDeclaration(e) => self.declare(&e.declaration),
                Statement::ExportDefaultDeclaration(e) => {
                    let (id, is_type) = match &e.declaration {
                        ExportDefaultDeclarationKind::FunctionDeclaration(f) => (&f.id, false),
                        ExportDefaultDeclarationKind::ClassDeclaration(c) => (&c.id, true),
                        // Documented by its own name.
                        ExportDefaultDeclarationKind::TSInterfaceDeclaration(i) => {
                            self.types.insert(i.id.name.to_string());
                            continue;
                        }
                        _ => continue,
                    };
                    let Some(id) = id else {
                        continue;
                    };
                    let name = id.name.to_string();
                    // `export { name }` documents it by its own.
                    let own = exported.get(&name).is_some_and(|e| e.apart);
                    if is_type {
                        if !own {
                            self.documented.insert(name.clone(), "default".to_owned());
                        }
                        self.types.insert(name.clone());
                    } else if !own {
                        self.default_function = Some(name.clone());
                    }
                    self.values.insert(name);
                }
                Statement::ImportDeclaration(i) => {
                    let names = i.specifiers.iter().flatten().map(|s| match s {
                        ImportDeclarationSpecifier::ImportSpecifier(s) => &s.local,
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => &s.local,
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => &s.local,
                    });
                    self.imported.extend(names.map(|n| n.name.to_string()));
                }
                Statement::TSImportEqualsDeclaration(i) => self.import(i),
                other => {
                    if let Some(declaration) = other.as_declaration() {
                        self.declare(declaration);
                    }
                }
            }
        }
    }

    /// Adds the name `import X = ...` declares.
    fn import(&mut self, i: &TSImportEqualsDeclaration<'_>) {
        let name = i.id.name.to_string();
        let parts = match &i.module_reference {
            TSModuleReference::IdentifierReference(i) => Some(vec![i.name.to_string()]),
            TSModuleReference::QualifiedName(q) => {
                parts_of(&q.left).map(|left| [left, vec![q.right.name.to_string()]].concat())
            }
            TSModuleReference::ExternalModuleReference(_) => None,
        };
        if let Some(parts) = parts {
            self.aliases.insert(name, parts);
        } else {
            self.imported.insert(name);
        }
    }

    fn declare(&mut self, declaration: &Declaration<'_>) {
        if let Declaration::TSImportEqualsDeclaration(i) = declaration {
            return self.import(i);
        }
        let (is_type, is_value, is_space) = match declaration {
            Declaration::ClassDeclaration(_) => (true, true, false),
            Declaration::TSEnumDeclaration(_) => (true, true, true),
            Declaration::TSNamespaceDeclaration(_) => (false, true, true),
            Declaration::TSInterfaceDeclaration(_) | Declaration::TSTypeAliasDeclaration(_) => {
                (true, false, false)
            }
            _ => (false, true, false),
        };
        for name in declared_names(declaration) {
            for (is, names) in [
                (is_type, &mut self.types),
                (is_value, &mut self.values),
                (is_space, &mut self.spaces),
            ] {
                if is {
                    names.insert(name.clone());
                }
            }
        }
    }
}

/// The names in the types of a file that stand for something declared
/// outside of the type.
#[derive(Debug, Default)]
pub(crate) struct Names {
    all: Vec<Name>,
    /// Where they are (start and end) and which each is.
    places: BTreeMap<u32, (u32, usize)>,
    /// What the module declares (by an empty path) and its namespaces, by
    /// the names they have in it.
    levels: BTreeMap<Vec<String>, Level>,
}

impl Names {
    /// Those of `program`.
    pub fn read(program: &Program<'_>) -> Self {
        let mut reader = Reader::default();
        reader.names.level(&[]).read(&program.body);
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

    /// What `namespace` declares.
    fn level(&mut self, namespace: &[String]) -> &mut Level {
        self.levels.entry(namespace.to_vec()).or_default()
    }

    /// Makes the marked names in the signatures of `module` and all it holds
    /// links, and takes the marks off the rest.
    pub fn link(&self, module: &mut Item) {
        let targets: Vec<Option<(Vec<String>, String)>> = self
            .all
            .iter()
            .map(|name| {
                // `Kind.Circle` may be a member of an enum.
                let any = name.value || name.parts.len() > 1;
                let role = if any { "obj" } else { "type" };
                let path = self.path_of(name, &module.path, MAX_ALIASES)?;
                Some((path, role.to_owned()))
            })
            .collect();
        settle(module, &targets);
    }

    /// The path of what `name` stands for in the module at `module`: what
    /// the innermost namespace around it, or the module, has by its first
    /// part. Else it is a global.
    fn path_of(&self, name: &Name, module: &[String], aliases: usize) -> Option<Vec<String>> {
        let first = name.parts.first()?;
        for depth in (0..=name.within.len()).rev() {
            let within = &name.within[..depth];
            let Some(level) = self.levels.get(within) else {
                continue;
            };
            if let Some(parts) = level.aliases.get(first) {
                let stands_for = Name {
                    parts: [parts, &name.parts[1..]].concat(),
                    within: within.to_vec(),
                    value: name.value,
                };
                return self.path_of(&stands_for, module, aliases.checked_sub(1)?);
            }
            let own = if name.value {
                &level.values
            } else if name.parts.len() > 1 {
                &level.spaces
            } else {
                &level.types
            };
            let documented = own.contains(first);
            if !documented && !level.imported.contains(first) {
                continue;
            }
            let mut path = module.to_vec();
            path.extend((0..depth).map(|i| self.documented(&within[..i], &within[i], false)));
            let is_type = !name.value && name.parts.len() == 1;
            path.push(match documented {
                true => self.documented(within, first, is_type),
                false => first.clone(),
            });
            path.extend_from_slice(&name.parts[1..]);
            return Some(path);
        }
        // Any role finds the module itself by its name.
        (!name.value || name.parts != module).then(|| name.parts.clone())
    }

    /// The name what `namespace` has as `name`, a type or not, is
    /// documented by.
    fn documented(&self, namespace: &[String], name: &str, is_type: bool) -> String {
        let Some(level) = self.levels.get(namespace) else {
            return name.to_owned();
        };
        match level.documented.get(name) {
            Some(other) => other.clone(),
            None if !is_type && level.default_function.as_deref() == Some(name) => {
                "default".to_owned()
            }
            None => name.to_owned(),
        }
    }
}

/// How many `import X = Y` are followed: they may stand for each other.
const MAX_ALIASES: usize = 16;

/// Turns the marks in `item` and all it holds into links, whose targets are
/// those of the names.
fn settle(item: &mut Item, targets: &[Option<(Vec<String>, String)>]) {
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
            let (shown, links) = linked(text, |id| targets.get(id.parse::<usize>().ok()?)?.clone());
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
    /// Whether it is a conditional type, which has what it infers.
    conditional: bool,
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
        if let Some(parts) = parts_of(name) {
            self.add(parts, name.span(), value);
        }
    }
}

/// The parts of a type's name; `None` for one of `this`.
fn parts_of(name: &TSTypeName<'_>) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    let mut left = name;
    loop {
        match left {
            TSTypeName::IdentifierReference(i) => {
                parts.push(i.name.to_string());
                parts.reverse();
                return Some(parts);
            }
            TSTypeName::QualifiedName(q) => {
                parts.push(q.right.name.to_string());
                left = &q.left;
            }
            TSTypeName::ThisExpression(_) => return None,
        }
    }
}

impl<'a> Visit<'a> for Reader {
    fn enter_scope(&mut self, flags: ScopeFlags, _: &std::cell::Cell<Option<ScopeId>>) {
        self.scopes.push(Scope {
            items: flags.intersects(ScopeFlags::Top | ScopeFlags::TsModuleBlock),
            conditional: flags.contains(ScopeFlags::TsConditional),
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

    fn visit_ts_infer_type(&mut self, it: &TSInferType<'a>) {
        // Of the conditional type around it, not of a function's in that.
        if let Some(scope) = self.scopes.iter_mut().rev().find(|s| s.conditional) {
            scope.types.insert(it.type_parameter.name.name.to_string());
        }
        walk::walk_ts_infer_type(self, it);
    }

    fn visit_formal_parameters(&mut self, it: &FormalParameters<'a>) {
        // Each may name those after it.
        if let Some(scope) = self.scopes.last_mut() {
            for param in &it.items {
                let names = param.pattern.get_binding_identifiers();
                scope
                    .values
                    .extend(names.iter().map(|n| n.name.to_string()));
            }
        }
        walk::walk_formal_parameters(self, it);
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
        let level = self.names.level(&self.within);
        match &it.body {
            TSNamespaceDeclarationBody::TSModuleBlock(block) => level.read(&block.body),
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
                let name = inner.id.name.to_string();
                level.values.insert(name.clone());
                level.spaces.insert(name);
            }
        }
        walk::walk_ts_namespace_declaration(self, it);
        self.within.pop();
    }

    /// What is in it is another module's.
    fn visit_ts_external_module_declaration(&mut self, _: &TSExternalModuleDeclaration<'a>) {}

    /// As above: it is every module's.
    fn visit_ts_global_declaration(&mut self, _: &TSGlobalDeclaration<'a>) {}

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
