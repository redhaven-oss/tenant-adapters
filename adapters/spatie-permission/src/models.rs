use laravel::db::Builder;
use laravel::db::schema::Blueprint;
use laravel::model::{BelongsToMany, Column, ManyToMany, Model, create, model};
use spatie_permission::{GrantModel, PermissionModel, Registrar, RoleModel};

use crate::tenant::Tenant;

/// The registrar of [`TenantRole`], for an application without teams.
pub type TenantRegistrar = Registrar<TenantRole>;

/// A permission of one tenant, in the table `permissions`.
///
/// It is Spatie's `Permission`, with the column `tenant_id`. Spatie reads it through
/// `GrantModel::query`, which holds the permissions of the work's tenant alone. In the work of
/// another tenant, its `GrantModel::grant_key` is a key that no row has, so Spatie neither reloads,
/// gives, nor deletes it there. With a database for each tenant, another tenant has a row of the
/// same key.
#[model(table = "permissions", morph = "permission")]
pub struct TenantPermission {
    /// The key.
    pub id: i64,
    /// The ID of the permission's tenant. It is empty for a permission of no tenant.
    pub tenant_id: String,
    /// The ability's name in its guard.
    pub name: String,
    /// The guard: the permission's namespace, apart from the session guard.
    pub guard_name: String,
    /// When the permission was created.
    pub created_at: Option<laravel::time::Timestamp>,
    /// When the permission last changed.
    pub updated_at: Option<laravel::time::Timestamp>,
    /// The roles that have the permission.
    #[belongs_to_many(
        table = "role_has_permissions",
        foreign_join_key = "permission_id",
        related_join_key = "role_id"
    )]
    pub roles: BelongsToMany<TenantRole>,
}

/// A role of one tenant, in the table `roles`, for an application without teams.
///
/// It is Spatie's `Role`, with the column `tenant_id`. Spatie reads it through
/// `GrantModel::query`, which holds the roles of the work's tenant alone. In the work of another
/// tenant, its `GrantModel::grant_key` is a key that no row has, so Spatie neither reloads,
/// assigns, nor deletes it there.
#[model(table = "roles", morph = "role")]
pub struct TenantRole {
    /// The key.
    pub id: i64,
    /// The ID of the role's tenant. It is empty for a role of no tenant.
    pub tenant_id: String,
    /// The role's name in its guard.
    pub name: String,
    /// The guard: the role's namespace, apart from the session guard.
    pub guard_name: String,
    /// When the role was created.
    pub created_at: Option<laravel::time::Timestamp>,
    /// When the role last changed.
    pub updated_at: Option<laravel::time::Timestamp>,
    /// The role's permissions.
    #[belongs_to_many(
        table = "role_has_permissions",
        foreign_join_key = "role_id",
        related_join_key = "permission_id"
    )]
    pub permissions: BelongsToMany<TenantPermission>,
}

/// A role of one tenant, in the table `roles`, for an application with teams.
///
/// It is Spatie's `TeamRole`, with the column `tenant_id`. A team is the application's own, inside
/// a tenant. A role of no team is the tenant's role in each of its teams, and never another
/// tenant's. In the work of another tenant, its `GrantModel::grant_key` is a key that no row has.
#[model(table = "roles", morph = "role")]
pub struct TenantTeamRole {
    /// The key.
    pub id: i64,
    /// The ID of the role's tenant. It is empty for a role of no tenant.
    pub tenant_id: String,
    /// The role's name in its guard and its team.
    pub name: String,
    /// The guard: the role's namespace, apart from the session guard.
    pub guard_name: String,
    /// When the role was created.
    pub created_at: Option<laravel::time::Timestamp>,
    /// When the role last changed.
    pub updated_at: Option<laravel::time::Timestamp>,
    /// The role's team. `None` is a role of each team of the tenant.
    pub team_id: Option<i64>,
    /// The role's permissions.
    #[belongs_to_many(
        table = "role_has_permissions",
        foreign_join_key = "role_id",
        related_join_key = "permission_id"
    )]
    pub permissions: BelongsToMany<TenantPermission>,
}

