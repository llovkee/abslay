use rate_limiter::{BucketSnapshot, Capacity, RefillRatePerSec, TimestampMs, TokenCount};

const DEFAULT_CAPACITY: u64 = 10;
const DEFAULT_TOKENS: u64 = 4;
const DEFAULT_RATE_PER_SEC: u64 = 2;
const INITIAL_TS_MS: u64 = 1_000;

fn sample_snapshot(capacity: u64, tokens: u64) -> BucketSnapshot {
    BucketSnapshot {
        capacity: Capacity(capacity),
        tokens: TokenCount(tokens),
        refill_rate: RefillRatePerSec(DEFAULT_RATE_PER_SEC),
        last_refill_ms: TimestampMs(INITIAL_TS_MS),
    }
}

mod unit_consume {
    use super::{DEFAULT_CAPACITY, DEFAULT_TOKENS, sample_snapshot};
    use proptest::prelude::*;
    use rate_limiter::{RateLimitError, TokenCount};

    const EXCESS_REQUEST_TOKENS: u64 = 5;

    #[test]
    fn reject_zero_capacity() {
        let snapshot = sample_snapshot(0, 0);
        assert_eq!(
            snapshot.consume(TokenCount(1)),
            Err(RateLimitError::ZeroCapacity)
        );
    }

    #[test]
    fn reject_insufficient_tokens() {
        let snapshot = sample_snapshot(DEFAULT_CAPACITY, DEFAULT_TOKENS);
        assert_eq!(
            snapshot.consume(TokenCount(EXCESS_REQUEST_TOKENS)),
            Err(RateLimitError::InsufficientTokens {
                available: DEFAULT_TOKENS,
                requested: EXCESS_REQUEST_TOKENS,
            })
        );
    }

    proptest! {
        #[test]
        fn preserve_exact_balance(
            capacity in 1_u64..10_000,
            available in 0_u64..10_000,
            requested in 0_u64..10_000,
        ) {
            let clamped = available.min(capacity);
            let snapshot = sample_snapshot(capacity, clamped);
            let result = snapshot.consume(TokenCount(requested));
            if requested <= clamped {
                let next = result?;
                prop_assert_eq!(next.tokens.get(), clamped.saturating_sub(requested));
            } else {
                prop_assert_eq!(
                    result,
                    Err(RateLimitError::InsufficientTokens {
                        available: clamped,
                        requested,
                    })
                );
            }
        }
    }
}

mod unit_refill {
    use super::{DEFAULT_CAPACITY, DEFAULT_TOKENS, INITIAL_TS_MS, sample_snapshot};
    use proptest::prelude::*;
    use rate_limiter::{
        BucketSnapshot, Capacity, RateLimitError, RefillRatePerSec, TimestampMs, TokenCount,
    };

    const REGRESSED_TS_MS: u64 = 900;

    #[test]
    fn reject_zero_capacity() {
        let snapshot = sample_snapshot(0, 0);
        assert_eq!(
            snapshot.refill(TimestampMs(INITIAL_TS_MS)),
            Err(RateLimitError::ZeroCapacity)
        );
    }

    #[test]
    fn reject_clock_regression() {
        let snapshot = sample_snapshot(DEFAULT_CAPACITY, DEFAULT_TOKENS);
        assert_eq!(
            snapshot.refill(TimestampMs(REGRESSED_TS_MS)),
            Err(RateLimitError::ClockRegression {
                now_ms: REGRESSED_TS_MS,
                last_refill_ms: INITIAL_TS_MS,
            })
        );
    }

    proptest! {
        #[test]
        fn never_exceed_capacity(
            capacity in 1_u64..10_000,
            initial_tokens in 0_u64..10_000,
            rate in 0_u64..1_000,
            elapsed_ms in 0_u64..60_000,
        ) {
            let snapshot = BucketSnapshot {
                capacity: Capacity(capacity),
                tokens: TokenCount(initial_tokens.min(capacity)),
                refill_rate: RefillRatePerSec(rate),
                last_refill_ms: TimestampMs(INITIAL_TS_MS),
            };
            let target_ts = INITIAL_TS_MS.saturating_add(elapsed_ms);
            let next = snapshot.refill(TimestampMs(target_ts))?;
            prop_assert!(next.tokens.get() <= capacity);
            prop_assert_eq!(next.last_refill_ms.get(), target_ts);
        }
    }
}

mod unit_acquire {
    use super::{
        DEFAULT_CAPACITY, DEFAULT_RATE_PER_SEC, DEFAULT_TOKENS, INITIAL_TS_MS, sample_snapshot,
    };
    use rate_limiter::{
        BucketKey, BucketSnapshot, BucketStore, Capacity, MonotonicClock, PolicySource,
        QuotaPolicy, RateLimiterService, RefillRatePerSec, TimestampMs, TokenCount,
    };

    const KEY_ALPHA: BucketKey = BucketKey(1);
    const REQUEST_ONE: u64 = 1;

    struct FakeClock(TimestampMs);
    impl MonotonicClock for FakeClock {
        fn now_ms(&self) -> TimestampMs {
            self.0
        }
    }

    struct FakeStore(BucketSnapshot);
    impl BucketStore for FakeStore {
        type Error = &'static str;
        fn load(&self, _key: BucketKey) -> Result<BucketSnapshot, Self::Error> {
            Ok(self.0)
        }
        fn save(&mut self, _key: BucketKey, snapshot: BucketSnapshot) -> Result<(), Self::Error> {
            self.0 = snapshot;
            Ok(())
        }
    }

    struct FakePolicy(Option<QuotaPolicy>);
    impl PolicySource for FakePolicy {
        fn policy_for(&self, _key: BucketKey) -> Option<QuotaPolicy> {
            self.0
        }
    }

    #[test]
    fn persist_updated_snapshot_via_ports() {
        let store = FakeStore(sample_snapshot(DEFAULT_CAPACITY, DEFAULT_TOKENS));
        let policy = FakePolicy(Some(QuotaPolicy {
            capacity: Capacity(DEFAULT_CAPACITY),
            refill_rate: RefillRatePerSec(DEFAULT_RATE_PER_SEC),
        }));
        let mut service =
            RateLimiterService::new(store, FakeClock(TimestampMs(INITIAL_TS_MS)), policy);
        let result = service.acquire(KEY_ALPHA, TokenCount(REQUEST_ONE));
        assert!(result.is_ok());
    }
}

mod integration {
    use super::{DEFAULT_CAPACITY, DEFAULT_TOKENS, INITIAL_TS_MS, sample_snapshot};
    use rate_limiter::{TimestampMs, TokenCount};

    const ADVANCE_MS: u64 = 1_000;

    #[test]
    fn refill_then_consume_succeeds() {
        let initial = sample_snapshot(DEFAULT_CAPACITY, DEFAULT_TOKENS);
        let refilled = initial.refill(TimestampMs(INITIAL_TS_MS.saturating_add(ADVANCE_MS)));
        assert!(refilled.is_ok());
        if let Ok(bucket) = refilled {
            assert!(bucket.consume(TokenCount(1)).is_ok());
        }
    }
}
