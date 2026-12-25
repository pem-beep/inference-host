@echo off
setlocal
cd /d "%~dp0"
set "APP=%~1"
if not defined APP if exist ".local-build-path" set /p APP=<".local-build-path"
if not defined APP set "APP=%~dp0src-tauri\target\release\inference-host.exe"
if not defined INFERENCE_HOST_SETTINGS if not defined LLM_CONTROL_SETTINGS set "INFERENCE_HOST_SETTINGS=%~dp0settings.local.toml"
if not exist "%APP%" (
  echo Built app not found. Run build.bat first.
  exit /b 1
)
start "" "%APP%"
