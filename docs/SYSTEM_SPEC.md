# BLNT Lockup Backfill Contract V2 System Specification

## 1. Purpose

The BLNT lockup backfill contract V2 distributes voluntarily contributed BLNT through three new immutable contributor-grant allocations of `1,000,000 BLNT` each. It is a separately deployed successor to the immutable V1 lockup-backfill contract and does not modify V1 allocations, claims, custody, or accounting.

V2 accepts an initial direct contribution and may subsequently top itself up from BLNT that the immutable owner retains when V2 atomically invokes the deployed V1 contract's `claim_and_fund()` entrypoint. V1 always completes its own funding policy, including its existing backstop-manager allocation, before V2 observes the remainder. V2 performs no manager allocation of its own.

The contract MUST NOT mint BLNT, assume issuer authority, upgrade either deployed backfill contract, or consume more than the newly retained BLNT produced by its nested V1 call. Normative terms `MUST`, `MUST NOT`, `SHOULD`, and `MAY` are acceptance criteria.

## 2. Immutable bindings and inherited vesting

The production deployment MUST bind:

- BLNT Stellar Asset Contract `CCBNWP5L7ZSXA3DBWCMFAVKFVRW3ZHWO7B5J557W42O64DDZNPJP7VDS`;
- deployed V1 lockup-backfill contract `CBNRUFL5KYTT7TQMYKRMHQU5KY4LDQEUVXLI6ECKJU7OJGHC3OLGJFBV`, whose deployed WASM hash is `7c3d3591b6227827c21a0fe0da5df402bd55394fa5ed38c0bbace0400a823ddb`;
- the immutable owner supplied as a constructor argument, which MUST equal the owner reported by V1 and is the sole refund recipient; and
- the primary source-backfill address, contributor-grant vesting start, and contributor-grant vesting end reported by V1.

Construction MUST read V1 configuration and verify that V1 reports the supplied BLNT token and owner, that its source-backfill address differs from V2, that its contributor-grant vesting start is not later than construction, and that its vesting end is exactly 360 days after its vesting start. V2 MUST store and use those reported timestamps without restarting, extending, or otherwise changing the contributor-grant schedule.

The V2 constructor MUST NOT accept or store a backstop-manager address. It MUST NOT validate manager ownership or independently fund a manager. Any manager validation and transfer performed inside V1 remains an immutable part of V1's nested `claim_and_fund()` execution.

Network-specific test deployments MAY use different addresses, but MUST preserve these binding and schedule invariants.

## 3. Allocations and deployment evidence

All amounts use seven-decimal raw units. Production V2 MUST contain exactly three immutable beneficiary allocations of `1,000,000.0000000 BLNT` (`10,000,000,000,000` raw units) each, for an aggregate of `3,000,000.0000000 BLNT` (`30,000,000,000,000` raw units).

The reusable contract MUST accept a nonempty list of immutable beneficiary/allocation pairs through its constructor, reject its own address, duplicate beneficiaries, non-positive amounts, and allocation-sum overflow, and derive the immutable aggregate from the accepted list. It MUST NOT embed beneficiary addresses or independently enforce a production-specific count or amount.

Production deployment tooling MUST consume an ignored private V2 allocation manifest supplied at deployment time and MUST fail unless it contains exactly three approved, unique beneficiary addresses, three exact one-million-BLNT amounts, and the exact three-million-BLNT aggregate. The constructor argument MUST be generated from that same validated private input. Beneficiary addresses MUST NOT be committed, copied into tracked documentation, or printed in committed logs. A tracked deployment record MAY retain only the private manifest's SHA-256 digest, entry count, and aggregate. Until the private manifest is independently reviewed and passes validation, V2 MUST NOT be treated as production-deployable.

This repository restriction does not make the beneficiaries confidential after deployment. Constructor arguments and contract storage are public on Stellar, and V2 deliberately exposes the immutable allocation list for verification.

Funding these allocations reuses already-issued BLNT and creates no additional issuance.

## 4. Vesting and immediate availability

For allocation `A`, inherited V1 contributor-grant vesting start `S`, inherited vesting end `E`, and current ledger timestamp `T`, cumulative vested BLNT MUST equal:

- zero when `T <= S`;
- `floor(A * (T - S) / (E - S))` when `S < T < E`; and
- exactly `A` when `T >= E`.

