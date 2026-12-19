#!/usr/bin/env bash
# =============================================================================
# scripts/download_models.sh — Machine Learning Model Download and Verification
# =============================================================================
# Downloads, cryptographically verifies (SHA-256), and deploys the attested
# ONNX models cataloged in models/manifest.toml to /var/lib/soos/models/.
#
# Supported Options:
#   -t, --target-dir <DIR>    Target models directory (default: /var/lib/soos/models)
#   -m, --manifest <PATH>     Path to manifest.toml (default: models/manifest.toml)
#   --check-only              Verify integrity of existing deployed models without downloading
#   --dry-run                 Parse manifest and display download actions without modifying disk
#   --preflight               Validate the manifest and required tools, then exit (no disk writes)
#   --with-optional           Also fetch/verify the attested, disabled optional models of
#                             models/optional_models.toml (they stay disabled: the deployed
#                             manifest.toml is still the main manifest; GitHub #212)
#   --optional-manifest <P>   Path to the optional models file (default: models/optional_models.toml)
#   --optional-only <ID>      Fetch/verify ONLY the optional model <ID> of the optional models
#                             file: no attested model is touched and the deployed manifest.toml
#                             is neither copied nor changed (scripts/setup.sh --eye-model attests
#                             it itself; GitHub #881)
#   --require-url-prefix <P>  With --optional-only: refuse that model unless its source_url starts
#                             with <P>, an https:// prefix (scripts/setup.sh passes the official
#                             MediaPipe prefix; GitHub #881)
#   -h, --help                Display this help message
#
# Requirements: bash >= 4, coreutils (sha256sum), and curl + ca-certificates for
# https:// sources. No Python: the manifest is parsed in bash (GitHub #167).
#
# Invariants:
#   - The manifest is validated and the tool preflight passes BEFORE any write.
#   - Model filenames must be bare names (no '/', no leading '.'), SHA-256
#     digests exactly 64 hex characters, sources https:// or file:// only.
#   - Every model file must strictly match its attested SHA-256 checksum.
#   - Files are installed with permissions mode 0644 (root:root if executed as root).
#   - Directory is created with mode 0755 (root:root if executed as root).
#   - manifest.toml is copied to <target-dir>/manifest.toml upon completion.
#   - Mismatched or corrupted downloads fail loudly and are removed immediately.
#   - Download URLs come from the manifest only (no fallback table, GitHub #208);
#     curl is HTTPS-only, TLS >= 1.2, time- and size-bounded (--max-filesize).
#   - Every model file is bounded by MAX_MODEL_BYTES before it is hashed, and is
#     staged in an unpredictable mktemp file (umask 077) next to its destination.
#   - An optional per-model 'size_bytes' (bare integer, 1..size cap) is printed,
#     bounds curl --max-filesize for that model and must match the staged file
#     exactly before hashing; a mismatch discards the file (GitHub #269).
#   - Optional models are fetched only with --with-optional, through the same
#     validation, size bound and SHA-256 check, and are never written into the
#     deployed manifest.toml: enabling one is a separate operator step (GitHub #212).
#   - --optional-only <ID> runs the same validation, size bound and SHA-256 check for that one
#     optional model only; it never writes manifest.toml (GitHub #881).
# =============================================================================

set -euo pipefail

# Terminal Colors
if [[ -t 1 ]]; then
    readonly GREEN='\033[0;32m'
    readonly RED='\033[0;31m'
    readonly YELLOW='\033[1;33m'
    readonly BLUE='\033[0;34m'
    readonly BOLD='\033[1m'
    readonly NC='\033[0m'
else
    readonly GREEN=''
    readonly RED=''
    readonly YELLOW=''
    readonly BLUE=''
    readonly BOLD=''
    readonly NC=''
fi

info()    { echo -e "${BLUE}[INFO]${NC}  $*"; }
success() { echo -e "${GREEN}[OK]${NC}    $*"; }
warn()    { echo -e "${YELLOW}[WARN]${NC}  $*"; }
error()   { echo -e "${RED}[ERROR]${NC} $*" >&2; }

