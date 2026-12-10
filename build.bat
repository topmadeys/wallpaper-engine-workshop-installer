@echo off
setlocal

cd /d "%~dp0"

echo ============================================
echo  Wallpaper Workshop -- Release Build
echo ============================================
echo.

cargo build --release --workspace
if %ERRORLEVEL% neq 0 (
    echo.
    echo [FAILED] cargo build exited with code %ERRORLEVEL%.
    pause
    exit /b %ERRORLEVEL%
)

set "TARGET_DIR=target"
if defined CARGO_TARGET_DIR set "TARGET_DIR=%CARGO_TARGET_DIR%"

copy /y "%TARGET_DIR%\release\wallpaper-workshop-gui.exe" "wallpaper-workshop-gui.exe" >nul
copy /y "%TARGET_DIR%\release\wallpaper-workshop-installer.exe" "wallpaper-workshop-installer.exe" >nul
del /q "wallpaper-workshop-browser.exe" >nul 2>nul

echo.
echo ============================================
echo  Build complete.
echo.
echo   GUI : wallpaper-workshop-gui.exe (single exe, browser included)
echo   CLI : wallpaper-workshop-installer.exe
echo ============================================
echo.

set /p LAUNCH="Launch GUI now? [y/N] "
if /i "%LAUNCH%"=="y" (
    start "" "wallpaper-workshop-gui.exe"
)

endlocal
