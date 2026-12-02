use crate::{
    clients::V1Config, BlntLockupBackfillContract, BlntLockupBackfillContractClient, Config,
    VESTING_DURATION_SECONDS,
};
use soroban_sdk::{
    contract, contractimpl, contracttype,
    testutils::{Address as _, Ledger, MockAuth, MockAuthInvoke},
    token::TokenClient,
    vec, Address, Env, Vec,
};

const ONE_MILLION_BLNT: i128 = 10_000_000_000_000;
const TOTAL_ALLOCATION: i128 = 3 * ONE_MILLION_BLNT;

fn aggregate_vested_at(now: u64, start: u64) -> i128 {
    if now <= start {
        0
    } else if now >= start + VESTING_DURATION_SECONDS {
        TOTAL_ALLOCATION
    } else {
        TOTAL_ALLOCATION * i128::from(now - start) / i128::from(VESTING_DURATION_SECONDS)
    }
}

#[derive(Clone)]
#[contracttype]
enum TokenKey {
    Allowance(Address, Address),
    Balance(Address),
    ShortCredit,
}

#[derive(Clone)]
#[contracttype]
struct MockAllowance {
    amount: i128,
    expiration_ledger: u32,
}

#[contract]
struct MockToken;

fn token_balance(e: &Env, address: &Address) -> i128 {
    e.storage()
        .persistent()
        .get(&TokenKey::Balance(address.clone()))
        .unwrap_or(0)
}

fn set_token_balance(e: &Env, address: &Address, amount: i128) {
    e.storage()
        .persistent()
        .set(&TokenKey::Balance(address.clone()), &amount);
}

fn token_allowance(e: &Env, from: &Address, spender: &Address) -> i128 {
    match e
        .storage()
        .persistent()
        .get::<_, MockAllowance>(&TokenKey::Allowance(from.clone(), spender.clone()))
    {
        Some(value) if value.expiration_ledger >= e.ledger().sequence() => value.amount,
        _ => 0,
    }
}

fn move_token(e: &Env, from: &Address, to: &Address, amount: i128) {
    assert!(amount >= 0);
    let from_balance = token_balance(e, from);
    assert!(from_balance >= amount);
    let short_credit = e
        .storage()
        .persistent()
        .get::<_, bool>(&TokenKey::ShortCredit)
        .unwrap_or(false);
    let credited = if short_credit && amount > 0 {
        amount - 1
    } else {
        amount
    };
    set_token_balance(e, from, from_balance - amount);
    set_token_balance(e, to, token_balance(e, to) + credited);
}

#[contractimpl]
impl MockToken {
    pub fn decimals(_e: Env) -> u32 {
        7
    }

    pub fn balance(e: Env, address: Address) -> i128 {
        token_balance(&e, &address)
    }

    pub fn allowance(e: Env, from: Address, spender: Address) -> i128 {
        token_allowance(&e, &from, &spender)
    }

    pub fn approve(e: Env, from: Address, spender: Address, amount: i128, expiration_ledger: u32) {
        from.require_auth();
        assert!(amount >= 0);
        assert!(amount == 0 || expiration_ledger >= e.ledger().sequence());
        e.storage().persistent().set(
            &TokenKey::Allowance(from, spender),
            &MockAllowance {
                amount,
                expiration_ledger,
            },
        );
    }

    pub fn mint(e: Env, to: Address, amount: i128) {
        assert!(amount >= 0);
        set_token_balance(&e, &to, token_balance(&e, &to) + amount);
    }

    pub fn set_short_credit(e: Env, enabled: bool) {
        e.storage()
            .persistent()
            .set(&TokenKey::ShortCredit, &enabled);
    }

    pub fn transfer(e: Env, from: Address, to: Address, amount: i128) {
        from.require_auth();
        move_token(&e, &from, &to, amount);
    }

