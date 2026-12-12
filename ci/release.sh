#!/usr/bin/env bash
set -euo pipefail

version=$(sed -nE 's/^version = "([0-9]+\.[0-9]+\.[0-9]+)"$/\1/p' Cargo.toml)
[[ -n $version ]]
echo "version=$version" >>"$GITHUB_ENV"
tag="v$version"
api="$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY/releases"
download="$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/releases/download/$tag"
auth="Authorization: token $TOKEN"

status=$(curl -sS -H "$auth" -o /dev/null -w '%{http_code}' "$api/tags/$tag")
if [[ $status == 200 ]]; then
  for file in Hermes.dmg Hermes.dmg.sha256; do
    curl -fsSL -H "$auth" -o "$file" "$download/$file"
  done
  sha256sum -c Hermes.dmg.sha256
  exit 0
fi
[[ $status == 404 ]]

ssh -T -i /run/credentials/forgejo-runner-spark.service/ci-deploy-key \
  rathi@mac-server mac-release hermes-bot "$GITHUB_SHA" >Hermes.dmg
test -s Hermes.dmg
sha256sum Hermes.dmg >Hermes.dmg.sha256

draft=$(jq -n --arg tag "$tag" --arg sha "$GITHUB_SHA" --arg name "Hermes $version" \
  '{tag_name:$tag, target_commitish:$sha, name:$name, draft:true}')
id=$(curl -fsS -H "$auth" --json "$draft" "$api" | jq -er .id)
for file in Hermes.dmg Hermes.dmg.sha256; do
  curl -fsS -H "$auth" -F "attachment=@$file" "$api/$id/assets?name=$file" >/dev/null
done
curl -fsS -H "$auth" -X PATCH --json '{"draft":false}' "$api/$id" | jq -er .html_url
