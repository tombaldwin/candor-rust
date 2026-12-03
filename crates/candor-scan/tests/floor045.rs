//! SOUNDNESS R2187–R2191 (lane rust-floor045) — the five executed silences of the rust-r2184 attack matrix, over the checked-in
//! cfgtwin cells `soundness/cfgtwin/fx/r2187*`..`r2191*`. Every `_e` probe writes its marker when run (`run.py --exec`) and read
//! ABSENT on v0.44.3 and on main (`deny Unknown` and `deny Fs <probe>` exit 0; the `pub` / `main` columns of
//! `soundness/cfgtwin/expect.tsv`), so this test fails on that code. Every `_q` probe runs a pure body (or no body at all), and
//! the vacuity cells (`r2187none`, `r2190none`) hold the release / consumption sites with nothing the new rules key on.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

type Rows = BTreeMap<String, (Vec<String>, Vec<String>)>; // fn -> (inferred, unknownWhy)

fn fx(cell: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/cfgtwin/fx").join(cell)
}

fn scan(cell: &str) -> Rows {
    let d = std::env::temp_dir().join(format!("candor-floor045-{cell}-{}", std::process::id()));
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
        let strs = |x: &serde_json::Value| -> Vec<String> {
            x.as_array().map(|a| a.iter().filter_map(|y| y.as_str().map(String::from)).collect()).unwrap_or_default()
        };
        for f in v["functions"].as_array().unwrap() {
            r.insert(f["fn"].as_str().unwrap().to_string(), (strs(&f["inferred"]), strs(&f["unknownWhy"])));
        }
    }
    let _ = std::fs::remove_dir_all(&d);
    r
}

fn row<'a>(r: &'a Rows, probe: &str) -> Option<&'a (Vec<String>, Vec<String>)> {
    r.iter().find(|(k, _)| k.as_str() == probe || k.ends_with(&format!("::{probe}"))).map(|(_, v)| v)
}
/// A gate can see it: `Unknown` or a concrete effect.
fn seen(r: &Rows, p: &str) -> bool {
    row(r, p).is_some_and(|(i, _)| !i.is_empty())
}
fn concrete(r: &Rows, p: &str) -> bool {
    row(r, p).is_some_and(|(i, _)| i.iter().any(|x| x != "Unknown"))
}
fn why(r: &Rows, p: &str, w: &str) -> bool {
    row(r, p).is_some_and(|(_, y)| y.iter().any(|x| x.starts_with(w)))
}

#[test]
fn r2187_a_block_local_drop_released_elsewhere_is_disclosed_at_the_releasing_unit() {
    let r = scan("r2187fx");
    for p in [
        "r2187_dropdyn_e", "r2187_dropdynscope_e", "r2187_dropany_e", "r2187_dropgen_e", "r2187_dropgenscope_e",
        "r2187_dropfield_e", "r2187_dropimpl_e", "r2187_dropimplscope_e", "r2187_deferdrop_e",
    ] {
        assert!(why(&r, p, "dispatch:Drop.drop"), "`{p}` releases a block-local guard that writes (executed) and read:\n{r:#?}");
    }
    for p in ["r2187_dropcaller_ctl", "r2187_deferhost_ctl", "r2187_deferpass_ctl"] {
        assert!(concrete(&r, p), "`{p}` is charged by containment on 0.44.3 and must stay so:\n{r:#?}");
    }
    // The module-level control keeps its concrete charge.
    let c = scan("r2187ctl");
    for p in ["r2187c_dropdyn_ctl", "r2187c_dropany_ctl", "r2187c_dropgen_ctl"] {
        assert!(concrete(&c, p), "`{p}` (module-level Drop) lost its charge:\n{c:#?}");
    }
    // Pure twin: a hedge may read Unknown, never a concrete effect.
    let q = scan("r2187q");
    for p in ["r2187q_dropdyn_q", "r2187q_dropdynscope_q", "r2187q_dropany_q", "r2187q_dropgen_q"] {
        assert!(!concrete(&q, p), "`{p}` releases a PURE block-local Drop — a concrete effect fabricates:\n{q:#?}");
    }
    // No ESCAPING block-local Drop (only a guard released in its own body): nothing is hedged, the host is charged.
    let n = scan("r2187none");
    assert!(concrete(&n, "r2187n_host_e"), "the guard's host is charged by containment:\n{n:#?}");
    for p in ["r2187n_dropdyn_q", "r2187n_dropany_q", "r2187n_dropgen_q", "r2187n_dropimpl_q"] {
        assert!(!seen(&n, p), "`{p}`: no block-local Drop can reach it, and it was hedged:\n{n:#?}");
    }
}

