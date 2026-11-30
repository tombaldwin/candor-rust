use crate::other::{g, h, S};
pub fn v1_out_of_scope() -> bool { use crate::a::zz::*; g() }
pub fn v9_out_of_scope_use() -> bool { use crate::a::zz2::*; h() }
pub fn v2_outside() -> bool { use crate::par::zz::*; g() }
pub fn v11_pubsuper_glob_outside() -> bool { use crate::par::zg::*; g() }
pub fn v3_cycle_a() -> bool { use crate::ca::*; g() }
pub fn v3_cycle_b() -> bool { use crate::cb::*; g() }
pub fn v3_cycle_none() -> bool { use crate::cc::*; g() }
pub fn v4_pubcrate_mod_chain() -> bool { use crate::zzc::*; g() }
pub fn v4_pubcrate_use_chain() -> bool { use crate::zzc2::*; h() }
pub fn v5_shadow_priv_use_over_pub_glob() -> bool { use crate::zzs::*; g() }
pub fn v5_shadow_h_control() -> bool { use crate::zzs::*; h() }
pub fn v6_type_only_pub() -> bool { use crate::zzt::*; g() }
pub fn v6_type_only_priv() -> bool { use crate::zzt2::*; g() }
pub fn v7_struct_assoc() -> bool { use crate::zzS::*; S::new() }
pub fn v8_pubself_use() -> bool { use crate::zzp::*; g() }
pub fn c_none() -> bool { g() || h() || S::new() }