    pub fn transfer_from(e: Env, spender: Address, from: Address, to: Address, amount: i128) {
        spender.require_auth();
        assert!(amount >= 0);
        let allowance = token_allowance(&e, &from, &spender);
        assert!(allowance >= amount);
        let expiration_ledger = e
            .storage()
            .persistent()
            .get::<_, MockAllowance>(&TokenKey::Allowance(from.clone(), spender.clone()))
            .unwrap()
            .expiration_ledger;
        e.storage().persistent().set(
            &TokenKey::Allowance(from.clone(), spender),
            &MockAllowance {
                amount: allowance - amount,
                expiration_ledger,
            },
        );
        move_token(&e, &from, &to, amount);
    }
}

#[derive(Clone)]
#[contracttype]
enum V1Key {
    Calls,
    Claim,
    Config,
    Fail,
    ManagerAmount,
    Reenter,
    Remainder,
}

#[contract]
struct MockV1Backfill;

#[contractimpl]
impl MockV1Backfill {
    pub fn __constructor(
        e: Env,
        config: V1Config,
        claim: i128,
        remainder: i128,
        manager_amount: i128,
    ) {
        assert!(claim >= remainder + manager_amount);
        e.storage().instance().set(&V1Key::Config, &config);
        e.storage().instance().set(&V1Key::Claim, &claim);
        e.storage().instance().set(&V1Key::Remainder, &remainder);
        e.storage()
            .instance()
            .set(&V1Key::ManagerAmount, &manager_amount);
        e.storage().instance().set(&V1Key::Calls, &0_u32);
        e.storage().instance().set(&V1Key::Fail, &false);
    }

    pub fn claim_and_fund(e: Env) -> i128 {
        let config: V1Config = e.storage().instance().get(&V1Key::Config).unwrap();
        config.owner.require_auth();
        assert!(!e.storage().instance().get::<_, bool>(&V1Key::Fail).unwrap());
        if let Some(target) = e.storage().instance().get::<_, Address>(&V1Key::Reenter) {
            BlntLockupBackfillContractClient::new(&e, &target).get_totals();
        }

        let claim: i128 = e.storage().instance().get(&V1Key::Claim).unwrap();
        let remainder: i128 = e.storage().instance().get(&V1Key::Remainder).unwrap();
        let manager_amount: i128 = e.storage().instance().get(&V1Key::ManagerAmount).unwrap();
        assert!(claim > 0 && claim >= remainder + manager_amount);
        e.storage().instance().set(&V1Key::Claim, &0_i128);
        let calls: u32 = e.storage().instance().get(&V1Key::Calls).unwrap();
        e.storage().instance().set(&V1Key::Calls, &(calls + 1));

        let contract = e.current_contract_address();
        let token = TokenClient::new(&e, &config.blnt);
        token.transfer(&contract, &config.owner, &claim);
        let v1_funding = claim - remainder - manager_amount;
        if v1_funding > 0 {
            token.transfer_from(&contract, &config.owner, &contract, &v1_funding);
        }
        if manager_amount > 0 {
            token.transfer_from(&contract, &config.owner, &config.manager, &manager_amount);
        }
        claim
    }

    pub fn get_config(e: Env) -> V1Config {
        e.storage().instance().get(&V1Key::Config).unwrap()
    }

    pub fn calls(e: Env) -> u32 {
        e.storage().instance().get(&V1Key::Calls).unwrap()
    }

    pub fn remaining_claim(e: Env) -> i128 {
        e.storage().instance().get(&V1Key::Claim).unwrap()
    }

    pub fn set_claim(e: Env, claim: i128, remainder: i128, manager_amount: i128) {
        assert!(claim >= remainder + manager_amount);
        e.storage().instance().set(&V1Key::Claim, &claim);
        e.storage().instance().set(&V1Key::Remainder, &remainder);
        e.storage()
            .instance()
            .set(&V1Key::ManagerAmount, &manager_amount);
    }

    pub fn set_fail(e: Env, fail: bool) {
        e.storage().instance().set(&V1Key::Fail, &fail);
    }

    pub fn set_reenter(e: Env, target: Address) {
        e.storage().instance().set(&V1Key::Reenter, &target);
    }
}

struct Fixture {
    e: Env,
    contract: Address,
    owner: Address,
    beneficiaries: Vec<Address>,
    blnt: Address,
    v1: Address,
    manager: Address,
    source_backfill: Address,
    start: u64,
}

