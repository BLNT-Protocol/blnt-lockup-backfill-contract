# BLNT Lockup Backfill Contract

An immutable Soroban contract for three supplemental contributor grants of 1,000,000 BLNT each. Beneficiaries receive the original BLNT contributor-grant vesting schedule, including immediate access to the portion already vested when this contract is funded.

V2 is designed to work alongside the deployed V1 backfill contract. Its constructor binds the BLNT token, deployed V1 address, immutable owner, and deployment-supplied beneficiary/allocation list. It reads V1's configuration to inherit the original source contract and exact 360-day vesting timestamps. V2 does not store or independently fund a backstop manager.

The owner may fund V2 directly. The no-argument `claim_and_fund()` entrypoint also:

1. atomically invokes V1 `claim_and_fund()`, allowing V1 to complete its immutable lockup and manager funding;
2. measures only the BLNT that V1 newly leaves in the owner wallet;
3. transfers the lesser of that amount and V2's currently vested funding gap into V2; and
4. leaves every excess token, plus all pre-existing owner BLNT, in the owner wallet.

The owner must maintain the allowances required independently by V1 and V2. If either nested operation, allowance transfer, balance reconciliation, or state update fails, the complete call rolls back.

Beneficiaries authorize their own claims, and underfunding never erases unpaid entitlement. The immutable owner may call `expire_claims()` to permanently close V2 claims and recover all BLNT held by V2 if the backfill must be unwound. There is no administrator, upgrade, allocation mutation, arbitrary recovery, minting, or V2 manager-funding path.

See [the system specification](docs/SYSTEM_SPEC.md) for normative behavior.

## Private production allocations

Production uses exactly three unique beneficiaries with exactly `10000000000000` raw units each, for `30000000000000` raw units total. Beneficiary addresses are deliberately excluded from this repository. They must be supplied at deployment in an ignored private manifest, which defaults to `.deployment/v2-allocations.json`:

```json
{
  "schema_version": 2,
  "allocation_total_raw": "30000000000000",
  "allocations": [
    { "beneficiary": "<private Stellar G-address>", "amount_raw": "10000000000000" },
    { "beneficiary": "<private Stellar G-address>", "amount_raw": "10000000000000" },
    { "beneficiary": "<private Stellar G-address>", "amount_raw": "10000000000000" }
  ]
}
```

Validate the private input and generate the constructor argument from that same validated file:

```sh
make validate-production-allocations
make production-allocation-args
make production-allocation-digest
```

The constructor argument command intentionally prints the private addresses to the deployment terminal. Do not redirect it into tracked files or attach it to public CI logs. A tracked deployment record may include only the manifest digest, beneficiary count, and aggregate allocation. The committed `allocations/production.json` is historical V1 evidence and is not a V2 deployment input.

The addresses will become public in the Stellar constructor invocation and V2 contract storage after deployment. Keeping the private manifest out of Git prevents premature repository disclosure; it does not provide on-chain confidentiality.

## Development

The workspace pins Rust 1.91.1 and Soroban SDK 27.0.3.

```sh
make test
make build
```

No V2 production deployment is recorded. Deployment, funding, or publishing requires a separately reviewed deployment procedure and private allocation input.
