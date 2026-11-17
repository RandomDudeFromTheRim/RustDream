@echo off
rem Headless .dmb runtime "server" launcher.
rem Mirrors the project's RUN_SERVER.cmd convention: build if needed, then run.
rem   run_server.cmd [dmb_path] [ticks]
rem dmb_path is required; ticks defaults to 200.
setlocal
cd /d "%~dp0.."

set "GAME=%~1"
if "%GAME%"=="" ( echo usage: run_server.cmd ^<dmb_path^> [ticks] & exit /b 2 )
set "TICKS=%~2"
if "%TICKS%"=="" set "TICKS=200"

if not exist "target\release\byond-dmb.exe" (
    echo [run_server] building runtime...
    pushd .
    cargo build --release
    if errorlevel 1 ( popd & exit /b 1 )
    popd
)

if not exist "%GAME%" (
    echo [run_server] dmb not found: %GAME%
    exit /b 1
)

echo [run_server] booting %GAME% (serve %TICKS% ticks)
if not exist "logs" mkdir "logs"
target\release\byond-dmb.exe "%GAME%" --auto --boot --serve %TICKS% --quiet > "logs\server.out.log" 2> "logs\server.err.log"
set RC=%errorlevel%
echo [run_server] exit=%RC%  out=logs\server.out.log  err=logs\server.err.log
findstr /b /c:"BOOT " /c:"SERVE" "logs\server.out.log"
exit /b %RC%