impl Fixture {
    fn create(claim: i128, remainder: i128, manager_amount: i128) -> Self {
        Self::create_with_auth(claim, remainder, manager_amount, true)
    }

    fn create_without_auth(claim: i128, remainder: i128, manager_amount: i128) -> Self {
        Self::create_with_auth(claim, remainder, manager_amount, false)
    }

    fn create_with_auth(
        claim: i128,
        remainder: i128,
        manager_amount: i128,
        mock_auths: bool,
    ) -> Self {
        let e = Env::default();
        e.cost_estimate().budget().reset_unlimited();
        if mock_auths {
            e.mock_all_auths();
        }
        e.ledger().set_timestamp(2_000_000_000);

        let owner = Address::generate(&e);
        let manager = Address::generate(&e);
        let source_backfill = Address::generate(&e);
        let beneficiaries = vec![
            &e,
            Address::generate(&e),
            Address::generate(&e),
            Address::generate(&e),
        ];
        let allocation_list = vec![
            &e,
            (beneficiaries.get_unchecked(0), ONE_MILLION_BLNT),
            (beneficiaries.get_unchecked(1), ONE_MILLION_BLNT),
            (beneficiaries.get_unchecked(2), ONE_MILLION_BLNT),
        ];
        let blnt = e.register(MockToken, ());
        let start = e.ledger().timestamp() - 10 * 24 * 60 * 60;
        let v1 = e.register(
            MockV1Backfill,
            (
                V1Config {
                    blnt: blnt.clone(),
                    owner: owner.clone(),
                    manager: manager.clone(),
                    source_backfill: source_backfill.clone(),
                    total_allocation: 37_442_405_803_143,
                    vesting_end: start + VESTING_DURATION_SECONDS,
                    vesting_start: start,
                },
                claim,
                remainder,
                manager_amount,
            ),
        );
        MockTokenClient::new(&e, &blnt).mint(&v1, &claim);
        let contract = e.register(
            BlntLockupBackfillContract,
            (blnt.clone(), v1.clone(), owner.clone(), allocation_list),
        );

        if !mock_auths {
            e.mock_all_auths();
        }
        let token = TokenClient::new(&e, &blnt);
        token.approve(&owner, &v1, &i128::MAX, &u32::MAX);
        token.approve(&owner, &contract, &i128::MAX, &u32::MAX);
        if !mock_auths {
            e.set_auths(&[]);
        }

        Self {
            e,
            contract,
            owner,
            beneficiaries,
            blnt,
            v1,
            manager,
            source_backfill,
            start,
        }
    }

    fn client(&self) -> BlntLockupBackfillContractClient<'_> {
        BlntLockupBackfillContractClient::new(&self.e, &self.contract)
    }
}

fn register_with_allocations(
    e: &Env,
    config: Config,
    allocations: Vec<(Address, i128)>,
) -> Address {
    e.register(
        BlntLockupBackfillContract,
        (config.blnt, config.v1_backfill, config.owner, allocations),
    )
}

fn register_with_v1_config(e: &Env, config: V1Config) -> Address {
    let blnt = config.blnt.clone();
    let owner = config.owner.clone();
    let v1 = e.register(MockV1Backfill, (config, 900_i128, 600_i128, 300_i128));
    MockTokenClient::new(e, &blnt).mint(&v1, &900);
    e.register(
        BlntLockupBackfillContract,
        (
            blnt,
            v1,
            owner,
            vec![e, (Address::generate(e), ONE_MILLION_BLNT)],
        ),
    )
}

#[test]
fn constructor_binds_v1_schedule_and_three_allocations() {
    let fixture = Fixture::create(900, 600, 300);
    let config = fixture.client().get_config();
    assert_eq!(config.blnt, fixture.blnt);
    assert_eq!(config.owner, fixture.owner);
    assert_eq!(config.v1_backfill, fixture.v1);
    assert_eq!(config.source_backfill, fixture.source_backfill);
    assert_eq!(config.vesting_start, fixture.start);
    assert_eq!(config.vesting_end, fixture.start + VESTING_DURATION_SECONDS);
    assert_eq!(config.total_allocation, TOTAL_ALLOCATION);
    assert_eq!(fixture.client().get_allocations().len(), 3);
}

