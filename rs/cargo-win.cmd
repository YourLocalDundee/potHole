@echo off
rem Runs cargo on Windows with what wreq's BoringSSL build needs: the Visual Studio C tools (for the C headers),
rem NASM and LLVM's libclang. Example: rs\cargo-win.cmd build -p net
set "PATH=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer;%PATH%"
for /f "usebackq delims=" %%i in (`vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSDIR=%%i"
call "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" >nul
set "PATH=%USERPROFILE%\.cargo\bin;%LOCALAPPDATA%\bin\NASM;%ProgramFiles%\LLVM\bin;%PATH%"
set "LIBCLANG_PATH=%ProgramFiles%\LLVM\bin"
cd /d "%~dp0"
cargo %*
