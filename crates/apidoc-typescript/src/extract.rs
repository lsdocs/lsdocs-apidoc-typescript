//! TypeScript (and JavaScript) source to API items, statically, with the
//! oxc parser. Types are kept as written; nothing is type-checked.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use lsdocs_apidoc::docstring::{closes, fence, leaves_item, list_content};
use lsdocs_apidoc::{
    DocNode, DocSpan, Item, ItemKind, Location, Param, ParamKind, RecordedNode, Signature,
    Visibility, placeholder,
};
use lsdocs_apidoc_plugin::Run;
use lsdocs_apidoc_plugin::reexports::{self, Module};
use lsdocs_plugin_sdk::protocol::{Diagnostic, Severity};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    BindingPattern, Class, ClassElement, Declaration, ExportDefaultDeclarationKind, Expression,
    FormalParameters, Function, MethodDefinitionKind, ModuleExportName, PropertyKey, Statement,
    TSAccessibility, TSMethodSignatureKind, TSNamespaceDeclarationBody, TSSignature,
    TSTypeAnnotation, TSTypeParameterDeclaration,
};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use crate::aliases::Specifiers;
use crate::imports;
use crate::names::Names;

/// Values longer than this are cut (`...`).
const MAX_VALUE: usize = 80;

/// One entry of the `paths` option: a file or directory, and optionally
/// the module name it has (an npm package name, say). A table may also
/// carry `doc_format` and `doc_style`, which the framework reads.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum Entry {
    /// A path; module names come from it.
    Path(String),
    /// A path, and what it names or overrides.
    Named {
        /// The path.
        path: String,
        /// The module name (for a file) or the prefix of its modules'
        /// names (for a directory). Without one, an entry inside another
        /// documents nothing new: it only sets the syntax of its files.
        #[serde(default)]
        module: Option<String>,
    },
}

impl Entry {
    fn path(&self) -> &str {
        match self {
            Self::Path(path) | Self::Named { path, .. } => path,
        }
    }

    fn module(&self) -> Option<&str> {
        match self {
            Self::Path(_) => None,
            Self::Named { module, .. } => module.as_deref(),
        }
    }
}

/// `path` with `/` separators, without `.` segments or a trailing `/`,
/// and with each `..` folded into the segment before it.
pub(crate) fn normalise(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// Whether the entry path `entry` holds `file`; both normalised.
fn holds(entry: &str, file: &str) -> bool {
    entry.is_empty()
        || file == entry
        || file
            .strip_prefix(entry)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// What extraction found.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub items: Vec<Item>,
    pub files: Vec<String>,
    /// The directories walked, and what is not there yet: a change to one
    /// is a reason to extract again.
    pub looked_for: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Extensions of the files read, longest first.
pub(crate) const EXTENSIONS: &[&str] = &[
    ".d.mts", ".d.cts", ".d.ts", ".mts", ".cts", ".tsx", ".ts", ".mjs", ".cjs", ".jsx", ".js",
];

fn stem(name: &str) -> Option<&str> {
    EXTENSIONS.iter().find_map(|ext| name.strip_suffix(ext))
}

/// A file to read, and the module it is.
struct Job {
    full: std::path::PathBuf,
    module: String,
    shown: String,
}

/// Extracts the modules at `entries` (relative to `root`): a file is a
/// module (named after the file, or its directory for `index`), a
/// directory every module below it (named by their paths in it). A file
/// is named by the longest entry holding it that names modules: an entry
/// without `module` inside another only sets syntax, so it adds nothing.
/// A file no entry holds is only read for what the others export of it.
/// Returns `Err` once `run` is cancelled.
pub(crate) fn extract(entries: &[Entry], root: &Path, run: &Run) -> Result<Found, String> {
    let mut found = Found::default();
    let paths: Vec<String> = entries.iter().map(|e| normalise(e.path())).collect();
    // The entries that name modules: those not held by another, or with
    // a module name of their own.
    let naming: Vec<usize> = (0..entries.len())
        .filter(|&i| {
            entries[i].module().is_some()
                || !(0..entries.len()).any(|j| {
                    j != i && holds(&paths[j], &paths[i]) && (paths[j] != paths[i] || j < i)
                })
        })
        .collect();
    // The entry naming the file at `file` (normalised).
    let owner = |file: &str| -> Option<usize> {
        naming
            .iter()
            .copied()
            .filter(|&i| holds(&paths[i], file))
            .max_by_key(|&i| (paths[i].len(), std::cmp::Reverse(i)))
    };
    let mut jobs = Vec::new();
    for &i in &naming {
        let entry = &entries[i];
        let (path, name) = (entry.path(), entry.module());
        let full = root.join(path);
        if full.is_dir() {
            let mut files = Vec::new();
            let mut dirs = Vec::new();
            walk(&full, "", &mut files, &mut dirs);
            files.sort();
            let below = |rel: String| format!("{}/{rel}", path.trim_end_matches('/'));
            let dirs = dirs.into_iter().map(below);
            found
                .looked_for
                .extend(dirs.map(|d| d.trim_end_matches('/').to_owned()));
            for rel in files {
                let Some(module_stem) = stem(&rel) else {
                    continue;
                };
                let shown = format!("{}/{rel}", path.trim_end_matches('/'));
                if owner(&normalise(&shown)) != Some(i) {
                    continue;
                }
                let module = match (name, module_stem) {
                    (Some(prefix), "index") => prefix.to_owned(),
                    (Some(prefix), s) => format!("{prefix}/{}", s.trim_end_matches("/index")),
                    (None, s) => s.trim_end_matches("/index").to_owned(),
                };
                jobs.push(Job {
                    full: full.join(&rel),
                    module,
                    shown,
                });
            }
        } else if full.is_file() {
            if owner(&paths[i]) != Some(i) {
                continue;
            }
            let file = full
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let module = match name {
                Some(name) => name.to_owned(),
                None => match stem(&file) {
                    Some("index") => full
                        .parent()
                        .and_then(Path::file_name)
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "index".into()),
                    Some(s) => s.to_owned(),
                    None => file.clone(),
                },
            };
            jobs.push(Job {
                full: full.clone(),
                module,
                shown: path.to_owned(),
            });
        } else {
            found.looked_for.push(path.to_owned());
            found.diagnostics.push(problem(
                path,
                None,
                format!("no such file or directory: {path}"),
            ));
        }
    }
    let total = jobs.len();
    // The module each file is.
    let modules_of: BTreeMap<String, String> = jobs
        .iter()
        .map(|job| (file_key(&job.full), job.module.clone()))
        .collect();
    let names: BTreeSet<&String> = modules_of.values().collect();
    // The module of each file there is, however its path is written.
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let mut known: BTreeMap<PathBuf, String> = BTreeMap::new();
    for job in &jobs {
        if let Some(file) = real(&job.full) {
            known.entry(file).or_insert_with(|| job.module.clone());
        }
    }
    let known = RefCell::new(known);
    let specifiers = Specifiers::default();
    // The path of the module `specifier` names in `file`: that of a file no
    // entry holds is the file's.
    let resolve = |file: &Path, specifier: &str| match specifiers.file_of(file, specifier) {
        Some(found) => {
            let key = file_key(&found);
            if let Some(module) = modules_of.get(&key) {
                return module.clone();
            }
            match real(&found) {
                Some(file) => known.borrow_mut().entry(file).or_insert(key).clone(),
                None => key,
            }
        }
        None => specifier.to_owned(),
    };
    let mut modules: Vec<Module> = Vec::new();
    for (read, job) in jobs.into_iter().enumerate() {
        if run.cancelled() {
            return Err("cancelled".into());
        }
        run.progress(
            "Reading TypeScript files",
            u8::try_from(read * 100 / total).ok(),
        );
        // A `.d.ts` next to its `.ts` adds nothing.
        if modules.iter().any(|m| m.item.path == [job.module.clone()]) {
            continue;
        }
        modules.extend(module_file(
            &job.full, job.module, &job.shown, true, &resolve, &mut found,
        ));
    }
    let base = file_key(root);
    reexports::resolve(&mut modules, &imports::TypeScript, &mut |path| {
        let [key] = path else {
            return None;
        };
        // A package's name is no file, nor is one of a module that could
        // not be read.
        if run.cancelled() || names.contains(key) || !key.contains('/') {
            return None;
        }
        let full = Path::new(key);
        if !full.is_absolute() || !full.is_file() {
            return None;
        }
        let shown = relative(&base, key);
        module_file(full, key.clone(), &shown, false, &resolve, &mut found)
    });
    if run.cancelled() {
        return Err("cancelled".into());
    }
    for module in &mut modules {
        drop_files(&mut module.item);
    }
    // Where the files would be that are exported from, but are not there:
    // they are read once they are. What would be read in place of one shows
    // in the list of its directory.
    let mut listed: BTreeSet<String> = found
        .looked_for
        .iter()
        .map(|dir| file_key(&root.join(dir)))
        .collect();
    let mut seen: BTreeSet<String> = found.files.iter().cloned().collect();
    let mut broken = BTreeSet::new();
    let exports = modules
        .iter()
        .flat_map(|m| &m.imports)
        // Without a specifier, it is something of the module itself.
        .filter(|i| i.exported && !i.written.is_empty())
        .filter_map(|i| Some((&i.location.as_ref()?.file, &i.written)));
    for (file, specifier) in exports {
        let file = root.join(file);
        if let Some(configs) = specifiers.configs(&file, specifier) {
            for path in &configs.files {
                let shown = relative(&base, &file_key(path));
                if seen.insert(shown.clone()) {
                    found.files.push(shown);
                }
            }
            for (path, problem) in &configs.problems {
                let shown = relative(&base, &file_key(path));
                if broken.insert(shown.clone()) {
                    found.diagnostics.push(self::problem(
                        &shown,
                        None,
                        format!("cannot read {shown}: {problem}"),
                    ));
                }
            }
        }
        let candidates = specifiers.candidates(&file, specifier);
        let there = candidates.iter().position(|p| p.is_file());
        for path in &candidates[..there.unwrap_or(candidates.len())] {
            if there.is_none() {
                let shown = relative(&base, &file_key(path));
                if seen.insert(shown.clone()) {
                    found.files.push(shown);
                }
                continue;
            }
            let dir = path.ancestors().skip(1).find(|dir| dir.is_dir());
            let Some(dir) = dir.map(file_key) else {
                continue;
            };
            if listed.insert(dir.clone()) {
                found.looked_for.push(match relative(&base, &dir) {
                    here if here.is_empty() => ".".to_owned(),
                    shown => shown,
                });
            }
        }
    }
    found.items = modules
        .into_iter()
        .filter(|m| m.documented)
        .map(|m| m.item)
        .collect();
    Ok(found)
}

/// Drops the links in the signatures of `item` and all it holds to what is
/// in a file that is not documented.
fn drop_files(item: &mut Item) {
    if let Some(signature) = &mut item.signature {
        signature.links.retain(|link| {
            let module = link.target.first().map_or("", String::as_str);
            !imports::is_relative(module) && !Path::new(module).is_absolute()
        });
    }
    for one in item.overloads.iter_mut().chain(&mut item.members) {
        drop_files(one);
    }
}

/// The path of a file, to tell files apart by.
fn file_key(path: &Path) -> String {
    imports::absolute(path)
}

/// What [`normalise`] takes off the start of an absolute `path`: on
/// Windows, two slashes are a network share's.
pub(crate) fn root_of(path: &str) -> &'static str {
    if cfg!(windows) && path.starts_with("//") {
        "//"
    } else if path.starts_with('/') {
        "/"
    } else {
        ""
    }
}

