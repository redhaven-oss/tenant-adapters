//! A model of one tenant's tags and their assignments, in two processes: work as the tenant that
//! creates a tag, attaches one to a model, alone or with the create of its tag in one transaction,
//! orders, detaches, and reads them, and the tenancy package's delete of the tenant. Stateright
//! checks the properties in each order of their steps, and with a crash of a process at any step.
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
    (
        "model::TenantTag::updating",
        "The hook of an update of a tag's names. It neither creates nor deletes a row, and refuses \
         a tag of another tenant before Spatie's hook.",
    ),
    (
        "model::TenantTag::types",
        "A read of the tenant's types. It writes no row.",
    ),
    (
        "assignments::TenantTaggable::translated",
        "Spatie's read of the model's tags, through `TagModel::query`. It writes no row.",
    ),
    (
        "assignments::TenantTaggable::has_name",
        "Spatie's read of the model's tags, through `TagModel::query`. It writes no row.",
    ),
];

/// The calls that each `async fn` of src/ that the model runs awaits, in the order of its code.
/// Another task can run at each `.await`, so the steps of the model follow them.
/// `rules/tests/architecture.rs` reads the same list from src/, and fails when the code changes.
/// Then change the model first, and this list after it.
#[expect(dead_code, reason = "rules/tests/architecture.rs reads it")]
const AWAITS: &[(&str, &[&str])] = &[
    ("model::TenantTag::creating", &["max", "creating"]),
    (
        "model::TenantTag::set_order",
        &["transaction", "known", "update"],
    ),
    ("model::known", &["count", "count"]),
    (
        "assignments::TenantTaggable::attach",
        &["transaction", "known", "attach"],
    ),
    ("assignments::TenantTaggable::sync", &["replace"]),
    ("assignments::TenantTaggable::sync_with_type", &["replace"]),
    (
        "assignments::TenantTaggable::replace",
        &["transaction", "known", "delete", "attach"],
    ),
    ("assignments::TenantTaggable::attach_names", &["names"]),
    ("assignments::TenantTaggable::sync_names", &["names"]),
    (
        "assignments::TenantTaggable::sync_names_with_type",
        &["names"],
    ),
    (
        "assignments::TenantTaggable::names",
        &[
            "transaction",
            "find_many_or_create",
            "attach",
            "sync",
            "sync_with_type",
        ],
    ),
    ("assignments::TenantTaggable::detach", &["delete"]),
    ("assignments::TenantTaggable::detach_names", &["delete"]),
    ("assignments::TenantTaggable::detach_all", &["delete"]),
    ("assignments::TenantTaggable::has_tag", &["exists"]),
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
    /// Spatie's `Tags::find_or_create` of a new tag, which commits at once.
    Create,
    /// `TenantTaggable::attach`, `sync`, or `sync_with_type` of the tenant's tag, in a transaction.
    Attach,
    /// `TenantTaggable::attach_names`, `sync_names`, or `sync_names_with_type` of a new name: the
    /// create of the tag and its assignment in one transaction.
    AttachNames,
    /// `TenantTag::set_order` of the tenant's tag, in a transaction.
    Order,
    /// `TenantTaggable::detach`, `detach_names`, or `detach_all`.
    Detach,
    /// `TenantTaggable::has_tag`.
    Read,
    /// Tenantry's `tenants::delete` of the tenant.
    Delete,
}

/// The step that a task takes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// Tenantry's `registry::run_as`: with a database for each tenant, the tenant must have its
    /// row and its database. In one database, work needs no row.
    Start,
    /// `TenantTag::creating`'s `max`: the read of the tenant's last place in the order.
    Max,
    /// `TenantTag::creating`'s call of Spatie's hook, then the framework's insert of the tag. A
    /// create alone commits at once. In the transaction of `names`, no other transaction sees the
    /// tag until the commit.
    InsertTag,
    /// `known`: the two counts of the tag of the tenant. It fails when the tag is gone: a delete
    /// committed between the steps. The transaction sees its own tag.
    Known,
    /// Spatie's `Taggable::attach`: its count of the tag, and its insert of the assignment. Its
    /// foreign key fails when the tag is gone. Until the commit, the row holds a lock on the tag,
    /// and a delete of the tag waits for the commit.
    InsertAssignment,
    /// The commit of the transaction.
    Commit,
    /// `TenantTag::set_order`'s `update` of the tag's place, and the commit. It writes no new row.
    Update,
    /// The `delete` of the model's assignments of the tenant's tags.
    DeleteRows,
    /// `TenantTaggable::has_tag`'s `exists`.
    Read,
    /// Tenantry's `registry::known`: the tenant must have its row.
    KnownTenant,
    /// Tenantry's `database::destroy`: drops the tenant's database, and Spatie's tables with it. A
    /// transaction on the database fails at its next statement.
    Drop,
    /// Tenantry's `registry::remove`: one transaction deletes the rows of `tags` whose `tenant_id`
    /// is the tenant, their assignments by the foreign key, and the tenant's row. It doesn't see a
    /// row of a transaction that hasn't committed, and waits for the commit of an assignment of a
    /// tag that it deletes.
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
    /// A committed tag of the tenant in `tags`.
    tag: bool,
    /// A committed assignment of the tenant's tag in `taggables`.
    assignment: bool,
    /// The tag that `names` inserted, and hasn't committed.
    new_tag: bool,
    /// The assignment that an attach inserted, and hasn't committed. It holds a lock on the tag.
    locked: bool,
    /// The assignment of the new tag that `names` inserted, and hasn't committed.
    new_assignment: bool,
    /// A delete returned.
    deleted: bool,
    /// A detach deleted the assignment.
    detached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct State {
    tenant: Tenant,
    tasks: Vec<Task>,
    /// A read saw the assignment.
    seen: bool,
    /// A process crashed. The model has one crash at most, which keeps it small.
    crashed: bool,
}

