#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
source_dir=$(dirname -- "$(readlink -f -- "$0")")
evidence_dir=$(readlink -f -- "$1")
test -d "$evidence_dir"
build_dir=$(mktemp -d)
cleanup() {
    rm -f -- "$build_dir/libagentos-target.so" "$build_dir/libagentos-wrapper.so" "$build_dir/agentos-preload-fixture"
    rmdir -- "$build_dir"
}
trap cleanup EXIT
cd "$build_dir"
cc -Wall -Wextra -Werror -shared -fPIC "$source_dir/preload-target.c" -o libagentos-target.so
cc -Wall -Wextra -Werror -shared -fPIC "$source_dir/preload-library.c" -o libagentos-wrapper.so -ldl -pthread
cc -Wall -Wextra -Werror "$source_dir/preload-fixture.c" -o agentos-preload-fixture -L. -lagentos-target \
    -Wl,-rpath,'$ORIGIN' -ldl -pthread
{
    uname -srmo
    getconf GNU_LIBC_VERSION
    sha256sum libagentos-target.so libagentos-wrapper.so agentos-preload-fixture
    env -u LD_PRELOAD ./agentos-preload-fixture baseline
    env LD_PRELOAD="$build_dir/libagentos-wrapper.so" ./agentos-preload-fixture wrapped
    env -u LD_PRELOAD ./agentos-preload-fixture baseline
} 2>&1 | tee "$evidence_dir/ld-preload-regression.log"
