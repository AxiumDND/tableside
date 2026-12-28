param(
    [string]$NewInstallDir = $env:TABLESIDE_MIGRATION_INSTALL_DIR,
    [switch]$MachineOnly,
    [string]$ContextFile = ''
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0

$LegacyId = '1842ee24-d590-5fab-a545-f92c8f0db219'
$LegacyUninstallKey = "Software\Microsoft\Windows\CurrentVersion\Uninstall\$LegacyId"
$LegacyInstallKey = "Software\$LegacyId"

function Normalize-MigrationPath([string]$Path) {
    if ([string]::IsNullOrWhiteSpace($Path)) { throw 'Empty installation or data path.' }
    $Path = $Path.Trim('"')
    if ($env:OS -eq 'Windows_NT') {
        if ($Path -notmatch '^(?:[A-Za-z]:[\\/]|\\\\[^\\]+\\[^\\]+)') {
            throw "Path is not absolute: $Path"
        }
    } elseif (-not [IO.Path]::IsPathRooted($Path)) {
        throw "Path is not absolute: $Path"
    }
    $full = [IO.Path]::GetFullPath($Path)
    $root = [IO.Path]::GetPathRoot($full)
    if ($full.Length -gt $root.Length) {
        $full = $full.TrimEnd([char[]]@('\', '/'))
    }
    return $full
}

function Test-SamePath([string]$A, [string]$B) {
    return [string]::Equals($A, $B, [StringComparison]::OrdinalIgnoreCase)
}

function Test-WithinPath([string]$Path, [string]$Parent) {
    if (Test-SamePath $Path $Parent) { return $true }
    $prefix = $Parent
    if (-not $prefix.EndsWith([string][IO.Path]::DirectorySeparatorChar)) {
        $prefix += [IO.Path]::DirectorySeparatorChar
    }
    return $Path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)
}

function Join-MigrationPath([string]$Root, [string]$Relative) {
    $result = $Root
    foreach ($part in $Relative.Split([char[]]@('/'))) {
        $result = [IO.Path]::Combine($result, $part)
    }
    return $result
}

function Get-PathAttributes([string]$Path) {
    try {
        return [IO.File]::GetAttributes($Path)
    } catch [IO.FileNotFoundException] {
        return $null
    } catch [IO.DirectoryNotFoundException] {
        return $null
    }
}

function Test-ReparsePoint($Attributes) {
    return (($Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)
}

function Read-MigrationManifest([string]$Path) {
    $manifest = New-Object 'System.Collections.Generic.Dictionary[string,string]' ([StringComparer]::OrdinalIgnoreCase)
    foreach ($line in [IO.File]::ReadAllLines($Path, [Text.Encoding]::UTF8)) {
        if ($line.Length -eq 0) { continue }
        $parts = $line.Split([char[]]@("`t"), 2)
        if ($parts.Count -ne 2) { throw 'Invalid Electron file manifest.' }
        $relative = $parts[0]
        if ($relative.StartsWith('/') -or $relative.Contains('\') -or $relative.Contains(':') -or
            @($relative.Split([char[]]@('/')) | Where-Object { $_ -eq '..' -or $_ -eq '.' -or $_ -eq '' }).Count -gt 0) {
            throw "Invalid path in Electron file manifest: $relative"
        }
        $manifest.Add($relative, $parts[1])
    }
    return ,$manifest
}

function Get-BytesHash([byte[]]$Bytes) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($sha.ComputeHash($Bytes))).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }
}

function Test-OriginalResource([string]$Path, [string]$Expected) {
    if ($Expected -eq '*') { return $true }
    $bytes = [IO.File]::ReadAllBytes($Path)
    $hashes = $Expected.Split([char[]]@(','))
    if ($hashes -contains (Get-BytesHash $bytes)) { return $true }
    $extension = [IO.Path]::GetExtension($Path).ToLowerInvariant()
    if ($extension -in @('.md', '.json', '.txt')) {
        # Windows builds can package text files with CRLF line endings.
        $stream = New-Object IO.MemoryStream
        try {
            $start = 0
            for ($i = 0; $i -lt $bytes.Length - 1; $i++) {
                if ($bytes[$i] -eq 13 -and $bytes[$i + 1] -eq 10) {
                    $stream.Write($bytes, $start, $i - $start)
                    $start = $i + 1
                }
            }
            $stream.Write($bytes, $start, $bytes.Length - $start)
            return ($hashes -contains (Get-BytesHash $stream.ToArray()))
        } finally {
            $stream.Dispose()
        }
    }
    return $false
}

function Add-JsonStrings($Value, $Strings) {
    if ($null -eq $Value) { return }
    if ($Value -is [string]) {
        $Strings.Add($Value)
    } elseif ($Value -is [System.Management.Automation.PSCustomObject]) {
        foreach ($property in $Value.PSObject.Properties) {
            Add-JsonStrings $property.Value $Strings
        }
    } elseif ($Value -is [System.Collections.IDictionary]) {
        foreach ($item in $Value.Values) { Add-JsonStrings $item $Strings }
    } elseif ($Value -is [System.Collections.IEnumerable]) {
        foreach ($item in $Value) { Add-JsonStrings $item $Strings }
    }
}

function Get-SavedReferences([string[]]$DataDirectories) {
    $references = New-Object 'System.Collections.Generic.List[string]'
    foreach ($directory in $DataDirectories) {
        $settings = [IO.Path]::Combine($directory, 'settings.json')
        if ([IO.File]::Exists($settings)) {
            $json = [IO.File]::ReadAllText($settings) | ConvertFrom-Json
            $strings = New-Object 'System.Collections.Generic.List[string]'
            Add-JsonStrings $json $strings
            foreach ($value in $strings) {
                if ($value -match '^(?:[A-Za-z]:[\\/]|\\\\[^\\]+\\[^\\]+|/)') {
                    $references.Add((Normalize-MigrationPath $value))
                }
            }
        }
    }
    return ,$references
}

function Get-MigrationInventory([string]$Root) {
    $files = New-Object 'System.Collections.Generic.List[string]'
    $directories = New-Object 'System.Collections.Generic.List[string]'
    $links = New-Object 'System.Collections.Generic.List[string]'
    $pending = New-Object 'System.Collections.Generic.Stack[string]'
    $pending.Push($Root)
    while ($pending.Count -gt 0) {
        $directory = $pending.Pop()
        foreach ($entry in [IO.Directory]::GetFileSystemEntries($directory)) {
            $attributes = [IO.File]::GetAttributes($entry)
            if (Test-ReparsePoint $attributes) {
                $links.Add($entry)
            } elseif (($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
                $directories.Add($entry)
                $pending.Push($entry)
            } else {
                $files.Add($entry)
            }
        }
    }
    return @{ Files = $files; Directories = $directories; Links = $links }
}

function Remove-ElectronFiles {
    param(
        [string]$OldDirectory,
        [string]$NewDirectory,
        $Manifest,
        [string[]]$DataDirectories = @(),
        [string[]]$OtherInstallations = @()
    )

    $old = Normalize-MigrationPath $OldDirectory
    $new = Normalize-MigrationPath $NewDirectory
    if (Test-SamePath $old ([IO.Path]::GetPathRoot($old))) {
        throw "Refusing to remove files from a drive root: $old"
    }
    $attributes = Get-PathAttributes $old
    if ($null -eq $attributes) { return }
    if (Test-ReparsePoint $attributes) {
        throw "The previous installation directory is a link: $old"
    }
    if (($attributes -band [IO.FileAttributes]::Directory) -eq 0) {
        throw "The previous installation path is not a directory: $old"
    }

    $protected = New-Object 'System.Collections.Generic.List[string]'
    foreach ($directory in $DataDirectories) {
        $data = Normalize-MigrationPath $directory
        if (Test-WithinPath $old $data) {
            throw "The previous installation overlaps user data: $old"
        }
        if (Test-WithinPath $data $old) { $protected.Add($data) }
    }

    $sameDirectory = Test-SamePath $old $new
    foreach ($directory in @($new) + @($OtherInstallations)) {
        if ([string]::IsNullOrWhiteSpace($directory)) { continue }
        $installed = Normalize-MigrationPath $directory
        if ((Test-WithinPath $installed $old) -and -not (Test-SamePath $installed $old)) {
            $protected.Add($installed)
        }
    }

    $inventory = Get-MigrationInventory $old
    $references = Get-SavedReferences $DataDirectories
    $examples = Join-MigrationPath $old 'resources/examples'

    function Get-BundledCampaign([string]$Path) {
        if ((Test-WithinPath $Path $examples) -and -not (Test-SamePath $Path $examples)) {
            $relative = $Path.Substring($examples.Length + 1)
            $name = $relative.Split([char[]]@([IO.Path]::DirectorySeparatorChar))[0]
            return [IO.Path]::Combine($examples, $name)
        }
        return $null
    }

    foreach ($reference in $references) {
        if (Test-WithinPath $reference $old) {
            if (Test-SamePath $reference $old) {
                throw "Saved settings refer to the previous installation directory: $old"
            }
            $campaign = Get-BundledCampaign $reference
            if ($campaign) { $protected.Add($campaign) } else { $protected.Add($reference) }
        }
    }

    $delete = New-Object 'System.Collections.Generic.List[string]'
    foreach ($file in $inventory.Files) {
        $relative = $file.Substring($old.Length + 1).Replace([IO.Path]::DirectorySeparatorChar, [char]'/')
        $known = $Manifest.ContainsKey($relative)
        $original = $false
        if ($known) {
            $original = Test-OriginalResource $file $Manifest[$relative]
        }
        if ($original) {
            $delete.Add($file)
        } else {
            $campaign = Get-BundledCampaign $file
            if ($campaign) { $protected.Add($campaign) }
        }
    }
    foreach ($link in $inventory.Links) {
        $campaign = Get-BundledCampaign $link
        if ($campaign) { $protected.Add($campaign) }
    }

    # A campaign created inside the old installation must remain intact.
    foreach ($directory in $inventory.Directories) {
        $marker = [IO.Path]::Combine($directory, 'campaign.json')
        if ([IO.File]::Exists($marker)) {
            $campaign = Get-BundledCampaign $directory
            if (-not $campaign) {
                $protected.Add($directory)
            } elseif (-not (Test-SamePath $campaign $directory)) {
                $protected.Add($campaign)
            }
        }
    }

    $uninstaller = [IO.Path]::Combine($old, 'Uninstall Tableside.exe')
    $failed = New-Object 'System.Collections.Generic.List[string]'
    foreach ($file in $delete) {
        if (Test-SamePath $file $uninstaller) { continue }
        if ($sameDirectory -and (Test-SamePath $file ([IO.Path]::Combine($new, 'Tableside.exe')))) { continue }
        $skip = $false
        foreach ($path in $protected) {
            if (Test-WithinPath $file $path) { $skip = $true; break }
        }
        if ($skip) { continue }
        try {
            [IO.File]::Delete($file)
        } catch {
            $failed.Add("$file ($($_.Exception.Message))")
        }
    }
    if ($failed.Count -gt 0) {
        throw ("Could not remove previous Tableside files: " + ($failed -join '; '))
    }

    $skipUninstaller = $false
    foreach ($path in $protected) {
        if (Test-WithinPath $uninstaller $path) { $skipUninstaller = $true }
    }
    if (-not $skipUninstaller -and [IO.File]::Exists($uninstaller)) {
        $attr = [IO.File]::GetAttributes($uninstaller)
        if (-not (Test-ReparsePoint $attr)) { [IO.File]::Delete($uninstaller) }
    }

    $knownDirectories = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    foreach ($relative in $Manifest.Keys) {
        $parts = $relative.Split([char[]]@('/'))
        for ($i = 1; $i -lt $parts.Length; $i++) {
            [void]$knownDirectories.Add((Join-MigrationPath $old (($parts[0..($i - 1)]) -join '/')))
        }
    }
    [void]$knownDirectories.Add($old)

    $ordered = @($inventory.Directories | Sort-Object -Property Length -Descending) + @($old)
    foreach ($directory in $ordered) {
        if (-not $knownDirectories.Contains($directory)) { continue }
        if (Test-WithinPath $directory $new) { continue }
        $skip = $false
        foreach ($path in $protected) {
            if (Test-WithinPath $directory $path) { $skip = $true; break }
        }
        if ($skip) { continue }
        $attr = Get-PathAttributes $directory
        if ($null -ne $attr -and -not (Test-ReparsePoint $attr)) {
            if ([IO.Directory]::GetFileSystemEntries($directory).Length -eq 0) {
                [IO.Directory]::Delete($directory, $false)
            }
        }
    }
}

function Read-RegistryValue($Base, [string]$Key, [string]$Name) {
    $opened = $Base.OpenSubKey($Key, $false)
    if ($null -eq $opened) { return '' }
    try {
        $value = $opened.GetValue($Name, '')
        if ($null -eq $value) { return '' }
        return [string]$value
    } finally {
        $opened.Dispose()
    }
}

function Test-RegistryKey($Base, [string]$Key) {
    $opened = $Base.OpenSubKey($Key, $false)
    if ($null -eq $opened) { return $false }
    $opened.Dispose()
    return $true
}

function Get-LegacyEntries([string[]]$Hives) {
    $entries = New-Object 'System.Collections.Generic.List[object]'
    foreach ($hive in $Hives) {
        foreach ($view in @([Microsoft.Win32.RegistryView]::Registry64, [Microsoft.Win32.RegistryView]::Registry32)) {
            if ($view -eq [Microsoft.Win32.RegistryView]::Registry64 -and -not [Environment]::Is64BitOperatingSystem) { continue }
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]$hive, $view)
            try {
                if ((Test-RegistryKey $base $LegacyUninstallKey) -or (Test-RegistryKey $base $LegacyInstallKey)) {
                    $location = Read-RegistryValue $base $LegacyInstallKey 'InstallLocation'
                    $uninstall = Read-RegistryValue $base $LegacyUninstallKey 'UninstallString'
                    $entries.Add(@{
                        Hive = $hive
                        View = $view
                        Location = $location
                        Uninstall = $uninstall
                    })
                }
            } finally {
                $base.Dispose()
            }
        }
    }
    return ,$entries
}

