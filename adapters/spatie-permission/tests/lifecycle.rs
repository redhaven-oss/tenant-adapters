//! A model of one tenant's rows of Spatie's tables in two processes: work as the tenant that
//! creates a role, assigns it, and checks it, and the tenancy package's delete of the tenant.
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
        "models::TenantPermission::names",
        "A read of the permissions. It writes nothing, and the model has the roles alone.",
    ),
    (
        "helpers::registrar",
        "It resolves the registrar from the container, and reads no row.",
    ),
    (
        "models::TenantPermission::create_permission",
        "The insert of a permission. It is the `InsertRole` step with another table: the model has \
         the roles alone.",
    ),
];

/// The calls that each `async fn` of src/ that the model runs awaits, in the order of its code.
/// Another task can run at each `.await`, so the steps of the model follow them.
/// `rules/tests/architecture.rs` reads the same list from src/, and fails when the code changes.
/// Then change the model first, and this list after it.
#[expect(dead_code, reason = "rules/tests/architecture.rs reads it")]
const AWAITS: &[(&str, &[&str])] = &[
    ("models::TenantRole::create_role", &["create!"]),
    ("models::TenantTeamRole::create_role", &["create!"]),
    (
        "models::delete_model_assignments",
        &["transaction", "delete"],
    ),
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
    /// `Registrar::create_role` of the role `admin`, which calls `TenantRole::create_role`.
    CreateRole,
    /// `User::assign_role("admin")` of an account.
    Assign,
    /// `User::get_role_names` of the account.
    Check,
    /// The crate's `delete_model_assignments` of the account.
    Unassign,
    /// Tenantry's `tenants::delete` of the tenant.
    Delete,
}

/// The step that a task takes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Step {
    /// Tenantry's `registry::run_as`: with a database for each tenant, the tenant must have its
    /// row and its database. In one database, work needs no row.
    Start,
    /// `TenantRole::create_role`: `Tenant::of_the_work`, then the insert of the role. The unique
    /// key on the tenant, the name, and the guard refuses a second role `admin`. With a database
    /// for each tenant, an insert after the drop finds no table.
    InsertRole,
    /// Spatie's `User::assign_role`: reads the role through `GrantModel::query`, which holds the
    /// tenant's roles alone.
    FindRole,
    /// Spatie's `User::assign_role`: inserts the row of `model_has_roles`. Its foreign key refuses
    /// a role that no longer exists.
    InsertAssignment,
    /// Spatie's `User::get_role_names`: reads the assignments whose role `GrantModel::query` holds.
    Read,
    /// The crate's `delete_model_assignments`: one transaction deletes the account's rows of
    /// `model_has_roles` and `model_has_permissions` whose role or permission is the tenant's. With
    /// a database for each tenant, a delete after the drop finds no table.
    DeleteAssignments,
    /// Tenantry's `registry::known`: the tenant must have its row.
    Known,
    /// Tenantry's `database::destroy`: drops the tenant's database, and Spatie's tables with it.
    Drop,
    /// Tenantry's `registry::remove`: one transaction deletes the rows of `roles` and
    /// `permissions` whose `tenant_id` is the tenant, and the tenant's row. The foreign keys of
    /// Spatie's pivots cascade, so the tenant's assignments go with its roles.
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
    /// The tenant's role `admin` in `roles`.
    role: bool,
    /// The account's row in `model_has_roles`, of the role `admin`.
    assignment: bool,
    /// A delete returned.
    deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct State {
    tenant: Tenant,
    tasks: Vec<Task>,
    /// A check read the role `admin` of the account.
    seen: bool,
    /// A process crashed. The model has one crash at most, which keeps it small.
    crashed: bool,
}

impl State {
    fn finish(&mut self, index: usize, ok: bool) {
        self.tasks[index].step = Step::Done { ok };
    }