/// The file `key` as seen from the directory `base`, both as [`file_key`]
/// has them.
fn relative(base: &str, key: &str) -> String {
    let (from, to): (Vec<&str>, Vec<&str>) = (base.split('/').collect(), key.split('/').collect());
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return key.to_owned();
    }
    let mut parts = vec![".."; from.len() - shared];
    parts.extend(&to[shared..]);
    parts.join("/")
}

/// Source files under `dir`, relative to it, skipping `node_modules`,
/// hidden entries and tests (`*.test.ts`, `*.spec.ts`), and in `dirs` the
/// directories, `dir` too.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>, dirs: &mut Vec<String>) {
    dirs.push(prefix.to_owned());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if entry.path().is_dir() {
            walk(&entry.path(), &rel, out, dirs);
        } else if stem(&name).is_some_and(|s| !s.ends_with(".test") && !s.ends_with(".spec")) {
            out.push(rel);
        }
    }
}

fn problem(file: &str, line: Option<u32>, message: String) -> Diagnostic {
    Diagnostic {
        severity: Severity::Warning,
        message: match line {
            Some(line) => format!("{file}:{line}: {message}"),
            None => message,
        },
        code: Some("apidoc-typescript".into()),
        ..Diagnostic::default()
    }
}

fn line_of(source: &str, at: u32) -> u32 {
    let at = (at as usize).min(source.len());
    let line = source[..at].bytes().filter(|b| *b == b'\n').count() + 1;
    u32::try_from(line).unwrap_or(u32::MAX)
}