function Resolve-LegacyDirectory($Entry) {
    $location = [string]$Entry.Location
    $uninstall = [string]$Entry.Uninstall
    $fromUninstaller = ''
    if ($uninstall) {
        $match = [regex]::Match($uninstall, '^\s*"([^"]+)"(?:\s+/[A-Za-z]+)*\s*$')
        if (-not $match.Success) { throw "Unrecognized previous Tableside uninstall entry: $uninstall" }
        $uninstaller = Normalize-MigrationPath $match.Groups[1].Value
        if (-not (Test-SamePath ([IO.Path]::GetFileName($uninstaller)) 'Uninstall Tableside.exe')) {
            throw "Unrecognized previous Tableside uninstaller: $uninstaller"
        }
        $fromUninstaller = Normalize-MigrationPath ([IO.Path]::GetDirectoryName($uninstaller))
    }
    if ($location) {
        $directory = Normalize-MigrationPath $location
        if ($fromUninstaller -and -not (Test-SamePath $directory $fromUninstaller)) {
            throw "Previous Tableside installation records disagree: $directory and $fromUninstaller"
        }
        return $directory
    }
    if ($fromUninstaller) { return $fromUninstaller }
    throw 'Previous Tableside installation has no recorded directory.'
}

function Get-OtherInstallations {
    $result = New-Object 'System.Collections.Generic.List[string]'
    foreach ($hive in @([Microsoft.Win32.RegistryHive]::CurrentUser, [Microsoft.Win32.RegistryHive]::LocalMachine)) {
        foreach ($view in @([Microsoft.Win32.RegistryView]::Registry64, [Microsoft.Win32.RegistryView]::Registry32)) {
            if ($view -eq [Microsoft.Win32.RegistryView]::Registry64 -and -not [Environment]::Is64BitOperatingSystem) { continue }
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
            try {
                foreach ($product in @('Tableside', 'Tableside Player')) {
                    $location = Read-RegistryValue $base "Software\Tableside\$product" ''
                    if ($location) { $result.Add((Normalize-MigrationPath $location)) }
                    $location = Read-RegistryValue $base "Software\Microsoft\Windows\CurrentVersion\Uninstall\$product" 'InstallLocation'
                    if ($location) { $result.Add((Normalize-MigrationPath $location)) }
                }
            } finally {
                $base.Dispose()
            }
        }
    }
    return ,$result
}

