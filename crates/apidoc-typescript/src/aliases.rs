//! What specifiers that are neither relative nor a package's name lead to:
//! `paths` and `baseUrl` of a `tsconfig.json`, and `imports` of a
//! `package.json`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::imports;

/// The strings of a JSON value, in order: a target, a list of some, or
/// some by condition.
#[derive(Debug, Clone, Default)]
struct Strings(Vec<String>);

impl<'de> Deserialize<'de> for Strings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read;
        impl<'de> Visitor<'de> for Read {
            type Value = Strings;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a path, or several")
            }

            fn visit_str<E>(self, text: &str) -> Result<Strings, E> {
                Ok(Strings(vec![text.to_owned()]))
            }

            fn visit_unit<E>(self) -> Result<Strings, E> {
                Ok(Strings::default())
            }

            fn visit_bool<E>(self, _: bool) -> Result<Strings, E> {
                Ok(Strings::default())
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Strings, A::Error> {
                let mut out = Strings::default();
                while let Some(Strings(more)) = seq.next_element()? {
                    out.0.extend(more);
                }
                Ok(out)
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Strings, A::Error> {
                let mut out = Strings::default();
                while let Some((_, Strings(more))) = map.next_entry::<IgnoredAny, Strings>()? {
                    out.0.extend(more);
                }
                Ok(out)
            }
        }
        deserializer.deserialize_any(Read)
    }
}

/// A `tsconfig.json`, as far as it matters here.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct TsConfig {
    extends: Strings,
    compiler_options: Option<Options>,
    references: Option<Vec<Reference>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Options {
    #[serde(deserialize_with = "given")]
    base_url: Option<Option<String>>,
    #[serde(deserialize_with = "given")]
    paths: Option<Option<BTreeMap<String, Strings>>>,
}

/// What an option is given as, `null` too: it takes back what a config that
/// is extended says.
fn given<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

#[derive(Debug, Deserialize)]
struct Reference {
    path: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Package {
    imports: Option<BTreeMap<String, Strings>>,
}

/// Where the targets of patterns are, by pattern.
#[derive(Debug, Clone, Default)]
struct Patterns {
    /// The directory they are relative to.
    dir: PathBuf,
    targets: BTreeMap<String, Strings>,
}

impl Patterns {
    /// The paths `specifier` stands for, in order, from `dir` if that is
    /// another directory; `None` if no pattern has it.
    fn of(&self, specifier: &str, dir: Option<&Path>) -> Option<Vec<PathBuf>> {
        let (star, Strings(targets)) = match self.targets.get(specifier) {
            Some(targets) => ("", targets),
            None => self
                .targets
                .iter()
                .filter_map(|(pattern, targets)| {
                    let (start, end) = pattern.split_once('*')?;
                    let star = specifier.strip_prefix(start)?.strip_suffix(end)?;
                    Some((start.len(), star, targets))
                })
                .max_by_key(|(start, ..)| *start)
                .map(|(_, star, targets)| (star, targets))?,
        };
        let dir = dir.unwrap_or(&self.dir);
        let paths = targets.iter().map(|target| target.replace('*', star));
        Some(paths.filter_map(|path| below(dir, &path)).collect())
    }
}

/// `path` from `dir`, unless it is a package's: what one has is not of this
/// project.
fn below(dir: &Path, path: &str) -> Option<PathBuf> {
    let of_package = path.split(['/', '\\']).any(|part| part == "node_modules");
    (!of_package).then(|| dir.join(path))
}

/// What a `tsconfig.json` says, with those it extends.
#[derive(Debug, Clone, Default)]
struct Scope {
    base_url: Option<PathBuf>,
    paths: Option<Patterns>,
}

impl Scope {
    /// The paths `specifier` stands for, in order.
    fn of(&self, specifier: &str) -> Vec<PathBuf> {
        let base = self.base_url.as_deref();
        let found = self.paths.as_ref().and_then(|p| p.of(specifier, base));
        found.unwrap_or_else(|| {
            let path = base.and_then(|dir| below(dir, specifier));
            path.into_iter().collect()
        })
    }
}

/// The configs that decide for the files of a directory.
#[derive(Debug, Default)]
pub(crate) struct Configs {
    /// The nearest `tsconfig.json`, and those it refers to.
    scopes: Vec<Scope>,
    /// The `imports` of the nearest `package.json`.
    imports: Patterns,
    /// The files that were read, and those that would have been, had they
    /// been there.
    pub files: Vec<PathBuf>,
    /// Those that could not be read, and why.
    pub problems: Vec<(PathBuf, String)>,
}

impl Configs {
    /// Reads the JSON file at `path`; `None` if it is not there or not
    /// readable.
    fn read<T: for<'de> Deserialize<'de>>(&mut self, path: &Path) -> Option<T> {
        self.files.push(path.to_path_buf());
        if !path.is_file() {
            return None;
        }
        let read = std::fs::read_to_string(path).map_err(|e| e.to_string());
        let read = read.and_then(|text| {
            let text = plain(&text);
            let text = if text.trim().is_empty() { "{}" } else { &text };
            serde_json::from_str(text).map_err(|e| e.to_string())
        });
        match read {
            Ok(value) => Some(value),
            Err(e) => {
                self.problems.push((path.to_path_buf(), e));
                None
            }
        }
    }

