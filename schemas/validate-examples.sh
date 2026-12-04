#!/usr/bin/env sh
# Validate every schemas/examples/<schema>/{valid,invalid}-*.json against its
# versioned JSON Schema. valid-* must pass and invalid-* must fail.
set -u
cd "$(dirname "$0")"
status=0
for dir in examples/*/; do
  name=$(basename "$dir")
  refs=""
  [ "$name" = assistant-report ] && refs="-r worker-summary.v1.schema.json"
  for f in "$dir"*.json; do
    npx --yes -p ajv-cli@5 -p ajv-formats@2 ajv validate --spec=draft7 -c ajv-formats \
      -s "$name.v1.schema.json" $refs -d "$f" >/dev/null 2>&1
    rc=$?
    case "$(basename "$f")" in
      valid-*) [ $rc -eq 0 ] || { echo "FAIL (expected valid): $f"; status=1; } ;;
      invalid-*) [ $rc -ne 0 ] || { echo "FAIL (expected invalid): $f"; status=1; } ;;
    esac
  done
done
[ $status -eq 0 ] && echo "all schema examples behave as expected"
exit $status