function Update-LegacyShortcuts([string]$OldDirectory, [string]$NewDirectory) {
    $oldExe = [IO.Path]::Combine($OldDirectory, 'Tableside.exe')
    $newExe = [IO.Path]::Combine($NewDirectory, 'Tableside.exe')
    if (Test-SamePath $oldExe $newExe) { return }
    $shell = New-Object -ComObject WScript.Shell
    $folders = New-Object 'System.Collections.Generic.List[string]'
    foreach ($name in @('DesktopDirectory', 'CommonDesktopDirectory', 'StartMenu', 'CommonStartMenu', 'Programs', 'CommonPrograms')) {
        $folder = [Environment]::GetFolderPath([Environment+SpecialFolder]$name)
        if ($folder -and [IO.Directory]::Exists($folder) -and -not $folders.Contains($folder)) {
            $folders.Add($folder)
        }
    }
    $pending = New-Object 'System.Collections.Generic.Stack[string]'
    foreach ($folder in $folders) { $pending.Push($folder) }
    $seen = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    while ($pending.Count -gt 0) {
        $folder = $pending.Pop()
        if (-not $seen.Add($folder)) { continue }
        try {
            foreach ($link in [IO.Directory]::GetFiles($folder, '*.lnk')) {
                try {
                    $attributes = [IO.File]::GetAttributes($link)
                    if (Test-ReparsePoint $attributes) { continue }
                    $shortcut = $shell.CreateShortcut($link)
                    if ($shortcut.TargetPath -and (Test-SamePath (Normalize-MigrationPath $shortcut.TargetPath) $oldExe)) {
                        $shortcut.TargetPath = $newExe
                        $shortcut.WorkingDirectory = $NewDirectory
                        $shortcut.Arguments = ''
                        $shortcut.IconLocation = "$newExe,0"
                        $shortcut.Save()
                    }
                } catch {
                    Write-Output "Could not update shortcut ${link}: $($_.Exception.Message)"
                }
            }
            # Desktop folders can contain unrelated directory trees; only inspect their top level.
            $desktop = [Environment]::GetFolderPath([Environment+SpecialFolder]::DesktopDirectory)
            $commonDesktop = [Environment]::GetFolderPath([Environment+SpecialFolder]::CommonDesktopDirectory)
            if (-not (Test-SamePath $folder $desktop) -and -not (Test-SamePath $folder $commonDesktop)) {
                foreach ($child in [IO.Directory]::GetDirectories($folder)) {
                    if (-not (Test-ReparsePoint ([IO.File]::GetAttributes($child)))) { $pending.Push($child) }
                }
            }
        } catch {
            Write-Output "Could not inspect shortcuts in ${folder}: $($_.Exception.Message)"
        }
    }
}

