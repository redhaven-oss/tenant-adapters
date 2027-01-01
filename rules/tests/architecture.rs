//! Rules for the shape of each adapter and of the repository, read from their syntax and their
//! manifests. Each rule runs over each adapter. Each failure says how to fix it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::{LineColumn, TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Item, UseTree};

/// One adapter: its folder of `adapters/`, the crate of the package that it adapts, its modules
/// from the bottom layer up, and the framework's surfaces that only some of its modules use.
struct Adapter {
    folder: &'static str,
    adapts: &'static str,
    /// A module uses only the modules below it.
    layers: &'static [&'static str],
    /// Each surface, with the only modules that use it, and what the others do instead. The
    /// surfaces of `SURFACES` hold for each adapter too.
    surfaces: &'static [(&'static str, &'static [&'static str], &'static str)],
}

/// Each adapter. A new adapter adds its entry here.
const ADAPTERS: &[Adapter] = &[
    Adapter {
        folder: "spatie-activitylog",
        adapts: "spatie-laravel-activitylog",
        layers: &["error", "tenant", "model", "query", "schema"],
        surfaces: &[
            (
                "spatie_activitylog",
                &["model", "query"],
                "Only `src/model.rs` and `src/query.rs` reach Spatie's crate: its `ActivityRecord`, \
                 and its `Activity`. Give the other modules plain values.",
            ),
            (
                "laravel::db",
                &["model", "query", "schema"],
                "Only `src/model.rs`, `src/query.rs`, and `src/schema.rs` reach the database: the \
                 insert and the clean, the read, and the migration. Add what you need to one of \
                 them, and give the other modules plain values, such as the tenant's ID.",
            ),
            (
                "laravel::config",
                &[],
                "No module of src/ reads the application's config. The adapter has no config of \
                 its own.",
            ),
        ],
    },
    Adapter {
        folder: "spatie-medialibrary",
        adapts: "spatie-laravel-medialibrary",
        layers: &[
            "error",
            "tenant",
            "models",
            "paths",
            "repository",
            "schema",
            "library",
        ],
        surfaces: &[
            (
                "spatie_medialibrary",
                &["models", "paths", "repository", "library"],
                "Only `src/models.rs`, `src/paths.rs`, `src/repository.rs`, and `src/library.rs` \
                 reach Spatie's crate: its traits, and its library. Give the other modules plain \
                 values.",
            ),
            (
                "laravel::db",
                &["models", "repository", "schema"],
                "Only `src/models.rs`, `src/repository.rs`, and `src/schema.rs` reach the \
                 database: the models' queries, the repository's statements, and the migration. \
                 Add what you need to one of them, and give the other modules plain values, such \
                 as the tenant's ID.",
            ),
            (
                "laravel::config",
                &[],
                "No module of src/ reads the application's config. The adapter has no config of \
                 its own.",
            ),
        ],
    },
    Adapter {
        folder: "spatie-permission",
        adapts: "spatie-laravel-permission",
        layers: &["error", "tenant", "models", "helpers", "schema"],
        surfaces: &[
            (
                "spatie_permission",
                &["models", "helpers", "schema"],
                "Only `src/models.rs`, `src/helpers.rs`, and `src/schema.rs` reach Spatie's crate: \
             its traits, its registrar, and its migration. Give the other modules plain values.",
            ),
            (
                "laravel::db",
                &["models", "schema"],
                "Only `src/models.rs` and `src/schema.rs` reach the database: the models' queries and \
             the migration. Add what you need to one of them, and give the other modules plain \
             values, such as the tenant's ID.",
            ),
            (
                "laravel::config",
                &["schema"],
                "Only `src/schema.rs` reads the application's config: whether Spatie's config has \
                 teams. The adapter has no config of its own.",
            ),
        ],
    },
    Adapter {
        folder: "spatie-tags",
        adapts: "spatie-laravel-tags",
        layers: &["error", "tenant", "model", "assignments", "query", "schema"],
        surfaces: &[
            (
                "spatie_tags",
                &["model", "assignments", "query", "schema"],
                "Only `src/model.rs`, `src/assignments.rs`, `src/query.rs`, and `src/schema.rs` \
                 reach Spatie's crate: its `TagModel`, its `Taggable`, its `TagQuery`, and its \
                 migration. Give the other modules plain values.",
            ),
            (
                "laravel::db",
                &["model", "assignments", "query", "schema"],
                "Only `src/model.rs`, `src/assignments.rs`, `src/query.rs`, and `src/schema.rs` \
                 reach the database: the model's reads and writes, the assignments, the filters, \
                 and the migration. Give the other modules plain values, such as the tenant's ID.",
            ),
            (
                "laravel::config",
                &["model"],
                "Only `src/model.rs` reads the application's config: the table of assignments, \
                 from Spatie's config. The adapter has no config of its own.",
            ),
        ],
    },
    Adapter {
        folder: "spatie-webhook-client",
        adapts: "spatie-laravel-webhook-client",
        layers: &["error", "tenant", "model", "schema"],
        surfaces: &[
            (
                "spatie_laravel_webhook_client",
                &["model"],
                "Only `src/model.rs` reaches Spatie's crate: its `WebhookCallModel`, and its \
                 `WebhookCall`. Give the other modules plain values.",
            ),
            (
                "laravel::db",
                &["model", "schema"],
                "Only `src/model.rs` and `src/schema.rs` reach the database: the calls' reads and \
                 writes, and the migration. Give the other modules plain values, such as the \
                 tenant's ID.",
            ),
            (
                "laravel::config",
                &[],
                "No module of src/ reads the application's config. The adapter has no config of \
                 its own.",
            ),
        ],
    },
];

/// The surfaces of each adapter, with the only modules that use each one, and what the others do
/// instead.
const SURFACES: &[(&str, &[&str], &str)] = &[
    (
        "redhaven_tenant_contract",
        &["tenant"],
        "Only `src/tenant.rs` reads `redhaven-tenant-contract`: where the work is, and whether the program \
         has a tenancy package. Add what you need to it, and give the other modules its `Tenant`.",
    ),
    (
        "laravel::context",
        &[],
        "No module of src/ reads the framework's context. Call helpers of the framework, which \
         find the context themselves.",
    ),
    (
        "laravel_database",
        &[],
        "`laravel_database` is the framework's own crate, outside its public API, so a release can \
         change it. No module of src/ uses it. Build what you need from the public API of \
         `laravel`.",
    ),
];

/// The tests that each adapter has, beside its `src/`: each the same kind of test as the others'.
const TESTS: [(&str, &str); 5] = [
    (
        "tests/no_tenancy.rs",
        "a program without a tenancy package: it names the adapter's tenant tables, and the \
         adapter works in a tenant, in central, and outside both, as the adapted package alone",
    ),
    (
        "tests/tenants.rs",
        "a program with a tenancy package: each tenant's rows stay apart, and a delete of a \
         tenant's rows of the tenant tables removes each row of the tenant",
    ),
    (
        "tests/tenant_tables.rs",
        "each table that the adapter creates is a tenant table, or each of its rows goes with a \
         row of one",
    ),
    (
        "tests/production.rs",
        "applications in the `production` environment, on databases of their own, whose writers \
         commit",
    ),
    (
        "tests/lifecycle.rs",
        "a Stateright model of one tenant's rows through create, work, and delete, with a crash \
         at any step, with its `AWAITS` and `OUTSIDE_THE_MODEL`",
    ),
];

