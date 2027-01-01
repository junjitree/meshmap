#!/bin/sh
# Render corescope/data/config.json from the template, inserting the broker
# password from corescope/mqtt-password (a root-only file holding just the
# password). jq does the insertion, so any character in it is JSON-escaped.
set -eu
cd "$(dirname "$0")/../corescope"
[ -s mqtt-password ] || { echo "corescope/mqtt-password missing or empty" >&2; exit 1; }
mkdir -p data
umask 077
jq --rawfile pw mqtt-password \
  '(.mqttSources[] | select(.name == "home")).password = ($pw | rtrimstr("\n"))' \
  config.template.json > data/config.json.tmp
mv data/config.json.tmp data/config.json
cp theme.json data/theme.json
chown 1000:1000 data data/config.json data/theme.json
echo "wrote corescope/data/config.json and theme.json"
