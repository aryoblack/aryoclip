//! Error classification, exponential backoff with jitter, and Retry-After scheduling.

use chrono::{Duration, Utc};
use rand::Rng;

use crate::publisher::provider_traits::ProviderErrorKind;
use crate::publisher::PublisherError;

#[derive(Debug, Clone)]
pub struct RetryDecision {
    pub category: ProviderErrorKind,
    pub next_status: &'static str,
    pub next_retry_at: Option<String>,
    pub should_mark_auth_required: bool,
}

pub fn classify_error(err: &PublisherError) -> ProviderErrorKind {
    match err {
        PublisherError::Provider { kind, .. } => *kind,
        PublisherError::Http(e) => {
            if e.is_timeout() || e.is_connect() {
                ProviderErrorKind::Retryable
            } else {
                ProviderErrorKind::Permanent
            }
        }
        PublisherError::OAuth(_) => ProviderErrorKind::Authorization,
        PublisherError::Unsupported(_) | PublisherError::Validation(_) => ProviderErrorKind::Permanent,
        PublisherError::Io(_) | PublisherError::Database(_) => ProviderErrorKind::Retryable,
        PublisherError::Vault(_) | PublisherError::NotFound(_) | PublisherError::Json(_) => {
            ProviderErrorKind::Permanent
        }
    }
}

pub fn compute_backoff_secs(attempt: u32, retry_after_secs: Option<u64>) -> u64 {
    if let Some(ra) = retry_after_secs {
        return ra.clamp(5, 3600);
    }
    let exp = 2u64.saturating_pow(attempt.min(8));
    let base = 15u64.saturating_mul(exp).min(1800);
    let jitter: u64 = rand::thread_rng().gen_range(0..=15);
    base + jitter
}

pub fn decide_retry(err: &PublisherError, attempt: u32, max_attempts: u32) -> RetryDecision {
    let category = classify_error(err);
    let retry_after = match err {
        PublisherError::Provider { retry_after_secs, .. } => *retry_after_secs,
        _ => None,
    };

    match category {
        ProviderErrorKind::Authorization => RetryDecision {
            category,
            next_status: "AUTH_REQUIRED",
            next_retry_at: None,
            should_mark_auth_required: true,
        },
        ProviderErrorKind::UserActionRequired => RetryDecision {
            category,
            next_status: "NEEDS_USER_ACTION",
            next_retry_at: None,
            should_mark_auth_required: false,
        },
        ProviderErrorKind::Permanent => RetryDecision {
            category,
            next_status: "FAILED",
            next_retry_at: None,
            should_mark_auth_required: false,
        },
        ProviderErrorKind::Retryable | ProviderErrorKind::RateLimit => {
            if attempt >= max_attempts {
                RetryDecision {
                    category,
                    next_status: "FAILED",
                    next_retry_at: None,
                    should_mark_auth_required: false,
                }
            } else {
                let wait = compute_backoff_secs(attempt, retry_after);
                let next_at = (Utc::now() + Duration::seconds(wait as i64))
                    .format("%Y-%m-%dT%H:%M:%SZ")
                    .to_string();
                RetryDecision {
                    category,
                    next_status: "RETRY_WAIT",
                    next_retry_at: Some(next_at),
                    should_mark_auth_required: false,
                }
            }
        }
    }
}
