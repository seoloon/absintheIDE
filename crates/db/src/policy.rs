//! What a connection lets through before a statement is sent (conception §3.4): reads always; destructive statements
//! only once the user confirmed them; any write on a « production » connection too; nothing but reads on a read-only
//! one (the server enforces it again, this refuses early and says why).
use absinthe_i18n::tr;
use serde::Serialize;

use crate::profile::Profile;
use crate::sql::StmtKind;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Gate {
    Run,
    /// Shown with the statement; no key accepts it by default.
    Confirm { reason: String, production: bool },
    Refuse { message: String },
}

pub fn gate(p: &Profile, kind: &StmtKind) -> Gate {
    match kind {
        StmtKind::Read | StmtKind::Transaction => Gate::Run,
        _ if p.read_only => Gate::Refuse { message: tr!("rs.db.policy.is_read_only_only_reads", a0 = p.name) },
        StmtKind::Destructive { reason } => Gate::Confirm { reason: reason.clone(), production: p.production },
        _ if p.production => Gate::Confirm { reason: tr!("rs.db.policy.write_on_a_production_connection").into(), production: true },
        _ => Gate::Run,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Engine;
    use crate::sql::classify;
    use crate::Dialect;

    fn profile(read_only: bool, production: bool) -> Profile {
        let mut p = Profile::new("a", "base", Engine::Postgres);
        (p.read_only, p.production) = (read_only, production);
        p
    }

    #[test]
    fn destructive_waits_for_confirmation() {
        let k = |s: &str| classify(Dialect::Postgres, s);
        // Whatever the connection: no « don't ask again ».
        for p in [profile(false, false), profile(false, true)] {
            assert!(matches!(gate(&p, &k("delete from t")), Gate::Confirm { .. }));
            assert!(matches!(gate(&p, &k("-- x\ndrop table t")), Gate::Confirm { .. }));
            assert_eq!(gate(&p, &k("select 1")), Gate::Run);
        }
        assert_eq!(gate(&profile(false, false), &k("insert into t values (1)")), Gate::Run);
        assert!(matches!(gate(&profile(false, true), &k("insert into t values (1)")), Gate::Confirm { production: true, .. }));
    }

    #[test]
    fn read_only_connection_refuses_before_sending() {
        let p = profile(true, false);
        for s in ["insert into t values (1)", "create table x(a int)", "delete from t", "set x = 1"] {
            assert!(matches!(gate(&p, &classify(Dialect::Postgres, s)), Gate::Refuse { .. }), "{s}");
        }
        assert_eq!(gate(&p, &classify(Dialect::Postgres, "select * from t")), Gate::Run);
    }
}