/// Reads one file. `resolve` finds the module a specifier in it names.
fn module_file(
    file: &Path,
    module: String,
    shown: &str,
    documented: bool,
    resolve: &dyn Fn(&Path, &str) -> String,
    found: &mut Found,
) -> Option<Module> {
    found.files.push(shown.to_owned());
    let source = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => {
            found
                .diagnostics
                .push(problem(shown, None, format!("cannot read: {e}")));
            return None;
        }
    };
    let source_type = SourceType::from_path(file).unwrap_or_else(|_| SourceType::ts());
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &source, source_type).parse();
    if let Some(error) = parsed.diagnostics.first() {
        let at = error.labels.first().map(|l| l.offset());
        found.diagnostics.push(problem(
            shown,
            at.map(|a| line_of(&source, a)),
            format!("syntax error: {}", error.message),
        ));
        if parsed.fatal_error {
            return None;
        }
    }
    // Doc comments by the position of the token they come before.
    let mut docs = BTreeMap::new();
    for comment in &parsed.program.comments {
        if comment.is_jsdoc() {
            let (start, end) = (comment.span.start as usize, comment.span.end as usize);
            docs.insert(comment.attached_to, doc_of(&source, start, end, |_| false));
        }
    }
    let body = &parsed.program.body;
    let cx = Cx {
        source: &source,
        file: shown,
        docs,
        names: Names::read(&parsed.program),
    };
    let mut item = Item::new(ItemKind::Module, vec![module.clone()]);
    item.location = Some(Location {
        file: shown.to_owned(),
        line: None,
    });
    // A file's first doc comment, if a `@module` / `@packageDocumentation`
    // one, documents the module.
    if let Some(first) = parsed.program.comments.iter().find(|c| c.is_jsdoc()) {
        let (start, end) = (first.span.start as usize, first.span.end as usize);
        let text = source[start..end].to_owned();
        if text.contains("@packageDocumentation")
            || text.contains("@module")
            || text.contains("@file")
            || text.contains("@fileoverview")
        {
            let doc = doc_of(&source, start, end, |line| {
                let t = line.trim();
                t.starts_with("@packageDocumentation")
                    || t.starts_with("@module")
                    || t.starts_with("@file")
            });
            item.docs = Some(doc.text);
            item.docs_map = doc.map;
            item.docs_nodes = doc.nodes;
        }
    }
    item.members = cx.statements(body, std::slice::from_ref(&module));
    cx.names.link(&mut item, &imports::locals(body));
    let members = &item.members;
    let imports = imports::read(
        &cx,
        body,
        &module,
        &|specifier| resolve(file, specifier),
        &|name| members.iter().any(|m| m.name() == name),
    );
    Some(Module {
        item,
        all: None,
        whole: imports::whole(body),
        documented,
        imports,
    })
}

/// A doc comment's text with what maps it to the source.
#[derive(Debug, Clone, Default)]
pub(crate) struct Doc {
    /// The text: delimiters and the leading `*` of each line removed, and
    /// each `{@link}` tag a placeholder.
    pub text: String,
    /// Which bytes of `text` come from which bytes of the file.
    pub map: Vec<DocSpan>,
    /// What the placeholders stand for.
    pub nodes: Vec<RecordedNode>,
}

/// What starts the lines of a block comment after its first.
#[derive(Debug, Clone, Copy)]
enum Margin {
    /// A `*` marker, first at this column.
    Star(usize),
    /// This much indentation: the lines have no marker, and a `*` is text.
    Indent(usize),
}

impl Margin {
    /// The margin of `lines`, without the `*/`. The first with text tells
    /// whether they have markers (`** bold **` is text, a rule of stars
    /// tells nothing).
    fn of<'a>(lines: impl Iterator<Item = &'a str> + Clone) -> Self {
        let first = lines
            .clone()
            .map(|l| (indent(l), l.trim()))
            .find(|(_, l)| l.len() < 2 && !l.is_empty() || l.contains(|c| c != '*'));
        match first {
            Some((at, l)) if l.starts_with('*') && !l.starts_with("**") => Self::Star(at),
            _ => Self::Indent(
                lines
                    .filter(|l| !l.trim().is_empty())
                    .map(indent)
                    .min()
                    .unwrap_or(0),
            ),
        }
    }
}

/// `line` without the `*/` that closes a comment, more stars before it
/// (`**/`) included.
fn unclosed(line: &str) -> &str {
    let Some(text) = line.strip_suffix("*/") else {
        return line;
    };
    let rest = text.trim_end_matches('*');
    if rest.is_empty() || rest.ends_with(char::is_whitespace) {
        rest.trim_end()
    } else {
        text.trim_end()
    }
}

/// How many bytes of spaces and tabs `line` starts with.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// Whether a doc comment has a tag that makes its item private, anywhere
/// in its text but in code.
fn is_private(docs: &str) -> bool {
    // The fence of the code block around the line, and where the content
    // of the list item it started begins.
    let mut open: Option<((char, usize), usize)> = None;
    docs.lines().any(|line| {
        if open.is_some_and(|(_, item)| leaves_item(item, line)) {
            open = None;
        }
        if let Some((marker, _)) = open {
            if closes(marker, line.trim_start()) {
                open = None;
            }
            return false;
        }
        let item = list_content(line);
        // A tag's own line may open one too (`@example ```ts`).
        let content = line[item..].trim_start();
        let after_tag = content
            .strip_prefix('@')
            .and_then(|tag| tag.split_once(char::is_whitespace))
            .map(|(_, rest)| rest.trim_start());
        if let Some(marker) = fence(content).or_else(|| after_tag.and_then(fence)) {
            open = Some((marker, item));
            return false;
        }
        has_private_tag(line)
    })
}

/// Whether one of the tags is in `line` outside inline code, not part of a
/// word (`me@private.org`), an inline tag (`{@internal x}`) or a package's
/// name (`@internal/x`).
fn has_private_tag(line: &str) -> bool {
    let mut at = 0;
    while let Some(found) = line[at..].find(['`', '@']) {
        let start = at + found;
        let rest = &line[start..];
        if rest.starts_with('`') {
            let ticks = rest.len() - rest.trim_start_matches('`').len();
            at = start + ticks;
            // To the next run of as many; without one they are text.
            let mut from = at;
            while let Some(next) = line[from..].find('`') {
                let run = &line[from + next..];
                let len = run.len() - run.trim_start_matches('`').len();
                from += next + len;
                if len == ticks {
                    at = from;
                    break;
                }
            }
            continue;
        }
        let end = rest[1..]
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .map_or(rest.len(), |end| end + 1);
        let part = rest[end..].starts_with('/')
            || line[..start].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '{');
        if !part && matches!(&rest[1..end], "internal" | "private" | "hidden" | "ignore") {
            return true;
        }
        at = start + 1;
    }
    false
}

