#!/bin/sh
# Installs for this user only: ./install.sh, or ./install.sh remove
set -eu
cd "$(dirname "$0")"
data=${XDG_DATA_HOME:-$HOME/.local/share}
if [ "${1:-}" = remove ]; then
	rm -rf "$HOME/.local/share/toren-assistant" "$HOME/.local/bin/toren-assistant" "$data/applications/toren-assistant.desktop"
	echo "Removed. Your chats are still in ~/.local/state/toren-assistant"
	exit
fi
cargo build --release --locked
mkdir -p "$HOME/.local/bin" "$data/applications"
rm -rf "$HOME/.local/share/toren-assistant" # an older version kept its panel there
install -m755 "${CARGO_TARGET_DIR:-target}/release/toren-assistant" "$HOME/.local/bin/toren-assistant"
# the launcher of the desktop may not have ~/.local/bin in its PATH
sed "s|^Exec=.*|Exec=$HOME/.local/bin/toren-assistant|" toren-assistant.desktop >"$data/applications/toren-assistant.desktop"
echo "Installed. Open “Toren Assistant” from the launcher."
