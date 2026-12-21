//! A model of one tenant's activity log, in two processes: work as the tenant that logs an
//! activity, in a transaction of a model's write or alone, reads the log, and cleans it, and the
//! tenancy package's delete of the tenant. Stateright checks the properties in each order of their
//! steps, and with a crash of a process at any step.
//!
//! A step is the code of one task between two `.await`s, so a step runs whole. The doc of each
//! step names the functions that it models. `rules/tests/architecture.rs` checks that `AWAITS` has
//! the `.await`s that the crate's `async fn`s have in src/, and that each other `async fn` of src/
//! is in `OUTSIDE_THE_MODEL`.
//!
//! The delete is Tenantry's, the tenancy package that this repository tests with. Each scenario
//! runs with a database for each tenant, and in one database, where the tenants have only their
//! rows in the tenant tables.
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
];

/// The calls that each `async fn` of src/ that the model runs awaits, in the order of its code.
/// Another task can run at each `.await`, so the steps of the model follow them.
/// `rules/tests/architecture.rs` reads the same list from src/, and fails when the code changes.
/// Then change the model first, and this list after it.
#[expect(dead_code, reason = "rules/tests/architecture.rs reads it")]
const AWAITS: &[(&str, &[&str])] = &[
    (
        "model::TenantActivity::insert_activity",
        &["insert_activity"],
    ),
    ("model::TenantActivity::clean_activities", &["delete"]),
    ("query::TenantActivityQuery::get", &["get"]),
];

/// Where the tenant's tables are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Driver {
    /// A database for each tenant. Tenantry's delete drops it, and Spatie's table goes with it.
    DatabaseForEachTenant,
    /// The tenant tables of the application's database hold the tenants' rows. Tenantry's delete
    /// removes the rows of each table that `tenant_table!` declares.
    OneDatabase,
}

/// The work that a task does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Op {
    /// Spatie's `PendingActivityLog::log`, outside a transaction.
    Log,
    /// A model's write in a transaction, whose observer logs its activity in the transaction.
    Write,
    /// `TenantActivityQuery::get` of the tenant's activities.
    Read,
    /// Spatie's `ModelActivityLog::clean` of the tenant's activities.
    Clean,
    /// Tenantry's `tenants::delete` of the tenant.
    Delete,
}

/// The step that a task takes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// Tenantry's `registry::run_as`: with a database for each tenant, the tenant must have its
    /// row and its database. In one database, work needs no row.
    Start,
    /// `TenantActivity::insert_activity`: Spatie's insert of the activity with the tenant's ID. Outside a
    /// transaction, it commits at once. In the write's transaction, no other transaction sees it
    /// until the commit. With a database for each tenant, an insert after the drop finds no table.
    Insert,
    /// The commit of the write's transaction, with the model's row and its activity.
    Commit,
    /// `TenantActivityQuery::get`: the read of the tenant's activities.
    Read,
    /// `TenantActivity::clean_activities`: the delete of the tenant's committed activities.
    DeleteRows,
    /// Tenantry's `registry::known`: the tenant must have its row.
    Known,
    /// Tenantry's `database::destroy`: drops the tenant's database, and Spatie's table with it. A
    /// transaction on the database fails at its next statement.
    Drop,
    /// Tenantry's `registry::remove`: one transaction deletes the rows of `activity_log` whose
    /// `tenant_id` is the tenant, and the tenant's row. It doesn't see a row of a transaction that
    /// hasn't committed.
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

impl Task {
    fn is_finished(&self) -> bool {
        matches!(self.step, Step::Done { .. })
    }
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
    /// A committed activity of the tenant in `activity_log`.
    activity: bool,
    /// The activity that a write inserted, and hasn't committed.
    inserted: bool,
    /// A delete returned. A delete that crashed after its drop has dropped the tenant's activities
    /// too: then `database` is false.
    deleted: bool,
    /// A clean deleted the tenant's activities.
    cleaned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct State {
    tenant: Tenant,
    tasks: Vec<Task>,
    /// A read saw an activity.
    seen: bool,
    /// A process crashed. The model has one crash at most, which keeps it small.
    crashed: bool,
}

impl State {
    fn finish(&mut self, index: usize, ok: bool) {
        self.tasks[index].step = Step::Done { ok };
    }