# Determine default paths
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORKSPACE_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

DEFAULT_TARGET_DIR="${SOOS_MODELS_DIR:-/var/lib/soos/models}"
DEFAULT_MANIFEST="${SOOS_MANIFEST_PATH:-${WORKSPACE_ROOT}/models/manifest.toml}"
DEFAULT_OPTIONAL_MANIFEST="${SOOS_OPTIONAL_MANIFEST_PATH:-${WORKSPACE_ROOT}/models/optional_models.toml}"

TARGET_DIR="${DEFAULT_TARGET_DIR}"
MANIFEST_PATH="${DEFAULT_MANIFEST}"
CHECK_ONLY=false
DRY_RUN=false
PREFLIGHT=false
WITH_OPTIONAL=false
OPTIONAL_MANIFEST_PATH="${DEFAULT_OPTIONAL_MANIFEST}"
OPTIONAL_ONLY=""
REQUIRE_URL_PREFIX=""

# Upper bound for one model file (GitHub #208). The largest attested model
# (sface_2021dec.onnx) is 38,696,353 bytes; 256 MiB leaves ample headroom while
# bounding disk use. SOOS_MODEL_MAX_BYTES may only tighten this cap.
readonly MAX_MODEL_BYTES=268435456
MODEL_MAX_BYTES="${MAX_MODEL_BYTES}"

usage() {
    cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Downloads, verifies (SHA-256), and deploys attested ONNX models to the system.

Options:
  -t, --target-dir <DIR>   Target destination directory (default: ${DEFAULT_TARGET_DIR})
  -m, --manifest <PATH>    Path to models manifest.toml (default: ${DEFAULT_MANIFEST})
  --check-only             Verify integrity of existing deployed models
  --dry-run                Show download plan and checksums without downloading
  --preflight              Validate manifest and required tools only (no writes)
  --with-optional          Also fetch/verify the disabled optional models (they stay disabled)
  --optional-manifest <P>  Optional models file (default: ${DEFAULT_OPTIONAL_MANIFEST})
  --optional-only <ID>     Fetch/verify only that optional model; manifest.toml is untouched
  --require-url-prefix <P> With --optional-only: its source must start with this https:// prefix
  -h, --help               Show this help message and exit

Environment Variables:
  SOOS_MODELS_DIR          Override default target directory
  SOOS_MANIFEST_PATH       Override default manifest.toml path
  SOOS_OPTIONAL_MANIFEST_PATH  Override default optional_models.toml path
  SOOS_MODEL_MAX_BYTES     Tighten the per-model size cap (1..${MAX_MODEL_BYTES} bytes)
EOF
}

