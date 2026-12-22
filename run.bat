@echo off
setlocal
cd /d "%~dp0"
set "APP=%~1"
if not defined APP if exist ".local-build-path" set /p APP=<".local-build-path"
if not defined APP set "APP=%~dp0src-tauri\target\release\llm-control-panel.exe"
if not defined LLM_CONTROL_SETTINGS if exist "%~dp0settings.local.toml" set "LLM_CONTROL_SETTINGS=%~dp0settings.local.toml"
if not exist "%APP%" (
  echo Built app not found. Run build.bat first.
  exit /b 1
)
start "" "%APP%"