    /// Reads the `tsconfig.json` of the files in `dir`.
    fn read_tsconfig(&mut self, dir: &Path) {
        let Some(path) = self.nearest(dir, &["tsconfig.json", "jsconfig.json"]) else {
            return;
        };
        // Those it refers to after it, and what they refer to.
        let mut configs = vec![path];
        let mut seen = BTreeSet::new();
        while let Some(path) = configs.pop() {
            if !seen.insert(imports::absolute(&path)) {
                continue;
            }
            let dir = dir_of(&path);
            let (scope, references) = self.scope(&path, dir, &mut Vec::new());
            self.scopes.push(scope);
            configs.extend(references.iter().rev().map(|to| {
                let to = dir.join(&to.path);
                if to.extension().is_some_and(|e| e == "json") {
                    to
                } else {
                    to.join("tsconfig.json")
                }
            }));
        }
    }

    /// Reads the `package.json` of the files in `dir`.
    fn read_package(&mut self, dir: &Path) {
        if let Some(path) = self.nearest(dir, &["package.json"]) {
            let package: Package = self.read(&path).unwrap_or_default();
            let mut targets = package.imports.unwrap_or_default();
            for Strings(targets) in targets.values_mut() {
                targets.retain(|t| t.starts_with("./")); // Others are packages.
            }
            self.imports = Patterns {
                dir: dir_of(&path).to_path_buf(),
                targets,
            };
        }
    }

    /// The first file called one of `names` in `dir` or above it, in the
    /// repository.
    fn nearest(&mut self, dir: &Path, names: &[&str]) -> Option<PathBuf> {
        for dir in dir.ancestors() {
            for name in names {
                let path = dir.join(name);
                if path.is_file() {
                    return Some(path);
                }
                self.files.push(path);
            }
            if dir.join(".git").exists() {
                break;
            }
        }
        None
    }

