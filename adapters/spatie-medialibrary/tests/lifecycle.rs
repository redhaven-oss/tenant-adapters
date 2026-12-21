//! A model of one tenant's media item, its row and its file, in two processes: work as the tenant
//! that adds the item, reads it, and removes it, and the tenancy package's delete of the tenant.
//! Stateright checks the properties in each order of their steps, and with a crash of a process at
//! any step.
//!
//! A step is the code of one task between two `.await`s, so a step runs whole. The doc of each
//! step names the functions that it models. `rules/tests/architecture.rs` checks that `AWAITS` has
//! the `.await`s that the crate's `async fn`s have in src/, and that each other `async fn` of src/
//! is in `OUTSIDE_THE_MODEL`.
//!
//! The delete is Tenantry's, the tenancy package that this repository tests with. Each scenario
//! runs with a database for each tenant, and in one database, where the tenants have only their
//! rows in the tenant tables. Each tenant's files are in its directory of the disk.
//!
//! A `fault!` scenario breaks one property: a fault that the code still has. It fails when the
//! model no longer breaks it.

use std::collections::BTreeSet;

use stateright::{Checker, Expectation, Model, Property};

/// The `async fn`s of src/ that no step of the model runs, each with why.
#[expect(dead_code, reason = "rules/tests/architecture.rs reads it")]
const OUTSIDE_THE_MODEL: &[(&str, &str)] = &[
    (
        "schema::create_tables",
        "A migration. It runs before any work of a tenant, never beside it.",
    ),
    (
        "schema::add_tenant_columns",
        "A migration. It runs before any work of a tenant, never beside it.",
    ),
    (
        "repository::get_many",
        "The read of many owners' media. It is the `Read` step with other owners: the model has \
         one owner.",
    ),
    (
        "repository::page",
        "The read of a page of every media item, for Spatie's maintenance commands. It is the \
         `Read` step with another filter.",
    ),
];

/// The calls that each `async fn` of src/ that the model runs awaits, in the order of its code.
/// Another task can run at each `.await`, so the steps of the model follow them.
/// `rules/tests/architecture.rs` reads the same list from src/, and fails when the code changes.
/// Then change the model first, and this list after it.
#[expect(dead_code, reason = "rules/tests/architecture.rs reads it")]
const AWAITS: &[(&str, &[&str])] = &[
    ("repository::find", &["find"]),
    ("repository::get", &["get"]),
    ("repository::insert", &["create!"]),
    ("repository::update", &["update_values"]),
    ("repository::delete", &["delete"]),
];

/// Where the tenant's tables are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Driver {
    /// A database for each tenant. Tenantry's delete drops it, and Spatie's tables go with it.
    DatabaseForEachTenant,
    /// The tenant tables of the application's database hold the tenants' rows. Tenantry's delete
    /// removes the rows of each table that `tenant_table!` declares.
    OneDatabase,
}

/// The work that a task does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Op {
    /// Spatie's `FileAdder::to_media_collection` of a file of the article `1`.
    Add,
    /// Spatie's `MediaLibrary::get_media` of the article `1`.
    Read,
    /// Spatie's `MediaLibrary::delete_media` of the media item.
    Remove,
    /// Tenantry's `tenants::delete` of the tenant.
    Delete,
}

