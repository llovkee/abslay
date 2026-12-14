use thiserror::Error;

/// Stable identifier of a rate-limited tenant or resource bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BucketKey(pub u64);

/// Maximum number of tokens a bucket can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Capacity(pub u64);

impl Capacity {
    /// Returns the raw token capacity value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Current number of tokens stored in a bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TokenCount(pub u64);

impl TokenCount {
    /// Returns the raw token count value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Explicit monotonic timestamp in milliseconds passed by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimestampMs(pub u64);

impl TimestampMs {
    /// Returns the raw millisecond timestamp.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Token refill velocity expressed in tokens per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RefillRatePerSec(pub u64);

impl RefillRatePerSec {
    /// Returns the raw refill rate per second.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Immutable state snapshot of a token bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BucketSnapshot {
    pub capacity: Capacity,
    pub tokens: TokenCount,
    pub refill_rate: RefillRatePerSec,
    pub last_refill_ms: TimestampMs,
}

/// Per-tenant quota policy resolved from an external policy port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaPolicy {
    pub capacity: Capacity,
    pub refill_rate: RefillRatePerSec,
}

/// Exhaustive domain errors for pure token bucket transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RateLimitError {
    #[error("bucket capacity must be greater than zero")]
    ZeroCapacity,
    #[error("monotonic timestamp regressed: now={now_ms} < last={last_refill_ms}")]
    ClockRegression { now_ms: u64, last_refill_ms: u64 },
    #[error("insufficient tokens: available={available}, requested={requested}")]
    InsufficientTokens { available: u64, requested: u64 },
}

impl BucketSnapshot {
    /// Advances this bucket snapshot to `now_ms` without exceeding `capacity`.
    pub fn refill(self, now_ms: TimestampMs) -> Result<Self, RateLimitError> {
        let _ = (self, now_ms);
        todo!("abslay:unit:refill")
    }

    /// Deducts `requested` tokens from this snapshot when balance is sufficient.
    pub fn consume(self, requested: TokenCount) -> Result<Self, RateLimitError> {
        __abslay_unit_consume::execute(self, requested)
    }
}

/// Hexagonal port for reading monotonic time in the Imperative Shell.
pub trait MonotonicClock {
    fn now_ms(&self) -> TimestampMs;
}

/// Hexagonal port for persisting bucket snapshots in the Imperative Shell.
pub trait BucketStore {
    type Error;

    fn load(&self, key: BucketKey) -> Result<BucketSnapshot, Self::Error>;
    fn save(&mut self, key: BucketKey, snapshot: BucketSnapshot) -> Result<(), Self::Error>;
}

/// Hexagonal port for resolving per-tenant rate-limit quota policies.
pub trait PolicySource {
    fn policy_for(&self, key: BucketKey) -> Option<QuotaPolicy>;
}

/// Composite error bridging pure domain transitions and external ports.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ServiceError<E> {
    #[error("domain violation: {0}")]
    Domain(#[from] RateLimitError),
    #[error("missing quota policy for key {0:?}")]
    MissingPolicy(BucketKey),
    #[error("store failure: {0}")]
    Store(E),
}

/// Port-orchestrated application service composing pure transitions over capability ports.
pub struct RateLimiterService<S, C, P> {
    store: S,
    clock: C,
    policy: P,
}

impl<S, C, P> RateLimiterService<S, C, P> {
    /// Constructs a service bound to explicit store, clock, and policy ports.
    #[must_use]
    pub const fn new(store: S, clock: C, policy: P) -> Self {
        Self {
            store,
            clock,
            policy,
        }
    }
}

impl<S: BucketStore, C: MonotonicClock, P: PolicySource> RateLimiterService<S, C, P> {
    /// Resolves policy, loads bucket state, refills, consumes, and persists via injected ports.
    pub fn acquire(
        &mut self,
        key: BucketKey,
        requested: TokenCount,
    ) -> Result<BucketSnapshot, ServiceError<S::Error>> {
        let _ = (&mut self.store, &self.clock, &self.policy, key, requested);
        todo!("abslay:unit:acquire")
    }
}

mod __abslay_unit_consume {
    use super::{BucketSnapshot, RateLimitError, TokenCount};

    fn ensure_nonzero_capacity(snapshot: BucketSnapshot) -> Result<(), RateLimitError> {
        if snapshot.capacity.get() == 0 {
            return Err(RateLimitError::ZeroCapacity);
        }
        Ok(())
    }

    pub(super) fn execute(
        snapshot: BucketSnapshot,
        requested: TokenCount,
    ) -> Result<BucketSnapshot, RateLimitError> {
        ensure_nonzero_capacity(snapshot)?;
        let available = snapshot.tokens.get();
        let needed = requested.get();
        let Some(remaining) = available.checked_sub(needed) else {
            return Err(RateLimitError::InsufficientTokens {
                available,
                requested: needed,
            });
        };
        Ok(BucketSnapshot {
            tokens: TokenCount(remaining),
            ..snapshot
        })
    }
}