    /// What the config at `path` says, and which ones it refers to. `first`
    /// is the directory of the one that is asked for, and `open` has those
    /// extending this one.
    fn scope(
        &mut self,
        path: &Path,
        first: &Path,
        open: &mut Vec<PathBuf>,
    ) -> (Scope, Vec<Reference>) {
        let mut scope = Scope::default();
        let key = PathBuf::from(imports::absolute(path));
        if open.contains(&key) {
            return (scope, Vec::new());
        }
        let config: TsConfig = self.read(path).unwrap_or_default();
        let dir = dir_of(path);
        open.push(key);
        for other in &config.extends.0 {
            // One of a package has no paths of this project.
            if !(other.starts_with('.') || Path::new(other).is_absolute()) {
                continue;
            }
            let mut other = dir.join(other);
            if !other.is_file() && other.extension().is_none_or(|e| e != "json") {
                self.files.push(other.clone());
                other.as_mut_os_string().push(".json");
            }
            let (other, _) = self.scope(&other, first, open);
            scope.base_url = other.base_url.or(scope.base_url);
            scope.paths = other.paths.or(scope.paths);
        }
        open.pop();
        let options = config.compiler_options.unwrap_or_default();
        let here = |path: &str| match path.strip_prefix("${configDir}") {
            Some(rest) => first.join(rest.trim_start_matches('/')),
            None => dir.join(path),
        };
        if let Some(base) = &options.base_url {
            scope.base_url = base.as_deref().map(here);
        }
        if let Some(mut paths) = options.paths {
            for target in paths
                .iter_mut()
                .flat_map(BTreeMap::values_mut)
                .flat_map(|t| &mut t.0)
            {
                if target.starts_with("${configDir}") {
                    *target = here(target).to_string_lossy().into_owned();
                }
            }
            scope.paths = paths.map(|targets| Patterns {
                dir: dir.to_path_buf(),
                targets,
            });
        }
        (scope, config.references.unwrap_or_default())
    }
}

/// The directory of the file `path`.
fn dir_of(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// `text`, JSON as `tsconfig.json` has it, without its comments and the
/// commas before a closing bracket.
fn plain(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}');
    let mut out = String::with_capacity(text.len());
    // Where the last comma is, if only space came after it.
    let mut comma = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let length = match c {
            '"' => {
                let mut escaped = false;
                let end = rest[1..].find(|c| {
                    let ends = c == '"' && !escaped;
                    escaped = c == '\\' && !escaped;
                    ends
                });
                end.map_or(rest.len(), |end| end + 2)
            }
            '/' if rest.starts_with("//") => {
                rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
                continue;
            }
            '/' if rest.starts_with("/*") => {
                let end = rest[2..].find("*/").map_or(rest.len(), |end| end + 4);
                // Lines stay, for the place of a problem.
                out.extend(rest[..end].chars().filter(|c| *c == '\n'));
                rest = &rest[end..];
                continue;
            }
            c => c.len_utf8(),
        };
        match c {
            ',' => comma = Some(out.len()),
            '}' | ']' => {
                if let Some(at) = comma.take() {
                    out.replace_range(at..=at, " ");
                }
            }
            c if c.is_whitespace() => {}
            _ => comma = None,
        }
        out.push_str(&rest[..length]);
        rest = &rest[length..];
    }
    out
}

/// Finds the files specifiers name.
#[derive(Debug, Default)]
pub(crate) struct Specifiers {
    /// By directory, and whether a `package.json` decides too.
    configs: RefCell<BTreeMap<(PathBuf, bool), Rc<Configs>>>,
    /// The file each path an alias stands for is, if one is.
    known: RefCell<BTreeMap<PathBuf, Option<PathBuf>>>,
}

impl Specifiers {
    /// The configs that decide what `specifier`, written in `file`, is;
    /// `None` for a relative one.
    pub fn configs(&self, file: &Path, specifier: &str) -> Option<Rc<Configs>> {
        if imports::is_relative(specifier) {
            return None;
        }
        let dir = PathBuf::from(imports::absolute(dir_of(file)));
        let is_import = specifier.starts_with('#');
        let mut configs = self.configs.borrow_mut();
        let configs = configs
            .entry((dir, is_import))
            .or_insert_with_key(|(dir, _)| {
                let mut configs = Configs::default();
                configs.read_tsconfig(dir);
                if is_import {
                    configs.read_package(dir);
                }
                Rc::new(configs)
            });
        Some(Rc::clone(configs))
    }

    /// The paths `specifier`, written in `file`, stands for, in order. An
    /// extension may be missing.
    fn paths(&self, file: &Path, specifier: &str) -> Vec<PathBuf> {
        let Some(configs) = self.configs(file, specifier) else {
            return vec![dir_of(file).join(specifier)];
        };
        let of_scopes = configs.scopes.iter().flat_map(|s| s.of(specifier));
        let mut out: Vec<PathBuf> = of_scopes.collect();
        out.extend(configs.imports.of(specifier, None).unwrap_or_default());
        out
    }

    /// The files `specifier`, written in `file`, may name, the first of
    /// which there is being the one; none for a package.
    pub fn candidates(&self, file: &Path, specifier: &str) -> Vec<PathBuf> {
        let paths = self.paths(file, specifier);
        paths.iter().flat_map(|p| imports::sources(p)).collect()
    }

    /// The source file `specifier` (`./shapes.js`, `@/shapes`) names,
    /// written in `file`; `None` for a package.
    pub fn file_of(&self, file: &Path, specifier: &str) -> Option<PathBuf> {
        let is_there = |path: PathBuf| {
            let mut known = self.known.borrow_mut();
            let find = |path: &PathBuf| imports::sources(path).into_iter().find(|p| p.is_file());
            known.entry(path).or_insert_with_key(find).clone()
        };
        self.paths(file, specifier).into_iter().find_map(is_there)
    }
}