#[test]
fn r2188_a_trait_call_on_a_value_taken_out_of_a_std_container_is_judged_as_untyped() {
    let r = scan("r2188fx");
    for p in ["r2188_static_dup_e", "r2188_static_ctl_e", "r2188_chan_dup_e", "r2188_chan_ctl_e", "r2188_static_typed_e", "r2188_chan_typed_e"] {
        assert!(seen(&r, p), "`{p}` runs a trait impl that writes (executed) and read:\n{r:#?}");
    }
    for p in ["r2188_static_q", "r2188_chan_q"] {
        assert!(!seen(&r, p), "`{p}`: every implementor is pure, and it was hedged:\n{r:#?}");
    }
}

#[test]
fn r2189_an_error_bound_and_a_pointer_over_a_trait_object_stringify_through_the_formatter() {
    let r = scan("r2189fx");
    for p in [
        "r2189_boxdyntostr_e", "r2189_refdynerr_e", "r2189_boxdynerr_e", "r2189_boxdynerrss_e", "r2189_boxdynerrtostr_e",
        "r2189_generr_e", "r2189_refdyndisp_ctl", "r2189_boxdyndisp_ctl",
    ] {
        assert!(concrete(&r, p), "`{p}` runs the crate's `Display::fmt` that writes (executed) and read:\n{r:#?}");
    }
    let d = scan("r2189dup");
    for p in ["r2189d_errorfmt_e", "r2189d_display_e"] {
        assert!(why(&d, p, "dispatch:Display.fmt"), "`{p}` formats a block-local impl that writes and read:\n{d:#?}");
    }
    let q = scan("r2189q");
    for p in ["r2189q_boxdynerr_q", "r2189q_generr_q", "r2189q_boxdyntostr_q"] {
        assert!(!seen(&q, p), "`{p}`: the only formatter is pure:\n{q:#?}");
    }
}

#[test]
fn r2190_a_driven_member_behind_an_opaque_return_reaches_the_holder() {
    let r = scan("r2190fx");
    for p in ["r2190_iterhost_e", "r2190_iterlet_e", "r2190_awaithost_e"] {
        assert!(concrete(&r, p), "`{p}` drives the maker's local implementor (executed) and read:\n{r:#?}");
    }
    for p in ["r2190_iterator_e", "r2190_iterdyn_e", "r2190_future_e", "r2190_await_e"] {
        assert!(seen(&r, p), "`{p}` drives an iterator/future the crate makes behind an opaque type and read:\n{r:#?}");
    }
    assert!(concrete(&r, "r2190_direct_ctl"), "the caller-witness control lost its charge:\n{r:#?}");
    let d = scan("r2190dup");
    for p in ["r2190d_iterator_e", "r2190d_iterhost_e", "r2190d_iterdyn_e", "r2190d_future_e", "r2190d_await_e"] {
        assert!(seen(&d, p), "`{p}` drives a block-local implementor that writes and read:\n{d:#?}");
    }
    let q = scan("r2190q");
    for p in ["r2190q_iterhost_q", "r2190q_iterator_q"] {
        assert!(!concrete(&q, p), "`{p}`: the only implementor is pure:\n{q:#?}");
    }
    let n = scan("r2190none");
    for p in ["r2190n_iterator_q", "r2190n_iterdyn_q"] {
        assert!(!seen(&n, p), "`{p}`: no maker in the crate, and it was hedged:\n{n:#?}");
    }
}

#[test]
fn r2191_an_untyped_receiver_of_a_member_a_block_local_impl_implements_is_disclosed() {
    let r = scan("r2191fx");
    assert!(why(&r, "r2191_proj_dup_e", "dispatch:Tr2191.go_2191"), "the block-local implementor's write (executed) read:\n{r:#?}");
    assert!(seen(&r, "r2191_proj_ctl_e"), "the module-level control lost its hedge:\n{r:#?}");
    assert!(!concrete(&r, "r2191_proj_q"), "a pure twin read a concrete effect:\n{r:#?}");
}