/// The doc comment at `start..end` of `source`, cleaned: the lines
/// `dropped` says so are left out, `{@link X}`, `{@link X | text}`,
/// `{@link X text}` (and `@linkcode`, `@linkplain`) become placeholders
/// of a `ts:obj` role node, or a link node for a URL.
pub(crate) fn doc_of(
    source: &str,
    start: usize,
    end: usize,
    dropped: impl Fn(&str) -> bool,
) -> Doc {
    let Some(comment) = source.get(start..end) else {
        return Doc::default();
    };
    // The kept lines, joined, and where each starts in both texts.
    let mut raw = String::new();
    let mut starts: Vec<(usize, usize)> = Vec::new();
    let mut at = start;
    let text = |line: &'_ str| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        unclosed(line).len()
    };
    let margin = Margin::of(comment.split('\n').skip(1).map(|l| &l[..text(l)]));
    for line in comment.split('\n') {
        let text = &line[..text(line)];
        let indent = indent(text);
        let skip = if at == start {
            let rest = text.get(3..).unwrap_or_default(); // After `/**`.
            text.len() - rest.trim_start().len()
        } else {
            match (margin, text[indent..].strip_prefix('*')) {
                (Margin::Star(_), Some(after)) => indent + 1 + usize::from(after.starts_with(' ')),
                (Margin::Star(column), None) => indent.min(column + 2),
                (Margin::Indent(margin), _) => indent.min(margin),
            }
        };
        let content = &text[skip..];
        if !dropped(content) {
            if !starts.is_empty() {
                raw.push('\n');
            }
            starts.push((raw.len(), at + skip));
            raw.push_str(content);
        }
        at += line.len() + 1;
    }
    let from = raw.len() - raw.trim_start().len();
    let to = raw.trim_end().len().max(from);
    let source_at = |pos: usize| -> usize {
        let line = starts.partition_point(|(raw_start, _)| *raw_start <= pos);
        let (raw_start, src) = starts[line.saturating_sub(1)];
        src + pos - raw_start
    };
    let mut doc = Doc::default();
    let plain = |doc: &mut Doc, a: usize, b: usize| {
        let mut pos = a;
        for piece in raw[a..b].split('\n') {
            if !piece.is_empty() {
                let (t, s) = (doc.text.len(), source_at(pos));
                doc.text.push_str(piece);
                if let (Ok(t0), Ok(t1), Ok(s0), Ok(s1)) = (
                    u32::try_from(t),
                    u32::try_from(t + piece.len()),
                    u32::try_from(s),
                    u32::try_from(s + piece.len()),
                ) {
                    doc.map.push(DocSpan {
                        text: [t0, t1],
                        source: [s0, s1],
                    });
                }
            }
            pos += piece.len();
            if pos < b {
                doc.text.push('\n');
                pos += 1;
            }
        }
    };
    let mut cursor = from;
    while let Some(found) = raw[cursor..to].find("{@link") {
        let open = cursor + found;
        let Some(close) = raw[open..to].find('}').map(|c| open + c) else {
            break;
        };
        let Some(node) = link_node(&raw[open + 6..close]) else {
            // Not a link: the text stays.
            plain(&mut doc, cursor, open + 6);
            cursor = open + 6;
            continue;
        };
        plain(&mut doc, cursor, open);
        let token = placeholder(doc.nodes.len());
        let (t, s) = (doc.text.len(), source_at(open));
        if let (Ok(t0), Ok(t1), Ok(s0), Ok(s1)) = (
            u32::try_from(t),
            u32::try_from(t + token.len()),
            u32::try_from(s),
            u32::try_from(source_at(close) + 1),
        ) {
            doc.map.push(DocSpan {
                text: [t0, t1],
                source: [s0, s1],
            });
        }
        doc.text.push_str(&token);
        doc.nodes.push(RecordedNode {
            node,
            original: raw[open..=close].to_owned(),
        });
        cursor = close + 1;
    }
    plain(&mut doc, cursor, to);
    doc
}

/// What the text after `{@link` and before `}` stands for: a role to an
/// item, or a link to a URL. `None` if it names nothing.
fn link_node(body: &str) -> Option<DocNode> {
    let mut body = body;
    for tag in ["code", "plain"] {
        if let Some(rest) = body.strip_prefix(tag)
            && rest.starts_with(char::is_whitespace)
        {
            body = rest;
        }
    }
    let body = body.trim();
    let (target, label) = match body
        .split_once('|')
        .or_else(|| body.split_once(char::is_whitespace))
    {
        Some((t, l)) => (
            t.trim(),
            // It may go on over lines.
            Some(l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()),
        ),
        None => (body, None),
    };
    if target.is_empty() {
        return None;
    }
    Some(if target.contains("://") {
        DocNode::Link {
            url: target.to_owned(),
            title: label,
        }
    } else {
        DocNode::Role {
            domain: "ts".into(),
            role: "obj".into(),
            target: target.replace('#', "."),
            title: label,
        }
    })
}

pub(crate) struct Cx<'s> {
    source: &'s str,
    file: &'s str,
    docs: BTreeMap<u32, Doc>,
    names: Names,
}