#[test]
fn already_vested_prefunded_claims_are_immediately_available() {
    let fixture = Fixture::create(900, 600, 300);
    let funder = Address::generate(&fixture.e);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    token.mint(&funder, &TOTAL_ALLOCATION);
    fixture.client().fund(&funder, &TOTAL_ALLOCATION);

    let beneficiary = fixture.beneficiaries.get_unchecked(0);
    let expected =
        ONE_MILLION_BLNT * i128::from(10 * 24 * 60 * 60) / i128::from(VESTING_DURATION_SECONDS);
    assert_eq!(fixture.client().get_claim(&beneficiary).payable, expected);
    assert_eq!(fixture.client().claim(&beneficiary), expected);
}

#[test]
fn claim_and_fund_uses_only_the_v1_wallet_remainder() {
    let fixture = Fixture::create(900, 600, 300);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    token.mint(&fixture.owner, &5_000);

    assert_eq!(fixture.client().claim_and_fund(), 900);
    assert_eq!(token.balance(&fixture.contract), 600);
    assert_eq!(token.balance(&fixture.manager), 300);
    assert_eq!(token.balance(&fixture.owner), 5_000);
    assert_eq!(
        MockV1BackfillClient::new(&fixture.e, &fixture.v1).calls(),
        1
    );
}

#[test]
fn v1_funding_and_manager_transfer_precede_v2_top_up() {
    let fixture = Fixture::create(1_200, 600, 300);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);

    fixture.client().claim_and_fund();
    assert_eq!(token.balance(&fixture.v1), 300);
    assert_eq!(token.balance(&fixture.manager), 300);
    assert_eq!(token.balance(&fixture.contract), 600);
    assert_eq!(token.balance(&fixture.owner), 0);
}

#[test]
fn prefunding_the_vested_gap_leaves_the_complete_remainder_with_owner() {
    let fixture = Fixture::create(900, 600, 300);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    let vested = aggregate_vested_at(fixture.e.ledger().timestamp(), fixture.start);
    token.mint(&funder, &vested);
    fixture.client().fund(&funder, &vested);

    assert_eq!(fixture.client().get_totals().funding_gap, 0);
    assert_eq!(fixture.client().claim_and_fund(), 900);
    assert_eq!(token.balance(&fixture.contract), vested);
    assert_eq!(token.balance(&fixture.manager), 300);
    assert_eq!(token.balance(&fixture.owner), 600);
}

#[test]
fn top_up_is_capped_at_the_current_vested_gap() {
    let fixture = Fixture::create(900, 600, 300);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    let vested = aggregate_vested_at(fixture.e.ledger().timestamp(), fixture.start);
    token.mint(&funder, &(vested - 100));
    fixture.client().fund(&funder, &(vested - 100));

    fixture.client().claim_and_fund();
    assert_eq!(token.balance(&fixture.contract), vested);
    assert_eq!(token.balance(&fixture.owner), 500);
    assert_eq!(token.balance(&fixture.manager), 300);
}

#[test]
fn later_vesting_reopens_only_the_new_gap() {
    let fixture = Fixture::create(10_000_000, 7_000_000, 3_000_000);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    let before = aggregate_vested_at(fixture.e.ledger().timestamp(), fixture.start);
    token.mint(&funder, &before);
    fixture.client().fund(&funder, &before);

    fixture
        .e
        .ledger()
        .set_timestamp(fixture.e.ledger().timestamp() + 1);
    let after = aggregate_vested_at(fixture.e.ledger().timestamp(), fixture.start);
    let newly_vested = after - before;
    assert!(newly_vested > 0 && newly_vested < 7_000_000);

    fixture.client().claim_and_fund();
    assert_eq!(token.balance(&fixture.contract), after);
    assert_eq!(token.balance(&fixture.owner), 7_000_000 - newly_vested);
    assert_eq!(token.balance(&fixture.manager), 3_000_000);
}

