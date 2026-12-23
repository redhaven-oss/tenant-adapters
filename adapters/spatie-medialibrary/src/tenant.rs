use redhaven_tenant_contract::{Current, Id, TenantTable};

use crate::error::Error;

pub(crate) const MEDIA: &str = "media";
pub(crate) const UPLOADS: &str = "temporary_uploads";
pub(crate) const COLUMN: &str = "tenant_id";
const DIRECTORY: &str = "tenants";
const LONGEST_ID: usize = 63;

redhaven_tenant_contract::tenant_table!(TenantTable::new(MEDIA, COLUMN));
redhaven_tenant_contract::tenant_table!(TenantTable::new(UPLOADS, COLUMN));

pub(crate) struct Tenant(Option<Id>);

impl Tenant {
    pub(crate) fn of_the_work() -> Result<Self, Error> {
        let tenancy = redhaven_tenant_contract::tenancy().is_some();
        tenant_of(redhaven_tenant_contract::current(), tenancy)
    }

    pub(crate) fn as_str(&self) -> &str {
        self.0.as_ref().map_or("", Id::as_str)
    }

    pub(crate) fn directory(&self) -> Option<String> {
        let id = self.0.as_ref()?;
        Some(format!("{DIRECTORY}/{}", id.as_str()))
    }
}

fn tenant_of(current: Current, tenancy: bool) -> Result<Tenant, Error> {
    match current {
        Current::Tenant(id) => {
            let length = id.as_str().chars().count();
            if !(1..=LONGEST_ID).contains(&length) {
                return Err(Error::InvalidTenant { length });
            }
            if !names_a_directory(id.as_str()) {
                return Err(Error::UnsafeTenant);
            }
            Ok(Tenant(Some(id)))
        }
        Current::Outside if tenancy => Err(Error::Outside),
        Current::Central | Current::Outside => Ok(Tenant(None)),
        _ => Err(Error::UnknownScope),
    }
}

fn names_a_directory(id: &str) -> bool {
    id != "." && id != ".." && !id.contains(['/', '\\']) && !id.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tenant(id: &str) -> Current {
        Current::Tenant(Id::from(id))
    }

    fn decided(current: Current, tenancy: bool) -> Result<String, String> {
        tenant_of(current, tenancy)
            .map(|tenant| tenant.as_str().to_owned())
            .map_err(|error| format!("{error:?}"))
    }

    #[test]
    fn without_a_tenancy_package_the_work_in_a_tenant_has_the_tenant_and_all_else_has_none() {
        assert_eq!(decided(tenant("acme"), false), Ok("acme".into()));
        assert_eq!(decided(Current::Central, false), Ok(String::new()));
        assert_eq!(decided(Current::Outside, false), Ok(String::new()));
    }

    #[test]
    fn with_a_tenancy_package_central_has_no_tenant_and_outside_is_an_error() {
        assert_eq!(decided(tenant("acme"), true), Ok("acme".into()));
        assert_eq!(decided(Current::Central, true), Ok(String::new()));
        assert_eq!(decided(Current::Outside, true), Err("Outside".into()));
    }

    #[test]
    fn a_tenant_s_id_names_one_directory_of_a_disk() {
        for tenancy in [false, true] {
            for id in [
                ".",
                "..",
                "acme/globex",
                "../acme",
                "acme\\globex",
                "acme\n",
                "\u{7f}",
            ] {
                assert_eq!(
                    decided(tenant(id), tenancy),
                    Err("UnsafeTenant".into()),
                    "{id:?}"
                );
            }
            for id in ["acme", "...", ".acme", "acme.", "ACME", "ä"] {
                assert_eq!(decided(tenant(id), tenancy), Ok(id.into()), "{id:?}");
            }
        }
    }

    #[test]
    fn each_tenant_has_a_directory_of_its_own_and_no_tenant_has_none() {
        let directory = |current| tenant_of(current, true).ok().and_then(|of| of.directory());

        assert_eq!(directory(tenant("acme")), Some("tenants/acme".into()));
        assert_eq!(directory(tenant("...")), Some("tenants/...".into()));
        assert_eq!(directory(Current::Central), None);
        assert_eq!(
            tenant_of(Current::Outside, false)
                .ok()
                .and_then(|of| of.directory()),
            None
        );
    }

    #[test]
    fn a_tenant_s_id_has_1_to_63_characters() {
        let longest = "ä".repeat(63);
        for tenancy in [false, true] {
            assert_eq!(decided(tenant(&longest), tenancy), Ok(longest.clone()));
            for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
                let invalid = format!("InvalidTenant {{ length: {length} }}");
                assert_eq!(decided(tenant(&id), tenancy), Err(invalid));
            }
        }
    }
}