impl Cx<'_> {
    fn text(&self, span: Span) -> String {
        self.source[span.start as usize..span.end as usize].to_owned()
    }

    /// Text with whitespace runs (newlines too) made single spaces.
    fn flat(&self, span: Span) -> String {
        flat(&self.text(span))
    }

    /// [`Self::flat`], of a type, with the names in it marked.
    fn ty(&self, span: Span) -> String {
        flat(&self.names.marked(self.source, span))
    }

    fn short(&self, span: Span) -> String {
        let flat = self.flat(span);
        if flat.chars().count() > MAX_VALUE {
            format!("{}...", flat.chars().take(MAX_VALUE).collect::<String>())
        } else {
            flat
        }
    }

    fn annotation(
        &self,
        a: &Option<oxc_allocator::Box<'_, TSTypeAnnotation<'_>>>,
    ) -> Option<String> {
        a.as_ref().map(|a| self.ty(a.type_annotation.span()))
    }

    fn generics(
        &self,
        t: &Option<oxc_allocator::Box<'_, TSTypeParameterDeclaration<'_>>>,
    ) -> Vec<String> {
        t.as_ref()
            .map(|t| t.params.iter().map(|p| self.ty(p.span)).collect())
            .unwrap_or_default()
    }

    fn doc(&self, at: u32) -> Option<Doc> {
        self.docs.get(&at).cloned()
    }

    pub(crate) fn location(&self, span: Span) -> Option<Location> {
        Some(Location {
            file: self.file.to_owned(),
            line: Some(line_of(self.source, span.start)),
        })
    }

    fn item(&self, kind: ItemKind, scope: &[String], name: &str, span: Span, doc_at: u32) -> Item {
        let mut path = scope.to_vec();
        path.push(name.to_owned());
        // The `ts` construct of kinds the vocabulary has none of: a
        // `const` is a variable, a class field a property, a constructor
        // a method.
        let construct = match kind {
            ItemKind::Constant => Some("variable"),
            ItemKind::Field => Some("property"),
            ItemKind::Constructor => Some("method"),
            _ => None,
        };
        let mut item = Item::new(kind, path);
        item.construct = construct.map(str::to_owned);
        if let Some(doc) = self.doc(doc_at).or_else(|| self.doc(span.start)) {
            item.docs = Some(doc.text);
            item.docs_map = doc.map;
            item.docs_nodes = doc.nodes;
        }
        if let Some(docs) = &item.docs
            && is_private(docs)
        {
            item.visibility = Visibility::Private;
        }
        item.location = self.location(span);
        item
    }

    /// The items a module or namespace body declares. Without any export,
    /// everything is public (a script, or a `.d.ts` of globals);
    /// otherwise only what is exported.
    fn statements(&self, body: &[Statement<'_>], scope: &[String]) -> Vec<Item> {
        let has_exports = body.iter().any(|s| {
            matches!(
                s,
                Statement::ExportDeclaration(_)
                    | Statement::ExportNamedDeclaration(_)
                    | Statement::ExportDefaultDeclaration(_)
                    | Statement::ExportAllDeclaration(_)
                    | Statement::ExportFromDeclaration(_)
                    | Statement::TSExportAssignment(_)
            )
        });
        // `export { local as exported }`: local names and what they are
        // exported as.
        let exported_names = imports::exported_names(body);
        let mut items: Vec<Item> = Vec::new();
        // The functions whose body was read.
        let mut implemented = HashSet::new();
        for statement in body {
            let (declared, exported) = match statement {
                Statement::ExportDeclaration(e) => {
                    (self.declaration(&e.declaration, scope, e.span.start), true)
                }
                Statement::ExportDefaultDeclaration(e) => {
                    let made = match &e.declaration {
                        ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                            vec![self.function(f, scope, e.span.start, "default")]
                        }
                        ExportDefaultDeclarationKind::ClassDeclaration(c) => {
                            vec![self.class(c, scope, e.span.start, "default")]
                        }
                        ExportDefaultDeclarationKind::TSInterfaceDeclaration(i) => {
                            self.declaration_interface(i, scope, e.span.start)
                        }
                        _ => Vec::new(),
                    };
                    (made, true)
                }
                other => match other.as_declaration() {
                    Some(d) => (self.declaration(d, scope, other.span().start), false),
                    None => continue,
                },
            };
            let implements = has_body(statement);
            for mut item in declared {
                match exported_names.get(item.name()) {
                    Some(how) if exported || how.apart => {
                        // Documented under the name it is exported as.
                        if how.name != item.name() {
                            rename(&mut item, &how.name);
                        }
                    }
                    _ if !exported && has_exports => item.visibility = Visibility::Private,
                    _ => {}
                }
                let again = implements && !implemented.insert(item.path.clone());
                match overloaded(&mut items, &item) {
                    Some(existing) if again => define_again(existing, item),
                    Some(existing) if implements => implement(existing, item),
                    _ => declare(&mut items, item),
                }
            }
        }
        items
    }

    fn declaration(&self, d: &Declaration<'_>, scope: &[String], doc_at: u32) -> Vec<Item> {
        match d {
            Declaration::FunctionDeclaration(f) => {
                let name = f.id.as_ref().map_or("default", |i| i.name.as_str());
                vec![self.function(f, scope, doc_at, name)]
            }
            Declaration::ClassDeclaration(c) => {
                let name = c.id.as_ref().map_or("default", |i| i.name.as_str());
                vec![self.class(c, scope, doc_at, name)]
            }
            Declaration::TSInterfaceDeclaration(i) => self.declaration_interface(i, scope, doc_at),
            Declaration::TSTypeAliasDeclaration(t) => {
                let mut item = self.item(
                    ItemKind::TypeAlias,
                    scope,
                    t.id.name.as_str(),
                    t.span,
                    doc_at,
                );
                let generics = self.generics(&t.type_parameters);
                let span = t.type_annotation.span();
                let flat = self.ty(span);
                item.ty = Some(flat.clone());
                // Long types keep their own lines, as written.
                let shown = if self.flat(span).len() > 100 {
                    dedent(&self.names.marked(self.source, span))
                } else {
                    flat
                };
                item.signature = Some(Signature {
                    text: Some(format!("type {}{} = {shown}", t.id.name, angle(&generics))),
                    generics,
                    ..Signature::default()
                });
                vec![item]
            }
            Declaration::TSEnumDeclaration(e) => {
                let mut item = self.item(ItemKind::Enum, scope, e.id.name.as_str(), e.span, doc_at);
                let prefix = if e.r#const { "const enum" } else { "enum" };
                item.signature = Some(Signature {
                    text: Some(format!("{prefix} {}", e.id.name)),
                    ..Signature::default()
                });
                for member in &e.body.members {
                    let name = self.flat(member.id.span());
                    let name = name.trim_matches(['"', '\'']).to_owned();
                    let mut variant = self.item(
                        ItemKind::Variant,
                        &item.path,
                        &name,
                        member.span,
                        member.span.start,
                    );
                    variant.value = member.initializer.as_ref().map(|i| self.short(i.span()));
                    item.members.push(variant);
                }
                vec![item]
            }
            Declaration::VariableDeclaration(v) => {
                let constant = v.kind.is_const();
                v.declarations
                    .iter()
                    .filter_map(|decl| {
                        let name = binding_name(&decl.id)?;
                        // `const f = (x: T) => ...` documents a function.
                        let function = decl.init.as_ref().and_then(|init| match init {
                            Expression::ArrowFunctionExpression(a) => {
                                Some((&a.type_parameters, &a.params, &a.return_type, a.r#async))
                            }
                            Expression::FunctionExpression(f) => {
                                Some((&f.type_parameters, &f.params, &f.return_type, f.r#async))
                            }
                            _ => None,
                        });
                        let kind = match (&function, constant) {
                            (Some(_), _) => ItemKind::Function,
                            (None, true) => ItemKind::Constant,
                            (None, false) => ItemKind::Variable,
                        };
                        let mut item = self.item(kind, scope, name, decl.span, doc_at);
                        match function {
                            Some((type_parameters, params, returns, is_async)) => {
                                item.signature = Some(self.signature(
                                    name,
                                    if is_async {
                                        "async function"
                                    } else {
                                        "function"
                                    },
                                    type_parameters,
                                    params,
                                    returns,
                                ));
                            }
                            None => {
                                item.ty = self.annotation(&decl.type_annotation);
                                item.value = decl.init.as_ref().map(|i| self.short(i.span()));
                                let keyword = v.kind.as_str();
                                let mut text = format!("{keyword} {name}");
                                if let Some(ty) = &item.ty {
                                    text.push_str(&format!(": {ty}"));
                                }
                                if let Some(value) = &item.value {
                                    text.push_str(&format!(" = {value}"));
                                }
                                item.signature = Some(Signature {
                                    text: Some(text),
                                    ..Signature::default()
                                });
                            }
                        }
                        Some(item)
                    })
                    .collect()
            }
            Declaration::TSNamespaceDeclaration(n) => {
                vec![self.namespace(n.id.name.as_str(), &n.body, scope, n.span, doc_at)]
            }
            _ => Vec::new(),
        }
    }

    /// A namespace. `namespace a.b { }` is `b` in `a`, and its comment is
    /// `b`'s.
    fn namespace(
        &self,
        name: &str,
        body: &TSNamespaceDeclarationBody<'_>,
        scope: &[String],
        span: Span,
        doc_at: u32,
    ) -> Item {
        let mut item = self.item(ItemKind::Namespace, scope, name, span, doc_at);
        item.signature = Some(namespace_signature(&item));
        match body {
            TSNamespaceDeclarationBody::TSModuleBlock(block) => {
                item.members = self.statements(&block.body, &item.path);
            }
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
                item.docs = None;
                item.docs_map = Vec::new();
                item.docs_nodes = Vec::new();
                let inner = self.namespace(
                    inner.id.name.as_str(),
                    &inner.body,
                    &item.path,
                    span,
                    doc_at,
                );
                item.members.push(inner);
            }
        }
        item
    }

    fn declaration_interface(
        &self,
        i: &oxc_ast::ast::TSInterfaceDeclaration<'_>,
        scope: &[String],
        doc_at: u32,
    ) -> Vec<Item> {
        let mut item = self.item(
            ItemKind::Interface,
            scope,
            i.id.name.as_str(),
            i.span,
            doc_at,
        );
        let generics = self.generics(&i.type_parameters);
        item.bases = i.extends.iter().map(|e| self.ty(e.span)).collect();
        item.signature = Some(interface_signature(
            i.id.name.as_str(),
            generics,
            &item.bases,
        ));
        for member in &i.body.body {
            if let Some(m) = self.signature_member(member, &item.path) {
                match member {
                    TSSignature::TSMethodSignature(s)
                        if s.kind != TSMethodSignatureKind::Method =>
                    {
                        let getter = s.kind == TSMethodSignatureKind::Get;
                        add_accessor(&mut item.members, m, getter);
                    }
                    _ => add_member(&mut item.members, m),
                }
            }
        }
        vec![item]
    }

    /// A member of an interface (or type literal).
    fn signature_member(&self, member: &TSSignature<'_>, scope: &[String]) -> Option<Item> {
        match member {
            TSSignature::TSPropertySignature(p) => {
                let name = key_name(&p.key, self)?;
                let mut item = self.item(ItemKind::Property, scope, &name, p.span, p.span.start);
                item.ty = self.annotation(&p.type_annotation);
                let mut text = String::new();
                if p.readonly {
                    text.push_str("readonly ");
                }
                text.push_str(&name);
                if p.optional {
                    text.push('?');
                }
                if let Some(ty) = &item.ty {
                    text.push_str(&format!(": {ty}"));
                }
                item.signature = Some(Signature {
                    text: Some(text),
                    ..Signature::default()
                });
                Some(item)
            }
            TSSignature::TSMethodSignature(m) => {
                let name = key_name(&m.key, self)?;
                let (kind, prefix) = match m.kind {
                    TSMethodSignatureKind::Method => (ItemKind::Method, ""),
                    TSMethodSignatureKind::Get => (ItemKind::Property, "get"),
                    TSMethodSignatureKind::Set => (ItemKind::Property, "set"),
                };
                let mut item = self.item(kind, scope, &name, m.span, m.span.start);
                if item.kind == ItemKind::Property {
                    item.ty = self.annotation(&m.return_type);
                }
                let shown = if m.optional {
                    format!("{name}?")
                } else {
                    name.clone()
                };
                item.signature = Some(self.signature(
                    &shown,
                    prefix,
                    &m.type_parameters,
                    &m.params,
                    &m.return_type,
                ));
                Some(item)
            }
            TSSignature::TSCallSignatureDeclaration(c) => {
                let mut item = self.item(ItemKind::Method, scope, "(call)", c.span, c.span.start);
                item.signature = Some(Signature {
                    text: Some(self.ty(c.span).trim_end_matches([';', ',']).to_owned()),
                    ..self.signature("", "", &c.type_parameters, &c.params, &c.return_type)
                });
                Some(item)
            }
            TSSignature::TSConstructSignatureDeclaration(c) => {
                let mut item = self.item(ItemKind::Constructor, scope, "new", c.span, c.span.start);
                item.signature = Some(Signature {
                    text: Some(self.ty(c.span).trim_end_matches([';', ',']).to_owned()),
                    ..self.signature("", "", &c.type_parameters, &c.params, &c.return_type)
                });
                Some(item)
            }
            TSSignature::TSIndexSignature(s) => {
                let text = self.ty(s.span).trim_end_matches([';', ',']).to_owned();
                let mut item = self.item(ItemKind::Field, scope, INDEX, s.span, s.span.start);
                item.signature = Some(Signature {
                    text: Some(text),
                    ..Signature::default()
                });
                Some(item)
            }
        }
    }

    /// A callable's signature: `prefix name<T>(params): R`.
    fn signature(
        &self,
        name: &str,
        prefix: &str,
        type_parameters: &Option<oxc_allocator::Box<'_, TSTypeParameterDeclaration<'_>>>,
        params: &FormalParameters<'_>,
        returns: &Option<oxc_allocator::Box<'_, TSTypeAnnotation<'_>>>,
    ) -> Signature {
        let generics = self.generics(type_parameters);
        let mut list: Vec<Param> = params
            .items
            .iter()
            .map(|p| {
                let mut name = binding_name(&p.pattern)
                    .map_or_else(|| self.flat(p.pattern.span()), str::to_owned);
                if p.optional {
                    name.push('?');
                }
                Param {
                    name,
                    ty: self.annotation(&p.type_annotation),
                    default: p.initializer.as_ref().map(|i| self.short(i.span())),
                    kind: ParamKind::Normal,
                }
            })
            .collect();
        if let Some(rest) = &params.rest {
            list.push(Param {
                name: binding_name(&rest.rest.argument)
                    .map_or_else(|| self.flat(rest.rest.argument.span()), str::to_owned),
                ty: self.annotation(&rest.type_annotation),
                default: None,
                kind: ParamKind::Variadic,
            });
        }
        let returns = self.annotation(returns);
        let shown: Vec<String> = list
            .iter()
            .map(|p| {
                let mut s = if p.kind == ParamKind::Variadic {
                    format!("...{}", p.name)
                } else {
                    p.name.clone()
                };
                if let Some(ty) = &p.ty {
                    s.push_str(&format!(": {ty}"));
                }
                if let Some(d) = &p.default {
                    s.push_str(&format!(" = {d}"));
                }
                s
            })
            .collect();
        let mut text = String::new();
        if !prefix.is_empty() {
            text.push_str(prefix);
            text.push(' ');
        }
        text.push_str(name);
        text.push_str(&angle(&generics));
        text.push_str(&format!("({})", shown.join(", ")));
        if let Some(r) = &returns {
            text.push_str(&format!(": {r}"));
        }
        Signature {
            generics,
            params: list,
            returns,
            text: Some(text),
            ..Signature::default()
        }
    }

    fn function(&self, f: &Function<'_>, scope: &[String], doc_at: u32, name: &str) -> Item {
        let mut item = self.item(ItemKind::Function, scope, name, f.span, doc_at);
        let prefix = match (f.r#async, f.generator) {
            (true, true) => "async function*",
            (true, false) => "async function",
            (false, true) => "function*",
            (false, false) => "function",
        };
        item.signature =
            Some(self.signature(name, prefix, &f.type_parameters, &f.params, &f.return_type));
        item
    }

    fn class(&self, c: &Class<'_>, scope: &[String], doc_at: u32, name: &str) -> Item {
        let mut item = self.item(ItemKind::Class, scope, name, c.span, doc_at);
        let generics = self.generics(&c.type_parameters);
        let mut text = String::new();
        if c.r#abstract {
            text.push_str("abstract ");
        }
        text.push_str(&format!("class {name}{}", angle(&generics)));
        if let Some(heritage) = &c.heritage {
            let base = self.ty(heritage.expression.span());
            let base = match &heritage.type_arguments {
                Some(args) => format!("{base}{}", self.ty(args.span)),
                None => base,
            };
            text.push_str(&format!(" extends {base}"));
            item.bases.push(base);
        }
        let implements: Vec<String> = c.implements.iter().map(|i| self.ty(i.span)).collect();
        if !implements.is_empty() {
            text.push_str(&format!(" implements {}", implements.join(", ")));
            item.bases.extend(implements);
        }
        item.signature = Some(Signature {
            generics,
            text: Some(text),
            ..Signature::default()
        });
        // The methods whose body was read, and whether they are static.
        let mut implemented = HashSet::new();
        for element in &c.body.body {
            match element {
                ClassElement::MethodDefinition(m) => {
                    let Some(member_name) = key_name(&m.key, self) else {
                        continue;
                    };
                    let f = &m.value;
                    let (kind, member_name) = match m.kind {
                        MethodDefinitionKind::Constructor => {
                            (ItemKind::Constructor, "constructor".to_owned())
                        }
                        MethodDefinitionKind::Get | MethodDefinitionKind::Set => {
                            (ItemKind::Property, member_name)
                        }
                        MethodDefinitionKind::Method => (ItemKind::Method, member_name),
                    };
                    let mut member =
                        self.item(kind.clone(), &item.path, &member_name, m.span, m.span.start);
                    member.visibility =
                        visibility(m.accessibility, &m.key).min_with(member.visibility);
                    let mut prefix = Vec::new();
                    if m.r#static {
                        prefix.push("static");
                    }
                    if f.r#async {
                        prefix.push("async");
                    }
                    match m.kind {
                        MethodDefinitionKind::Get => prefix.push("get"),
                        MethodDefinitionKind::Set => prefix.push("set"),
                        _ => {}
                    }
                    let shown = if m.optional {
                        format!("{member_name}?")
                    } else {
                        member_name.clone()
                    };
                    member.signature = Some(self.signature(
                        &shown,
                        &prefix.join(" "),
                        &f.type_parameters,
                        &f.params,
                        &f.return_type,
                    ));
                    if kind == ItemKind::Property {
                        member.ty = self.annotation(&f.return_type);
                        let getter = m.kind == MethodDefinitionKind::Get;
                        add_accessor(&mut item.members, member, getter);
                        continue;
                    }
                    let implements = f.body.is_some();
                    let again = implements && !implemented.insert((member_name, m.r#static));
                    match overloaded(&mut item.members, &member) {
                        Some(existing) if again => define_again(existing, member),
                        Some(existing) if implements => implement(existing, member),
                        _ => add_member(&mut item.members, member),
                    }
                }
                ClassElement::PropertyDefinition(p) => {
                    let Some(member_name) = key_name(&p.key, self) else {
                        continue;
                    };
                    let mut member = self.item(
                        ItemKind::Field,
                        &item.path,
                        &member_name,
                        p.span,
                        p.span.start,
                    );
                    member.visibility =
                        visibility(p.accessibility, &p.key).min_with(member.visibility);
                    member.ty = self.annotation(&p.type_annotation);
                    member.value = p.value.as_ref().map(|v| self.short(v.span()));
                    let mut text = String::new();
                    if p.r#static {
                        text.push_str("static ");
                    }
                    if p.readonly {
                        text.push_str("readonly ");
                    }
                    text.push_str(&member_name);
                    if p.optional {
                        text.push('?');
                    }
                    if let Some(ty) = &member.ty {
                        text.push_str(&format!(": {ty}"));
                    }
                    if let Some(v) = &member.value {
                        text.push_str(&format!(" = {v}"));
                    }
                    member.signature = Some(Signature {
                        text: Some(text),
                        ..Signature::default()
                    });
                    item.members.push(member);
                }
                _ => {}
            }
        }
        item
    }
}