    /// Process `process` stops. Its tasks end without their next steps. A transaction of its
    /// steps that hasn't committed rolls back.
    fn crash(&mut self, process: usize) {
        for task in &mut self.tasks {
            if task.process == process && !task.is_finished() {
                if task.op == Op::Write && task.step == Step::Commit {
                    self.tenant.inserted = false;
                }
                task.step = Step::Done { ok: false };
            }
        }
        self.crashed = true;
    }

    fn succeeded(&self, op: Op) -> bool {
        let succeeded = |task: &Task| task.op == op && task.step == Step::Done { ok: true };
        self.tasks.iter().any(succeeded)
    }

    fn settled(&self) -> bool {
        self.tasks.iter().all(Task::is_finished)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Action {
    /// A step of one task.
    Step { task: usize, op: Op, step: Step },
    /// A process stops, such as when its server restarts, between two steps of its tasks.
    Crash { process: usize },
}

/// What the tenant has before the tasks start.
#[derive(Clone, Copy, Debug)]
enum Given {
    /// A tenant without activities.
    Nothing,
    /// A tenant with an activity.
    Logged,
}

struct Lifecycle {
    driver: Driver,
    given: Given,
    tasks: Vec<(usize, Op)>,
}

impl Model for Lifecycle {
    type State = State;
    type Action = Action;

    fn init_states(&self) -> Vec<State> {
        let tasks = self
            .tasks
            .iter()
            .map(|&(process, op)| Task {
                process,
                op,
                step: match op {
                    Op::Delete => Step::Known,
                    Op::Log | Op::Write | Op::Read | Op::Clean => Step::Start,
                },
            })
            .collect();

        vec![State {
            tenant: Tenant {
                row: true,
                database: true,
                activity: matches!(self.given, Given::Logged),
                inserted: false,
                deleted: false,
                cleaned: false,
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
        let (index, op, step) = match action {
            Action::Step { task, op, step } => (task, op, step),
            Action::Crash { process } => {
                state.crash(process);
                return Some(state);
            }
        };
        let one_database = self.driver == Driver::OneDatabase;
        let tenant = &mut state.tenant;
        let next = match step {
            Step::Start if !one_database && (!tenant.row || !tenant.database) => {
                state.finish(index, false);
                return Some(state);
            }
            Step::Start => match op {
                Op::Log | Op::Write => Step::Insert,
                Op::Read => Step::Read,
                Op::Clean => Step::DeleteRows,
                Op::Delete => Step::Known,
            },
            Step::Insert if tenant.database && op == Op::Write => {
                tenant.inserted = true;
                Step::Commit
            }
            Step::Insert if tenant.database => {
                tenant.activity = true;
                state.finish(index, true);
                return Some(state);
            }
            Step::Commit if tenant.database && tenant.inserted => {
                tenant.inserted = false;
                tenant.activity = true;
                state.finish(index, true);
                return Some(state);
            }
            Step::Read => {
                let ok = tenant.database;
                state.seen |= ok && tenant.activity;
                state.finish(index, ok);
                return Some(state);
            }
            Step::DeleteRows if tenant.database => {
                tenant.cleaned |= tenant.activity;
                tenant.activity = false;
                state.finish(index, true);
                return Some(state);
            }
            Step::Known if tenant.row => {
                if one_database {
                    Step::Remove
                } else {
                    Step::Drop
                }
            }
            Step::Insert | Step::Commit | Step::DeleteRows | Step::Known => {
                tenant.inserted = false;
                state.finish(index, false);
                return Some(state);
            }
            Step::Drop => {
                tenant.database = false;
                tenant.activity = false;
                tenant.inserted = false;
                Step::Remove
            }
            Step::Remove => {
                let ok = tenant.row;
                tenant.activity = false;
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
            Property::<Self>::always("a deleted tenant keeps no activities", |_, state| {
                !(state.settled() && state.tenant.deleted && state.tenant.activity)
            }),
            Property::<Self>::always(
                "a logged activity stays until a clean or a delete",
                |_, state| {
                    let logged = state.succeeded(Op::Log) || state.succeeded(Op::Write);
                    let deleting = state.tenant.deleted || !state.tenant.database;
                    !(state.settled()
                        && logged
                        && !state.tenant.activity
                        && !state.tenant.cleaned
                        && !deleting)
                },
            ),
        ];
        let has = |op: Op| self.tasks.iter().any(|&(_, work)| work == op);
        if has(Op::Log) {
            properties.push(Property::<Self>::sometimes("a log succeeds", |_, state| {
                state.succeeded(Op::Log)
            }));
        }
        if has(Op::Write) {
            properties.push(Property::<Self>::sometimes(
                "a write succeeds",
                |_, state| state.succeeded(Op::Write),
            ));
        }
        if has(Op::Clean) {
            properties.push(Property::<Self>::sometimes(
                "a clean succeeds",
                |_, state| state.succeeded(Op::Clean),
            ));
        }
        if has(Op::Delete) {
            properties.push(Property::<Self>::sometimes(
                "a delete succeeds",
                |_, state| state.succeeded(Op::Delete),
            ));
        }
        let logged = matches!(self.given, Given::Logged) || has(Op::Log) || has(Op::Write);
        if has(Op::Read) && logged {
            properties.push(Property::<Self>::sometimes(
                "a read sees the activity",
                |_, state| state.seen,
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

scenario!(two_logs, given: Given::Nothing, [(0, Op::Log), (1, Op::Log)]);
scenario!(a_write_and_a_read, given: Given::Nothing, [(0, Op::Write), (1, Op::Read)]);
scenario!(a_log_and_a_clean, given: Given::Nothing, [(0, Op::Log), (1, Op::Clean)]);
scenario!(a_write_and_a_clean, given: Given::Logged, [(0, Op::Write), (1, Op::Clean)]);
scenario!(a_read_while_the_tenant_is_deleted, given: Given::Logged, [(0, Op::Delete), (1, Op::Read)]);
scenario!(a_clean_while_the_tenant_is_deleted, given: Given::Logged, [(0, Op::Delete), (1, Op::Clean)]);
scenario!(two_deletes_and_a_read, given: Given::Logged, [(0, Op::Delete), (1, Op::Delete), (0, Op::Read)]);
scenario!(work_in_the_process_of_the_delete, given: Given::Logged, [(0, Op::Delete), (0, Op::Clean), (0, Op::Read)]);

// Work as the tenant that starts before the delete, or a job that runs after it, still runs. In one
// database, Tenantry's `registry::run_as` doesn't need the tenant's row, so a log writes an activity
// of the deleted tenant, and so does a write whose transaction commits after Tenantry's remove.
// With a database for each tenant, the dropped database takes the activity with it.
// `redhaven-tenant-contract` doesn't tell the crate that a tenant was deleted. The README says so in its
// limits.
fault!(
    a_log_while_the_tenant_is_deleted,
    given: Given::Nothing,
    [(0, Op::Delete), (1, Op::Log)],
    with_a_database_for_each_tenant: [],
    in_one_database: ["a deleted tenant keeps no activities"]
);
fault!(
    a_write_while_the_tenant_is_deleted,
    given: Given::Nothing,
    [(0, Op::Delete), (1, Op::Write)],
    with_a_database_for_each_tenant: [],
    in_one_database: ["a deleted tenant keeps no activities"]
);