/// The folders and files of the repository's root that are no tool: the packages, the build, and
/// what a reader of the repository opens. Each other one is a tool, which each adapter's `exclude`
/// names.
const NO_TOOL: [&str; 10] = [
    ".git",
    ".gitignore",
    "Cargo.lock",
    "Cargo.toml",
    "LICENSE",
    "README.md",
    "adapters",
    "rules",
    "target",
    "with-tenantry",
];

/// The dependencies of a new application of `laravel/rust` that an example can name. A README
/// doesn't tell an application to add them.
const IN_A_NEW_APPLICATION: [&str; 3] = ["laravel-rust", "serde", "serde_json"];

/// The files and folders of an adapter's folder: its package. Anything else there would be
/// published with it.
const IN_AN_ADAPTER: [&str; 4] = ["Cargo.toml", "README.md", "src", "tests"];

#[test]
fn each_folder_of_adapters_is_an_adapter_of_the_rules() {
    let folders: BTreeSet<String> = fs::read_dir(root().join("adapters"))
        .expect("adapters/ is readable")
        .map(|entry| {
            let entry = entry.expect("adapters/ is readable");
            entry.file_name().to_string_lossy().into_owned()
        })
        .collect();
    let listed: BTreeSet<String> = ADAPTERS
        .iter()
        .map(|adapter| adapter.folder.to_owned())
        .collect();
    let members = members();
    let mut broken = Vec::new();
    for folder in folders.difference(&listed) {
        broken.push(format!(
            "adapters/{folder} has no entry in `ADAPTERS` of rules/tests/architecture.rs. Add one, \
             with the crate that it adapts, its modules from the bottom layer up, and the \
             surfaces that only some of its modules use."
        ));
    }
    for folder in listed.difference(&folders) {
        broken.push(format!(
            "`ADAPTERS` in rules/tests/architecture.rs has `{folder}`, and adapters/ has no such \
             folder. Remove the entry."
        ));
    }
    for folder in &folders {
        let member = format!("adapters/{folder}");
        if !members.contains(&member) {
            broken.push(format!(
                "adapters/{folder} isn't a member of the workspace. Add \"{member}\" to `members` \
                 and to `default-members` in Cargo.toml."
            ));
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_module_uses_only_the_modules_below_it() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let source = Source::read(adapter);
        let folder = adapter.folder;
        for module in source.modules.keys().filter(|module| *module != "lib") {
            if !adapter.layers.contains(&module.as_str()) {
                broken.push(format!(
                    "adapters/{folder}/src/{module}.rs has no layer. Add `{module}` to the \
                     `layers` of `{folder}` in rules/tests/architecture.rs, above every module \
                     that it uses."
                ));
            }
        }
        for ((from, to), line) in source.uses() {
            let layer = |module: &str| {
                let mut layers = adapter.layers.iter();
                layers
                    .position(|layer| *layer == module)
                    .unwrap_or(usize::MAX)
            };
            if layer(&to) > layer(&from) {
                let below = adapter.layers.get(..layer(&from)).unwrap_or_default();
                let fix = if below.is_empty() {
                    format!(
                        "`{from}` is the bottom layer. Move what it needs from `{to}` into \
                         `{from}`."
                    )
                } else {
                    format!(
                        "`{from}` uses only the modules below it: `{}`. Move what it needs from \
                         `{to}` down into one of them, or into `{from}`.",
                        below.join("`, `")
                    )
                };
                broken.push(format!(
                    "adapters/{folder}/src/{from}.rs:{line} uses `{to}`, which is above it. {fix}"
                ));
            }
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn only_its_owners_use_each_framework_surface() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let source = Source::read(adapter);
        for (module, paths) in &source.modules {
            for (path, line) in paths {
                let path = path.join("::");
                for (surface, owners, why) in SURFACES.iter().chain(adapter.surfaces) {
                    let on_surface = path == *surface || path.starts_with(&format!("{surface}::"));
                    if on_surface && !owners.contains(&module.as_str()) {
                        broken.push(format!(
                            "adapters/{}/src/{module}.rs:{line} uses `{surface}`. {why}",
                            adapter.folder
                        ));
                    }
                }
            }
        }
    }
    broken.dedup();

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn src_uses_no_item_that_the_framework_hides() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        for (module, paths) in &Source::read(adapter).modules {
            for (path, line) in paths {
                let hidden =
                    |segment: &String| segment.starts_with("__") || segment.ends_with("Internals");
                if path.iter().any(hidden) {
                    broken.push(format!(
                        "adapters/{}/src/{module}.rs:{line} uses `{}`. A name that starts with \
                         `__` or ends in `Internals` is outside the framework's public API, so a \
                         release can change it. Build what you need from the public API of \
                         `laravel`.",
                        adapter.folder,
                        path.join("::"),
                    ));
                }
            }
        }
    }
    broken.dedup();

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn the_library_has_no_comments() {
    let found = comments();

    assert!(
        found.is_empty(),
        "\nThe adapters' libraries have `//` comments:\n{}\nPut the fact of each comment in a \
         name, a type, an assert's message, or a test that fails without it. Then delete the \
         comment.\n",
        found.join("\n"),
    );
}

#[test]
fn private_items_have_no_docs() {
    let mut found = Vec::new();
    for (file, text) in library_files() {
        let mut docs = PrivateDocs::default();
        docs.visit_file(&syn::parse_file(&text).expect("a file of the library parses"));
        found.extend(docs.0.into_iter().map(|line| format!("{file}:{line}")));
    }

    assert!(
        found.is_empty(),
        "\nItems that aren't `pub` have doc lines:\n{}\nRustdoc shows no private item, so its doc \
         is a comment. Put the fact of each line in a name, a type, an assert's message, or a test \
         that fails without it. Then delete the line. Text that a derive reads, such as clap's \
         help, goes in its attribute: `#[arg(help = \"...\")]`.\n",
        found.join("\n"),
    );
}

#[test]
fn a_function_that_cargo_mutants_skips_holds_no_logic() {
    let mut found = Vec::new();
    for (file, text) in library_files() {
        let mut unmutated = Unmutated::default();
        unmutated.visit_file(&syn::parse_file(&text).expect("a file of the library parses"));
        found.extend(unmutated.found.into_iter().map(|((line, function), code)| {
            format!("{file}:{line} `{function}` holds {}", code.join(", "))
        }));
    }

    assert!(
        found.is_empty(),
        "\ncargo-mutants makes no mutant in a function named `new`, or in an `impl Default`. So \
         `scripts/mutants-in-diff` asks for no test of these lines:\n{}\nMove the logic into a \
         function with another name, and call that from `new` or from `default`. \
         cargo-mutants mutates it there, and a missed mutant names each line that no test checks.\n",
        found.join("\n"),
    );
}

#[test]
fn each_adapter_has_the_lints_of_the_library() {
    let lints = |text: &str| {
        let start = text.find("#![warn(").expect("the lints of the library");
        let end = start + text[start..].find(")]").expect("the end of the lints");
        text[start..end].to_owned()
    };
    let library = read("rules/src/lib.rs");
    let differ: Vec<_> = ADAPTERS
        .iter()
        .map(|adapter| format!("adapters/{}/src/lib.rs", adapter.folder))
        .filter(|lib| lints(&read(lib)) != lints(&library))
        .collect();

    assert!(
        differ.is_empty(),
        "\nThe lints at the top of {} differ from those of rules/src/lib.rs, the lints of each \
         adapter's library. Give each adapter the same list. A change to the list goes in \
         rules/src/lib.rs first.\n",
        differ.join(", "),
    );
}

#[test]
fn each_adapter_is_named_for_the_vendor_and_the_package_that_it_adapts() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let manifest = Manifest::of(&format!("adapters/{folder}"));
        let expected = format!("redhaven-tenant-{folder}");
        let vendor_and_package = folder.split_once('-').is_some_and(|(vendor, package)| {
            let part = |text: &str| {
                !text.is_empty()
                    && text
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            };
            part(vendor) && part(package)
        });
        if !vendor_and_package {
            broken.push(format!(
                "adapters/{folder} isn't named `<vendor>-<package>`, in lowercase, such as \
                 `spatie-permission`. Rename the folder for the vendor and the package that it \
                 adapts."
            ));
        }
        if manifest.name != expected {
            broken.push(format!(
                "adapters/{folder}/Cargo.toml names the crate `{}`. An adapter is named \
                 `redhaven-tenant-<vendor>-<package>`, for its folder: name it `{expected}`.",
                manifest.name
            ));
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_depends_on_redhaven_tenant_contract_1_and_its_package_and_never_on_tenantry() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let manifest = Manifest::of(&format!("adapters/{folder}"));
        let dependencies = manifest.table("dependencies");
        let requirement = |name: &str| {
            dependencies.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == name).then(|| value.trim().to_owned())
            })
        };
        if requirement("redhaven-tenant-contract").as_deref() != Some("\"1\"") {
            broken.push(format!(
                "adapters/{folder}/Cargo.toml doesn't have `redhaven-tenant-contract = \"1\"` in \
                 `[dependencies]`. An adapter reads the tenant of the work from `redhaven-tenant-contract` \
                 1, which every tenancy package that says the tenant implements. Add the line."
            ));
        }
        if requirement(adapter.adapts).is_none() {
            broken.push(format!(
                "adapters/{folder}/Cargo.toml doesn't depend on `{}`, the package that it adapts, \
                 in `[dependencies]`. Add it, or set `adapts` of `{folder}` in \
                 rules/tests/architecture.rs to the crate that it adapts.",
                adapter.adapts
            ));
        }
        for (line, table) in manifest.lines_naming_tenantry() {
            broken.push(format!(
                "adapters/{folder}/Cargo.toml:{line} names Tenantry in `{table}`. An adapter \
                 depends on `redhaven-tenant-contract` alone, in each section, `[dev-dependencies]` too, \
                 so an application chooses its tenancy package. Put a test that needs Tenantry in \
                 with-tenantry/tests/, which is never published, and remove the line."
            ));
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_declares_its_tenant_tables_and_tests_each_table() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let declared: usize = files(adapter)
            .iter()
            .map(|(_, text)| {
                let file = syn::parse_file(text).expect("a file of src/ parses");
                let mut macros = Macros::default();
                macros.visit_file(&file);
                macros
                    .names
                    .iter()
                    .filter(|name| *name == "tenant_table")
                    .count()
            })
            .sum();
        if declared == 0 {
            broken.push(format!(
                "adapters/{folder}/src declares no tenant table. A tenancy package deletes the \
                 rows of each table that `redhaven_tenant_contract::tenant_table!` declares when it deletes \
                 a tenant. Declare each table of the adapter that holds a tenant column, in \
                 src/tenant.rs, with `redhaven_tenant_contract::tenant_table!(TenantTable::new(table, \
                 column))`."
            ));
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_has_the_tests_of_an_adapter() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let snake = folder.replace('-', "_");
        let tests = TESTS
            .iter()
            .map(|(file, what)| (format!("adapters/{folder}/{file}"), *what));
        let elsewhere = [
            (
                format!("with-tenantry/tests/{snake}.rs"),
                "the adapter with Tenantry, in each of its two modes: runs, requests, jobs, \
                 spawns, and `tenants::delete`",
            ),
            (
                format!("with-tenantry/tests/{snake}_oracle/main.rs"),
                "the cross-tenant oracle: random work of many tenants, each step checked against \
                 the rows that it may touch, with a seed from `TENANT_ADAPTERS_ORACLE_SEED`",
            ),
        ];
        for (file, what) in tests.chain(elsewhere) {
            if !root().join(&file).is_file() {
                broken.push(format!(
                    "{file} is missing. Each adapter has it: {what}. Copy the file of another \
                     adapter, and write its tests for `{folder}`."
                ));
            }
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_s_readme_has_its_limits_and_the_upstream_limits() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let path = format!("adapters/{folder}/README.md");
        let Ok(readme) = fs::read_to_string(root().join(&path)) else {
            broken.push(format!(
                "{path} is missing. Each adapter has its own README: what it does, how to set it \
                 up, its Limits, and its Upstream limits."
            ));
            continue;
        };
        let section = |title: &str| {
            let start = readme.find(&format!("\n## {title}\n"))?;
            let body = &readme[start + title.len() + 5..];
            Some(body[..body.find("\n## ").unwrap_or(body.len())].to_owned())
        };
        match section("Limits") {
            None => broken.push(format!(
                "{path} has no section `## Limits`. Add it: what the adapter can't do, each in a \
                 sentence."
            )),
            Some(body) if body.trim().is_empty() => {
                broken.push(format!("The section `## Limits` of {path} is empty."));
            }
            Some(_) => {}
        }
        match section("Upstream limits") {
            None => broken.push(format!(
                "{path} has no section `## Upstream limits`. Add it, with a table of what `{}` \
                 doesn't expose, and what that costs.",
                adapter.adapts
            )),
            Some(body) if !body.lines().any(|line| line.starts_with('|')) => {
                broken.push(format!(
                    "The section `## Upstream limits` of {path} has no table. Give each hook that \
                     `{}` doesn't expose a row: the hook, and what its lack costs.",
                    adapter.adapts
                ));
            }
            Some(_) => {}
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_s_readme_names_the_versions_of_its_manifest() {
    let version = |text: &str| -> String {
        let mut parts = text.split(|it: char| !it.is_ascii_digit() && it != '.');
        let number = parts.next().unwrap_or_default();
        number.trim_end_matches('.').to_owned()
    };
    let after = |text: &str, before: &str| -> Vec<String> {
        text.split(before).skip(1).map(version).collect()
    };
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let readme = read(&format!("adapters/{folder}/README.md"));
        let manifest = Manifest::of(&format!("adapters/{folder}"));
        let crate_name = &manifest.name;
        let own = after(&manifest.table("package"), "\nversion = \"").concat();
        let framework = after(
            &manifest.table("dependencies"),
            "\nlaravel-rust = { version = \"",
        )
        .concat();

        let named = after(&readme, "`laravel-rust` ");
        let named: BTreeSet<_> = named.into_iter().filter(|it| !it.is_empty()).collect();
        if framework.is_empty() || named != BTreeSet::from([framework.clone()]) {
            broken.push(format!(
                "adapters/{folder}/README.md names the versions {named:?} of `laravel-rust`, and \
                 adapters/{folder}/Cargo.toml needs \"{framework}\". Write \"`laravel-rust` \
                 {framework}\" in the README, and no other version. The daily run of \
                 redhaven-maintenance updates those words with the manifest."
            ));
        }
        let line = format!("\n{crate_name} = {{ version = \"");
        let installed = after(&readme, &line);
        let fits = |it: &String| !it.is_empty() && format!("{own}.").starts_with(&format!("{it}."));
        if installed.is_empty() || !installed.iter().all(fits) {
            broken.push(format!(
                "adapters/{folder}/README.md tells an application to add {installed:?} of \
                 `{crate_name}`, and adapters/{folder}/Cargo.toml has the version {own}. Write that \
                 version, without its patch number, in the `[dependencies]` of the README."
            ));
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_s_readme_installs_the_crates_that_its_examples_name() {
    let compiled = requirements(&Manifest::of("readme").table("dev-dependencies"));
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let path = format!("adapters/{}/README.md", adapter.folder);
        let readme = read(&path);
        let examples = blocks(&readme, "rust");
        let installed = requirements(&blocks(&readme, "toml"));
        for (package, version) in &compiled {
            let library = package.replace('-', "_");
            let libraries = [library.replace("_laravel_", "_"), library];
            let used = libraries.iter().any(|library| {
                let path = format!("{library}::");
                examples.match_indices(&path).any(|(at, _)| {
                    !examples[..at].ends_with(|it: char| it.is_alphanumeric() || it == '_')
                })
            });
            if !used || IN_A_NEW_APPLICATION.contains(&package.as_str()) {
                continue;
            }
            match installed.get(package) {
                None => broken.push(format!(
                    "{path} has a Rust example that names `{package}`, and its `[dependencies]` \
                     don't. An application that follows the README doesn't compile. Add \
                     `{package}` there, with the version of readme/Cargo.toml."
                )),
                Some(listed)
                    if !version.is_empty()
                        && !format!("{version}.").starts_with(&format!("{listed}.")) =>
                {
                    broken.push(format!(
                        "{path} tells an application to add `{package}` {listed}, and its examples \
                         compile with {version}, from readme/Cargo.toml. Write the same version in \
                         both. The README can leave out the patch number."
                    ));
                }
                Some(_) => {}
            }
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_s_package_holds_its_folder_and_no_tool() {
    let tools: Vec<String> = fs::read_dir(root())
        .expect("the root is readable")
        .map(|entry| {
            let entry = entry.expect("the root is readable");
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
            (name, is_dir)
        })
        .filter(|(name, _)| !NO_TOOL.contains(&name.as_str()))
        .map(|(name, is_dir)| if is_dir { format!("{name}/") } else { name })
        .collect();
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let manifest = Manifest::of(&format!("adapters/{folder}"));
        let excluded = manifest.list("exclude");
        for tool in tools.iter().filter(|tool| !excluded.contains(*tool)) {
            broken.push(format!(
                "`exclude` in adapters/{folder}/Cargo.toml doesn't name `{tool}`, a tool of the \
                 repository. Add it, so that a copy of it in the folder stays out of the package. \
                 If `{tool}` is no tool, add it to `NO_TOOL` in rules/tests/architecture.rs."
            ));
        }
        for entry in fs::read_dir(root().join("adapters").join(folder))
            .expect("the adapter's folder is readable")
        {
            let name = entry
                .expect("a file")
                .file_name()
                .to_string_lossy()
                .into_owned();
            if !IN_AN_ADAPTER.contains(&name.as_str()) {
                broken.push(format!(
                    "adapters/{folder}/{name} would be published with the adapter. An adapter's \
                     folder holds {} alone. Move the tool to the root of the repository.",
                    IN_AN_ADAPTER.join(", ")
                ));
            }
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_is_published_and_each_other_member_never_is() {
    let mut broken = Vec::new();
    for member in members() {
        let unpublished = Manifest::of(&member)
            .text
            .lines()
            .any(|line| line.trim() == "publish = false");
        let is_an_adapter = member.starts_with("adapters/");
        if is_an_adapter && unpublished {
            broken.push(format!(
                "{member}/Cargo.toml has `publish = false`. An adapter is published, with its own \
                 version and tag. Remove the line, or move the package out of adapters/."
            ));
        }
        if !is_an_adapter && !unpublished {
            broken.push(format!(
                "{member}/Cargo.toml can be published. A member of the workspace outside \
                 adapters/ holds tests or rules. Give its `[package]` the line `publish = false`, \
                 or move an adapter to adapters/."
            ));
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_adapter_builds_alone_and_on_docs_rs() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let manifest = Manifest::of(&format!("adapters/{folder}"));
        for driver in ["database-mysql", "database-postgres", "database-sqlite"] {
            let turns_on = manifest.list_in("features", driver);
            let wanted = format!("laravel-rust/{driver}");
            if !turns_on.contains(&wanted) {
                broken.push(format!(
                    "adapters/{folder}/Cargo.toml has no feature `{driver} = [\"{wanted}\"]` in \
                     `[features]`. The framework doesn't compile without a driver, so each \
                     adapter builds alone with one of its three features. Add it."
                ));
            }
        }
        if !manifest
            .list_in("package.metadata.docs.rs", "features")
            .contains(&"database-sqlite".to_owned())
        {
            broken.push(format!(
                "adapters/{folder}/Cargo.toml has no `[package.metadata.docs.rs]` with \
                 `features = [\"database-sqlite\"]`. docs.rs builds the adapter alone, so it needs \
                 a driver. Add the table, as `scripts/check` builds the docs."
            ));
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn no_name_of_a_deployment_with_tenantry_starts_another() {
    let mut names = Vec::new();
    let mut broken = Vec::new();
    let mut folders = vec![root().join("with-tenantry/tests")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("with-tenantry/tests is readable") {
            let path = entry.expect("with-tenantry/tests is readable").path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let file = path
                .strip_prefix(root())
                .expect("a file of the repository")
                .display()
                .to_string();
            let text = fs::read_to_string(&path).expect("a test file is readable");
            for (index, line) in text.lines().enumerate() {
                let Some((_, after)) = line.split_once("Deployment::new(") else {
                    continue;
                };
                let at = format!("{file}:{}", index + 1);
                match after
                    .trim_start()
                    .strip_prefix('"')
                    .and_then(|rest| rest.split_once('"'))
                {
                    Some((name, _)) => names.push((name.to_owned(), at)),
                    None => broken.push(format!(
                        "{at} names a `Deployment` with no string literal. Give \
                         `Deployment::new` the name itself, on the same line, such as \
                         `Deployment::new(\"sp_runs\", mode)`, so that this rule can read it."
                    )),
                }
            }
        }
    }
    assert!(
        !names.is_empty(),
        "No test of with-tenantry/ calls `Deployment::new`. If its tests name their databases in \
         another way now, read that way here."
    );
    for (name, at) in &names {
        for (other, other_at) in &names {
            if at != other_at && other.starts_with(name.as_str()) {
                broken.push(format!(
                    "{at} names a `Deployment` `{name}`, and {other_at} names one `{other}`, which \
                     starts with it. A test of with-tenantry/ finds the tenants' databases by the \
                     prefix of its name, so the two tests would see each other's databases. Rename \
                     one, so that neither name starts the other. Start each name with the \
                     adapter's own prefix, such as `sp_`."
                ));
            }
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn each_package_outside_the_workspace_is_never_published_and_scripts_check_tests_it() {
    let root_manifest = Manifest::of(".");
    let check = read("scripts/check");
    let tests = read(".github/workflows/tests.yml");
    let listed = check
        .lines()
        .find_map(|line| line.trim().strip_prefix("for package in "))
        .and_then(|line| line.strip_suffix("; do"))
        .unwrap_or_default();
    let mut broken = Vec::new();
    for package in root_manifest.list_in("workspace", "exclude") {
        if !Manifest::of(&package)
            .text
            .lines()
            .any(|line| line.trim() == "publish = false")
        {
            broken.push(format!(
                "{package}/Cargo.toml can be published. It holds tests, so give its `[package]` \
                 the line `publish = false`."
            ));
        }
        if !listed.split_whitespace().any(|listed| listed == package) {
            broken.push(format!(
                "scripts/check doesn't run the tests of {package}. `cargo test` of the workspace \
                 doesn't build a package that the workspace excludes. Add it to the list of \
                 `for package in` in scripts/check, which runs its fmt, clippy, and tests."
            ));
        }
        if !tests.contains(&format!("cargo test --manifest-path {package}/Cargo.toml")) {
            broken.push(format!(
                ".github/workflows/tests.yml doesn't run the tests of {package} on each server. \
                 Add `cargo test --manifest-path {package}/Cargo.toml` to each database step."
            ));
        }
    }

    assert!(
        broken.is_empty(),
        "\nA package that `exclude` of `[workspace]` in Cargo.toml names:\n{}\n",
        broken.join("\n"),
    );
}

#[test]
fn codeowners_lists_the_rule_files_of_each_adapter() {
    let owners = read(".github/CODEOWNERS");
    let listed: BTreeSet<&str> = owners
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter_map(|path| path.strip_prefix('/'))
        .collect();
    let mut broken = Vec::new();
    if owners
        .lines()
        .find(|line| !line.starts_with('#') && !line.trim().is_empty())
        .and_then(|line| line.split_whitespace().next())
        != Some("*")
    {
        broken.push(
            "The first rule of .github/CODEOWNERS isn't `*`. The owner reviews each pull request, \
             and the last line that matches a file names its owner, so `*  @therecluse26` is \
             first."
                .to_owned(),
        );
    }
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        for file in [
            "Cargo.toml",
            "src/lib.rs",
            "tests/lifecycle.rs",
            "tests/tenant_tables.rs",
        ] {
            let path = format!("adapters/{folder}/{file}");
            if !listed.contains(path.as_str()) {
                broken.push(format!(
                    "/{path} isn't in .github/CODEOWNERS. It holds rules of the adapter, so the \
                     `rules` job of CI warns when a pull request changes it. Add the line \
                     `/{path}  @therecluse26` beside the other adapters' files."
                ));
            }
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

#[test]
fn the_lifecycle_model_has_the_awaits_of_src() {
    let mut broken = Vec::new();
    for adapter in ADAPTERS {
        let folder = adapter.folder;
        let model = Model::read(adapter);
        let functions = async_functions(adapter);
        for (name, awaits) in &functions {
            match (model.awaits.get(name), model.outside.contains_key(name)) {
                (Some(modeled), _) if modeled != awaits => broken.push(format!(
                    "`{name}` awaits {awaits:?} in adapters/{folder}/src. The model in \
                     adapters/{folder}/tests/lifecycle.rs is of {modeled:?}. Another task can \
                     run at each `.await`, so the model has a step for each. Change the steps of \
                     the model to match the code, then set its entry in `AWAITS`."
                )),
                (Some(_), true) => broken.push(format!(
                    "adapters/{folder}/tests/lifecycle.rs has `{name}` in `AWAITS` and in \
                     `OUTSIDE_THE_MODEL`. A function is in the model or outside it. Remove one."
                )),
                (None, false) => broken.push(format!(
                    "`{name}` is an `async fn` of adapters/{folder}/src, and \
                     adapters/{folder}/tests/lifecycle.rs neither models it nor has it in \
                     `OUTSIDE_THE_MODEL`. Another task can run at each of its `.await`s. If that \
                     task can change what the model checks, model it: give it a step, and add \
                     (\"{name}\", &{awaits:?}) to `AWAITS`. Else add it to `OUTSIDE_THE_MODEL`, \
                     with why."
                )),
                _ => {}
            }
        }
        for name in model.awaits.keys().chain(model.outside.keys()) {
            if !functions.contains_key(name) {
                broken.push(format!(
                    "adapters/{folder}/tests/lifecycle.rs names `{name}`, which isn't an `async fn` \
                     of adapters/{folder}/src. Change the model to match the code, then remove \
                     `{name}`."
                ));
            }
        }
    }

    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

/// The root of the repository.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("rules/ is in the repository")
        .to_path_buf()
}

/// The text of a file of the repository, by its path from the root.
fn read(path: &str) -> String {
    fs::read_to_string(root().join(path)).unwrap_or_else(|_| panic!("{path} is readable"))
}

/// The text of each code block of `readme` in `language`.
fn blocks(readme: &str, language: &str) -> String {
    let fence = format!("```{language}\n");
    let blocks = readme.split(&fence).skip(1);
    blocks.filter_map(|it| it.split("```").next()).collect()
}

/// Each package of the dependencies `table`, with its version. A path has the version `""`.
fn requirements(table: &str) -> BTreeMap<String, String> {
    let lines = table.lines().filter_map(|line| line.split_once(" = "));
    lines
        .map(|(package, value)| {
            let version = value.strip_prefix('"');
            let version = version.or_else(|| Some(value.split_once("version = \"")?.1));
            let version = version.and_then(|it| it.split('"').next());
            (package.to_owned(), version.unwrap_or_default().to_owned())
        })
        .collect()
}

/// A `Cargo.toml` of the repository.
struct Manifest {
    name: String,
    text: String,
}

impl Manifest {
    /// The manifest of the package in `folder`: `.` for the root.
    fn of(folder: &str) -> Self {
        let text = read(&format!("{folder}/Cargo.toml"));
        let name = text
            .lines()
            .find_map(|line| line.strip_prefix("name = \""))
            .and_then(|name| name.strip_suffix('"'))
            .unwrap_or_default()
            .to_owned();
        Self { name, text }
    }

    /// The lines of the table `[name]`.
    fn table(&self, name: &str) -> String {
        let header = format!("{name}]");
        format!("\n{}", self.text)
            .split("\n[")
            .find_map(|table| table.strip_prefix(header.as_str()))
            .unwrap_or_default()
            .to_owned()
    }

    /// The strings of the array `key = [...]` of the table `[table]`.
    fn list_in(&self, table: &str, key: &str) -> Vec<String> {
        strings_of(&self.table(table), key)
    }

    /// The strings of the array `key = [...]` of the `[package]` table.
    fn list(&self, key: &str) -> Vec<String> {
        self.list_in("package", key)
    }

    /// Each line that names Tenantry outside a comment and a `[patch]` table, with its table.
    fn lines_naming_tenantry(&self) -> Vec<(usize, String)> {
        let mut table = String::new();
        let mut found = Vec::new();
        for (index, line) in self.text.lines().enumerate() {
            let line = line.trim();
            if line.starts_with('[') {
                line.clone_into(&mut table);
            }
            let names_tenantry =
                line.contains("redhaven-tenantry") || line.contains("redhaven_tenantry");
            if names_tenantry && !line.starts_with('#') && !table.starts_with("[patch.") {
                found.push((index + 1, table.clone()));
            }
        }
        found
    }
}

/// The strings of the array `key = [...]` in `table`, on one line or on many.
fn strings_of(table: &str, key: &str) -> Vec<String> {
    let Some(start) = table
        .find(&format!("\n{key} = ["))
        .or_else(|| table.starts_with(&format!("{key} = [")).then_some(0))
    else {
        return Vec::new();
    };
    let rest = &table[start..];
    let open = rest.find('[').unwrap_or_default();
    let close = rest.find(']').unwrap_or(rest.len());
    rest.get(open + 1..close)
        .unwrap_or_default()
        .split(',')
        .map(|item| item.trim().trim_matches('"').to_owned())
        .filter(|item| !item.is_empty())
        .collect()
}

/// The members of the workspace, as their folders.
fn members() -> Vec<String> {
    Manifest::of(".").list_in("workspace", "members")
}

/// The paths in each file of an adapter's `src/`, by module, with the line of each path.
struct Source {
    modules: BTreeMap<String, Vec<(Vec<String>, usize)>>,
    /// The module that each name of the crate root comes from.
    root: BTreeMap<String, String>,
    layers: &'static [&'static str],
}

impl Source {
    fn read(adapter: &Adapter) -> Self {
        let mut modules = BTreeMap::new();
        let mut root = BTreeMap::new();
        for (module, text) in files(adapter) {
            let file = syn::parse_file(&text).expect("a file of src/ parses");
            if module == "lib" {
                root = root_names(&file);
            }
            let mut paths = Paths::default();
            paths.visit_file(&file);
            modules.insert(module, paths.found);
        }

        Self {
            modules,
            root,
            layers: adapter.layers,
        }
    }

    /// Each use of one module by another, with the first line of it.
    fn uses(&self) -> BTreeMap<(String, String), usize> {
        let mut uses = BTreeMap::new();
        for (from, paths) in self.modules.iter().filter(|(module, _)| *module != "lib") {
            for (path, line) in paths {
                if let Some(to) = self.owner(path)
                    && to != *from
                {
                    let first = uses.entry((from.clone(), to)).or_insert(*line);
                    *first = (*first).min(*line);
                }
            }
        }
        uses
    }

    /// The module that a path through the crate root names. `None` for an item of the root.
    fn owner(&self, path: &[String]) -> Option<String> {
        let [first, name, ..] = path else {
            return None;
        };
        if first != "crate" {
            return None;
        }
        if self.layers.contains(&name.as_str()) {
            return Some(name.clone());
        }
        self.root.get(name).cloned()
    }
}

/// Each file of an adapter's `src/`, by its module, with its text.
fn files(adapter: &Adapter) -> Vec<(String, String)> {
    let src = root().join("adapters").join(adapter.folder).join("src");
    let mut files = Vec::new();
    for entry in fs::read_dir(&src).expect("src/ is readable") {
        let path = entry.expect("src/ is readable").path();
        let module = path
            .file_stem()
            .expect("a file")
            .to_string_lossy()
            .into_owned();
        let text = fs::read_to_string(&path).expect("a file of src/ is readable");
        files.push((module, text));
    }
    files.sort();
    files
}

/// Each file of each adapter's library, as `adapters/spatie-permission/src/lib.rs`, with its
/// text.
fn library_files() -> Vec<(String, String)> {
    ADAPTERS
        .iter()
        .flat_map(|adapter| {
            files(adapter).into_iter().map(|(module, text)| {
                (format!("adapters/{}/src/{module}.rs", adapter.folder), text)
            })
        })
        .collect()
}

/// Each `//` comment of the adapters' libraries, as `adapters/x/src/lib.rs:12`. A doc comment
/// doesn't count, and neither does `//` in a string.
fn comments() -> Vec<String> {
    let mut found = Vec::new();
    for (file, text) in library_files() {
        let tokens: TokenStream = text.parse().expect("a file of src/ lexes");
        let mut literals = Vec::new();
        literal_spans(tokens, &mut literals);
        let in_a_literal = |at: LineColumn| {
            let at = (at.line, at.column);
            literals
                .iter()
                .any(|(start, end)| (start.line, start.column) <= at && at < (end.line, end.column))
        };
        for (index, line) in text.lines().enumerate() {
            let is_a_comment = |&(at, _): &(usize, &str)| {
                let doc = line[at + 2..].starts_with(['/', '!']) || line[..at].ends_with('/');
                let column = line[..at].chars().count();
                !doc && !in_a_literal(LineColumn {
                    line: index + 1,
                    column,
                })
            };
            if line.match_indices("//").any(|found| is_a_comment(&found)) {
                found.push(format!("{file}:{}", index + 1));
            }
        }
    }
    found
}

/// Adds the start and the end of each literal in `tokens` to `spans`.
fn literal_spans(tokens: TokenStream, spans: &mut Vec<(LineColumn, LineColumn)>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => literal_spans(group.stream(), spans),
            TokenTree::Literal(literal) => {
                spans.push((literal.span().start(), literal.span().end()));
            }
            TokenTree::Ident(_) | TokenTree::Punct(_) => {}
        }
    }
}

/// The names that `lib.rs` takes from its modules, such as `pub use self::module::name`.
fn root_names(lib: &syn::File) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    for item in &lib.items {
        match item {
            Item::Use(item) => {
                for path in expand(&item.tree) {
                    if let [first, module, .., name] = path.as_slice()
                        && first == "self"
                    {
                        names.insert(name.clone(), module.clone());
                    }
                }
            }
            Item::Mod(item) => {
                let uses = item.content.iter().flat_map(|(_, items)| items);
                for path in uses.filter_map(|item| match item {
                    Item::Use(item) => Some(expand(&item.tree)),
                    _ => None,
                }) {
                    if let Some([_, module, ..]) = path.first().map(Vec::as_slice) {
                        names.insert(item.ident.to_string(), module.clone());
                    }
                }
            }
            _ => {}
        }
    }
    names
}

/// Each path that a `use` item names, such as `crate::module::Name` in `use crate::module::{Name}`.
fn expand(tree: &UseTree) -> Vec<Vec<String>> {
    fn walk(tree: &UseTree, prefix: &mut Vec<String>, paths: &mut Vec<Vec<String>>) {
        let mut leaf = |name: String| {
            let mut path = prefix.clone();
            path.push(name);
            paths.push(path);
        };
        match tree {
            UseTree::Path(tree) => {
                prefix.push(tree.ident.to_string());
                walk(&tree.tree, prefix, paths);
                prefix.pop();
            }
            UseTree::Name(tree) => leaf(tree.ident.to_string()),
            UseTree::Rename(tree) => leaf(tree.ident.to_string()),
            UseTree::Glob(_) => leaf("*".to_owned()),
            UseTree::Group(group) => {
                for tree in &group.items {
                    walk(tree, prefix, paths);
                }
            }
        }
    }

    let mut paths = Vec::new();
    walk(tree, &mut Vec::new(), &mut paths);
    paths
}

/// Collects each path of a file: in `use` items, in code, and in the tokens of macro calls.
#[derive(Default)]
struct Paths {
    /// How many `mod` blocks deep the visit is.
    depth: usize,
    found: Vec<(Vec<String>, usize)>,
}

impl Paths {
    fn add(&mut self, mut path: Vec<String>, line: usize) {
        if path.first().is_some_and(|first| first == "super") {
            if self.depth > 0 {
                return;
            }
            "crate".clone_into(&mut path[0]);
        }
        self.found.push((path, line));
    }

    fn add_tokens(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let mut at = 0;
        while let Some(token) = tokens.get(at) {
            at += 1;
            match token {
                TokenTree::Group(group) => self.add_tokens(group.stream()),
                TokenTree::Ident(first) => {
                    let mut path = vec![first.to_string()];
                    while let (Some(TokenTree::Punct(a)), Some(TokenTree::Punct(b))) =
                        (tokens.get(at), tokens.get(at + 1))
                        && a.as_char() == ':'
                        && b.as_char() == ':'
                        && let Some(TokenTree::Ident(next)) = tokens.get(at + 2)
                    {
                        path.push(next.to_string());
                        at += 3;
                    }
                    if path.len() > 1 {
                        self.add(path, first.span().start().line);
                    }
                }
                TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Paths {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        self.depth += 1;
        visit::visit_item_mod(self, item);
        self.depth -= 1;
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        let line = item.span().start().line;
        for path in expand(&item.tree) {
            self.add(path, line);
        }
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let segments = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string());
        self.add(segments.collect(), path.span().start().line);
        visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        visit::visit_macro(self, mac);
        self.add_tokens(mac.tokens.clone());
    }
}

/// The name of each macro that a file calls, such as `tenant_table` of
/// `redhaven_tenant_contract::tenant_table!(..)`.
#[derive(Default)]
struct Macros {
    names: Vec<String>,
}

impl<'ast> Visit<'ast> for Macros {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.names.push(last(&mac.path));
        visit::visit_macro(self, mac);
    }
}

/// The last segment of `path`, such as `name` of `module::name`.
fn last(path: &syn::Path) -> String {
    path.segments
        .last()
        .map_or_default(|segment| segment.ident.to_string())
}

/// What an adapter's tests/lifecycle.rs says of its src/.
struct Model {
    /// Its `AWAITS`: each `async fn`, with the calls that it awaits.
    awaits: BTreeMap<String, Vec<String>>,
    /// Its `OUTSIDE_THE_MODEL`: each `async fn`, with why the model has no step in it.
    outside: BTreeMap<String, String>,
}

impl Model {
    fn read(adapter: &Adapter) -> Self {
        let path = format!("adapters/{}/tests/lifecycle.rs", adapter.folder);
        let text = read(&path);
        let file = syn::parse_file(&text).expect("tests/lifecycle.rs parses");
        let awaits = pairs(&file, "AWAITS", &path)
            .into_iter()
            .map(|(name, awaits)| {
                let awaits = array(awaits, "an entry of `AWAITS`")
                    .into_iter()
                    .map(|expr| string(expr, &path));
                (name, awaits.collect())
            })
            .collect();
        let outside = pairs(&file, "OUTSIDE_THE_MODEL", &path)
            .into_iter()
            .map(|(name, why)| (name, string(why, &path)))
            .collect();

        Self { awaits, outside }
    }
}

/// The entries of `const name: &[(&str, ..)]` in `file`, each with its string first.
fn pairs<'a>(file: &'a syn::File, name: &str, path: &str) -> Vec<(String, &'a syn::Expr)> {
    let list = file
        .items
        .iter()
        .find_map(|item| match item {
            Item::Const(item) if item.ident == name => Some(&*item.expr),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{path} has `const {name}`"));
    array(list, &format!("`{name}`"))
        .iter()
        .map(|entry| match entry {
            syn::Expr::Tuple(tuple) if tuple.elems.len() == 2 => {
                (string(&tuple.elems[0], path), &tuple.elems[1])
            }
            _ => panic!("an entry of `{name}` is a pair"),
        })
        .collect()
}

/// The elements of `&[...]`. `what` names `expr` in the panic when it is something else.
fn array<'a>(expr: &'a syn::Expr, what: &str) -> Vec<&'a syn::Expr> {
    if let syn::Expr::Reference(reference) = expr
        && let syn::Expr::Array(array) = &*reference.expr
    {
        return array.elems.iter().collect();
    }
    panic!("{what} is `&[...]`");
}

/// The text of a string literal of the file `path`.
fn string(expr: &syn::Expr, path: &str) -> String {
    match expr {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(text),
            ..
        }) => text.value(),
        _ => panic!(
            "{path}:{} has no string where rules/tests/architecture.rs reads one",
            expr.span().start().line
        ),
    }
}

/// Each `async fn` of an adapter's src/, as `module::function` or `module::Type::method`, with
/// the call that each of its `.await`s awaits, in the order of the code: a method's name, a
/// function's last segment, or a macro's name and `!`.
fn async_functions(adapter: &Adapter) -> BTreeMap<String, Vec<String>> {
    let mut functions = BTreeMap::new();
    for (module, text) in files(adapter) {
        let file = syn::parse_file(&text).expect("a file of src/ parses");
        let mut found = AsyncFunctions::default();
        found.visit_file(&file);
        for (name, awaits) in found.found {
            functions.insert(format!("{module}::{name}"), awaits);
        }
    }
    functions
}

#[derive(Default)]
struct AsyncFunctions {
    /// The type of the `impl` that the visit is in.
    of_type: Option<String>,
    /// The `async fn` that the visit is in.
    within: Option<String>,
    found: BTreeMap<String, Vec<String>>,
}

impl AsyncFunctions {
    fn function(
        &mut self,
        name: &syn::Ident,
        signature: &syn::Signature,
        visit: impl FnOnce(&mut Self),
    ) {
        let outer = self.within.take();
        if signature.asyncness.is_some() {
            let name = match &self.of_type {
                Some(of_type) => format!("{of_type}::{name}"),
                None => name.to_string(),
            };
            self.found.entry(name.clone()).or_default();
            self.within = Some(name);
        }
        visit(self);
        self.within = outer;
    }
}

/// The name of the call that `expr` awaits.
fn awaited(expr: &syn::Expr) -> String {
    match expr {
        syn::Expr::MethodCall(call) => call.method.to_string(),
        syn::Expr::Call(call) => match &*call.func {
            syn::Expr::Path(path) => last(&path.path),
            other => awaited(other),
        },
        syn::Expr::Macro(mac) => format!("{}!", last(&mac.mac.path)),
        syn::Expr::Paren(inner) => awaited(&inner.expr),
        syn::Expr::Path(path) => last(&path.path),
        _ => "async".to_owned(),
    }
}

impl Visit<'_> for AsyncFunctions {
    fn visit_item_mod(&mut self, item: &syn::ItemMod) {
        if !is_a_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &syn::ItemImpl) {
        let of_type = match &*item.self_ty {
            syn::Type::Path(path) => last(&path.path),
            _ => "_".to_owned(),
        };
        let outer = self.of_type.replace(of_type);
        visit::visit_item_impl(self, item);
        self.of_type = outer;
    }

    fn visit_item_fn(&mut self, item: &syn::ItemFn) {
        if is_a_test(&item.attrs) {
            return;
        }
        self.function(&item.sig.ident, &item.sig, |this| {
            visit::visit_item_fn(this, item);
        });
    }

    fn visit_impl_item_fn(&mut self, item: &syn::ImplItemFn) {
        self.function(&item.sig.ident, &item.sig, |this| {
            visit::visit_impl_item_fn(this, item);
        });
    }

    fn visit_expr_await(&mut self, expr: &syn::ExprAwait) {
        if let Some(within) = &self.within {
            let call = awaited(&expr.base);
            self.found.entry(within.clone()).or_default().push(call);
        }
        visit::visit_expr_await(self, expr);
    }
}

/// The line of each doc comment on an item that isn't `pub`. A variant, and an item of a trait or
/// of a trait's impl, is as public as its enum or its trait. A `#[macro_export]` macro is public.
#[derive(Default)]
struct PrivateDocs(Vec<usize>);

impl PrivateDocs {
    fn docs(&mut self, attributes: &[syn::Attribute], visibility: &syn::Visibility) {
        if matches!(visibility, syn::Visibility::Public(_)) {
            return;
        }
        let docs = attributes.iter().filter(|attribute| {
            attribute.path().is_ident("doc") && matches!(attribute.style, syn::AttrStyle::Outer)
        });
        self.0.extend(docs.map(|doc| doc.span().start().line));
    }

    fn fields(&mut self, fields: &syn::Fields, visibility: Option<&syn::Visibility>) {
        for field in fields {
            self.docs(&field.attrs, visibility.unwrap_or(&field.vis));
        }
    }
}

impl Visit<'_> for PrivateDocs {
    fn visit_item(&mut self, item: &Item) {
        let private = syn::Visibility::Inherited;
        match item {
            Item::Const(item) => self.docs(&item.attrs, &item.vis),
            Item::Fn(item) => self.docs(&item.attrs, &item.vis),
            Item::Mod(item) => self.docs(&item.attrs, &item.vis),
            Item::Static(item) => self.docs(&item.attrs, &item.vis),
            Item::Type(item) => self.docs(&item.attrs, &item.vis),
            Item::Use(item) => self.docs(&item.attrs, &item.vis),
            Item::Macro(item) => {
                let exported = item
                    .attrs
                    .iter()
                    .any(|attribute| attribute.path().is_ident("macro_export"));
                if !exported {
                    self.docs(&item.attrs, &private);
                }
            }
            Item::Struct(item) => {
                self.docs(&item.attrs, &item.vis);
                self.fields(&item.fields, None);
            }
            Item::Enum(item) => {
                self.docs(&item.attrs, &item.vis);
                for variant in &item.variants {
                    self.docs(&variant.attrs, &item.vis);
                    self.fields(&variant.fields, Some(&item.vis));
                }
            }
            Item::Trait(item) => {
                self.docs(&item.attrs, &item.vis);
                for inner in &item.items {
                    let attributes = match inner {
                        syn::TraitItem::Const(inner) => &inner.attrs,
                        syn::TraitItem::Fn(inner) => &inner.attrs,
                        syn::TraitItem::Type(inner) => &inner.attrs,
                        _ => continue,
                    };
                    self.docs(attributes, &item.vis);
                }
            }
            Item::Impl(item) if item.trait_.is_none() => {
                for inner in &item.items {
                    match inner {
                        syn::ImplItem::Const(inner) => self.docs(&inner.attrs, &inner.vis),
                        syn::ImplItem::Fn(inner) => self.docs(&inner.attrs, &inner.vis),
                        syn::ImplItem::Type(inner) => self.docs(&inner.attrs, &inner.vis),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        visit::visit_item(self, item);
    }
}

/// The code of the functions that cargo-mutants skips, which it mutates in other functions, by
/// line and function. cargo-mutants 27.1 skips each function named `new` of an `impl` or a trait,
/// and each `impl Default`: see `visit_impl_item_fn`, `visit_trait_item_fn`, and `visit_item_impl`
/// in its `src/visit.rs`. In other functions it mutates each binary operator, each `!` and `-`,
/// each arm of a `match` with a `_` arm, each match guard, and each field of a struct literal
/// with `..`. Like cargo-mutants, the visit skips tests.
#[derive(Default)]
struct Unmutated {
    /// The type of the `impl`, or the trait, that the visit is in.
    of_type: String,
    /// The visit is in an `impl Default`.
    in_default: bool,
    /// The function that cargo-mutants skips, and that the visit is in.
    within: Option<String>,
    found: BTreeMap<(usize, String), Vec<String>>,
}

impl Unmutated {
    fn function(
        &mut self,
        name: &syn::Ident,
        attributes: &[syn::Attribute],
        visit: impl FnOnce(&mut Self),
    ) {
        if is_a_test(attributes) {
            return;
        }
        let skipped = self.within.is_none() && (name == "new" || self.in_default);
        if skipped {
            self.within = Some(format!("{}::{name}", self.of_type));
        }
        visit(self);
        if skipped {
            self.within = None;
        }
    }

    fn add(&mut self, at: proc_macro2::Span, code: String) {
        if let Some(function) = &self.within {
            let line = (at.start().line, function.clone());
            self.found.entry(line).or_default().push(code);
        }
    }

    fn add_operator(&mut self, operator: &impl Spanned) {
        let span = operator.span();
        let text = span.source_text().unwrap_or_default();
        self.add(span, format!("`{text}`"));
    }
}

/// `#[cfg(test)]`, or an attribute whose path ends in `test`, such as `#[tokio::test]`.
fn is_a_test(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let cfg_test = attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<syn::Ident>()
                .is_ok_and(|ident| ident == "test");
        cfg_test || last(attribute.path()) == "test"
    })
}

impl Visit<'_> for Unmutated {
    fn visit_item_mod(&mut self, item: &syn::ItemMod) {
        if !is_a_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &syn::ItemImpl) {
        if is_a_test(&item.attrs) {
            return;
        }
        let of_type = match &*item.self_ty {
            syn::Type::Path(path) => last(&path.path),
            _ => "_".to_owned(),
        };
        let default = item
            .trait_
            .as_ref()
            .is_some_and(|(path, _)| last(path) == "Default");
        let outer_type = std::mem::replace(&mut self.of_type, of_type);
        let outer_default = std::mem::replace(&mut self.in_default, default);
        visit::visit_item_impl(self, item);
        self.of_type = outer_type;
        self.in_default = outer_default;
    }

    fn visit_item_trait(&mut self, item: &syn::ItemTrait) {
        if is_a_test(&item.attrs) {
            return;
        }
        let outer = std::mem::replace(&mut self.of_type, item.ident.to_string());
        visit::visit_item_trait(self, item);
        self.of_type = outer;
    }

    fn visit_impl_item_fn(&mut self, item: &syn::ImplItemFn) {
        self.function(&item.sig.ident, &item.attrs, |this| {
            visit::visit_impl_item_fn(this, item);
        });
    }

    fn visit_trait_item_fn(&mut self, item: &syn::TraitItemFn) {
        self.function(&item.sig.ident, &item.attrs, |this| {
            visit::visit_trait_item_fn(this, item);
        });
    }

    fn visit_expr_binary(&mut self, expr: &syn::ExprBinary) {
        self.add_operator(&expr.op);
        visit::visit_expr_binary(self, expr);
    }

    fn visit_expr_unary(&mut self, expr: &syn::ExprUnary) {
        if matches!(expr.op, syn::UnOp::Not(_) | syn::UnOp::Neg(_)) {
            self.add_operator(&expr.op);
        }
        visit::visit_expr_unary(self, expr);
    }

    fn visit_expr_match(&mut self, expr: &syn::ExprMatch) {
        let wild = |arm: &syn::Arm| match &arm.pat {
            syn::Pat::Guard(guarded) => matches!(*guarded.pat, syn::Pat::Wild(_)),
            pat => matches!(pat, syn::Pat::Wild(_)),
        };
        let has_wild = expr.arms.iter().any(wild);
        for arm in &expr.arms {
            if let syn::Pat::Guard(guarded) = &arm.pat {
                self.add(guarded.if_token.span, "a match guard".to_owned());
            } else if has_wild && !wild(arm) {
                self.add(arm.pat.span(), "an arm of a `match` with `_`".to_owned());
            }
        }
        visit::visit_expr_match(self, expr);
    }

    fn visit_expr_struct(&mut self, expr: &syn::ExprStruct) {
        if expr.rest.is_some() {
            for field in &expr.fields {
                if let syn::Member::Named(name) = &field.member {
                    self.add(name.span(), format!("the field `{name}` beside `..`"));
                }
            }
        }
        visit::visit_expr_struct(self, expr);
    }
}