/// Visibility from TypeScript's accessibility and `#private` names.
fn visibility(accessibility: Option<TSAccessibility>, key: &PropertyKey<'_>) -> Visibility {
    if matches!(key, PropertyKey::PrivateIdentifier(_)) {
        return Visibility::Private;
    }
    match accessibility {
        Some(TSAccessibility::Private) => Visibility::Private,
        Some(TSAccessibility::Protected) => Visibility::Protected,
        _ => Visibility::Public,
    }
}

/// The name of an index signature.
const INDEX: &str = "[index]";

/// The signature of a namespace.
pub(crate) fn namespace_signature(item: &Item) -> Signature {
    Signature {
        text: Some(format!("namespace {}", item.qualified("."))),
        ..Signature::default()
    }
}

/// Gives `item` the name it is exported as, in its members' paths and its
/// signature too.
pub(crate) fn rename(item: &mut Item, name: &str) {
    let old = std::mem::replace(
        match item.path.last_mut() {
            Some(last) => last,
            None => return,
        },
        name.to_owned(),
    );
    // After the keyword, which may be the name of a type too.
    let overloads = item.overloads.iter_mut().map(|o| &mut o.signature);
    for signature in std::iter::once(&mut item.signature).chain(overloads) {
        if let Some(signature) = signature
            && let Some(text) = &signature.text
            && let Some(keyword) = text.find(' ')
            && let Some(at) = word(&text[keyword..], &old).map(|at| keyword + at)
        {
            signature.replace(at..at + old.len(), name);
        }
    }
    if item.kind == ItemKind::Namespace {
        item.signature = Some(namespace_signature(item));
    }
    let at = item.path.len() - 1;
    for member in &mut item.members {
        rename_scope(member, at, name);
    }
}

