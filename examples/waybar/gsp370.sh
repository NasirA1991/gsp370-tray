#!/bin/sh
# Waybar expects one JSON object, including when the headset is off.
gsp370-tray --status --json | jq -c '{
  text: (if .state == "on" then "GSP \(.battery)%" else "GSP \(.state)" end),
  tooltip: ("GSP 370 · " + .state),
  class: (if .state == "on" and .battery <= 10 then "low" else .state end)
}'
