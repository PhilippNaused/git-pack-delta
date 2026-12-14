use std::sync::OnceLock;

type Inner = u8;

#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct CpuFlags(Inner);

static CPU_FEATURE_FLAGS: OnceLock<CpuFlags> = OnceLock::new();

impl Default for CpuFlags {
    fn default() -> Self {
        *CPU_FEATURE_FLAGS.get_or_init(Self::new)
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod x86 {
    use super::*;

    impl core::fmt::Debug for CpuFlags {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.debug_struct("CpuFlags")
                .field("sse2", &self.has_sse2())
                .field("avx2", &self.has_avx2())
                .field("avx512bw", &self.has_avx512bw())
                .field("avx512dq", &self.has_avx512dq())
                .field("avx512f", &self.has_avx512f())
                .finish()
        }
    }

    const FLAG_SSE2: Inner = 1 << 0;
    const FLAG_AVX2: Inner = 1 << 1;
    const FLAG_AVX512BW: Inner = 1 << 2;
    const FLAG_AVX512DQ: Inner = 1 << 3;
    const FLAG_AVX512F: Inner = 1 << 4;

    impl CpuFlags {
        pub(super) fn new() -> Self {
            let mut flags = 0;
            if is_x86_feature_detected!("sse2") {
                flags |= FLAG_SSE2;
            }
            if is_x86_feature_detected!("avx2") {
                flags |= FLAG_AVX2;
            }
            if is_x86_feature_detected!("avx512bw") {
                flags |= FLAG_AVX512BW;
            }
            if is_x86_feature_detected!("avx512dq") {
                flags |= FLAG_AVX512DQ;
            }
            if is_x86_feature_detected!("avx512f") {
                flags |= FLAG_AVX512F;
            }
            Self(flags)
        }

        pub(crate) const fn has_sse2(&self) -> bool {
            cfg_select! {
                target_feature = "sse2" => true,
                _ => self.0 & FLAG_SSE2 != 0
            }
        }

        pub(crate) const fn has_avx2(&self) -> bool {
            cfg_select! {
                target_feature = "avx2" => true,
                _ => self.0 & FLAG_AVX2 != 0
            }
        }

        pub(crate) const fn has_avx512bw(&self) -> bool {
            cfg_select! {
                target_feature = "avx512bw" => true,
                _ => self.0 & FLAG_AVX512BW != 0
            }
        }

        pub(crate) const fn has_avx512dq(&self) -> bool {
            cfg_select! {
                target_feature = "avx512dq" => true,
                _ => self.0 & FLAG_AVX512DQ != 0
            }
        }

        pub(crate) const fn has_avx512f(&self) -> bool {
            cfg_select! {
                target_feature = "avx512f" => true,
                _ => self.0 & FLAG_AVX512F != 0
            }
        }
    }
}

#[cfg(target_arch = "aarch64")]
mod aarch64 {
    use std::arch::is_aarch64_feature_detected;

    use super::*;

    impl core::fmt::Debug for CpuFlags {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.debug_struct("CpuFlags")
                .field("neon", &self.has_neon())
                .field("sve", &self.has_sve())
                .field("sve2", &self.has_sve2())
                .finish()
        }
    }

    const FLAG_SVE: Inner = 1 << 0;
    const FLAG_SVE2: Inner = 1 << 1;
    const FLAG_NEON: Inner = 1 << 2;

    impl CpuFlags {
        pub(super) fn new() -> Self {
            let mut flags = 0;
            if is_aarch64_feature_detected!("sve") {
                flags |= FLAG_SVE;
            }
            if is_aarch64_feature_detected!("sve2") {
                flags |= FLAG_SVE2;
            }
            if is_aarch64_feature_detected!("neon") {
                flags |= FLAG_NEON;
            }
            Self(flags)
        }

        pub(crate) const fn has_neon(&self) -> bool {
            cfg_select! {
                target_feature = "neon" => true,
                _ => self.0 & FLAG_NEON != 0
            }
        }
        pub(crate) const fn has_sve(&self) -> bool {
            cfg_select! {
                target_feature = "sve" => true,
                _ => self.0 & FLAG_SVE != 0
            }
        }
        pub(crate) const fn has_sve2(&self) -> bool {
            cfg_select! {
                target_feature = "sve2" => true,
                _ => self.0 & FLAG_SVE2 != 0
            }
        }
    }
}

#[cfg(not(any(
    target_arch = "x86",
    target_arch = "x86_64",
    target_arch = "aarch64"
)))]
mod other {
    use super::*;

    impl core::fmt::Debug for CpuFlags {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.debug_struct("CpuFlags").finish()
        }
    }

    impl CpuFlags {
        pub(super) const fn new() -> Self {
            Self(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cpu_feature_flags() {
        let flags = CpuFlags::default();
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        {
            assert_eq!(flags.has_sse2(), is_x86_feature_detected!("sse2"));
            assert_eq!(flags.has_avx2(), is_x86_feature_detected!("avx2"));
            assert_eq!(flags.has_avx512bw(), is_x86_feature_detected!("avx512bw"));
            assert_eq!(flags.has_avx512dq(), is_x86_feature_detected!("avx512dq"));
            assert_eq!(flags.has_avx512f(), is_x86_feature_detected!("avx512f"));
        }
        #[cfg(target_arch = "aarch64")]
        {
            use std::arch::is_aarch64_feature_detected;
            assert_eq!(flags.has_neon(), is_aarch64_feature_detected!("neon"));
            assert_eq!(flags.has_sve(), is_aarch64_feature_detected!("sve"));
            assert_eq!(flags.has_sve2(), is_aarch64_feature_detected!("sve2"));
        }
        #[cfg(not(any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "aarch64"
        )))]
        {
            _ = flags;
        }
    }
}
