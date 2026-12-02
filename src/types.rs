use soroban_sdk::{contracttype, Address};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub blnt: Address,
    pub owner: Address,
    pub source_backfill: Address,
    pub total_allocation: i128,
    pub v1_backfill: Address,
    pub vesting_end: u64,
    pub vesting_start: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaimState {
    pub allocation: i128,
    pub claimed: i128,
    pub payable: i128,
    pub unclaimed: i128,
    pub vested: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Totals {
    pub allocated: i128,
    pub claimed: i128,
    pub custody: i128,
    pub funding_gap: i128,
    pub outstanding: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaimAndFundDetails {
    pub source_claimed: i128,
    pub source_remainder: i128,
    pub supplemental_funded: i128,
    pub owner_retained: i128,
}
