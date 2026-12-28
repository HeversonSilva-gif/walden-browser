@echo off
if exist "%~dp0dist\Walden\Walden.exe" (
    start "" "%~dp0dist\Walden\Walden.exe"
) else (
    echo A pasta dist\Walden ainda nao foi criada. Veja README.md para compilar o Walden.
    pause
    exit /b 1
)
