@echo off
setlocal
if not exist "%~dp0..\ai-bridge-agent-tools.exe" (
  echo Run this file in the browser-bridge folder of your AI Bridge installation.
  pause
  exit /b 1
)
for %%K in ("Google\Chrome" "Microsoft\Edge") do (
  reg add "HKCU\Software\%%~K\NativeMessagingHosts\com.birkankader.ai_bridge_tab" /ve /t REG_SZ /d "%~dp0native-host.json" /f || exit /b 1
)
echo In your browser's extensions page, enable Developer mode and Load unpacked.
echo Choose this folder: "%~dp0"
pause
