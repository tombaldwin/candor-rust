//! SOUNDNESS R2178 — an `impl` written in a block that ALSO declares items (`use`, `fn`, `macro_rules!`, `struct`, `const`,
//! `extern crate`, `type`, `mod`, a glob `use`), or under a `#[cfg]` between its host and itself, mints its units with the
//! block's scope. The fixture is the checked-in matrix cell `soundness/cfgtwin/fx/r2178fx`: every `_e` probe writes its
//! marker when run (`run.py --exec`) and every `_q` probe does not. Every `_e` here read ABSENT on v0.44.3 and on main
//! (`deny Fs <probe>` exit 0; the `pub` / `main` columns of `soundness/cfgtwin/expect.tsv`), so this test fails on that code.
//! `r2168fx`'s `r2168_blockuse_e`, R2168's stated residual, is the same defect and is asserted here too.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

type Rows = BTreeMap<String, Vec<String>>; // fn -> inferred

fn fx(cell: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/cfgtwin/fx").join(cell)
}

fn scan(cell: &str) -> Rows {
    let d = std::env::temp_dir().join(format!("candor-r2178-{cell}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_candor-scan"));
    cmd.arg(fx(cell)).arg("--out").arg(d.join("out").join("r"));
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY"] {
        cmd.env_remove(k);
    }
    cmd.env("CANDOR_CACHE_DIR", d.join("c"));
    let o = cmd.output().expect("run candor-scan");
    let rc = o.status.code().unwrap_or(-1);
    assert!(rc == 0 || rc == 1, "scan failed: {}", String::from_utf8_lossy(&o.stderr));
    let mut r = Rows::new();
    for e in std::fs::read_dir(d.join("out")).unwrap() {
        let p = e.unwrap().path();
        if !p.file_name().unwrap().to_string_lossy().ends_with(".scan.json") {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        for f in v["functions"].as_array().unwrap() {
            let inf = f["inferred"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            r.insert(f["fn"].as_str().unwrap().to_string(), inf);
        }
    }
    let _ = std::fs::remove_dir_all(&d);
    r
}

fn row<'a>(r: &'a Rows, probe: &str) -> Option<&'a Vec<String>> {
    r.iter().find(|(k, _)| k.as_str() == probe || k.ends_with(&format!("::{probe}"))).map(|(_, v)| v)
}
fn has(r: &Rows, p: &str, e: &str) -> bool {
    row(r, p).is_some_and(|i| i.iter().any(|x| x == e))
}
fn concrete(r: &Rows, p: &str) -> bool {
    row(r, p).is_some_and(|i| i.iter().any(|x| x != "Unknown"))
}

#[test]
fn r2178_a_body_local_impl_in_a_block_that_declares_items_mints_its_units() {
    let r = scan("r2178fx");
    // RESOLUTIONS: the write the probe executes, read as `Fs` (one variable per probe: the kind of the block's other item).
    for p in [
        "r2178_use_e", "r2178_usehdr_e", "r2178_userename_e", "r2178_fn_e", "r2178_macro_e", "r2178_struct_e", "r2178_const_e",
        "r2178_extern_e", "r2178_localty_e", "r2178_method_e", "r2178_nested_e", "r2178_generic_e", "r2178_inherent_e",
        "r2178_ufcs_e", "r2178_alias_e", "r2178_glob_e", "r2178_mod_e", "r2178_cfg_e", "r2178_globbody_e", "r2178_globonly_e",
        "r2178_gateon_e", "r2178_cfgsib_e", "r2178_cfgattrdoc_e", "r2178_rkyv_e", "r2178_glob2_e", "r2178_cfgattr_e",
        "r2178_cfgparam_e",
    ] {
        assert!(has(&r, p, "Fs"), "`{p}` runs an in-block impl's write (executed) and was silent:\n{r:#?}");
    }
    // PURE TWINS: same shape, pure body. `r2178_fn_q`'s block holds an EFFECTFUL fn the impl does not name: carrying it into the
    // copy would charge the copy by containment.
    for p in ["r2178_use_q", "r2178_usehdr_q", "r2178_fn_q", "r2178_vac_q", "r2178_glob_q"] {
        assert!(!concrete(&r, p), "`{p}` runs a pure body (executed) — a concrete effect FABRICATES:\n{r:#?}");
    }
    // The block's own type (declined: nothing outside can name it) stays disclosed where a value of it is dispatched elsewhere.
    for p in ["r2178_localdyn_e", "r2178_localgen_e"] {
        assert!(row(&r, p).is_some_and(|i| !i.is_empty()), "`{p}` dispatches on a block-local type's impl and read nothing:\n{r:#?}");
    }
    // The one declined class with a probe (an attribute-macro-capable `cfg_attr` on the path) is the stated residual: it stays as
    // silent as on 0.44.3, and this assertion moves when it is closed.
    assert!(row(&r, "r2178_cfgattrmac_e").is_none_or(|i| i.is_empty()), "the stated residual moved — update the row:\n{r:#?}");
    // A gate between the host and the impl is carried: the body-local cfg twin reads exactly as its module-level spelling does.
    assert_eq!(row(&r, "r2178_gateoff_q"), row(&r, "r2178_gatemod_q"), "the body-local cfg twin must read as the module-level one:\n{r:#?}");
}

#[test]
fn r2168_blockuse_residual_is_closed() {
    let r = scan("r2168fx");
    assert!(has(&r, "r2168_blockuse_e", "Fs"), "R2168's stated residual (a `use` in the host block) is still silent:\n{r:#?}");
    assert!(!concrete(&r, "r2168_fnbody_q") && !concrete(&r, "r2168_vac_q"), "{r:#?}");
}