# Parse command line options
while [[ $# -gt 0 ]]; do
    case "$1" in
        -t|--target-dir)
            TARGET_DIR="$2"
            shift 2
            ;;
        -m|--manifest)
            MANIFEST_PATH="$2"
            shift 2
            ;;
        --check-only)
            CHECK_ONLY=true
            shift
            ;;
        --dry-run)
            DRY_RUN=true
            shift
            ;;
        --preflight)
            PREFLIGHT=true
            shift
            ;;
        --with-optional)
            WITH_OPTIONAL=true
            shift
            ;;
        --optional-manifest)
            OPTIONAL_MANIFEST_PATH="$2"
            shift 2
            ;;
        --optional-only)
            [[ $# -ge 2 && "$2" =~ ^[A-Za-z0-9_-]{1,64}$ ]] || {
                error "--optional-only takes a model id ([A-Za-z0-9_-], 1 to 64 characters)"
                exit 1
            }
            OPTIONAL_ONLY="$2"
            WITH_OPTIONAL=true
            shift 2
            ;;
        --require-url-prefix)
            [[ $# -ge 2 && "$2" =~ ^https://[A-Za-z0-9.-]+/[A-Za-z0-9._/-]*$ && "$2" != *..* ]] || {
                error "--require-url-prefix takes an https:// URL prefix"
                exit 1
            }
            REQUIRE_URL_PREFIX="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            error "Unknown option: $1"
            usage >&2
            exit 1
            ;;
    esac
done

if [[ ! -f "${MANIFEST_PATH}" ]]; then
    error "Manifest file not found at: ${MANIFEST_PATH}"
    exit 1
fi

if [[ "${WITH_OPTIONAL}" = true && ! -f "${OPTIONAL_MANIFEST_PATH}" ]]; then
    error "Optional models file not found at: ${OPTIONAL_MANIFEST_PATH}"
    exit 1
fi

if [[ -n "${REQUIRE_URL_PREFIX}" && -z "${OPTIONAL_ONLY}" ]]; then
    error "--require-url-prefix needs --optional-only"
    exit 1
fi

if [[ -n "${SOOS_MODEL_MAX_BYTES+set}" ]]; then
    # Digits only, at most 10 of them (no arithmetic overflow), 1..MAX_MODEL_BYTES.
    if [[ ! "${SOOS_MODEL_MAX_BYTES}" =~ ^[0-9]{1,10}$ ]] \
            || (( 10#${SOOS_MODEL_MAX_BYTES} < 1 || 10#${SOOS_MODEL_MAX_BYTES} > MAX_MODEL_BYTES )); then
        error "SOOS_MODEL_MAX_BYTES must be an integer between 1 and ${MAX_MODEL_BYTES}: '${SOOS_MODEL_MAX_BYTES}'"
        exit 1
    fi
    MODEL_MAX_BYTES=$((10#${SOOS_MODEL_MAX_BYTES}))
fi

info "Using manifest: ${MANIFEST_PATH}"
info "Target directory: ${TARGET_DIR}"

# -----------------------------------------------------------------------------
# Tool preflight and SHA-256 helper (no Python dependency, GitHub #167)
# -----------------------------------------------------------------------------
SHA256_TOOL=""
if command -v sha256sum >/dev/null 2>&1; then
    SHA256_TOOL="sha256sum"
elif command -v shasum >/dev/null 2>&1; then
    SHA256_TOOL="shasum"
fi

compute_sha256() {
    local file_path="$1" digest _rest
    if [[ "${SHA256_TOOL}" == "sha256sum" ]]; then
        read -r digest _rest < <(sha256sum -- "${file_path}")
    else
        read -r digest _rest < <(shasum -a 256 -- "${file_path}")
    fi
    printf '%s\n' "${digest}"
}

# -----------------------------------------------------------------------------
# Manifest parser for the fixed models/manifest.toml schema (pure bash)
# -----------------------------------------------------------------------------
# Supported subset: '[models.<id>]' tables whose 'filename', 'sha256',
# 'source_url' and 'license' keys hold single-line, double-quoted strings
# without escapes, plus an optional 'size_bytes' bare decimal integer.
# Every other table, key and multi-line array is skipped.
# Anything ambiguous for the five keys above fails closed.
M_IDS=()
M_FILES=()
M_SHAS=()
M_URLS=()
M_LICENSES=()
M_SIZES=()
M_OPTIONAL=()

# parse_manifest <file> <optional:true|false>: appends the file's model tables to the M_*
# arrays (ids must stay unique across files) and validates every entry parsed so far.
parse_manifest() {
    local manifest="$1"
    local optional="${2:-false}"
    local first_new=${#M_IDS[@]}
    local re_model_table='^\[models\.([A-Za-z0-9_-]+)\][[:space:]]*(#.*)?$'
    local re_other_table='^\[\[?[A-Za-z_"]'
    local re_key='^(filename|sha256|source_url|license|size_bytes)[[:space:]]*='
    local re_string='^[a-z0-9_]+[[:space:]]*=[[:space:]]*"([^"\\]*)"[[:space:]]*(#.*)?$'
    local re_integer='^size_bytes[[:space:]]*=[[:space:]]*([0-9]{1,10})[[:space:]]*(#.*)?$'
    local line trimmed key value lineno=0 cur=-1 in_model=false i
    declare -A seen_keys=()

    while IFS= read -r line || [[ -n "${line}" ]]; do
        lineno=$((lineno + 1))
        line="${line%$'\r'}"
        trimmed="${line#"${line%%[![:space:]]*}"}"
        [[ -z "${trimmed}" || "${trimmed}" == \#* ]] && continue

        if [[ "${trimmed}" =~ ${re_model_table} ]]; then
            local id="${BASH_REMATCH[1]}"
            for ((i = 0; i < ${#M_IDS[@]}; i++)); do
                if [[ "${M_IDS[i]}" == "${id}" ]]; then
                    error "Manifest line ${lineno}: duplicate model table [models.${id}]"
                    return 1
                fi
            done
            M_IDS+=("${id}")
            M_FILES+=("")
            M_SHAS+=("")
            M_URLS+=("")
            M_LICENSES+=("")
            M_SIZES+=("")
            M_OPTIONAL+=("${optional}")
            cur=$((${#M_IDS[@]} - 1))
            in_model=true
            seen_keys=()
            continue
        fi
        if [[ "${trimmed}" =~ ${re_other_table} ]]; then
            in_model=false
            continue
        fi
        [[ "${in_model}" == true ]] || continue
        [[ "${trimmed}" =~ ${re_key} ]] || continue

        key="${BASH_REMATCH[1]}"
        if [[ "${key}" == "size_bytes" ]]; then
            if [[ ! "${trimmed}" =~ ${re_integer} ]]; then
                error "Manifest line ${lineno}: 'size_bytes' must be a bare decimal integer"
                return 1
            fi
        elif [[ ! "${trimmed}" =~ ${re_string} ]]; then
            error "Manifest line ${lineno}: '${key}' must be a single-line double-quoted string"
            return 1
        fi
        value="${BASH_REMATCH[1]}"
        if [[ -n "${seen_keys[${key}]:-}" ]]; then
            error "Manifest line ${lineno}: duplicate key '${key}' in [models.${M_IDS[cur]}]"
            return 1
        fi
        seen_keys[${key}]=1
        case "${key}" in
            filename)   M_FILES[cur]="${value}" ;;
            sha256)     M_SHAS[cur]="${value}" ;;
            source_url) M_URLS[cur]="${value}" ;;
            license)    M_LICENSES[cur]="${value}" ;;
            size_bytes) M_SIZES[cur]="$((10#${value}))" ;;
        esac
    done < "${manifest}"

    if [[ ${#M_IDS[@]} -eq ${first_new} ]]; then
        error "Manifest declares no [models.<id>] table: ${manifest}"
        return 1
    fi

    for ((i = 0; i < ${#M_IDS[@]}; i++)); do
        local mid="${M_IDS[i]}"
        # A bare file name only: no path separator, no leading dot (no traversal).
        if [[ ! "${M_FILES[i]}" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
            error "Model '${mid}': invalid or missing filename '${M_FILES[i]}' (bare file name required)"
            return 1
        fi
        if [[ ! "${M_SHAS[i]}" =~ ^[0-9A-Fa-f]{64}$ ]]; then
            error "Model '${mid}': invalid or missing sha256 (64 hexadecimal characters required)"
            return 1
        fi
        if [[ -z "${M_URLS[i]}" ]]; then
            error "Model '${mid}': missing source_url"
            return 1
        fi
        if [[ -n "${M_SIZES[i]}" ]] && (( M_SIZES[i] < 1 || M_SIZES[i] > MODEL_MAX_BYTES )); then
            error "Model '${mid}': size_bytes ${M_SIZES[i]} is outside 1..${MODEL_MAX_BYTES} (size cap)"
            return 1
        fi
    done
    return 0
}

# -----------------------------------------------------------------------------
# 1. Validate the manifest and resolve every download URL (read-only)
# -----------------------------------------------------------------------------
if ! parse_manifest "${MANIFEST_PATH}" false; then
    error "Manifest validation failed: ${MANIFEST_PATH}"
    exit 1
fi
if [[ "${WITH_OPTIONAL}" = true ]]; then
    if ! parse_manifest "${OPTIONAL_MANIFEST_PATH}" true; then
        error "Optional models validation failed: ${OPTIONAL_MANIFEST_PATH}"
        exit 1
    fi
    info "Optional models: ${OPTIONAL_MANIFEST_PATH} (fetched and verified, NOT enabled)"
fi
# --optional-only <ID> (GitHub #881): keep exactly that optional entry, after the whole
# validation above; an id that only the main manifest declares is refused.
if [[ -n "${OPTIONAL_ONLY}" ]]; then
    keep=-1
    for ((idx = 0; idx < ${#M_IDS[@]}; idx++)); do
        if [[ "${M_IDS[idx]}" == "${OPTIONAL_ONLY}" && "${M_OPTIONAL[idx]}" == true ]]; then
            keep=${idx}
        fi
    done
    if (( keep < 0 )); then
        error "Optional model '${OPTIONAL_ONLY}' is not declared by ${OPTIONAL_MANIFEST_PATH}"
        exit 1
    fi
    M_IDS=("${M_IDS[keep]}")
    M_FILES=("${M_FILES[keep]}")
    M_SHAS=("${M_SHAS[keep]}")
    M_URLS=("${M_URLS[keep]}")
    M_LICENSES=("${M_LICENSES[keep]}")
    M_SIZES=("${M_SIZES[keep]}")
    M_OPTIONAL=(true)
    if [[ -n "${REQUIRE_URL_PREFIX}" ]] \
            && [[ "${M_URLS[0]}" != "${REQUIRE_URL_PREFIX}"* || "${M_URLS[0]}" == *..* ]]; then
        error "Optional model '${OPTIONAL_ONLY}': source_url is not under the required prefix ${REQUIRE_URL_PREFIX}: ${M_URLS[0]}"
        exit 1
    fi
    info "Optional model only: ${OPTIONAL_ONLY} (manifest.toml is neither copied nor changed)"
fi
TOTAL_MODELS=${#M_IDS[@]}

M_DOWNLOAD_URLS=()
NEEDS_CURL=false
for ((idx = 0; idx < TOTAL_MODELS; idx++)); do
    # The manifest is the single source of download URLs (GitHub #208): no
    # fallback table, no URL rewriting.
    url="${M_URLS[idx]}"
    case "${url}" in
        file://*) ;;
        https://*) NEEDS_CURL=true ;;
        *)
            error "Model '${M_IDS[idx]}': unsupported source URL scheme (https:// or file:// required): ${url}"
            exit 1
            ;;
    esac
    M_DOWNLOAD_URLS+=("${url}")
done

# -----------------------------------------------------------------------------
# 2. Tool preflight (before any filesystem mutation)
# -----------------------------------------------------------------------------
if [[ "${DRY_RUN}" = false ]]; then
    MISSING_TOOLS=()
    [[ -n "${SHA256_TOOL}" ]] || MISSING_TOOLS+=("sha256sum (coreutils)")
    if [[ "${CHECK_ONLY}" = false && "${NEEDS_CURL}" = true ]] && ! command -v curl >/dev/null 2>&1; then
        MISSING_TOOLS+=("curl")
    fi
    if [[ ${#MISSING_TOOLS[@]} -gt 0 ]]; then
        error "Missing required tools: ${MISSING_TOOLS[*]}"
        error "Install them first (see scripts/check_build_deps.sh --print-packages models)."
        exit 1
    fi
fi

if [[ "${PREFLIGHT}" = true ]]; then
    success "Preflight passed: ${TOTAL_MODELS} models attested, required tools present."
    exit 0
fi

# -----------------------------------------------------------------------------
# 3. Deploy / verify
# -----------------------------------------------------------------------------
if [[ "${DRY_RUN}" = false && "${CHECK_ONLY}" = false ]]; then
    mkdir -p "${TARGET_DIR}"
    chmod 755 "${TARGET_DIR}"
    if [[ "$(id -u)" -eq 0 ]]; then
        chown root:root "${TARGET_DIR}"
    fi
fi

VERIFIED_MODELS=0

# A temporary model file never survives an interrupted or failed run.
tmp_dest=""
cleanup_tmp() { if [[ -n "${tmp_dest}" ]]; then rm -f -- "${tmp_dest}"; fi; }
trap cleanup_tmp EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

for ((idx = 0; idx < TOTAL_MODELS; idx++)); do
    model_id="${M_IDS[idx]}"
    filename="${M_FILES[idx]}"
    expected_sha="${M_SHAS[idx]}"
    license_name="${M_LICENSES[idx]}"
    download_url="${M_DOWNLOAD_URLS[idx]}"
    expected_size="${M_SIZES[idx]}"
    dest_path="${TARGET_DIR}/${filename}"
    if [[ "${M_OPTIONAL[idx]}" = true ]]; then
        model_label="optional model '${model_id}' (disabled)"
    else
        model_label="model '${model_id}'"
    fi
    if [[ -n "${expected_size}" ]]; then
        size_label="${expected_size} bytes"
        curl_max_bytes="${expected_size}"
    else
        size_label="unspecified (cap ${MODEL_MAX_BYTES} bytes)"
        curl_max_bytes="${MODEL_MAX_BYTES}"
    fi

    if [[ "${DRY_RUN}" = true ]]; then
        info "[DRY-RUN] ${model_label^}:"
        info "          File:        ${filename}"
        info "          SHA-256:     ${expected_sha}"
        info "          License:     ${license_name}"
        info "          Size:        ${size_label}"
        info "          Source:      ${download_url}"
        continue
    fi

    if [[ "${CHECK_ONLY}" = true ]]; then
        if [[ ! -f "${dest_path}" ]]; then
            error "Model file not found: ${dest_path}"
            exit 1
        fi
        actual_sha=$(compute_sha256 "${dest_path}")
        if [[ "${actual_sha,,}" != "${expected_sha,,}" ]]; then
            error "SHA-256 checksum mismatch for '${model_id}' at ${dest_path}!"
            error "  Expected: ${expected_sha}"
            error "  Actual:   ${actual_sha}"
            exit 1
        fi
        success "Attestation verified: ${filename} (${expected_sha:0:16}...)"
        VERIFIED_MODELS=$((VERIFIED_MODELS + 1))
        continue
    fi

    # Check if target already exists and satisfies checksum
    if [[ -f "${dest_path}" ]]; then
        existing_sha=$(compute_sha256 "${dest_path}")
        if [[ "${existing_sha,,}" == "${expected_sha,,}" ]]; then
            success "Already deployed and verified: ${filename}"
            VERIFIED_MODELS=$((VERIFIED_MODELS + 1))
            continue
        else
            warn "Existing file ${filename} has mismatched checksum. Re-downloading..."
        fi
    fi

    info "Acquiring ${model_label} (${filename}, expected size ${size_label})..."
    # Unpredictable temporary name, created 0600 in the target directory so the
    # final rename stays atomic (GitHub #208).
    tmp_dest="$(umask 077 && mktemp "${TARGET_DIR}/.${filename}.XXXXXXXX")"

    if [[ "${download_url}" =~ ^file:// ]]; then
        local_src_path="${download_url#file://}"
        if [[ ! -f "${local_src_path}" ]]; then
            error "Local source file not found: ${local_src_path}"
            rm -f "${tmp_dest}"
            exit 1
        fi
        cp "${local_src_path}" "${tmp_dest}" || {
            error "Failed to copy model from ${local_src_path}"
            rm -f "${tmp_dest}"
            exit 1
        }
    else
        info "Downloading from: ${download_url}"
        curl -fSL --proto '=https' --proto-redir '=https' --tlsv1.2 \
            --retry 3 --connect-timeout 15 --max-time 900 \
            --max-filesize "${curl_max_bytes}" \
            -o "${tmp_dest}" "${download_url}" || {
            error "Failed to download model from ${download_url}"
            rm -f "${tmp_dest}"
            exit 1
        }
    fi

    # Size bound BEFORE hashing: never hash (or keep) an unbounded file.
    actual_size=$(wc -c < "${tmp_dest}")
    actual_size="${actual_size//[[:space:]]/}"
    if [[ ! "${actual_size}" =~ ^[0-9]+$ ]] || (( actual_size > MODEL_MAX_BYTES )); then
        rm -f "${tmp_dest}"
        error "Model '${model_id}' (${filename}) exceeds the size cap of ${MODEL_MAX_BYTES} bytes (${actual_size} bytes); discarded."
        exit 1
    fi
    if [[ -n "${expected_size}" ]] && (( actual_size != expected_size )); then
        rm -f "${tmp_dest}"
        error "Size mismatch for '${model_id}' (${filename}): expected ${expected_size} bytes, got ${actual_size} bytes; discarded."
        exit 1
    fi

    actual_sha=$(compute_sha256 "${tmp_dest}")
    if [[ "${actual_sha,,}" != "${expected_sha,,}" ]]; then
        rm -f "${tmp_dest}"
        error "═════════════════════════════════════════════════════════════"
        error "SECURITY VIOLATION: SHA-256 CHECKSUM MISMATCH!"
        error "Model:    ${model_id} (${filename})"
        error "Expected: ${expected_sha}"
        error "Actual:   ${actual_sha}"
        error "The downloaded file was discarded fail-closed."
        error "═════════════════════════════════════════════════════════════"
        exit 1
    fi

    chmod 0644 "${tmp_dest}"
    if [[ "$(id -u)" -eq 0 ]]; then
        chown root:root "${tmp_dest}"
    fi
    mv -f "${tmp_dest}" "${dest_path}"
    tmp_dest=""

    success "Verified and deployed: ${filename} (SHA-256 match)"
    VERIFIED_MODELS=$((VERIFIED_MODELS + 1))
done

if [[ "${DRY_RUN}" = true ]]; then
    success "Dry run complete. ${TOTAL_MODELS} models cataloged."
    exit 0
fi

if [[ -n "${OPTIONAL_ONLY}" ]]; then
    success "Optional model ${OPTIONAL_ONLY} verified in ${TARGET_DIR} (${VERIFIED_MODELS}/${TOTAL_MODELS}); manifest.toml unchanged"
    exit 0
fi

# Copy manifest.toml to destination directory
if [[ "${CHECK_ONLY}" = false ]]; then
    target_manifest="${TARGET_DIR}/manifest.toml"
    cp "${MANIFEST_PATH}" "${target_manifest}"
    chmod 0644 "${target_manifest}"
    if [[ "$(id -u)" -eq 0 ]]; then
        chown root:root "${target_manifest}"
    fi
    success "Attestation manifest deployed to: ${target_manifest}"
    if [[ "${WITH_OPTIONAL}" = true ]]; then
        warn "Optional models were verified but stay DISABLED: ${target_manifest} does not declare them."
        warn "Enabling one is an operator decision after PAD calibration (see ${OPTIONAL_MANIFEST_PATH})."
    fi
fi

# Report .onnx files left in the target directory that no attested entry names (for example
# the retired arcface_w600k_mbf.onnx after the SFace switch, GitHub #278). Nothing is deleted:
# removing a file from a root-owned directory stays an operator decision.
shopt -s nullglob
for present in "${TARGET_DIR}"/*.onnx; do
    present_name="${present##*/}"
    attested=false
    for i in "${!M_FILES[@]}"; do
        if [[ "${M_FILES[i]}" == "${present_name}" ]]; then
            attested=true
            break
        fi
    done
    if [[ "${attested}" = false ]]; then
        warn "${present_name} is not attested by ${MANIFEST_PATH}; it was left in place. If it is a retired model (for example the former ArcFace) remove it manually; if you enabled it in the deployed manifest (an optional model), keep it."
    fi
done
shopt -u nullglob

echo ""
success "==================================================================="
success "  All ${VERIFIED_MODELS}/${TOTAL_MODELS} models verified and deployed to ${TARGET_DIR}"
success "==================================================================="
exit 0