#[test]
fn grant_vesting_boundaries_and_flooring_are_exact() {
    let fixture = Fixture::create(900, 600, 300);
    let beneficiary = fixture.beneficiaries.get_unchecked(0);

    fixture.e.ledger().set_timestamp(fixture.start);
    assert_eq!(fixture.client().get_claim(&beneficiary).vested, 0);
    fixture
        .e
        .ledger()
        .set_timestamp(fixture.start + VESTING_DURATION_SECONDS / 2);
    assert_eq!(
        fixture.client().get_claim(&beneficiary).vested,
        ONE_MILLION_BLNT / 2
    );
    fixture
        .e
        .ledger()
        .set_timestamp(fixture.start + VESTING_DURATION_SECONDS - 1);
    assert_eq!(
        fixture.client().get_claim(&beneficiary).vested,
        ONE_MILLION_BLNT * i128::from(VESTING_DURATION_SECONDS - 1)
            / i128::from(VESTING_DURATION_SECONDS)
    );
    fixture
        .e
        .ledger()
        .set_timestamp(fixture.start + VESTING_DURATION_SECONDS);
    assert_eq!(
        fixture.client().get_claim(&beneficiary).vested,
        ONE_MILLION_BLNT
    );
}

#[test]
fn direct_partial_funding_preserves_unpaid_entitlement() {
    let fixture = Fixture::create(900, 600, 300);
    fixture
        .e
        .ledger()
        .set_timestamp(fixture.start + VESTING_DURATION_SECONDS);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    token.mint(&funder, &1_500);
    let beneficiary = fixture.beneficiaries.get_unchecked(0);

    fixture.client().fund(&funder, &1_000);
    assert_eq!(fixture.client().claim(&beneficiary), 1_000);
    assert_eq!(
        fixture.client().get_claim(&beneficiary).unclaimed,
        ONE_MILLION_BLNT - 1_000
    );
    fixture.client().fund(&funder, &500);
    assert_eq!(fixture.client().claim(&beneficiary), 500);
    assert_eq!(fixture.client().get_claim(&beneficiary).claimed, 1_500);
}

#[test]
fn full_prefunding_and_distribution_complete_all_claims() {
    let fixture = Fixture::create(900, 600, 300);
    fixture
        .e
        .ledger()
        .set_timestamp(fixture.start + VESTING_DURATION_SECONDS);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    token.mint(&funder, &TOTAL_ALLOCATION);
    fixture.client().fund(&funder, &TOTAL_ALLOCATION);

    for beneficiary in fixture.beneficiaries.iter() {
        assert_eq!(fixture.client().claim(&beneficiary), ONE_MILLION_BLNT);
    }
    assert_eq!(
        fixture.client().get_totals(),
        crate::Totals {
            allocated: TOTAL_ALLOCATION,
            claimed: TOTAL_ALLOCATION,
            custody: 0,
            funding_gap: 0,
            outstanding: 0,
        }
    );
}

#[test]
fn first_claimant_does_not_erase_later_entitlement() {
    let fixture = Fixture::create(900, 600, 300);
    fixture
        .e
        .ledger()
        .set_timestamp(fixture.start + VESTING_DURATION_SECONDS);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    token.mint(&funder, &150);
    fixture.client().fund(&funder, &100);
    let first = fixture.beneficiaries.get_unchecked(0);
    let second = fixture.beneficiaries.get_unchecked(1);

    assert_eq!(fixture.client().claim(&first), 100);
    assert_eq!(
        fixture.client().get_claim(&second).unclaimed,
        ONE_MILLION_BLNT
    );
    fixture.client().fund(&funder, &50);
    assert_eq!(fixture.client().claim(&second), 50);
}

#[test]
fn insufficient_v2_allowance_rolls_back_the_nested_v1_call() {
    let fixture = Fixture::create(900, 600, 300);
    TokenClient::new(&fixture.e, &fixture.blnt).approve(
        &fixture.owner,
        &fixture.contract,
        &599,
        &u32::MAX,
    );

    assert!(fixture.client().try_claim_and_fund().is_err());
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let v1 = MockV1BackfillClient::new(&fixture.e, &fixture.v1);
    assert_eq!(v1.remaining_claim(), 900);
    assert_eq!(v1.calls(), 0);
    assert_eq!(token.balance(&fixture.v1), 900);
    assert_eq!(token.balance(&fixture.manager), 0);
    assert_eq!(token.balance(&fixture.owner), 0);
    assert_eq!(token.balance(&fixture.contract), 0);
}

