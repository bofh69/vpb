#!/bin/sh
# Writes the list of libraries and their licences that the credits show. Run it
# when Cargo.lock has changed. It needs jq.
set -e
cd "$(dirname "$0")/.."
cargo metadata --format-version 1 --locked |
    LC_ALL=C jq -r '.packages[] | select(.source != null) |
        "\(.name) \(.version)\t\(.license // "see its \(.license_file)" | gsub(" */ *"; " OR "))"' |
    LC_ALL=C sort >src/licenses.tsv.new
mv src/licenses.tsv.new src/licenses.tsv
