@echo off
setlocal

rem Explorer may close the temporary console as soon as this batch ends.
rem Relaunch once in a persistent CMD window so build output/errors stay visible.
if /i not "%NYATERM_PACKAGE_PERSISTENT_WINDOW%"=="1" (
    set "NYATERM_PACKAGE_PERSISTENT_WINDOW=1"
    start "NyaTerm Windows Packaging" "%ComSpec%" /d /k ""%~f0" %*"
    exit /b
)

title NyaTerm Windows Packaging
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