/// Gives the scope at `at` of `item`'s path, and of its members', a name.
fn rename_scope(item: &mut Item, at: usize, name: &str) {
    if let Some(scope) = item.path.get_mut(at) {
        name.clone_into(scope);
    }
    if item.kind == ItemKind::Namespace {
        item.signature = Some(namespace_signature(item));
    }
    for member in &mut item.members {
        rename_scope(member, at, name);
    }
}

/// Where the name `word` is in `text`, not as a part of another.
fn word(text: &str, word: &str) -> Option<usize> {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    text.match_indices(word)
        .map(|(at, _)| at)
        .find(|&at| !text[..at].ends_with(part) && !text[at + word.len()..].starts_with(part))
}

/// Adds a declared item to its scope's. A name may be declared again: the
/// overloads of a function are one item, and the declarations of an
/// interface, a namespace or an enum are one with the members of all, as
/// are a class and the interfaces of its name. Of those the one shown is
/// the first documented one among the most visible (or the class); the
/// other doc comments are kept for their group tags.
fn declare(items: &mut Vec<Item>, mut item: Item) {
    if let Some(existing) = overloaded(items, &item) {
        existing.add_overload(item);
        return;
    }
    let is_type = |i: &Item| matches!(i.kind, ItemKind::Class | ItemKind::Interface);
    let Some(existing) = items
        .iter_mut()
        .find(|i| i.path == item.path && (i.kind == item.kind || is_type(i) && is_type(&item)))
    else {
        items.push(item);
        return;
    };
    let both = existing.kind != item.kind;
    let show_later = if item.visibility != existing.visibility {
        item.visibility.min_with(existing.visibility) == existing.visibility
    } else if both {
        item.kind == ItemKind::Class
    } else {
        existing.docs.is_none() && item.docs.is_some()
    };
    if both
        || matches!(
            item.kind,
            ItemKind::Interface | ItemKind::Namespace | ItemKind::Enum
        )
    {
        merge(existing, &mut item);
    }
    if show_later {
        std::mem::swap(existing, &mut item);
    }
    if both && item.visibility == existing.visibility {
        take_docs(existing, &mut item);
    }
    existing.add_merged_docs(item);
}

/// Adds a member of a class or an interface, overloads as one.
fn add_member(members: &mut Vec<Item>, member: Item) {
    match overloaded(members, &member) {
        Some(existing) => existing.add_overload(member),
        None => members.push(member),
    }
}

/// Adds an accessor of a class or an interface: a getter and its setter
/// are one property, which is as the getter has it.
fn add_accessor(members: &mut Vec<Item>, mut member: Item, getter: bool) {
    let Some(existing) = members.iter_mut().find(|m| m.path == member.path) else {
        members.push(member);
        return;
    };
    if existing.kind != member.kind {
        return;
    }
    if getter {
        std::mem::swap(existing, &mut member);
    }
    if existing.visibility == member.visibility {
        take_docs(existing, &mut member);
    }
}