Vesting MUST accrue per second from the original contributor-grant epoch. V2 deployment, direct funding, and periodic `claim_and_fund()` calls MUST NOT restart or delay vesting. If V2 is deployed after `S`, each beneficiary's already-vested and unclaimed portion MUST be immediately claimable to the extent V2 has BLNT custody.

Claims remain open until the immutable owner explicitly closes them through `expire_claims()`.

## 5. Funding

### 5.1 Direct prefunding

`fund(from, amount) -> i128` MUST:

1. require `from` authorization;
2. require a positive amount and reject the V2 contract as `from`;
3. reject a transfer that would make V2 custody exceed aggregate allocation less aggregate successful claims;
4. transfer exactly `amount` BLNT from `from` to V2;
5. verify the exact balance increase;
6. emit the funding source, amount, and post-funding balance; and
7. return exactly `amount`.

Any address MAY prefund V2. Funding creates no ownership, refund, governance, or allocation rights. Direct funding MUST fail after claims close.

The intended launch sequence is to prefund at least the aggregate entitlement already vested at deployment so that vested claims are immediately payable. Prefunding MAY cover the full three-million-BLNT allocation.

### 5.2 Atomic V1 claim and V2 top-up

`claim_and_fund() -> i128` MUST:

1. require authorization by the immutable owner;
2. set the V2 reentrancy lock before invoking V1;
3. record the owner's BLNT balance `B0` and V2 custody `K0`;
4. invoke `claim_and_fund()` on the bound V1 contract and receive its returned source-grant claim amount `C`;
5. read the owner's BLNT balance `B1` immediately after V1 returns and require `B1 >= B0`;
6. define the exact newly retained V1 remainder as `R = B1 - B0`, without treating any pre-existing owner balance as available to V2;
7. calculate V2's current vested-and-unclaimed funding gap `G` from the inherited vesting schedule, aggregate successful claims, and `K0`;
8. while V2 claims are open, set the V2 top-up `F = min(R, G)`; after claims close, set `F = 0`;
9. use a pre-existing BLNT allowance from the owner to V2 to transfer exactly `F` from the owner into V2;
10. define the final newly retained owner amount as `O = R - F`;
11. verify that V2 custody increased by exactly `F` and that the owner's final balance equals `B0 + O`;
12. emit `C`, `R`, `F`, and `O`; and
13. return exactly `C`.

V2 MUST NOT calculate, reserve, or transfer a manager amount. It MUST NOT inspect the V1 manager balance or depend on a manager address. V1 is responsible for completing its own lockup funding and manager transfer before returning. Consequently, `R` is the BLNT left in the owner's wallet only after all immutable V1 behavior succeeds.

The nested V1 operation, V2 top-up, and balance reconciliation MUST be one atomic call tree. Failure of owner authorization, V1 execution, the V2 allowance, transfer, arithmetic, or reconciliation MUST roll back V1 and V2 completely. The V2 transfer MUST use allowance-based `transfer_from` so the dynamically calculated `F` is not embedded in the owner's signed invocation tree and per-second vesting between simulation and submission does not invalidate authorization.

Periodic calls top up only the currently vested V2 shortfall. When direct prefunding already covers that shortfall, `F` MUST be zero and the entire remainder `R` MUST stay in the owner wallet. When later vesting or beneficiary payments create a new vested funding gap, a later call MAY fill only that gap. If V1 has no currently claimable source grant, its failure MUST leave all V1 and V2 state unchanged; independently held BLNT may still be contributed through `fund()`.

After V2 claims close, `claim_and_fund()` MAY still invoke V1 but MUST transfer zero BLNT into V2 and leave the complete V1 remainder in the owner wallet.

## 6. Beneficiary claims

`claim(beneficiary) -> i128` MUST:

1. require beneficiary authorization;
2. reject an address outside the immutable allocation table;
3. calculate vested-and-unclaimed entitlement from the inherited schedule;
4. pay the lesser of that entitlement and current V2 BLNT custody;
5. reject when the payable amount is zero;
6. increment beneficiary and aggregate progress by exactly the transferred amount;
7. transfer only to the beneficiary; and
8. verify the exact contract debit.