function Test-MigrationAdmin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Invoke-LegacyRemoval($Entry, $Manifest, $Context) {
    $old = Resolve-LegacyDirectory $Entry
    $new = Normalize-MigrationPath $Context.NewDirectory
    $attributes = Get-PathAttributes $old

    if ($null -ne $attributes) {
        if (Test-ReparsePoint $attributes) { throw "The previous installation directory is a link: $old" }
        $uninstaller = [IO.Path]::Combine($old, 'Uninstall Tableside.exe')
        $archive = Join-MigrationPath $old 'resources/app.asar'
        $hasUninstaller = [IO.File]::Exists($uninstaller)
        $hasArchive = [IO.File]::Exists($archive)
        if (-not $hasUninstaller -and -not $hasArchive) {
            if ([IO.Directory]::Exists($old) -and [IO.Directory]::GetFileSystemEntries($old).Length -eq 0) {
                if (-not (Test-WithinPath $old $new)) { [IO.Directory]::Delete($old, $false) }
            } else {
                throw "Cannot identify the previous Electron installation in $old"
            }
        } else {
            foreach ($process in @(Get-CimInstance Win32_Process -Filter "Name='Tableside.exe'")) {
                if ($process.ExecutablePath -and
                    (Test-SamePath (Normalize-MigrationPath $process.ExecutablePath) ([IO.Path]::Combine($old, 'Tableside.exe')))) {
                    throw "Close Tableside and run the installer again to remove the previous version in $old"
                }
            }
            Remove-ElectronFiles -OldDirectory $old -NewDirectory $new -Manifest $Manifest `
                -DataDirectories ([string[]]@($Context.DataDirectories)) `
                -OtherInstallations ([string[]]@($Context.OtherInstallations))
        }
    }

    Update-LegacyShortcuts $old $new

    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]$Entry.Hive, $Entry.View)
    try {
        $base.DeleteSubKeyTree($LegacyUninstallKey, $false)
        $base.DeleteSubKeyTree($LegacyInstallKey, $false)
    } finally {
        $base.Dispose()
    }
    Write-Output "Removed previous Electron Tableside installation from $old"
}

