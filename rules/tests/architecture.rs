//! Rules for the shape of each adapter and of the repository, read from their syntax and their
//! manifests. Each rule runs over each adapter. Each failure says how to fix it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use syn::Item;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

#[path = "../../tests/architecture/shape.rs"]
mod shape;

use shape::{Library, Surface, is_a_test, last};

/// One adapter: its folder of `adapters/`, the crate of the package that it adapts, its modules
/// from the bottom layer up, and the framework's surfaces that only some of its modules use.
struct Adapter {
    folder: &'static str,
    adapts: &'static str,
    /// A module uses only the modules below it.
    layers: &'static [&'static str],
    /// Each surface, with the only modules that use it, and what the others do instead. The
    /// surfaces of `SURFACES` hold for each adapter too.
    surfaces: &'static [Surface],
}

impl Adapter {
    fn library(&self) -> Library {
        Library {
            folder: format!("adapters/{}/src", self.folder),
            layers: self.layers,
            surfaces: [SURFACES, self.surfaces].concat(),
        }
    }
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
const SURFACES: &[Surface] = &[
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

/// The folders and files of the repository's root that are no tool: the packages, the build, what
/// a reader of the repository opens, and `tests`, which an adapter publishes of its own. Each other
/// one is a tool, which each adapter's `exclude` names.
const NO_TOOL: [&str; 11] = [
    ".git",
    ".gitignore",
    "Cargo.lock",
    "Cargo.toml",
    "LICENSE",
    "README.md",
    "adapters",
    "rules",
    "target",
    "tests",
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

/// The library of each adapter.
fn libraries() -> Vec<Library> {
    ADAPTERS.iter().map(Adapter::library).collect()
}

#[test]
fn each_module_uses_only_the_modules_below_it() {
    let broken = shape::layers(&libraries());
    assert!(broken.is_empty(), "\n{broken}\n");
}

#[test]
fn only_its_owners_use_each_framework_surface() {
    let broken = shape::surfaces(&libraries());
    assert!(broken.is_empty(), "\n{broken}\n");
}

#[test]
fn src_uses_no_item_that_the_framework_hides() {
    let broken = shape::hidden(&libraries());
    assert!(broken.is_empty(), "\n{broken}\n");
}

#[test]
fn the_library_has_no_comments() {
    let broken = shape::comments(&libraries());
    assert!(broken.is_empty(), "\n{broken}\n");
}

#[test]
fn private_items_have_no_docs() {
    let broken = shape::private_docs(&libraries());
    assert!(broken.is_empty(), "\n{broken}\n");
}

#[test]
fn a_function_that_cargo_mutants_skips_holds_no_logic() {
    let broken = shape::unmutated(&libraries());
    assert!(broken.is_empty(), "\n{broken}\n");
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
        let declared: usize = adapter
            .library()
            .files()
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
    for (module, text) in adapter.library().files() {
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
