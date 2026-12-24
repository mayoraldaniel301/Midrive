<#
  Configura MiDrive para arrancar con Windows y recuperarse si se cae.
  Cada cambio pide confirmación explícita. Ejecutar en PowerShell normal;
  para registrar la tarea puede ser necesario aceptar la elevación de Windows.
#>
[CmdletBinding()]
param(
    [string]$TaskName = 'MiDrive',
    [int]$Port = 18080
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Confirm-Change([string]$Question) {
    $answer = Read-Host "$Question [s/N]"
    return $answer -match '^(s|si|sí|y|yes)$'
}

Write-Host "Configuración segura de MiDrive en $PSScriptRoot" -ForegroundColor Cyan
Write-Host "No se cambiará nada sin tu confirmación."

if (Confirm-Change "¿Crear o actualizar la tarea '$TaskName' al iniciar sesión?") {
    $action = New-ScheduledTaskAction `
        -Execute 'powershell.exe' `
        -Argument "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\start.ps1`""
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
    $settings = New-ScheduledTaskSettingsSet `
        -StartWhenAvailable `
        -RestartCount 3 `
        -RestartInterval (New-TimeSpan -Minutes 1) `
        -ExecutionTimeLimit ([TimeSpan]::Zero)
    Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger `
        -Settings $settings -Description 'MiDrive: servidor local con reinicio automático' `
        -Force | Out-Null
    Write-Host "Tarea '$TaskName' configurada." -ForegroundColor Green
} else {
    Write-Host 'Tarea omitida.'
}

if (Confirm-Change '¿Desactivar la suspensión con corriente para mantener MiDrive disponible?') {
    powercfg /change standby-timeout-ac 0
    Write-Host 'Suspensión con corriente desactivada.' -ForegroundColor Green
} else {
    Write-Host 'Cambio de corriente omitido.'
}

if (Confirm-Change '¿Desactivar la suspensión con batería?') {
    powercfg /change standby-timeout-dc 0
    Write-Host 'Suspensión con batería desactivada.' -ForegroundColor Green
} else {
    Write-Host 'Cambio de batería omitido.'
}

if (Get-Command tailscale -ErrorAction SilentlyContinue) {
    Write-Host "`nEstado actual de Tailscale:" -ForegroundColor Cyan
    tailscale status
    if (Confirm-Change '¿Configurar Tailscale Serve para publicar solo en tu tailnet?') {
        tailscale serve --bg "http://127.0.0.1:$Port"
        tailscale serve status
        Write-Host 'Comprueba que diga "tailnet only" y que no aparezca Funnel.' -ForegroundColor Yellow
    } else {
        Write-Host 'Tailscale Serve omitido.'
    }
} else {
    Write-Host 'Tailscale no está instalado; se omite su configuración.' -ForegroundColor Yellow
}

Write-Host "`nListo. Para revisar la tarea: Get-ScheduledTask -TaskName '$TaskName'." -ForegroundColor Cyan