Partial funding MUST NOT erase unpaid entitlement. Available custody is shared in ledger order; a successful earlier claim may delay another beneficiary but cannot reduce the latter's recorded entitlement.

## 7. Claim closure and recovery

`expire_claims() -> i128` MUST atomically:

1. require authorization by the immutable owner;
2. reject repeated closure;
3. permanently close V2 beneficiary claims and new V2 funding;
4. transfer V2's complete remaining BLNT custody, if any, to the immutable owner;
5. verify the exact V2 debit and owner increase;
6. preserve immutable allocations and historical claim progress;
7. emit the owner, refunded amount, and aggregate claimed amount; and
8. return the refunded amount.

This is the sole recovery path and exists so prefunded BLNT can be recovered if the V2 distribution must be abandoned or an operational problem occurs. It MUST NOT accept a caller-selected recipient or recover any asset other than BLNT. Direct BLNT transfers received after closure are outside the supported API and cannot be recovered through a second closure call.

## 8. Views

The contract SHOULD expose only the views required to verify:

- BLNT, V1 lockup-backfill, primary source-backfill, owner, and inherited vesting bindings;
- immutable beneficiary allocations and complete bounded beneficiary list;
- whether claims are closed;
- each beneficiary's allocation, vested, claimed, unclaimed, and currently payable amounts; and
- aggregate allocated, claimed, custody, outstanding, and currently vested funding-gap amounts.

`currently payable` MUST reflect both vesting and custody. `outstanding` MUST include vested and unvested unclaimed allocation. Views remain informational after closure and MUST NOT reopen claims.

## 9. Security and lifecycle

The contract MUST:

- use checked `i128` arithmetic and no floating-point arithmetic;
- use a reentrancy lock around every token or V1 cross-contract call;
- update claim progress before transfer and rely on atomic rollback;
- verify exact token balance deltas;
- never spend the owner's balance existing before a nested V1 call;
- reject itself as funder, beneficiary, owner, or V1 binding;
- extend instance-state TTL through normal calls;
- contain no administrator, upgrade, allocation mutation, arbitrary withdrawal, mint, burn, manager funding, or arbitrary-call entrypoint; and
- include source repository metadata in release WASM.

Supported funding paths MUST prevent overfunding. Deployment instructions MUST warn that unsupported direct token transfers can overfund custody and remain recoverable only through beneficiary claims or the one-time owner closure.

## 10. Required tests

Tests MUST cover:

- constructor validation, immutable V1 bindings, and exact inherited vesting timestamps;
- duplicate, non-positive, self-beneficiary, and aggregate-overflow rejection;
- deployment after vesting start with immediately claimable prefunded amounts;
- start, midpoint-flooring, end, and post-end vesting boundaries;
- fail-closed validation and constructor-argument generation from an ignored private manifest containing exactly three unique one-million-BLNT allocations and a three-million aggregate;
- direct prefunding, full prefunding, partial funding, refill, and overfunding rejection;
- beneficiary authorization, unknown beneficiaries, repeated partial claims, and first-come custody consumption without entitlement loss;
- V1 execution preceding V2 top-up;
- V2 top-up capped by both the newly retained V1 remainder and the current vested funding gap;
- zero top-up when prefunding covers the current vested gap;
- later vesting reopening only the newly accrued funding gap;
- proof that V2 never spends the owner's pre-existing BLNT;
- proof that V2 performs no independent manager transfer or manager validation;
- owner authorization remaining valid when vesting advances between preparation and execution;
- V2 allowance failure and complete nested V1 rollback;
- V1 failure and complete V2 rollback;
- exact owner, V2 custody, and event reconciliation;
- reentrancy, token mismatch, transfer mismatch, and arithmetic failures;
- owner-only closure, complete refund, zero-custody closure, repeated-closure rejection, and unchanged historical progress;
- permanent claim and direct-funding rejection after closure;
- zero V2 top-up and complete owner retention when `claim_and_fund()` is called after closure; and
- TTL extension and restoration behavior.

Before production deployment, acceptance review MUST additionally reproduce the exact V1 mainnet binding and deployed WASM hash, BLNT token, owner, source-backfill address, inherited vesting timestamps, private-manifest digest, three exact private allocation entries, aggregate, optimized V2 WASM hash, and constructor arguments. The beneficiary addresses are reviewed at deployment time and MUST remain absent from tracked repository files.
