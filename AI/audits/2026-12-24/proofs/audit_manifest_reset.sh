#!/usr/bin/env bash
# Audit 2026-12-24, finding F-015, verifier V-med-C-full.
# Mock-level proof, no network, no root, no live system: every path is under the scratch
# directory given as $1. It shows that a second run of scripts/download_models.sh (what
# scripts/install.sh step 7 does on every reinstall) replaces a deployed manifest that an
# operator extended by hand with an optional [models.<id>] table, and removes that table.
set -euo pipefail
WT=${SOOS_WT:?set SOOS_WT to a soos checkout}
T="${1:?scratch directory}"
[[ "${T}" == /tmp/* ]] || { echo "refused: scratch must be under /tmp" >&2; exit 2; }
mkdir -p "${T}/src" "${T}/repo"
printf 'attested main model bytes\n' > "${T}/src/main_a.onnx"
printf 'optional second member bytes\n' > "${T}/src/opt_b.onnx"
sha_a="$(sha256sum "${T}/src/main_a.onnx" | cut -d' ' -f1)"
sha_b="$(sha256sum "${T}/src/opt_b.onnx" | cut -d' ' -f1)"
# The "repository" manifest: one attested model, a file:// source.
cat > "${T}/repo/manifest.toml" <<M
[manifest]
version = "2.0.0"

[models.main_a]
id = "main_a"
filename = "main_a.onnx"
sha256 = "${sha_a}"
license = "Apache-2.0"
source_url = "file://${T}/src/main_a.onnx"
M
run() { bash "${WT}/scripts/download_models.sh" "$@"; }

echo "== 1. first install"
run --target-dir "${T}/deployed" --manifest "${T}/repo/manifest.toml" >/dev/null
cmp -s "${T}/repo/manifest.toml" "${T}/deployed/manifest.toml" && echo "deployed manifest == repository manifest"

echo "== 2. operator enables the optional model by hand (the documented procedure)"
cp "${T}/src/opt_b.onnx" "${T}/deployed/opt_b.onnx"
cat >> "${T}/deployed/manifest.toml" <<M

[models.opt_b]
id = "opt_b"
filename = "opt_b.onnx"
sha256 = "${sha_b}"
license = "Apache-2.0"
source_url = "file://${T}/src/opt_b.onnx"
M
run --check-only --target-dir "${T}/deployed" --manifest "${T}/deployed/manifest.toml" | grep -E "models verified|All [0-9]+/[0-9]+" | tail -1
echo "tables in the deployed manifest: $(grep -c '^\[models\.' "${T}/deployed/manifest.toml")"

echo "== 3. reinstall (install.sh step 7 runs the same command with the repository manifest)"
rc=0
run --target-dir "${T}/deployed" --manifest "${T}/repo/manifest.toml" > "${T}/second_run.log" 2>&1 || rc=$?
echo "exit code of the second run: ${rc}"
echo "tables in the deployed manifest: $(grep -c '^\[models\.' "${T}/deployed/manifest.toml")"
if grep -q '^\[models\.opt_b\]' "${T}/deployed/manifest.toml"; then
    echo "RESULT: the hand-appended table SURVIVED"
else
    echo "RESULT: the hand-appended table is GONE (deployed manifest == repository manifest: $(cmp -s "${T}/repo/manifest.toml" "${T}/deployed/manifest.toml" && echo yes || echo no))"
fi
echo "-- lines of the second run that mention the optional file or a disabled model:"
grep -n -i "opt_b\|disabled\|optional" "${T}/second_run.log" | sed 's/\x1b\[[0-9;]*m//g' || echo "(none)"
