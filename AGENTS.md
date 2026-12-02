# Repository Instructions

These instructions apply to the entire repository.

## Mission

Implement and verify a minimal, immutable Soroban contract for three supplemental contributor grants of exactly 1,000,000 BLNT each. Preserve the deployed V1 backfill contract's contributor-grant vesting epoch, support direct prefunding, and permit bounded V2 top-ups from BLNT newly retained by the owner after an atomic V1 `claim_and_fund()` call.

Keep V2 narrowly limited to funding, vesting, beneficiary claims, owner-authorized claim closure and refund, and read-only accounting. V2 must not reproduce or alter V1's manager-funding policy.

## Normative source

Read `docs/SYSTEM_SPEC.md` completely before changing contract behavior. Its `MUST`, `MUST NOT`, `SHOULD`, and `MAY` statements are acceptance criteria.

Production construction is validated against:

- the deployed V1 BLNT backfill contract, including its deployed WASM hash, BLNT token, source address, immutable owner, and exact 360-day vesting timestamps; and
- a deployment-local, ignored private manifest containing exactly three unique beneficiary addresses with exactly 1,000,000 BLNT each.

Beneficiary addresses must not be committed, copied into tracked documentation, or printed in committed logs. A tracked deployment record may contain the private manifest digest, beneficiary count, and aggregate allocation, but not the addresses. Do not silently replace a beneficiary, allocation, token, contract, owner, timestamp, or reviewed digest.

## Critical invariants

- Never mint BLNT or hold BLNT issuer/admin authority.
- Never mutate a constructor-supplied allocation, beneficiary, vesting epoch, or binding after construction.
- Claims require authorization by the immutable beneficiary and pay only that beneficiary.
- Funding never accelerates vesting.
- Underfunding never erases entitlement: a claim pays the lesser of currently vested-and-unclaimed entitlement and available BLNT, leaving the remainder claimable later.
- A successful payout increments progress by exactly the transferred amount.
- Failed authorization, nested V1 execution, allowance transfer, balance verification, arithmetic, or state update must roll back the complete transaction.
- V2 `claim_and_fund()` must invoke the bound V1 `claim_and_fund()` first and return exactly the amount returned by V1.
- V2 may transfer only the nonnegative increase in the owner's BLNT balance caused by that nested V1 call, capped by V2's currently vested funding gap. It must never spend BLNT present in the owner wallet before the nested call.
- V2 must not accept, store, validate, reserve for, or fund a backstop manager. V1's immutable manager behavior remains entirely inside V1.
- The owner must independently approve the spenders required by V1 and V2. Insufficient or expired allowance must cause atomic rollback.
- The contract must reject overfunding while claims are open. Only the immutable owner may atomically close claims and refund V2's complete remaining BLNT custody to the owner. Claims remain open until that explicit call succeeds.
- `claim_and_fund()` accepts no arguments. Detailed source-remainder and supplemental-funding accounting belongs in its event.
- Use checked integer arithmetic and seven-decimal token units. Never use floating-point arithmetic in contract code or allocation generation.
- Claim and funding entrypoints must be constant in the number of beneficiaries. Production deployment checks enforce the three-entry private allocation list even though the reusable WASM accepts a generic nonempty list.
- Do not add an administrator, upgrade, arbitrary recovery, governance, arbitrary-call, manager-funding, or beneficiary-mutation path.

## Development workflow

Before editing, inspect `git status` and preserve unrelated user work. For contract changes:

1. Update the system specification first when behavior changes.
2. Add or update focused native tests.
3. Test authorization, inherited schedule validation, vesting boundaries, rounding, direct and nested partial funding, repeated claims, overfunding, preservation of pre-existing owner BLNT, exact balance reconciliation, closure authorization, reentrancy, token-balance mismatches, arithmetic boundaries, and rollback across V1 and V2.
4. Run the private-manifest validation self-test without recording production beneficiary addresses.
5. Build optimized `wasm32v1-none` WASM with the pinned toolchain.
6. Verify source metadata and record the optimized WASM hash before any deployment proposal.

Deployment, publishing, tagging, funding, or other external state changes require explicit user authorization. Never commit beneficiary manifests, secrets, signing material, private account configuration, generated target directories, deployment credentials, or terminal output containing private beneficiary addresses.

## Repository hygiene

- Use `apply_patch` for authored file changes.
- Keep the workspace lockfile and release inputs committed.
- Preserve AGPL-3.0 notices.
- Do not describe the contract as audited or official unless that status is independently established.
- Prefer the smallest auditable ABI and implementation consistent with the system specification.