function Invoke-Migration {
    $new = Normalize-MigrationPath $NewInstallDir
    if (-not [IO.File]::Exists([IO.Path]::Combine($new, 'Tableside.exe')) -or
        -not [IO.File]::Exists([IO.Path]::Combine($new, 'uninstall.exe'))) {
        throw "The new Tableside installation is incomplete: $new"
    }

    $manifest = Read-MigrationManifest ([IO.Path]::Combine($PSScriptRoot, 'electron-files.txt'))
    if ($ContextFile) {
        $context = [IO.File]::ReadAllText($ContextFile) | ConvertFrom-Json
    } else {
        $data = New-Object 'System.Collections.Generic.List[string]'
        $roaming = [Environment]::GetFolderPath([Environment+SpecialFolder]::ApplicationData)
        foreach ($name in @('Tableside', 'Tableside Player', 'table-dm')) {
            $data.Add([IO.Path]::Combine($roaming, $name))
        }
        foreach ($name in @('TABLESIDE_USER_DATA', 'TABLESIDE_PLAYER_DATA')) {
            $value = [Environment]::GetEnvironmentVariable($name)
            if (-not [string]::IsNullOrWhiteSpace($value)) { $data.Add((Normalize-MigrationPath $value)) }
        }
        $context = @{
            NewDirectory = $new
            DataDirectories = $data.ToArray()
            OtherInstallations = (Get-OtherInstallations).ToArray()
        }
    }

    $hives = @('CurrentUser', 'LocalMachine')
    if ($MachineOnly) { $hives = @('LocalMachine') }
    $entries = Get-LegacyEntries $hives
    $failed = $false
    $elevate = $false
    $elevatedDirectories = New-Object 'System.Collections.Generic.List[string]'

    foreach ($entry in $entries) {
        try {
            if ($entry.Hive -eq 'LocalMachine' -and -not (Test-MigrationAdmin)) {
                $elevate = $true
                $elevatedDirectories.Add((Resolve-LegacyDirectory $entry))
                continue
            }
            # The 32-bit and 64-bit views can refer to the same registry entry.
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]$entry.Hive, $entry.View)
            try {
                $exists = (Test-RegistryKey $base $LegacyUninstallKey) -or (Test-RegistryKey $base $LegacyInstallKey)
            } finally {
                $base.Dispose()
            }
            if ($exists) { Invoke-LegacyRemoval $entry $manifest $context }
        } catch {
            $failed = $true
            Write-Output "Tableside migration: $($_.Exception.Message)"
        }
    }

    if ($elevate) {
        $contextPath = [IO.Path]::Combine($PSScriptRoot, 'migration-context.json')
        try {
            [IO.File]::WriteAllText($contextPath, ($context | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))
            $powershell = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
            $arguments = '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{0}" -NewInstallDir "{1}" -MachineOnly -ContextFile "{2}"' -f `
                $PSCommandPath, $new, $contextPath
            # A drive-root path would escape the closing quote.
            if ($new.EndsWith('\')) { $arguments = $arguments.Replace(('"' + $new + '"'), ('"' + $new + '.\"')) }
            $process = Start-Process -FilePath $powershell -Verb RunAs -ArgumentList $arguments -Wait -PassThru -WindowStyle Hidden
            if ($process.ExitCode -ne 0) {
                $failed = $true
            } else {
                foreach ($directory in $elevatedDirectories) {
                    Update-LegacyShortcuts $directory $new
                }
            }
        } catch {
            $failed = $true
            Write-Output "Tableside migration could not remove the all-users installation: $($_.Exception.Message)"
        } finally {
            if ([IO.File]::Exists($contextPath)) { [IO.File]::Delete($contextPath) }
        }
    }
    if ($failed) { return 1 }
    return 0
}

if ($MyInvocation.InvocationName -ne '.') {
    try {
        $result = @(Invoke-Migration)
        # Forward informational output and use the final value as the exit code.
        if ($result.Count -gt 1) { $result[0..($result.Count - 2)] | ForEach-Object { Write-Output $_ } }
        exit ([int]$result[-1])
    } catch {
        Write-Output "Tableside migration: $($_.Exception.Message)"
        exit 1
    }
}