#[test]
fn expired_v2_allowance_rolls_back_the_nested_v1_call() {
    let fixture = Fixture::create(900, 600, 300);
    let current_ledger = fixture.e.ledger().sequence();
    TokenClient::new(&fixture.e, &fixture.blnt).approve(
        &fixture.owner,
        &fixture.contract,
        &600,
        &current_ledger,
    );
    fixture.e.ledger().set_sequence_number(current_ledger + 1);

    assert!(fixture.client().try_claim_and_fund().is_err());
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let v1 = MockV1BackfillClient::new(&fixture.e, &fixture.v1);
    assert_eq!(v1.remaining_claim(), 900);
    assert_eq!(v1.calls(), 0);
    assert_eq!(token.balance(&fixture.v1), 900);
    assert_eq!(token.balance(&fixture.manager), 0);
    assert_eq!(token.balance(&fixture.owner), 0);
    assert_eq!(token.balance(&fixture.contract), 0);
}

#[test]
fn failed_v1_execution_leaves_v2_unchanged() {
    let fixture = Fixture::create(900, 600, 300);
    MockV1BackfillClient::new(&fixture.e, &fixture.v1).set_fail(&true);
    assert!(fixture.client().try_claim_and_fund().is_err());
    assert_eq!(fixture.client().get_totals().custody, 0);
    assert_eq!(
        MockV1BackfillClient::new(&fixture.e, &fixture.v1).remaining_claim(),
        900
    );
}

#[test]
fn insufficient_v1_allowance_rolls_back_everything() {
    let fixture = Fixture::create(900, 600, 300);
    TokenClient::new(&fixture.e, &fixture.blnt).approve(
        &fixture.owner,
        &fixture.v1,
        &299,
        &u32::MAX,
    );
    assert!(fixture.client().try_claim_and_fund().is_err());
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    assert_eq!(token.balance(&fixture.v1), 900);
    assert_eq!(token.balance(&fixture.owner), 0);
    assert_eq!(token.balance(&fixture.manager), 0);
    assert_eq!(token.balance(&fixture.contract), 0);
}

#[test]
fn prepared_owner_auth_remains_valid_when_amounts_advance() {
    let fixture = Fixture::create(900, 600, 300);
    fixture.e.set_auths(&[]);
    let nested = [MockAuthInvoke {
        contract: &fixture.v1,
        fn_name: "claim_and_fund",
        args: vec![&fixture.e],
        sub_invokes: &[],
    }];
    let invocation = MockAuthInvoke {
        contract: &fixture.contract,
        fn_name: "claim_and_fund",
        args: vec![&fixture.e],
        sub_invokes: &nested,
    };

    MockV1BackfillClient::new(&fixture.e, &fixture.v1).set_claim(&905, &604, &301);
    MockTokenClient::new(&fixture.e, &fixture.blnt).mint(&fixture.v1, &5);
    fixture
        .e
        .ledger()
        .set_timestamp(fixture.e.ledger().timestamp() + 5);
    assert_eq!(
        fixture
            .client()
            .mock_auths(&[MockAuth {
                address: &fixture.owner,
                invoke: &invocation,
            }])
            .claim_and_fund(),
        905
    );
    assert_eq!(
        MockTokenClient::new(&fixture.e, &fixture.blnt).balance(&fixture.contract),
        604
    );
}

#[test]
fn reentrancy_from_v1_is_rejected_atomically() {
    let fixture = Fixture::create(900, 600, 300);
    MockV1BackfillClient::new(&fixture.e, &fixture.v1).set_reenter(&fixture.contract);
    assert!(fixture.client().try_claim_and_fund().is_err());
    assert_eq!(
        MockV1BackfillClient::new(&fixture.e, &fixture.v1).remaining_claim(),
        900
    );
    assert_eq!(fixture.client().get_totals().custody, 0);
}

