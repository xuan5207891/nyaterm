@echo off
setlocal EnableExtensions EnableDelayedExpansion

rem Cargo builds crates in parallel; default to 8 jobs while honoring an explicit override.
if not defined CARGO_BUILD_JOBS set "CARGO_BUILD_JOBS=8"

rem Explorer runs batch files with "cmd /c" in a temporary console that closes as
rem soon as this batch ends. Relaunch once in a persistent CMD window so build
rem output/errors stay visible. Inline /c invocations keep their real exit code.
if /i not "%NYATERM_PACKAGE_PERSISTENT_WINDOW%"=="1" if /i not "%NYATERM_PACKAGE_NO_RELAUNCH%"=="1" (
    set "LAUNCH_CMDLINE=!cmdcmdline!"
    echo !LAUNCH_CMDLINE! | find /i "%~f0" >nul
    if not errorlevel 1 (
        echo !LAUNCH_CMDLINE! | find /i "/c" >nul
        if not errorlevel 1 (
            set "NYATERM_PACKAGE_PERSISTENT_WINDOW=1"
            start "NyaTerm Windows Packaging" "%ComSpec%" /d /k ""%~f0" %*"
            exit /b 0
        )
    )
)

title NyaTerm Windows Packaging
echo Cargo build jobs: %CARGO_BUILD_JOBS%
set "SCRIPT=%~dp0package-windows.ps1"
if not exist "%SCRIPT%" (
    echo ERROR: package-windows.ps1 was not found next to this batch file.
    echo Expected: "%SCRIPT%"
    echo.
    echo This window will remain open. Type EXIT to close it.
    exit /b 1
)

where powershell.exe >nul 2>nul
if errorlevel 1 (
    echo ERROR: Windows PowerShell was not found.
    echo.
    echo This window will remain open. Type EXIT to close it.
    exit /b 1
)

echo Starting the interactive NyaTerm Windows packaging menu...
echo.
rem Bypass execution policy only for this PowerShell process; no policy is changed permanently.
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT%" %*
set "PACKAGE_EXIT_CODE=%ERRORLEVEL%"

if not "%PACKAGE_EXIT_CODE%"=="0" (
    echo.
    echo Packaging failed with exit code %PACKAGE_EXIT_CODE%.
) else (
    echo.
    echo Packaging completed successfully.
)

echo.
echo The console will stay open so you can review the output.
echo Type EXIT and press Enter when you want to close it.
exit /b %PACKAGE_EXIT_CODE%
