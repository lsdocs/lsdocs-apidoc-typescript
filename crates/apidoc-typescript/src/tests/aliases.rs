//! Re-exports through `paths` of a `tsconfig.json` and `imports` of a
//! `package.json`.

use serde_json::json;

use super::{Entry, Found, Visibility, extract, site};

/// What the project `files` has, `src/index.ts` being `pkg`.
fn package(label: &str, files: &[(&str, &str)]) -> Found {
    let dir = site(&format!("alias-{label}"), files);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let entries: Vec<Entry> =
        serde_json::from_value(json!([{"path": "src/index.ts", "module": "pkg"}])).unwrap();
    let found = extract(&entries, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    found
}

/// The names of what `found` documents in full in its only module, sorted.
fn names(found: &Found) -> Vec<&str> {
    let members = found.items[0].members.iter();
    let mut names: Vec<&str> = members
        .filter(|m| m.reexport_of.is_none() && m.visibility == Visibility::Public)
        .map(|m| m.name())
        .collect();
    names.sort_unstable();
    names
}

/// Checks that `index` of a project of `files` too exports `A` in full.
fn finds_a(label: &str, index: &str, files: &[(&str, &str)]) {
    let files = [&[("src/index.ts", index)], files].concat();
    let found = package(label, &files);
    assert_eq!(
        names(&found),
        ["A"],
        "{label}: {:?}",
        found.items[0].members
    );
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
}

const A: &str = "export class A {}\n";

#[test]
fn paths_of_a_tsconfig() {
    // With comments and trailing commas, as TypeScript allows.
    let config = "\u{feff}{\n  // Ours: \"x\"\n  \"compilerOptions\": {\n    /* \"paths\": {}, */\n    \"paths\": { \"@/*\": [\"./src/*\"], \"url\": [\"a//b\", ], },\n  },\n}\n";
    for (label, specifier) in [("stem", "@/a"), ("js", "@/a.js"), ("ts", "@/a.ts")] {
        let index = format!("export * from \"{specifier}\";\n");
        finds_a(label, &index, &[("tsconfig.json", config), ("src/a.ts", A)]);
    }
    finds_a(
        "import",
        "import { A } from \"@/a\";\nexport { A };\n",
        &[("tsconfig.json", config), ("src/a.ts", A)],
    );
    finds_a(
        "directory",
        "export * from \"@/a\";\n",
        &[("tsconfig.json", config), ("src/a/index.ts", A)],
    );
    // An alias in the file an alias leads to.
    finds_a(
        "chain",
        "export * from \"@/b/c\";\n",
        &[
            ("tsconfig.json", config),
            ("src/b/c.ts", "export { A } from \"@/a\";\n"),
            ("src/a.ts", A),
        ],
    );
}

/// The pattern with the longest start counts, one without `*` first, and
/// its targets in order.
#[test]
fn which_pattern_counts() {
    let config = r##"{"compilerOptions": {"paths": {
        "*": ["./no/*"],
        "@/*": ["./no/*"],
        "@/lib/*": ["./missing/*", "./lib/*", "./no/*"],
        "@/lib/exact": ["./lib/a"],
        "~*.gen": ["./lib/*"]
    }}}"##;
    let files = [
        ("tsconfig.json", config),
        ("lib/a.ts", A),
        ("no/a.ts", "export class No {}\n"),
        ("no/exact.ts", "export class No {}\n"),
        ("lib/exact.ts", "export class No {}\n"),
        ("no/lib/a.ts", "export class No {}\n"),
    ];
    for (i, specifier) in ["@/lib/a", "@/lib/exact", "~a.gen"].iter().enumerate() {
        let index = format!("export * from \"{specifier}\";\n");
        finds_a(&format!("pattern-{i}"), &index, &files);
    }
}

