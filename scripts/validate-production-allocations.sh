#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODE="${1:-validate}"
MANIFEST="${2:-${ROOT_DIR}/.deployment/v2-allocations.json}"
EXPECTED_COUNT="3"
EXPECTED_AMOUNT="10000000000000"
EXPECTED_TOTAL="30000000000000"

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

validate_manifest() {
    local manifest="$1"

    [[ -f "${manifest}" ]] || return 1
    jq -e \
        --arg count "${EXPECTED_COUNT}" \
        --arg amount "${EXPECTED_AMOUNT}" \
        --arg total "${EXPECTED_TOTAL}" '
        type == "object" and
        (keys == ["allocation_total_raw", "allocations", "schema_version"]) and
        .schema_version == 2 and
        .allocation_total_raw == $total and
        (.allocations | type == "array") and
        (.allocations | length) == ($count | tonumber) and
        all(.allocations[];
            type == "object" and
            (keys == ["amount_raw", "beneficiary"]) and
            (.beneficiary | type == "string") and
            (.beneficiary | test("^G[A-Z2-7]{55}$")) and
            .amount_raw == $amount
        ) and
        ([.allocations[].beneficiary] | unique | length) == ($count | tonumber) and
        ([.allocations[].amount_raw | tonumber] | add | tostring) == $total
    ' "${manifest}" >/dev/null || return 1

    while IFS= read -r beneficiary; do
        stellar strkey decode "${beneficiary}" >/dev/null 2>&1 || return 1
    done < <(jq -r '.allocations[].beneficiary' "${manifest}")
}

command -v jq >/dev/null 2>&1 || die "jq is required"
command -v stellar >/dev/null 2>&1 || die "stellar CLI is required"

case "${MODE}" in
    validate)
        validate_manifest "${MANIFEST}" ||
            die "private V2 allocation manifest is missing or violates production constraints: ${MANIFEST}"
        printf 'Validated private V2 allocations: %s beneficiaries, %s raw BLNT total.\n' \
            "${EXPECTED_COUNT}" "${EXPECTED_TOTAL}"
        ;;
    print-constructor-arg)
        validate_manifest "${MANIFEST}" ||
            die "private V2 allocation manifest is missing or violates production constraints: ${MANIFEST}"
        jq -c '[.allocations[] | [.beneficiary, .amount_raw]]' "${MANIFEST}"
        ;;
    digest)
        validate_manifest "${MANIFEST}" ||
            die "private V2 allocation manifest is missing or violates production constraints: ${MANIFEST}"
        command -v shasum >/dev/null 2>&1 || die "shasum is required"
        shasum -a 256 "${MANIFEST}" | awk '{print $1}'
        ;;
    self-test)
        valid_manifest="$(mktemp "${TMPDIR:-/tmp}/blnt-lockup-v2-valid.XXXXXX")"
        invalid_manifest="$(mktemp "${TMPDIR:-/tmp}/blnt-lockup-v2-invalid.XXXXXX")"
        trap 'rm -f -- "${valid_manifest}" "${invalid_manifest}"' EXIT
        first="$(stellar strkey zero public_key_ed25519)"
        second="$(stellar strkey encode '{"public_key_ed25519":"0000000000000000000000000000000000000000000000000000000000000001"}')"
        third="$(stellar strkey encode '{"public_key_ed25519":"0000000000000000000000000000000000000000000000000000000000000002"}')"
        jq -n \
            --arg first "${first}" \
            --arg second "${second}" \
            --arg third "${third}" \
            --arg amount "${EXPECTED_AMOUNT}" \
            --arg total "${EXPECTED_TOTAL}" '
            {
                schema_version: 2,
                allocation_total_raw: $total,
                allocations: [
                    {beneficiary: $first, amount_raw: $amount},
                    {beneficiary: $second, amount_raw: $amount},
                    {beneficiary: $third, amount_raw: $amount}
                ]
            }
        ' >"${valid_manifest}"
        validate_manifest "${valid_manifest}"
        jq '.allocations[0].amount_raw = "1"' "${valid_manifest}" >"${invalid_manifest}"
        if validate_manifest "${invalid_manifest}" >/dev/null 2>&1; then
            die "tampered V2 allocation manifest unexpectedly passed"
        fi
        jq '.allocations[0].beneficiary |= (.[0:55] + "A")' \
            "${valid_manifest}" >"${invalid_manifest}"
        if validate_manifest "${invalid_manifest}" >/dev/null 2>&1; then
            die "invalid beneficiary checksum unexpectedly passed"
        fi
        printf 'Validated V2 allocation rules and rejected tampered input.\n'
        ;;
    *)
        die "usage: $0 [validate|print-constructor-arg|digest|self-test] [manifest.json]"
        ;;
esac
