use soroban_sdk::{contractclient, contracttype, Address, Env};

/// Exact configuration shape returned by the deployed V1 lockup-backfill
/// contract. V2 reads it only during construction to bind the token, owner,
/// source contract, and original contributor-grant vesting epoch.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct V1Config {
    pub blnt: Address,
    pub owner: Address,
    pub manager: Address,
    pub source_backfill: Address,
    pub total_allocation: i128,
    pub vesting_end: u64,
    pub vesting_start: u64,
}

#[allow(dead_code)]
#[contractclient(name = "V1LockupBackfillClient")]
pub trait V1LockupBackfill {
    fn claim_and_fund(e: Env) -> i128;
    fn get_config(e: Env) -> V1Config;
}