/// The step that a task takes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// Tenantry's `registry::run_as`: with a database for each tenant, the tenant must have its
    /// row and its database. In one database, work needs no row.
    Start,
    /// `repository::insert`, in Spatie's transaction of the add: the row of the media item, which
    /// no other transaction sees until the commit. With a database for each tenant, an insert after
    /// the drop finds no table. Spatie's `get` of the collection before it is the `Read` step.
    Insert,
    /// Spatie's write of the file, at `TenantPathGenerator`'s path in the tenant's directory. A
    /// disk has no transaction, so the file is there at once, and stays when the transaction
    /// rolls back.
    Write,
    /// `repository::update` of the row with the file's path, in the transaction.
    Update,
    /// The commit of Spatie's transaction of the add.
    Commit,
    /// Spatie's clean up of a failed add: `repository::find` of the row. When the row isn't
    /// there, it deletes the file. When the find fails, the file stays.
    Clean,
    /// `repository::get` of the article's media.
    Read,
    /// Spatie's `delete_media`: `repository::find` of the item.
    Find,
    /// Spatie's `delete_media`: `repository::delete` of the row, and the dispatch of the job
    /// `CleanupMedia`, which deletes the file. One transaction holds both.
    DeleteRow,
    /// Tenantry's `registry::known`: the tenant must have its row.
    Known,
    /// Tenantry's `database::destroy`: drops the tenant's database, and Spatie's tables with it. A
    /// transaction on the database fails at its next statement.
    Drop,
    /// Tenantry's `registry::delete_files`: deletes the tenant's directory on each disk.
    DeleteFiles,
    /// Tenantry's `registry::remove`: one transaction deletes the rows of `media` and
    /// `temporary_uploads` whose `tenant_id` is the tenant, and the tenant's row. It doesn't see
    /// a row of a transaction that hasn't committed.
    Remove,
    Done {
        ok: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Task {
    process: usize,
    op: Op,
    step: Step,
}

/// What the model keeps of the tenant.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one fact of the tenant"
)]
struct Tenant {
    /// The tenant's row in Tenantry's `tenants` table.
    row: bool,
    /// The tenant's database exists. In one database, it always does.
    database: bool,
    /// The committed row of the media item in `media`.
    media: bool,
    /// The row of the media item that an add inserted, and hasn't committed.
    inserted: bool,
    /// The media item's file in the tenant's directory.
    file: bool,
    /// A job `CleanupMedia` of the media item waits in the queue.
    cleanup: bool,
    /// A delete returned.
    deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct State {
    tenant: Tenant,
    tasks: Vec<Task>,
    /// A read saw the media item.
    seen: bool,
    /// A process crashed. The model has one crash at most, which keeps it small.
    crashed: bool,
}

impl State {
    fn finish(&mut self, index: usize, ok: bool) {
        self.tasks[index].step = Step::Done { ok };
    }

    /// Process `process` stops. Its tasks end without their next steps. A transaction of its
    /// steps that hasn't committed rolls back. A file stays, and so does a queued job.
    fn crash(&mut self, process: usize) {
        for task in &mut self.tasks {
            if task.process == process && !task.is_finished() {
                if task.op == Op::Add && matches!(task.step, Step::Update | Step::Commit) {
                    self.tenant.inserted = false;
                }
                task.step = Step::Done { ok: false };
            }
        }
        self.crashed = true;
    }

    /// A crash, or the worker's run of the job `CleanupMedia`.
    fn outside_a_task(&mut self, action: &Action) {
        match *action {
            Action::Crash { process } => self.crash(process),
            Action::Cleanup => {
                self.tenant.file = false;
                self.tenant.cleanup = false;
            }
            Action::Step { .. } => {}
        }
    }

    fn succeeded(&self, op: Op) -> bool {
        let succeeded = |task: &Task| task.op == op && task.step == Step::Done { ok: true };
        self.tasks.iter().any(succeeded)
    }