    /// Process `process` stops. Its tasks end without their next steps. A transaction of its
    /// steps either committed or never did, so no step is half done.
    fn crash(&mut self, process: usize) {
        for task in &mut self.tasks {
            if task.process == process && !task.is_finished() {
                task.step = Step::Done { ok: false };
            }
        }
        self.crashed = true;
    }

    fn succeeded(&self, op: Op) -> bool {
        let succeeded = |task: &Task| task.op == op && task.step == Step::Done { ok: true };
        self.tasks.iter().any(succeeded)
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
    /// A process stops, such as when its server restarts, between two steps of its tasks.
    Crash { process: usize },
}

/// What the tenant has before the tasks start.
#[derive(Clone, Copy, Debug)]
enum Given {
    /// A tenant without roles.
    Nothing,
    /// A tenant with the role `admin`, which the account has.
    Assigned,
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
        let assigned = matches!(self.given, Given::Assigned);
        let tasks = self
            .tasks
            .iter()
            .map(|&(process, op)| Task {
                process,
                op,
                step: match op {
                    Op::Delete => Step::Known,
                    Op::CreateRole | Op::Assign | Op::Check | Op::Unassign => Step::Start,
                },
            })
            .collect();

        vec![State {
            tenant: Tenant {
                row: true,
                database: true,
                role: assigned,
                assignment: assigned,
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
            Action::Crash { process } => {
                state.crash(process);
                return Some(state);
            }
            Action::Step { task, op, step } => (task, op, step),
        };
        let tenant = &mut state.tenant;
        let next = match step {
            Step::Start if !self.one_database() && (!tenant.row || !tenant.database) => {
                state.finish(index, false);
                return Some(state);
            }
            Step::Start => match op {
                Op::CreateRole => Step::InsertRole,
                Op::Assign => Step::FindRole,
                Op::Check | Op::Delete => Step::Read,
                Op::Unassign => Step::DeleteAssignments,
            },
            Step::InsertRole => {
                let ok = tenant.database && !tenant.role;
                tenant.role |= ok;
                state.finish(index, ok);
                return Some(state);
            }
            Step::FindRole if tenant.database && tenant.role => Step::InsertAssignment,
            Step::InsertAssignment => {
                let ok = tenant.database && tenant.role;
                tenant.assignment |= ok;
                state.finish(index, ok);
                return Some(state);
            }
            Step::Read => {
                let ok = tenant.database;
                state.seen |= ok && tenant.role && tenant.assignment;
                state.finish(index, ok);
                return Some(state);
            }
            Step::DeleteAssignments => {
                let ok = tenant.database;
                tenant.assignment &= !ok;
                state.finish(index, ok);
                return Some(state);
            }
            Step::Known if tenant.row => {
                if self.one_database() {
                    Step::Remove
                } else {
                    Step::Drop
                }
            }
            Step::FindRole | Step::Known => {
                state.finish(index, false);
                return Some(state);
            }
            Step::Drop => {
                tenant.database = false;
                tenant.role = false;
                tenant.assignment = false;
                Step::Remove
            }
            Step::Remove => {
                let ok = tenant.row;
                tenant.role = false;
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
            Property::<Self>::always("an assignment never outlives its role", |_, state| {
                !state.tenant.assignment || state.tenant.role
            }),
            Property::<Self>::always("a deleted tenant keeps no rows", |_, state| {
                let tenant = &state.tenant;
                !(tenant.deleted && (tenant.role || tenant.assignment))
            }),
        ];
        let has = |op: Op| self.tasks.iter().any(|&(_, work)| work == op);
        if has(Op::CreateRole) && matches!(self.given, Given::Nothing) {
            properties.push(Property::<Self>::sometimes(
                "a role is created",
                |_, state| state.succeeded(Op::CreateRole),
            ));
        }
        if has(Op::Assign) {
            properties.push(Property::<Self>::sometimes(
                "an assign succeeds",
                |_, state| state.succeeded(Op::Assign),
            ));
        }
        if has(Op::Check) && (matches!(self.given, Given::Assigned) || has(Op::Assign)) {
            properties.push(Property::<Self>::sometimes(
                "a check sees the role",
                |_, state| state.seen,
            ));
        }
        if has(Op::Unassign) {
            properties.push(Property::<Self>::sometimes(
                "a delete of the assignments succeeds",
                |_, state| state.succeeded(Op::Unassign),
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

/// Checks that the model breaks the property `fault`, and keeps each other one. A fault of the
/// code that a later change fixes.
fn check_fault(driver: Driver, given: Given, tasks: &[(usize, Op)], fault: &str) {
    let model = model(driver, given, tasks);
    let expected: BTreeSet<&str> = model
        .properties()
        .iter()
        .filter(|property| property.expectation != Expectation::Always || property.name == fault)
        .map(|property| property.name)
        .collect();

    let checker = model.checker().spawn_bfs().join();
    let found: BTreeSet<&str> = checker.discoveries().keys().copied().collect();
    assert_eq!(
        found, expected,
        "\nThe model no longer breaks only \"{fault}\". If the code doesn't have the fault now, \
         move this scenario from `fault!` to `scenario!`.\n"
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

/// A scenario whose tasks break the property `$fault` in one database: a fault that the code still
/// has. With a database for each tenant, the scenario keeps each property.
macro_rules! fault_in_one_database {
    ($name:ident, given: $given:expr, $tasks:expr, $fault:literal) => {
        mod $name {
            use super::*;

            #[test]
            fn with_a_database_for_each_tenant() {
                check(Driver::DatabaseForEachTenant, $given, &$tasks);
            }

            #[test]
            fn in_one_database() {
                check_fault(Driver::OneDatabase, $given, &$tasks, $fault);
            }
        }
    };
}

scenario!(two_creates_of_one_role, given: Given::Nothing, [(0, Op::CreateRole), (1, Op::CreateRole)]);
scenario!(a_create_and_an_assign_of_the_role, given: Given::Nothing, [(0, Op::CreateRole), (1, Op::Assign), (1, Op::Check)]);
scenario!(an_assign_while_the_tenant_is_deleted, given: Given::Assigned, [(0, Op::Delete), (1, Op::Assign)]);
scenario!(a_check_while_the_tenant_is_deleted, given: Given::Assigned, [(0, Op::Delete), (1, Op::Check)]);
scenario!(two_deletes_and_an_assign, given: Given::Assigned, [(0, Op::Delete), (1, Op::Delete), (0, Op::Assign)]);
scenario!(a_delete_of_the_assignments_while_the_tenant_is_deleted, given: Given::Assigned, [(0, Op::Delete), (1, Op::Unassign)]);
scenario!(an_assign_and_a_delete_of_the_assignments, given: Given::Nothing, [(0, Op::CreateRole), (1, Op::Assign), (2, Op::Unassign), (2, Op::Check)]);
scenario!(an_assign_and_a_check_in_the_process_of_the_delete, given: Given::Assigned, [(0, Op::Delete), (0, Op::Assign), (0, Op::Check)]);

// In one database, Tenantry's `registry::run_as` doesn't need the tenant's row. So work as the
// tenant that starts before the delete, or a job that runs after it, writes a role of the deleted
// tenant. `redhaven-tenant-contract` doesn't tell the crate that a tenant was deleted. The README says so in
// its limits.
fault_in_one_database!(
    a_create_while_the_tenant_is_deleted,
    given: Given::Nothing,
    [(0, Op::Delete), (1, Op::CreateRole)],
    "a deleted tenant keeps no rows"
);
fault_in_one_database!(
    each_op_at_once,
    given: Given::Assigned,
    [(0, Op::Delete), (0, Op::Assign), (1, Op::CreateRole), (1, Op::Check)],
    "a deleted tenant keeps no rows"
);