#[test]
fn expire_refunds_prefunding_and_permanently_closes_claims() {
    let fixture = Fixture::create(900, 600, 300);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    token.mint(&funder, &1_000);
    fixture.client().fund(&funder, &1_000);

    assert_eq!(fixture.client().expire_claims(), 1_000);
    assert!(fixture.client().claims_closed());
    assert_eq!(token.balance(&fixture.owner), 1_000);
    assert_eq!(token.balance(&fixture.contract), 0);
    let beneficiary = fixture.beneficiaries.get_unchecked(0);
    assert!(fixture.client().try_claim(&beneficiary).is_err());
    token.mint(&funder, &1);
    assert!(fixture.client().try_fund(&funder, &1).is_err());
    assert!(fixture.client().try_expire_claims().is_err());
}

#[test]
fn claim_and_fund_after_expiration_leaves_the_full_remainder_in_wallet() {
    let fixture = Fixture::create(900, 600, 300);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    assert_eq!(fixture.client().expire_claims(), 0);
    assert_eq!(fixture.client().claim_and_fund(), 900);
    assert_eq!(token.balance(&fixture.contract), 0);
    assert_eq!(token.balance(&fixture.owner), 600);
    assert_eq!(token.balance(&fixture.manager), 300);
}

#[test]
fn authorization_is_required_for_every_mutating_entrypoint() {
    let fixture = Fixture::create_without_auth(900, 600, 300);
    let funder = Address::generate(&fixture.e);
    let beneficiary = fixture.beneficiaries.get_unchecked(0);
    MockTokenClient::new(&fixture.e, &fixture.blnt).mint(&funder, &100);

    assert!(fixture.client().try_fund(&funder, &100).is_err());
    assert!(fixture.client().try_claim(&beneficiary).is_err());
    assert!(fixture.client().try_claim_and_fund().is_err());
    assert!(fixture.client().try_expire_claims().is_err());
    assert_eq!(fixture.client().get_totals().custody, 0);
}

#[test]
fn transfer_balance_mismatch_rolls_back_funding() {
    let fixture = Fixture::create(900, 600, 300);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    token.mint(&funder, &100);
    token.set_short_credit(&true);

    assert!(fixture.client().try_fund(&funder, &100).is_err());
    assert_eq!(token.balance(&funder), 100);
    assert_eq!(token.balance(&fixture.contract), 0);
}

#[test]
fn transfer_balance_mismatch_rolls_back_claim_progress() {
    let fixture = Fixture::create(900, 600, 300);
    fixture
        .e
        .ledger()
        .set_timestamp(fixture.start + VESTING_DURATION_SECONDS);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    let beneficiary = fixture.beneficiaries.get_unchecked(0);
    token.mint(&funder, &100);
    fixture.client().fund(&funder, &100);
    token.set_short_credit(&true);

    assert!(fixture.client().try_claim(&beneficiary).is_err());
    assert_eq!(fixture.client().get_claim(&beneficiary).claimed, 0);
    assert_eq!(token.balance(&fixture.contract), 100);
    assert_eq!(token.balance(&beneficiary), 0);
}

#[test]
fn unknown_claims_and_overfunding_are_rejected() {
    let fixture = Fixture::create(900, 600, 300);
    let token = MockTokenClient::new(&fixture.e, &fixture.blnt);
    let funder = Address::generate(&fixture.e);
    let stranger = Address::generate(&fixture.e);
    token.mint(&funder, &(TOTAL_ALLOCATION + 1));

    assert!(fixture.client().try_get_claim(&stranger).is_err());
    assert!(fixture.client().try_claim(&stranger).is_err());
    assert!(fixture
        .client()
        .try_fund(&funder, &(TOTAL_ALLOCATION + 1))
        .is_err());
    fixture.client().fund(&funder, &TOTAL_ALLOCATION);
    assert!(fixture.client().try_fund(&funder, &1).is_err());
}

#[test]
fn constructor_accepts_deployment_supplied_allocations() {
    let fixture = Fixture::create(900, 600, 300);
    let config = fixture.client().get_config();
    let first = Address::generate(&fixture.e);
    let second = Address::generate(&fixture.e);
    let contract = register_with_allocations(
        &fixture.e,
        config,
        vec![
            &fixture.e,
            (first.clone(), 100_i128),
            (second.clone(), 200_i128),
        ],
    );
    let client = BlntLockupBackfillContractClient::new(&fixture.e, &contract);
    assert_eq!(client.get_config().total_allocation, 300);
    assert_eq!(client.get_claim(&first).allocation, 100);
    assert_eq!(client.get_claim(&second).allocation, 200);
}

