crate::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum CpuLevel {
        Baseline => "baseline",
        V2 => "x86-64-v2",
        V3 => "x86-64-v3",
    }
}

impl CpuLevel {
    pub const X86_64_DEFAULT: Self = Self::V2;

    pub fn default_for_triple(triple: Option<&str>) -> Self {
        let x86_64 = match triple {
            Some(triple) => triple.starts_with("x86_64"),
            None => cfg!(target_arch = "x86_64"),
        };
        if x86_64 {
            Self::X86_64_DEFAULT
        } else {
            Self::Baseline
        }
    }

    pub const fn x86_flags(self) -> &'static [&'static str] {
        match self {
            Self::Baseline => &[],
            Self::V2 => &[
                "has_sse3",
                "has_ssse3",
                "has_sse41",
                "has_sse42",
                "has_popcnt",
            ],
            Self::V3 => &[
                "has_sse3",
                "has_ssse3",
                "has_sse41",
                "has_sse42",
                "has_popcnt",
                "has_avx",
                "has_avx2",
                "has_bmi1",
                "has_bmi2",
                "has_lzcnt",
                "has_fma",
            ],
        }
    }

    #[cfg(target_arch = "x86_64")]
    pub fn host_supports(self) -> bool {
        let v2 = || {
            std::arch::is_x86_feature_detected!("sse3")
                && std::arch::is_x86_feature_detected!("ssse3")
                && std::arch::is_x86_feature_detected!("sse4.1")
                && std::arch::is_x86_feature_detected!("sse4.2")
                && std::arch::is_x86_feature_detected!("popcnt")
        };
        let v3 = || {
            std::arch::is_x86_feature_detected!("avx")
                && std::arch::is_x86_feature_detected!("avx2")
                && std::arch::is_x86_feature_detected!("bmi1")
                && std::arch::is_x86_feature_detected!("bmi2")
                && std::arch::is_x86_feature_detected!("lzcnt")
                && std::arch::is_x86_feature_detected!("fma")
        };
        match self {
            Self::Baseline => true,
            Self::V2 => v2(),
            Self::V3 => v2() && v3(),
        }
    }

    #[cfg(not(target_arch = "x86_64"))]
    pub fn host_supports(self) -> bool {
        self == Self::Baseline
    }
}
