use std::future::Future;

use laravel::auth::Authenticatable;
use laravel::container::Inject;
use laravel::model::Model;
use spatie_permission::{Identifier, PermissionModel, Registrar, Result};

use crate::models::{TenantPermission, TenantRegistrar, TenantRole, TenantTeamRole};

async fn registrar() -> Result<Inject<TenantRegistrar>> {
    laravel::resolve::<TenantRegistrar>().await
}

/// Spatie's `HasRoles`, for the roles and permissions of the work's tenant.
///
/// Spatie's `HasRoles` resolves `Registrar<Role>`, whose model has no tenant. This trait resolves
/// [`TenantRegistrar`], with the same methods. Each call uses the account's morph name and key,
/// with the default guard and no team. Use the registrar's `for_model` or `user` for another guard,
/// or for [`TenantTeamRole`].
///
/// ```no_run
/// # use laravel::auth::Authenticatable;
/// # async fn check<U: laravel::model::Model + Authenticatable>(user: &U) -> laravel::Result<bool>
/// # where U::Id: ToString {
/// use redhaven_tenant_spatie_permission::HasTenantRoles;
///
/// user.assign_role("editor").await?;
/// user.check_permission_to("edit articles").await
/// # }
/// ```
pub trait HasTenantRoles: Model + Authenticatable
where
    Self::Id: ToString,
{
    /// Whether the account has the role. An unknown role denies.
    fn has_role(&self, role: impl Into<Identifier>) -> impl Future<Output = Result<bool>> + Send {
        let role = role.into();
        async move { registrar().await?.for_model(self)?.has_role(role).await }
    }

    /// Whether the account has any of the roles. An empty list denies.
    fn has_any_role(
        &self,
        roles: impl IntoIterator<Item = impl Into<Identifier>>,
    ) -> impl Future<Output = Result<bool>> + Send {
        let roles: Vec<Identifier> = roles.into_iter().map(Into::into).collect();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .has_any_role(roles)
                .await
        }
    }

    /// Whether the account has each of the roles. An empty list allows.
    fn has_all_roles(
        &self,
        roles: impl IntoIterator<Item = impl Into<Identifier>>,
    ) -> impl Future<Output = Result<bool>> + Send {
        let roles: Vec<Identifier> = roles.into_iter().map(Into::into).collect();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .has_all_roles(roles)
                .await
        }
    }

    /// The names of the account's roles, in the order of their keys.
    fn get_role_names(&self) -> impl Future<Output = Result<Vec<String>>> + Send {
        async move { registrar().await?.for_model(self)?.get_role_names().await }
    }

    /// Gives the account the role. A role it has already stays one.
    fn assign_role(&self, role: impl Into<Identifier>) -> impl Future<Output = Result<()>> + Send {
        let role = role.into();
        async move { registrar().await?.for_model(self)?.assign_role(role).await }
    }

    /// Takes the role from the account, and leaves its other roles.
    fn remove_role(&self, role: impl Into<Identifier>) -> impl Future<Output = Result<()>> + Send {
        let role = role.into();
        async move { registrar().await?.for_model(self)?.remove_role(role).await }
    }

    /// Gives the account these roles of the default guard, and no other, in one transaction.
    fn sync_roles(
        &self,
        roles: impl IntoIterator<Item = impl Into<Identifier>>,
    ) -> impl Future<Output = Result<()>> + Send {
        let roles: Vec<Identifier> = roles.into_iter().map(Into::into).collect();
        async move { registrar().await?.for_model(self)?.sync_roles(roles).await }
    }

    /// Whether the account has the permission, directly or through a role. An unknown permission
    /// is an error.
    fn has_permission_to(
        &self,
        permission: impl Into<Identifier>,
    ) -> impl Future<Output = Result<bool>> + Send {
        let permission = permission.into();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .has_permission_to(permission)
                .await
        }
    }

    /// Whether the account has the permission, directly or through a role. An unknown permission
    /// denies.
    fn check_permission_to(
        &self,
        permission: impl Into<Identifier>,
    ) -> impl Future<Output = Result<bool>> + Send {
        let permission = permission.into();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .check_permission_to(permission)
                .await
        }
    }

    /// Whether the account has any of the permissions. An unknown permission denies.
    fn has_any_permission(
        &self,
        permissions: impl IntoIterator<Item = impl Into<Identifier>>,
    ) -> impl Future<Output = Result<bool>> + Send {
        let permissions: Vec<Identifier> = permissions.into_iter().map(Into::into).collect();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .has_any_permission(permissions)
                .await
        }
    }

    /// Whether the account has each of the permissions. An unknown permission denies.
    fn has_all_permissions(
        &self,
        permissions: impl IntoIterator<Item = impl Into<Identifier>>,
    ) -> impl Future<Output = Result<bool>> + Send {
        let permissions: Vec<Identifier> = permissions.into_iter().map(Into::into).collect();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .has_all_permissions(permissions)
                .await
        }
    }

    /// Whether the account has the permission directly. An unknown permission is an error.
    fn has_direct_permission(
        &self,
        permission: impl Into<Identifier>,
    ) -> impl Future<Output = Result<bool>> + Send {
        let permission = permission.into();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .has_direct_permission(permission)
                .await
        }
    }

    /// Gives the account the permission directly. A permission it has already stays one.
    fn give_permission_to(
        &self,
        permission: impl Into<Identifier>,
    ) -> impl Future<Output = Result<()>> + Send {
        let permission = permission.into();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .give_permission_to(permission)
                .await
        }
    }

    /// Takes the direct permission from the account. Its roles keep their permissions.
    fn revoke_permission_to(
        &self,
        permission: impl Into<Identifier>,
    ) -> impl Future<Output = Result<()>> + Send {
        let permission = permission.into();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .revoke_permission_to(permission)
                .await
        }
    }

    /// Gives the account these direct permissions, and no other, in one transaction. Its roles
    /// keep their permissions.
    fn sync_permissions(
        &self,
        permissions: impl IntoIterator<Item = impl Into<Identifier>>,
    ) -> impl Future<Output = Result<()>> + Send {
        let permissions: Vec<Identifier> = permissions.into_iter().map(Into::into).collect();
        async move {
            registrar()
                .await?
                .for_model(self)?
                .sync_permissions(permissions)
                .await
        }
    }

    /// The account's permissions, direct and through its roles, in the order of their keys.
    fn get_all_permissions(&self) -> impl Future<Output = Result<Vec<TenantPermission>>> + Send {
        async move {
            registrar()
                .await?
                .for_model(self)?
                .get_all_permissions()
                .await
        }
    }

    /// The names of the account's direct permissions. Those of its roles aren't among them.
    fn get_permission_names(&self) -> impl Future<Output = Result<Vec<String>>> + Send {
        async move {
            registrar()
                .await?
                .for_model(self)?
                .get_permission_names()
                .await
        }
    }
}