const NO_ROW: i64 = i64::MIN;

fn key_in_the_work(tenant: &str, key: i64) -> i64 {
    match Tenant::of_the_work() {
        Ok(of) if of.as_str() == tenant => key,
        _ => NO_ROW,
    }
}

fn of_the_tenant<M: Model>(
    query: Builder<M>,
    tenant: Column<M, String>,
    key: Column<M, i64>,
) -> Builder<M> {
    match Tenant::of_the_work() {
        Ok(of) => query.filter(tenant.eq(of.as_str())),
        Err(_) => query.filter(key.is_in(Vec::<i64>::new())),
    }
}

impl GrantModel for TenantPermission {
    const NAME: Column<Self, String> = Self::name;
    const GUARD: Column<Self, String> = Self::guard_name;

    fn query() -> Builder<Self> {
        of_the_tenant(Self::query(), Self::tenant_id, Self::id)
    }

    fn grant_key(&self) -> i64 {
        key_in_the_work(&self.tenant_id, self.id)
    }

    fn additional_columns(table: &mut Blueprint) {
        table.timestamps();
    }
}

impl PermissionModel for TenantPermission {
    async fn create_permission(name: &str, guard: &str) -> laravel::Result<Self> {
        let tenant = Tenant::of_the_work()?;
        create!(TenantPermission {
            tenant_id: tenant.as_str(),
            name,
            guard_name: guard,
        })
        .await
    }
}

impl GrantModel for TenantRole {
    const NAME: Column<Self, String> = Self::name;
    const GUARD: Column<Self, String> = Self::guard_name;

    fn query() -> Builder<Self> {
        of_the_tenant(Self::query(), Self::tenant_id, Self::id)
    }

    fn grant_key(&self) -> i64 {
        key_in_the_work(&self.tenant_id, self.id)
    }

    fn additional_columns(table: &mut Blueprint) {
        table.timestamps();
    }
}

impl RoleModel for TenantRole {
    type Permission = TenantPermission;
    type ModelKey = i64;
    type TeamKey = i64;

    async fn create_role(name: &str, guard: &str, _team: Option<&str>) -> laravel::Result<Self> {
        let tenant = Tenant::of_the_work()?;
        create!(TenantRole {
            tenant_id: tenant.as_str(),
            name,
            guard_name: guard,
        })
        .await
    }

    fn permission_relation(&self) -> ManyToMany<Self, TenantPermission> {
        self.permissions()
    }
}

impl GrantModel for TenantTeamRole {
    const NAME: Column<Self, String> = Self::name;
    const GUARD: Column<Self, String> = Self::guard_name;

    fn query() -> Builder<Self> {
        of_the_tenant(Self::query(), Self::tenant_id, Self::id)
    }

    fn grant_key(&self) -> i64 {
        key_in_the_work(&self.tenant_id, self.id)
    }

    fn additional_columns(table: &mut Blueprint) {
        table.timestamps();
    }
}

impl RoleModel for TenantTeamRole {
    type Permission = TenantPermission;
    type ModelKey = i64;
    type TeamKey = i64;
    const TEAM: Option<&'static str> = Some("team_id");

    fn team_id(&self) -> Option<String> {
        self.team_id.map(|id| id.to_string())
    }

    async fn create_role(name: &str, guard: &str, team: Option<&str>) -> laravel::Result<Self> {
        let tenant = Tenant::of_the_work()?;
        let team_id = team.map(str::parse::<i64>).transpose()?;
        create!(TenantTeamRole {
            tenant_id: tenant.as_str(),
            name,
            guard_name: guard,
            team_id,
        })
        .await
    }

    fn permission_relation(&self) -> ManyToMany<Self, TenantPermission> {
        self.permissions()
    }
}
