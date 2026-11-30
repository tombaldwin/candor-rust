// SOUNDNESS R2117 (Fable's T2a merge review §B.1). Executed: the default build runs nothing that writes; with
// `--features loud` the `l` and `m` markers are written; `platform_arm_e` writes only on Windows. Markers go under $MARK.
fn wr(tag: &str) {
    std::fs::write(format!("{}-{tag}", std::env::var("MARK").unwrap()), "1").unwrap();
}
/// default-compiled, a NON-default-feature arm: SPEC ⟨0.38⟩ R982, the arm is not in the described build -> pure
pub fn gated_arm_e() {
    #[cfg(feature = "loud")]
    std::fs::write(format!("{}-l", std::env::var("MARK").unwrap()), "1").unwrap();
}
/// twin, no arm
pub fn gated_arm_q() {
    let _ = 1;
}
/// default-compiled, a PLATFORM arm the host does not satisfy: ⟨0.38⟩ unions it -> Fs
pub fn platform_arm_e() {
    #[cfg(target_os = "windows")]
    wr("w");
}
/// compiled OUT by the default build, analysed anyway: R977, its own row -> Fs
#[cfg(feature = "loud")]
pub mod loud_mod {
    pub fn only_loud_e() {
        super::wr("m");
    }
}
/// default-compiled caller into the feature-only module: R982 -> pure
pub fn calls_loud_e() {
    #[cfg(feature = "loud")]
    loud_mod::only_loud_e();
}