    /// Each task is done, and no job waits.
    fn settled(&self) -> bool {
        self.tasks.iter().all(Task::is_finished) && !self.tenant.cleanup
    }
}

impl Task {
    fn is_finished(&self) -> bool {
        matches!(self.step, Step::Done { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Action {
    /// A step of one task.
    Step { task: usize, op: Op, step: Step },
    /// A worker runs the job `CleanupMedia`, outside the tenant: it deletes the file at the media
    /// item's path, and reads no row.
    Cleanup,
    /// A process stops, such as when its server restarts, between two steps of its tasks.
    Crash { process: usize },
}

/// What the tenant has before the tasks start.
#[derive(Clone, Copy, Debug)]
enum Given {
    /// A tenant without media.
    Nothing,
    /// A tenant with the media item and its file.
    Added,
}

struct Lifecycle {
    driver: Driver,
    given: Given,
    tasks: Vec<(usize, Op)>,
}

impl Lifecycle {
    fn one_database(&self) -> bool {
        self.driver == Driver::OneDatabase
    }
}

impl Model for Lifecycle {
    type State = State;
    type Action = Action;

    fn init_states(&self) -> Vec<State> {
        let added = matches!(self.given, Given::Added);
        let tasks = self
            .tasks
            .iter()
            .map(|&(process, op)| Task {
                process,
                op,
                step: match op {
                    Op::Delete => Step::Known,
                    Op::Add | Op::Read | Op::Remove => Step::Start,
                },
            })
            .collect();

        vec![State {
            tenant: Tenant {
                row: true,
                database: true,
                media: added,
                inserted: false,
                file: added,
                cleanup: false,
                deleted: false,
            },
            tasks,
            seen: false,
            crashed: false,
        }]
    }

    fn actions(&self, state: &State, actions: &mut Vec<Action>) {
        for (task, work) in state.tasks.iter().enumerate() {
            if !work.is_finished() {
                actions.push(Action::Step {
                    task,
                    op: work.op,
                    step: work.step,
                });
            }
        }
        if state.tenant.cleanup {
            actions.push(Action::Cleanup);
        }
        if !state.crashed {
            let processes: BTreeSet<usize> = state
                .tasks
                .iter()
                .filter(|task| !task.is_finished())
                .map(|task| task.process)
                .collect();
            actions.extend(
                processes
                    .into_iter()
                    .map(|process| Action::Crash { process }),
            );
        }
    }

    fn next_state(&self, last: &State, action: Action) -> Option<State> {
        let mut state = last.clone();
        let Action::Step {
            task: index,
            op,
            step,
        } = action
        else {
            state.outside_a_task(&action);
            return Some(state);
        };
        let one_database = self.one_database();
        let tenant = &mut state.tenant;
        let next = match step {
            Step::Start if !one_database && (!tenant.row || !tenant.database) => {
                state.finish(index, false);
                return Some(state);
            }
            Step::Start => match op {
                Op::Add if tenant.media || tenant.inserted => {
                    state.finish(index, false);
                    return Some(state);
                }
                Op::Add => Step::Insert,
                Op::Read => Step::Read,
                Op::Remove | Op::Delete => Step::Find,
            },
            Step::Insert if tenant.database => {
                tenant.inserted = true;
                Step::Write
            }
            Step::Write => {
                tenant.file = true;
                Step::Update
            }
            Step::Update if tenant.database && tenant.inserted => Step::Commit,
            Step::Commit if tenant.database && tenant.inserted => {
                tenant.inserted = false;
                tenant.media = true;
                state.finish(index, true);
                return Some(state);
            }
            Step::Update | Step::Commit => {
                tenant.inserted = false;
                Step::Clean
            }
            Step::Clean => {
                if tenant.database && !tenant.media {
                    tenant.file = false;
                }
                state.finish(index, false);
                return Some(state);
            }
            Step::Read => {
                let ok = tenant.database;
                state.seen |= ok && tenant.media;
                state.finish(index, ok);
                return Some(state);
            }
            Step::Find if tenant.database && tenant.media => Step::DeleteRow,
            Step::DeleteRow if tenant.database && tenant.media => {
                tenant.media = false;
                tenant.cleanup = true;
                state.finish(index, true);
                return Some(state);
            }
            Step::Known if tenant.row => {
                if one_database {
                    Step::DeleteFiles
                } else {
                    Step::Drop
                }
            }
            Step::Insert | Step::Find | Step::DeleteRow | Step::Known => {
                state.finish(index, false);
                return Some(state);
            }
            Step::Drop => {
                tenant.database = false;
                tenant.media = false;
                tenant.inserted = false;
                Step::DeleteFiles
            }
            Step::DeleteFiles => {
                tenant.file = false;
                Step::Remove
            }
            Step::Remove => {
                let ok = tenant.row;
                tenant.media = false;
                tenant.row = false;
                tenant.deleted |= ok;
                state.finish(index, ok);
                return Some(state);
            }
            Step::Done { .. } => return None,
        };
        state.tasks[index].step = next;

        Some(state)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        let mut properties = vec![
            Property::<Self>::always("a deleted tenant keeps no rows", |_, state| {
                !(state.settled() && state.tenant.deleted && state.tenant.media)
            }),
            Property::<Self>::always("a deleted tenant keeps no files", |_, state| {
                !(state.settled() && state.tenant.deleted && state.tenant.file)
            }),
            Property::<Self>::always(
                "a media item has its file once the work is done",
                |_, state| {
                    !(state.settled() && state.tenant.media && !state.tenant.file)
                        || state.tasks.iter().any(|task| task.op == Op::Delete)
                },
            ),
        ];
        let has = |op: Op| self.tasks.iter().any(|&(_, work)| work == op);
        if has(Op::Add) && matches!(self.given, Given::Nothing) {
            properties.push(Property::<Self>::sometimes(
                "an add succeeds",
                |_, state| state.succeeded(Op::Add),
            ));
        }
        if has(Op::Read) && (matches!(self.given, Given::Added) || has(Op::Add)) {
            properties.push(Property::<Self>::sometimes(
                "a read sees the media item",
                |_, state| state.seen,
            ));
        }
        if has(Op::Remove) && (matches!(self.given, Given::Added) || has(Op::Add)) {
            properties.push(Property::<Self>::sometimes(
                "a remove succeeds",
                |_, state| state.succeeded(Op::Remove),
            ));
        }
        if has(Op::Delete) {
            properties.push(Property::<Self>::sometimes(
                "a delete succeeds",
                |_, state| state.succeeded(Op::Delete),
            ));
        }

        properties
    }
}

fn model(driver: Driver, given: Given, tasks: &[(usize, Op)]) -> Lifecycle {
    Lifecycle {
        driver,
        given,
        tasks: tasks.to_vec(),
    }
}

fn check(driver: Driver, given: Given, tasks: &[(usize, Op)]) {
    model(driver, given, tasks)
        .checker()
        .spawn_bfs()
        .join()
        .assert_properties();
}

/// Checks that the model breaks each property of `faults`, and keeps each other one. A fault of
/// the code that a later change fixes.
fn check_faults(driver: Driver, given: Given, tasks: &[(usize, Op)], faults: &[&str]) {
    let model = model(driver, given, tasks);
    let expected: BTreeSet<&str> = model
        .properties()
        .iter()
        .filter(|property| {
            property.expectation != Expectation::Always || faults.contains(&property.name)
        })
        .map(|property| property.name)
        .collect();

    let checker = model.checker().spawn_bfs().join();
    let found: BTreeSet<&str> = checker.discoveries().keys().copied().collect();
    assert_eq!(
        found, expected,
        "\nThe model no longer breaks only {faults:?}. If the code doesn't have a fault now, \
         remove it from the scenario, or move the scenario to `scenario!`.\n"
    );
}

/// A test with a database for each tenant, and a test in one database, of tasks in their processes.
macro_rules! scenario {
    ($name:ident, given: $given:expr, $tasks:expr) => {
        mod $name {
            use super::*;

            #[test]
            fn with_a_database_for_each_tenant() {
                check(Driver::DatabaseForEachTenant, $given, &$tasks);
            }

            #[test]
            fn in_one_database() {
                check(Driver::OneDatabase, $given, &$tasks);
            }
        }
    };
}

/// A scenario whose tasks break the properties of each driver: faults that the code still has.
macro_rules! fault {
    (
        $name:ident,
        given: $given:expr,
        $tasks:expr,
        with_a_database_for_each_tenant: $each:expr,
        in_one_database: $one:expr
    ) => {
        mod $name {
            use super::*;

            #[test]
            fn with_a_database_for_each_tenant() {
                check_faults(Driver::DatabaseForEachTenant, $given, &$tasks, &$each);
            }

            #[test]
            fn in_one_database() {
                check_faults(Driver::OneDatabase, $given, &$tasks, &$one);
            }
        }
    };
}

scenario!(two_adds_of_one_item, given: Given::Nothing, [(0, Op::Add), (1, Op::Add)]);
scenario!(an_add_and_a_read, given: Given::Nothing, [(0, Op::Add), (1, Op::Read)]);
scenario!(an_add_and_a_remove, given: Given::Nothing, [(0, Op::Add), (1, Op::Remove)]);
scenario!(two_removes, given: Given::Added, [(0, Op::Remove), (1, Op::Remove)]);
scenario!(a_read_while_the_tenant_is_deleted, given: Given::Added, [(0, Op::Delete), (1, Op::Read)]);
scenario!(a_remove_while_the_tenant_is_deleted, given: Given::Added, [(0, Op::Delete), (1, Op::Remove)]);
scenario!(two_deletes_and_a_read, given: Given::Added, [(0, Op::Delete), (1, Op::Delete), (0, Op::Read)]);
scenario!(work_in_the_process_of_the_delete, given: Given::Added, [(0, Op::Delete), (0, Op::Remove), (0, Op::Read)]);

// Work as the tenant that starts before the delete, or a job that runs after it, still runs. In one
// database, Tenantry's `registry::run_as` doesn't need the tenant's row, so the add writes a row
// and a file of the deleted tenant. With a database for each tenant, the add's write of the file
// can come after Tenantry's delete of the tenant's directory: the disk has no transaction, and
// Spatie's clean up can't read the dropped database. `redhaven-tenant-contract` doesn't tell the crate that
// a tenant was deleted. The README says so in its limits.
fault!(
    an_add_while_the_tenant_is_deleted,
    given: Given::Nothing,
    [(0, Op::Delete), (1, Op::Add)],
    with_a_database_for_each_tenant: ["a deleted tenant keeps no files"],
    in_one_database: ["a deleted tenant keeps no rows", "a deleted tenant keeps no files"]
);
