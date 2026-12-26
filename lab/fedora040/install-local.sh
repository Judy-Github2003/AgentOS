#!/usr/bin/bash
# Deploy a local stdio endpoint. No changes to system packages, SSH, profiles or services.
set -euo pipefail
umask 077
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
src=$(cd -- "$here/../.." && pwd -P)
prefix="$HOME/.local/share/agentos/node-046"
base=''
browser=''
origins=''
network=()
fail() { printf 'AgentOS: %s\n' "$*" >&2; exit 1; }
usage() { echo 'install-local.sh [--prefix NEW_DIRECTORY] [--base EXISTING_RUNTIME] [--browser-runtime RUNTIME] [--origins ORIGINS_JSON] [--offline]'; }
while (($#)); do
    case "$1" in
        --prefix|--dest) [[ $# -ge 2 && -n "$2" ]] || fail 'Missing --prefix directory'; prefix=$2; shift 2 ;;
        --base) [[ $# -ge 2 && -n "$2" ]] || fail 'Missing --base directory'; base=$2; shift 2 ;;
        --browser-runtime) browser=$(realpath -e -- "$2"); shift 2 ;;
        --origins) origins=$(realpath -e -- "$2"); shift 2 ;;
        --offline) network=(--offline); shift ;;
        --help|-h) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done
(( EUID != 0 )) || fail 'Run as the intended ordinary user.'
[[ $(uname -s) == Linux ]] || fail 'Linux required.'
[[ ! -e "$prefix" && ! -L "$prefix" ]] || fail 'Destination already exists. Choose a new directory.'
prefix=$(realpath -m -- "$prefix")
[[ "$prefix" != *:* && "$prefix" != *$'\n'* ]] || fail 'Invalid destination path.'
if [[ -f "$src/SHA256SUMS" ]]; then
    (cd -- "$src" && sha256sum --quiet --check --strict SHA256SUMS)
fi
if [[ -n "$browser" ]]; then
    [[ "$browser" != *:* && "$browser" != *$'\n'* && -f "$browser/SHA256SUMS" ]] || fail 'Invalid managed browser runtime.'
    (cd -- "$browser" && sha256sum --quiet --check --strict SHA256SUMS)
elif [[ -n "$origins" ]]; then
    fail 'Specify --browser-runtime when using --origins.'
fi
if [[ -n "$base" ]]; then
    base=$(realpath -e -- "$base")
    [[ -f "$base/env.sh" ]] || fail 'Expected a trusted --base directory containing env.sh.'
    # This is the only external shell file sourced during installation.
    source "$base/env.sh"
    py=$(command -v python3)
else
    py=/usr/bin/python3
fi
[[ -x "$py" ]] || fail 'Missing Python 3.'
for command in cargo rustc cc Xvfb xauth xdotool openbox dbus-daemon gdbus; do
    command -v "$command" >/dev/null || fail "Missing executable: $command"
done
for exe in /usr/libexec/at-spi-bus-launcher /usr/libexec/at-spi2-registryd \
           /usr/bin/gnome-calculator /usr/bin/gnome-text-editor; do
    [[ -x "$exe" ]] || fail "Missing executable: $exe"
done
export PYTHONDONTWRITEBYTECODE=1 PYTHONNOUSERSITE=1
if [[ -z "$base" ]]; then unset PYTHONHOME PYTHONPATH; fi
"$py" -B - <<'PY'
import gi, pyatspi
from jsonschema import Draft202012Validator
from mcp.server import Server
from mcp.server.stdio import stdio_server
gi.require_version("GLibUnix", "2.0")
from gi.repository import GLibUnix
PY
parent=$(dirname -- "$prefix")
mkdir -p -- "$parent"
stage=$(mktemp -d -- "$parent/.agentos-stage.XXXXXXXX")
cleanup() {
    if [[ "$stage" == "$parent"/.agentos-stage.???????? && -d "$stage" && ! -L "$stage" ]]; then
        rm -rf -- "$stage"
    fi
}
trap cleanup EXIT
dest="$stage/new"
mkdir -m 700 -p "$dest/bin"
# The previous deployment's target and registry directories must not be mutated.
export CARGO_TARGET_DIR="$stage/target"
if [[ -n "$base" && -n "${CARGO_HOME:-}" && "$CARGO_HOME" == "$base/"* ]]; then
    cached="$CARGO_HOME/registry"
    export CARGO_HOME="$stage/cargo"
    mkdir -p -- "$CARGO_HOME"
    if [[ -d "$cached" && ! -L "$cached" ]]; then
        cp -a --reflink=auto -- "$cached" "$CARGO_HOME/registry"
    fi
fi
(
    cd -- "$src/lab/openapi029"
    cargo test --locked --release "${network[@]}" --bin agentos-openapi-mcp --bin agentos-spaces --test stdio
    cargo build --locked --release "${network[@]}" --bin agentos-openapi-mcp --bin agentos-spaces
)
install -m 700 "$CARGO_TARGET_DIR/release/agentos-openapi-mcp" "$CARGO_TARGET_DIR/release/agentos-spaces" "$dest/bin/"
for file in prepare.py run_desktop.py app_profiles.py desktop-mcp.sh check_editor.py README.md; do
    install -m 600 "$here/$file" "$dest/$file"
done
if [[ -n "$base" ]]; then
    "$py" -B "$dest/prepare.py" "$base" --source "$src"
else
    cat > "$dest/env.sh" <<'ENV'
export PATH=/usr/bin:/bin
export LC_ALL=C.UTF-8 PYTHONNOUSERSITE=1 PYTHONDONTWRITEBYTECODE=1
unset PYTHONHOME PYTHONPATH
ENV
    "$py" -B "$dest/prepare.py" "$dest" --source "$src"
    printf '%s\n' "$prefix" > "$dest/runtime/agentos-040-base"
fi
browser_files=()
if [[ -n "$browser" ]]; then
    mkdir -m 700 "$dest/browser"
    install -m 700 "$here/browser-mcp.sh" "$dest/"
    install -m 600 "$here/browser/agentos-browser.cjs" "$here/browser/semantic-match.cjs" "$dest/browser/"
    printf '%s\n' "$browser" > "$dest/runtime/browser-base"
    if [[ -n "$origins" ]]; then
        install -m 600 "$origins" "$dest/browser/origins.json"
    else
        printf '[]\n' > "$dest/browser/origins.json"
    fi
    count=$("$dest/browser-mcp.sh" --check) || fail 'Browser runtime unavailable.'
    if [[ -n "$origins" && "$count" == 0 ]]; then fail 'No valid browser origins configured.'; fi
    printf 'Browser configured for %s origin(s).\n' "$count"
    browser_files=(browser-mcp.sh browser/agentos-browser.cjs browser/semantic-match.cjs runtime/browser-base)
fi
(
    cd "$dest"
    bash -n desktop-mcp.sh
    sha256sum bin/agentos-openapi-mcp bin/agentos-spaces desktop-mcp.sh run_desktop.py app_profiles.py runtime/*/*.py "${browser_files[@]}" > SHA256SUMS
    sha256sum --quiet --check SHA256SUMS
)
mv -T --no-clobber -- "$dest" "$prefix"
[[ ! -e "$dest" ]] || fail 'Install destination changed during preparation.'
printf 'Installed AgentOS in %s\n' "$prefix"
printf 'OpenAPI MCP   %s/bin/agentos-openapi-mcp\nDesktop MCP   %s/desktop-mcp.sh calculator|editor\n' "$prefix" "$prefix"
printf 'Workspace MCP %s/bin/agentos-spaces\n' "$prefix"
echo 'No services started.'