impl State {
    fn finish(&mut self, index: usize, ok: bool) {
        self.tasks[index].step = Step::Done { ok };
    }

    /// The transaction of task `index` rolls back.
    fn roll_back(&mut self, index: usize) {
        match self.tasks[index].op {
            Op::Attach => self.tenant.locked = false,
            Op::AttachNames => {
                self.tenant.new_tag = false;
                self.tenant.new_assignment = false;
            }
            _ => {}
        }
    }

    fn fail(&mut self, index: usize) {
        self.roll_back(index);
        self.finish(index, false);
    }

    /// Process `process` stops. Its tasks end without their next steps. A transaction of its
    /// steps that hasn't committed rolls back.
    fn crash(&mut self, process: usize) {
        for index in 0..self.tasks.len() {
            let task = &self.tasks[index];
            if task.process == process && !task.is_finished() {
                self.fail(index);
            }
        }
        self.crashed = true;
    }

    /// The last step of task `index`, which succeeds: a commit, an update, a delete, or a read.
    fn last_step(&mut self, index: usize, step: Step) {
        let tenant = &mut self.tenant;
        match (step, self.tasks[index].op) {
            (Step::Commit, Op::AttachNames) => {
                tenant.tag = true;
                tenant.new_tag = false;
                tenant.new_assignment = false;
                tenant.assignment = true;
            }
            (Step::Commit, _) => {
                tenant.locked = false;
                tenant.assignment = true;
            }
            (Step::DeleteRows, _) => {
                tenant.detached |= tenant.assignment;
                tenant.assignment = false;
            }
            (Step::Read, _) => self.seen |= tenant.assignment,
            _ => {}
        }
        self.finish(index, true);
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
    /// A tenant without tags.
    Nothing,
    /// A tenant with a tag.
    Tagged,
    /// A tenant with a tag, which a model has.
    Assigned,
}

/// A property's check of a state.
type Condition = fn(&Lifecycle, &State) -> bool;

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
                    Op::Delete => Step::KnownTenant,
                    _ => Step::Start,
                },
            })
            .collect();

        vec![State {
            tenant: Tenant {
                row: true,
                database: true,
                tag: !matches!(self.given, Given::Nothing),
                assignment: matches!(self.given, Given::Assigned),
                new_tag: false,
                locked: false,
                new_assignment: false,
                deleted: false,
                detached: false,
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
        let sees_the_tag = tenant.tag || (op == Op::AttachNames && tenant.new_tag);
        let next = match step {
            Step::Start if !one_database && (!tenant.row || !tenant.database) => {
                state.fail(index);
                return Some(state);
            }
            Step::Start => match op {
                Op::Create | Op::AttachNames => Step::Max,
                Op::Attach | Op::Order => Step::Known,
                Op::Detach => Step::DeleteRows,
                Op::Read => Step::Read,
                Op::Delete => Step::KnownTenant,
            },
            Step::Max if tenant.database => Step::InsertTag,
            Step::InsertTag if tenant.database && op == Op::AttachNames => {
                tenant.new_tag = true;
                Step::Known
            }
            Step::InsertTag if tenant.database => {
                tenant.tag = true;
                state.finish(index, true);
                return Some(state);
            }
            Step::Known if tenant.database && sees_the_tag => match op {
                Op::Order => Step::Update,
                _ => Step::InsertAssignment,
            },
            Step::InsertAssignment if tenant.database && sees_the_tag => {
                if op == Op::AttachNames {
                    tenant.new_assignment = true;
                } else {
                    tenant.locked = true;
                }
                Step::Commit
            }
            Step::Commit | Step::Update | Step::DeleteRows | Step::Read if tenant.database => {
                state.last_step(index, step);
                return Some(state);
            }
            Step::KnownTenant if tenant.row => {
                if one_database {
                    Step::Remove
                } else {
                    Step::Drop
                }
            }
            Step::Remove if tenant.locked => return None,
            Step::Max
            | Step::InsertTag
            | Step::Known
            | Step::InsertAssignment
            | Step::Commit
            | Step::Update
            | Step::DeleteRows
            | Step::Read
            | Step::KnownTenant => {
                state.fail(index);
                return Some(state);
            }
            Step::Drop => {
                tenant.database = false;
                tenant.tag = false;
                tenant.assignment = false;
                tenant.new_tag = false;
                tenant.locked = false;
                tenant.new_assignment = false;
                Step::Remove
            }
            Step::Remove => {
                let ok = tenant.row;
                tenant.tag = false;
                tenant.assignment = false;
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
            Property::<Self>::always("a deleted tenant keeps no tags", |_, state| {
                !(state.settled() && state.tenant.deleted && state.tenant.tag)
            }),
            Property::<Self>::always("a deleted tenant keeps no assignments", |_, state| {
                !(state.settled() && state.tenant.deleted && state.tenant.assignment)
            }),
            Property::<Self>::always("each assignment has its tag", |_, state| {
                !state.tenant.assignment || state.tenant.tag
            }),
            Property::<Self>::always(
                "an attached tag stays until a detach or a delete",
                |_, state| {
                    let attached = state.succeeded(Op::Attach) || state.succeeded(Op::AttachNames);
                    let deleting = state.tenant.deleted || !state.tenant.database;
                    !(state.settled()
                        && attached
                        && !state.tenant.assignment
                        && !state.tenant.detached
                        && !deleting)
                },
            ),
        ];
        let has = |op: Op| self.tasks.iter().any(|&(_, work)| work == op);
        let succeeds: [(Op, &'static str, Condition); 6] = [
            (Op::Create, "a create succeeds", |_, state| {
                state.succeeded(Op::Create)
            }),
            (Op::Attach, "an attach succeeds", |_, state| {
                state.succeeded(Op::Attach)
            }),
            (
                Op::AttachNames,
                "an attach of names succeeds",
                |_, state| state.succeeded(Op::AttachNames),
            ),
            (Op::Order, "an order succeeds", |_, state| {
                state.succeeded(Op::Order)
            }),
            (Op::Detach, "a detach succeeds", |_, state| {
                state.succeeded(Op::Detach)
            }),
            (Op::Delete, "a delete succeeds", |_, state| {
                state.succeeded(Op::Delete)
            }),
        ];
        for (op, name, condition) in succeeds {
            if has(op) {
                properties.push(Property::<Self>::sometimes(name, condition));
            }
        }
        let assigned = matches!(self.given, Given::Assigned) || has(Op::Attach);
        if has(Op::Read) && assigned {
            properties.push(Property::<Self>::sometimes(
                "a read sees the assignment",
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

scenario!(two_creates, given: Given::Nothing, [(0, Op::Create), (1, Op::Create)]);
scenario!(an_attach_and_a_read, given: Given::Tagged, [(0, Op::Attach), (1, Op::Read)]);
scenario!(an_attach_and_a_detach, given: Given::Tagged, [(0, Op::Attach), (1, Op::Detach)]);
scenario!(an_attach_of_names_and_an_order, given: Given::Tagged, [(0, Op::AttachNames), (1, Op::Order)]);
scenario!(an_attach_while_the_tenant_is_deleted, given: Given::Tagged, [(0, Op::Delete), (1, Op::Attach)]);
scenario!(an_order_while_the_tenant_is_deleted, given: Given::Tagged, [(0, Op::Delete), (1, Op::Order)]);
scenario!(a_detach_while_the_tenant_is_deleted, given: Given::Assigned, [(0, Op::Delete), (1, Op::Detach)]);
scenario!(a_read_while_the_tenant_is_deleted, given: Given::Assigned, [(0, Op::Delete), (1, Op::Read)]);
scenario!(two_deletes_and_a_read, given: Given::Assigned, [(0, Op::Delete), (1, Op::Delete), (0, Op::Read)]);
scenario!(work_in_the_process_of_the_delete, given: Given::Assigned, [(0, Op::Delete), (0, Op::Detach), (0, Op::Read)]);

// Work as the tenant that starts before the delete, or a job that runs after it, still runs. In one
// database, Tenantry's `registry::run_as` doesn't need the tenant's row, so a create writes a tag
// of the deleted tenant, and so does an attach of names whose transaction commits after Tenantry's
// remove, with its assignment. With a database for each tenant, the dropped database takes them
// with it. `redhaven-tenant-contract` doesn't tell the crate that a tenant was deleted. The README says so
// in its limits.
fault!(
    a_create_while_the_tenant_is_deleted,
    given: Given::Nothing,
    [(0, Op::Delete), (1, Op::Create)],
    with_a_database_for_each_tenant: [],
    in_one_database: ["a deleted tenant keeps no tags"]
);
fault!(
    an_attach_of_names_while_the_tenant_is_deleted,
    given: Given::Nothing,
    [(0, Op::Delete), (1, Op::AttachNames)],
    with_a_database_for_each_tenant: [],
    in_one_database: ["a deleted tenant keeps no tags", "a deleted tenant keeps no assignments"]
);