#[test]
#[should_panic]
fn constructor_rejects_duplicate_beneficiaries() {
    let fixture = Fixture::create(900, 600, 300);
    let beneficiary = Address::generate(&fixture.e);
    register_with_allocations(
        &fixture.e,
        fixture.client().get_config(),
        vec![
            &fixture.e,
            (beneficiary.clone(), 100_i128),
            (beneficiary, 200_i128),
        ],
    );
}

#[test]
#[should_panic]
fn constructor_rejects_nonpositive_allocations() {
    let fixture = Fixture::create(900, 600, 300);
    register_with_allocations(
        &fixture.e,
        fixture.client().get_config(),
        vec![&fixture.e, (Address::generate(&fixture.e), 0_i128)],
    );
}

#[test]
#[should_panic]
fn constructor_rejects_an_empty_allocation_list() {
    let fixture = Fixture::create(900, 600, 300);
    register_with_allocations(
        &fixture.e,
        fixture.client().get_config(),
        Vec::new(&fixture.e),
    );
}

#[test]
#[should_panic]
fn constructor_rejects_a_future_inherited_vesting_start() {
    let fixture = Fixture::create(900, 600, 300);
    let start = fixture.e.ledger().timestamp() + 1;
    register_with_v1_config(
        &fixture.e,
        V1Config {
            blnt: fixture.blnt,
            owner: fixture.owner,
            manager: fixture.manager,
            source_backfill: fixture.source_backfill,
            total_allocation: 1,
            vesting_end: start + VESTING_DURATION_SECONDS,
            vesting_start: start,
        },
    );
}

#[test]
#[should_panic]
fn constructor_rejects_a_noncanonical_inherited_vesting_duration() {
    let fixture = Fixture::create(900, 600, 300);
    register_with_v1_config(
        &fixture.e,
        V1Config {
            blnt: fixture.blnt,
            owner: fixture.owner,
            manager: fixture.manager,
            source_backfill: fixture.source_backfill,
            total_allocation: 1,
            vesting_end: fixture.start + VESTING_DURATION_SECONDS + 1,
            vesting_start: fixture.start,
        },
    );
}

#[test]
#[should_panic]
fn constructor_rejects_allocation_overflow() {
    let fixture = Fixture::create(900, 600, 300);
    register_with_allocations(
        &fixture.e,
        fixture.client().get_config(),
        vec![
            &fixture.e,
            (Address::generate(&fixture.e), i128::MAX),
            (Address::generate(&fixture.e), 1_i128),
        ],
    );
}

#[test]
#[should_panic]
fn constructor_rejects_self_beneficiary() {
    let fixture = Fixture::create(900, 600, 300);
    let config = fixture.client().get_config();
    let contract = Address::generate(&fixture.e);
    fixture.e.register_at(
        &contract,
        BlntLockupBackfillContract,
        (
            config.blnt,
            config.v1_backfill,
            config.owner,
            vec![&fixture.e, (contract.clone(), 1_i128)],
        ),
    );
}

#[test]
#[should_panic]
fn constructor_rejects_a_different_v1_owner() {
    let fixture = Fixture::create(900, 600, 300);
    fixture.e.register(
        BlntLockupBackfillContract,
        (
            fixture.blnt,
            fixture.v1,
            Address::generate(&fixture.e),
            vec![
                &fixture.e,
                (Address::generate(&fixture.e), ONE_MILLION_BLNT),
            ],
        ),
    );
}

#[test]
#[should_panic]
fn constructor_rejects_a_different_blnt_token() {
    let fixture = Fixture::create(900, 600, 300);
    fixture.e.register(
        BlntLockupBackfillContract,
        (
            fixture.e.register(MockToken, ()),
            fixture.v1,
            fixture.owner,
            vec![
                &fixture.e,
                (Address::generate(&fixture.e), ONE_MILLION_BLNT),
            ],
        ),
    );
}
