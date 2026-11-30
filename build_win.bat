@echo off
call "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
set "PROTOC=C:\tools\protoc\bin\protoc.exe"
set "PROTOC_INCLUDE=C:\tools\protoc\include"
set "PATH=%USERPROFILE%\.cargo\bin;C:\tools\protoc\bin;%PATH%"
cd /d "%~dp0"
cargo build --release -p easytier --bin easytier-core --bin easytier-cli
