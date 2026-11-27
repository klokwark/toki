; Toki - small web installer (a few MB): Setup downloads the latest Toki.exe from tokigame.com
; while installing, checks its SHA-256 and sets everything up exactly like the full installer.
; Build: scripts/windows/build_on_linux.sh --web   (or: iscc installer\windows\toki-web.iss)
; Everything else (look, folder, shortcuts, uninstall, switches) is in toki.iss.
; Extra switch: /BETA=1 installs the latest beta (pre-release) instead.

#define WebInstall
#include "toki.iss"
