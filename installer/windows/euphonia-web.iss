; Euphonia - small web installer (a few MB): Setup downloads the latest Euphonia.exe from tokigame.com
; while installing, checks its SHA-256 and sets everything up exactly like the full installer.
; Build: scripts/windows/build_on_linux.sh --web   (or: iscc installer\windows\euphonia-web.iss)
; Everything else (look, folder, shortcuts, uninstall, switches) is in euphonia.iss.
; Extra switch: /BETA=1 installs the latest beta (pre-release) instead.

#define WebInstall
#include "euphonia.iss"
