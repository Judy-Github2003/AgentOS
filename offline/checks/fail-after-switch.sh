#!/bin/sh
# Container-only fixture that fails only when promoted to the current release.
test "$0" != /opt/agentos/current/agentos-core || exit 1
printf '%s\n' '{"ok":true,"result":{"product":"AgentOS Core","version":"0.1.3","schema_version":1,"journal":"ok","uid":1000}}'