impl<M: Model + Authenticatable> HasTenantRoles for M where M::Id: ToString {}

macro_rules! role_helpers {
    ($role:ty) => {
        impl $role {
            /// Gives the role the permission. A permission it has already stays one.
            ///
            /// # Errors
            ///
            /// Spatie's error where the permission isn't the tenant's, or has another guard.
            pub async fn give_permission_to(
                &self,
                permission: impl Into<Identifier>,
            ) -> Result<()> {
                laravel::resolve::<Registrar<Self>>()
                    .await?
                    .role(self)
                    .await?
                    .give_permission_to(permission)
                    .await
            }

            /// Gives the role the permissions, in one transaction.
            ///
            /// # Errors
            ///
            /// Spatie's error where a permission isn't the tenant's, or has another guard.
            pub async fn give_permissions_to(
                &self,
                permissions: impl IntoIterator<Item = impl Into<Identifier>>,
            ) -> Result<()> {
                laravel::resolve::<Registrar<Self>>()
                    .await?
                    .role(self)
                    .await?
                    .give_permissions_to(permissions)
                    .await
            }

            /// Takes the permission from the role.
            ///
            /// # Errors
            ///
            /// Spatie's error where the permission isn't the tenant's.
            pub async fn revoke_permission_to(
                &self,
                permission: impl Into<Identifier>,
            ) -> Result<()> {
                laravel::resolve::<Registrar<Self>>()
                    .await?
                    .role(self)
                    .await?
                    .revoke_permission_to(permission)
                    .await
            }

            /// Gives the role these permissions, and no other, in one transaction.
            ///
            /// # Errors
            ///
            /// Spatie's error where a permission isn't the tenant's, or has another guard.
            pub async fn sync_permissions(&self, permissions: &[TenantPermission]) -> Result<()> {
                laravel::resolve::<Registrar<Self>>()
                    .await?
                    .role(self)
                    .await?
                    .sync_permissions(permissions.iter().map(PermissionModel::identifier))
                    .await
            }
        }
    };
}

role_helpers!(TenantRole);
role_helpers!(TenantTeamRole);