#[test]
fn configs_that_extend_others() {
    let index = "export * from \"@/a\";\n";
    let base = r#"{"compilerOptions": {"paths": {"@/*": ["../src/*"]}}}"#;
    // From the directory of the config that has them.
    for (label, extends) in [
        ("name", "\"./config/base\""),
        ("list", "[\"./config/base.json\", \"./config/other.json\"]"),
    ] {
        let config = format!("{{\"extends\": {extends}}}");
        finds_a(
            &format!("extends-{label}"),
            index,
            &[
                ("tsconfig.json", &config),
                ("config/base.json", base),
                (
                    "config/other.json",
                    r#"{"extends": "../tsconfig.json", "compilerOptions": {"strict": true}}"#,
                ),
                ("src/a.ts", A),
            ],
        );
    }
    // Its own come first, and `${configDir}` is the first config's.
    finds_a(
        "extends-own",
        index,
        &[
            (
                "tsconfig.json",
                r#"{"extends": "./config/base.json", "compilerOptions": {"paths": {"@/*": ["./lib/*"]}}}"#,
            ),
            ("config/base.json", base),
            ("lib/a.ts", A),
            ("src/a.ts", "export class No {}\n"),
        ],
    );
    finds_a(
        "config-dir",
        index,
        &[
            ("tsconfig.json", r#"{"extends": "./config/base.json"}"#),
            (
                "config/base.json",
                r#"{"compilerOptions": {"paths": {"@/*": ["${configDir}/src/*"]}}}"#,
            ),
            ("src/a.ts", A),
        ],
    );
}

#[test]
fn a_base_url() {
    let with_paths = r#"{"compilerOptions": {"baseUrl": "./src", "paths": {"@/*": ["lib/*"]}}}"#;
    let files = [("tsconfig.json", with_paths), ("src/lib/a.ts", A)];
    finds_a("base-paths", "export * from \"@/a\";\n", &files);
    finds_a("base", "export * from \"lib/a\";\n", &files);
}

/// The config of a project with several leaves it to those it refers to.
#[test]
fn referenced_configs() {
    for (label, path) in [("file", "./tsconfig.app.json"), ("directory", "./app")] {
        let config = format!(
            "{{\"files\": [], \"references\": [{{\"path\": \"./tsconfig.node.json\"}}, {{\"path\": \"{path}\"}}]}}"
        );
        finds_a(
            &format!("references-{label}"),
            "export * from \"@/a\";\n",
            &[
                ("tsconfig.json", &config),
                ("tsconfig.node.json", "{}"),
                (
                    "tsconfig.app.json",
                    r#"{"compilerOptions": {"paths": {"@/*": ["./src/*"]}}}"#,
                ),
                (
                    "app/tsconfig.json",
                    r#"{"compilerOptions": {"paths": {"@/*": ["../src/*"]}}}"#,
                ),
                ("src/a.ts", A),
            ],
        );
    }
}

/// The nearest config is a file's, a `jsconfig.json` where there is no
/// `tsconfig.json`.
#[test]
fn nearest_config() {
    let index = "export * from \"@/a\";\n";
    let far = r#"{"compilerOptions": {"paths": {"@/*": ["./no/*"]}}}"#;
    let near = r#"{"compilerOptions": {"paths": {"@/*": ["./*"]}}}"#;
    finds_a(
        "nearest",
        index,
        &[
            ("tsconfig.json", far),
            ("src/jsconfig.json", near),
            ("src/a.js", A),
            ("no/a.ts", "export class No {}\n"),
        ],
    );
}

#[test]
fn imports_of_a_package() {
    let config = r##"{"name": "pkg", "imports": {
        "#lib/*": "./src/*.js",
        "#a": {"types": null, "node": {"import": "./src/missing.js"}, "default": ["./src/a.js"]},
        "#dep": "dep"
    }}"##;
    let files = [
        ("package.json", config),
        ("src/a.ts", A),
        ("dep.ts", "export class D {}\n"),
    ];
    finds_a("imports-pattern", "export * from \"#lib/a\";\n", &files);
    finds_a("imports-conditions", "export { A } from \"#a\";\n", &files);
    // `paths` may have such a name too.
    finds_a(
        "imports-paths",
        "export * from \"#b\";\n",
        &[
            ("package.json", config),
            (
                "tsconfig.json",
                r##"{"compilerOptions": {"paths": {"#b": ["./src/a"]}}}"##,
            ),
            ("src/a.ts", A),
        ],
    );
    let found = package(
        "imports-dep",
        &[
            &[("src/index.ts", "export { D } from \"#dep\";\n")],
            &files[..],
        ]
        .concat(),
    );
    assert!(names(&found).is_empty());
}

/// Packages stay packages, also those `paths` gives the types of.
#[test]
fn packages_are_not_read() {
    let config = r#"{"compilerOptions": {"paths": {"react": ["./node_modules/@types/react"], "*": ["./types/*"]}}}"#;
    let found = package(
        "packages",
        &[
            ("tsconfig.json", config),
            (
                "src/index.ts",
                "export { R } from \"react\";\nexport { V } from \"vue\";\n",
            ),
            (
                "node_modules/@types/react/index.d.ts",
                "export class R {}\n",
            ),
        ],
    );
    assert!(names(&found).is_empty(), "{:?}", found.items);
    let text = |i: usize| {
        let signature = found.items[0].members[i].signature.as_ref().unwrap();
        signature.text.as_deref().unwrap()
    };
    assert_eq!(text(0), "export { R } from \"react\"");
    assert_eq!(text(1), "export { V } from \"vue\"");
}

/// What a later build has to look at again: the configs, those that would
/// come before them, and files that are not there yet.
#[test]
fn files_that_decide() {
    let found = package(
        "decide",
        &[
            ("src/index.ts", "export * from \"@/later\";\n"),
            (
                "tsconfig.json",
                r#"{"extends": "./base", "references": [{"path": "./app"}]}"#,
            ),
            (
                "base.json",
                r#"{"compilerOptions": {"paths": {"@/*": ["./lib/*"]}}}"#,
            ),
        ],
    );
    for file in [
        "src/tsconfig.json",
        "src/jsconfig.json",
        "tsconfig.json",
        "base.json",
        "app/tsconfig.json",
        "lib/later.ts",
        "lib/later/index.ts",
    ] {
        assert!(
            found.files.iter().any(|f| f == file),
            "no {file}: {:?}",
            found.files
        );
    }
    let found = package(
        "decide-package",
        &[
            ("src/index.ts", "export * from \"#x\";\n"),
            ("package.json", "{}"),
        ],
    );
    for file in ["src/package.json", "package.json"] {
        assert!(
            found.files.iter().any(|f| f == file),
            "no {file}: {:?}",
            found.files
        );
    }
    // Nothing of them where only files next to each other are named.
    let found = package(
        "decide-none",
        &[
            ("src/index.ts", "import \"@/x\";\nexport * from \"./a\";\n"),
            ("src/a.ts", A),
        ],
    );
    assert!(
        !found.files.iter().any(|f| f.ends_with(".json")),
        "{:?}",
        found.files
    );
}

/// A config that cannot be read is said once.
#[test]
fn a_broken_config() {
    let found = package(
        "broken",
        &[
            (
                "src/index.ts",
                "export * from \"@/a\";\nexport * from \"@/b\";\n",
            ),
            ("tsconfig.json", "{\"compilerOptions\": {"),
        ],
    );
    let said: Vec<&str> = found.diagnostics.iter().map(|d| &*d.message).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("tsconfig.json"), "{said:?}");
}