/// The callable among `items` that `item` is an overload of.
fn overloaded<'i>(items: &'i mut [Item], item: &Item) -> Option<&'i mut Item> {
    // A class may have a static method of the name of another one.
    let is_static = |i: &Item| {
        let mut texts = i.declarations().filter_map(|o| o.signature.as_ref());
        let text = texts.next().and_then(|s| s.text.as_deref());
        text.is_some_and(|t| t.starts_with("static "))
    };
    if !item.kind.is_callable() {
        return None;
    }
    items
        .iter_mut()
        .find(|i| i.path == item.path && i.kind == item.kind && is_static(i) == is_static(item))
}

/// Takes the comment of `implementation`, which is none of the overloads
/// `item` has, if they have none.
fn implement(item: &mut Item, mut implementation: Item) {
    let shown = |o: &&Item| o.visibility == item.visibility;
    let documented = item.declarations().filter(shown).any(|o| o.docs.is_some());
    if !documented && implementation.visibility == item.visibility {
        take_docs(item, &mut implementation);
    }
    item.add_merged_docs(implementation);
}

/// Puts a function defined once more in place of the one before, unless it
/// says less.
fn define_again(item: &mut Item, again: Item) {
    if again.docs.is_some() || item.declarations().all(|o| o.docs.is_none()) {
        *item = again;
    }
}

/// Whether `statement` is a function with a body: after others of its
/// name, their implementation.
fn has_body(statement: &Statement<'_>) -> bool {
    let of = |d: &Declaration<'_>| match d {
        Declaration::FunctionDeclaration(f) => f.body.is_some(),
        _ => false,
    };
    match statement {
        Statement::ExportDeclaration(e) => of(&e.declaration),
        Statement::ExportDefaultDeclaration(e) => matches!(
            &e.declaration,
            ExportDefaultDeclarationKind::FunctionDeclaration(f) if f.body.is_some()
        ),
        other => other.as_declaration().is_some_and(of),
    }
}

/// Gives `item` the doc comment of `other` if it has none.
fn take_docs(item: &mut Item, other: &mut Item) {
    if item.docs.is_none() {
        item.docs = other.docs.take();
        item.docs_map = std::mem::take(&mut other.docs_map);
        item.docs_nodes = std::mem::take(&mut other.docs_nodes);
    }
}

/// Gives two declarations of one item the members of both, and the bases.
fn merge(first: &mut Item, later: &mut Item) {
    // What a less visible declaration adds is no more visible than it.
    for one in [&mut *first, &mut *later] {
        for member in &mut one.members {
            member.visibility = member.visibility.min_with(one.visibility);
            for overload in &mut member.overloads {
                overload.visibility = overload.visibility.min_with(one.visibility);
            }
        }
    }
    let mut members = std::mem::take(&mut first.members);
    for mut member in std::mem::take(&mut later.members) {
        if first.kind != later.kind {
            // Index signatures are items of their own; a property of both
            // is the class's.
            let same = members.iter_mut().find(|m| {
                m.path == member.path && !m.kind.is_callable() && !member.kind.is_callable()
            });
            match same {
                Some(same) if member.name() != INDEX => {
                    if later.kind == ItemKind::Class {
                        std::mem::swap(same, &mut member);
                    }
                    take_docs(same, &mut member);
                }
                _ => add_member(&mut members, member),
            }
        } else if first.kind == ItemKind::Interface && member.name() == INDEX {
            // Index signatures are items of their own, though they share a
            // name.
            members.push(member);
        } else {
            declare(&mut members, member);
        }
    }
    first.members.clone_from(&members);
    later.members = members;
    // The bases of a less visible declaration are not shown.
    if first.visibility != later.visibility {
        return;
    }
    if first.kind != later.kind {
        // A class is also what the interfaces of its name extend.
        let (class, interface) = if first.kind == ItemKind::Class {
            (first, later)
        } else {
            (later, first)
        };
        for base in &interface.bases {
            if class.bases.contains(base) {
                continue;
            }
            class.bases.push(base.clone());
            if let Some(text) = class.signature.as_mut().and_then(|s| s.text.as_mut()) {
                let before = if text.contains(" implements ") {
                    ", "
                } else {
                    " implements "
                };
                text.push_str(before);
                text.push_str(base);
            }
        }
    } else if first.kind == ItemKind::Interface {
        let mut bases = first.bases.clone();
        for base in &later.bases {
            if !bases.contains(base) {
                bases.push(base.clone());
            }
        }
        for one in [first, later] {
            let generics = one.signature.take().map_or_else(Vec::new, |s| s.generics);
            one.signature = Some(interface_signature(one.name(), generics, &bases));
            one.bases.clone_from(&bases);
        }
    }
}

/// The signature `interface Name<T> extends A, B`.
fn interface_signature(name: &str, generics: Vec<String>, bases: &[String]) -> Signature {
    let mut text = format!("interface {name}{}", angle(&generics));
    if !bases.is_empty() {
        text.push_str(&format!(" extends {}", bases.join(", ")));
    }
    Signature {
        generics,
        text: Some(text),
        ..Signature::default()
    }
}

trait MinWith {
    fn min_with(self, other: Visibility) -> Visibility;
}

impl MinWith for Visibility {
    /// The less visible of two.
    fn min_with(self, other: Visibility) -> Visibility {
        let rank = |v: Visibility| match v {
            Visibility::Public => 0,
            Visibility::Protected => 1,
            Visibility::Internal => 2,
            Visibility::Private => 3,
        };
        if rank(self) >= rank(other) {
            self
        } else {
            other
        }
    }
}

fn key_name(key: &PropertyKey<'_>, cx: &Cx<'_>) -> Option<String> {
    if let PropertyKey::PrivateIdentifier(p) = key {
        return Some(format!("#{}", p.name));
    }
    match key.static_name() {
        Some(name) => name.as_str().map(str::to_owned),
        None => Some(format!("[{}]", cx.flat(key.span()))),
    }
}

pub(crate) fn binding_name<'a>(pattern: &'a BindingPattern<'a>) -> Option<&'a str> {
    pattern.get_identifier_name().map(|n| n.as_str())
}

pub(crate) fn export_name(name: &ModuleExportName<'_>) -> String {
    match name {
        ModuleExportName::IdentifierName(n) => n.name.to_string(),
        ModuleExportName::IdentifierReference(n) => n.name.to_string(),
        ModuleExportName::StringLiteral(s) => s.value.as_str().unwrap_or_default().to_owned(),
    }
}

/// `text` without the indentation its lines after the first share.
fn dedent(text: &str) -> String {
    let indent = text
        .lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    let mut out: Vec<&str> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        out.push(if i == 0 {
            line
        } else {
            line.get(indent..).unwrap_or(line.trim_start())
        });
    }
    // Indent continuation lines by two spaces under `type X =`.
    out.iter()
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                (*l).to_owned()
            } else {
                format!("  {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn angle(generics: &[String]) -> String {
    if generics.is_empty() {
        String::new()
    } else {
        format!("<{}>", generics.join(", "))
    }
}
