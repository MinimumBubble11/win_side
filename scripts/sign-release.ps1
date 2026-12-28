param(
    [Parameter(Mandatory = $true)]
    [string]$Exe,
    [string]$SignDir = 'D:\MyWorking\HeiHaDe_Neo\sign',
    [string]$OpenSsl = 'D:\OpenSSL-Win64\bin\openssl.exe'
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $Exe)) {
    throw "Exe not found: $Exe"
}
if (-not (Test-Path -LiteralPath $SignDir)) {
    throw "Sign directory not found: $SignDir"
}

$keyPath = Join-Path $SignDir 'private.pem'
$certPath = Join-Path $SignDir 'certificate.pem'
if (-not (Test-Path -LiteralPath $keyPath)) { throw "Missing private key: $keyPath" }
if (-not (Test-Path -LiteralPath $certPath)) { throw "Missing certificate: $certPath" }

if (-not (Test-Path -LiteralPath $OpenSsl)) {
    $cmd = Get-Command openssl -ErrorAction SilentlyContinue
    if (-not $cmd) { throw "OpenSSL not found. Pass -OpenSsl <path>." }
    $OpenSsl = $cmd.Source
}

$subject = '/C=ZH/ST=HuNan/L=Huai hua/O=huashu/OU=huahsu/CN=huashu/emailAddress=2476768184@qq.com'
$tempDir = Join-Path $env:TEMP ('winside-sign-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempDir | Out-Null
$password = [Guid]::NewGuid().ToString('N')
$derivedCert = Join-Path $tempDir 'codesign.pem'
$pfxPath = Join-Path $tempDir 'codesign.pfx'

try {
    # The original certificate has no Code Signing EKU, so Windows refuses it for
    # Authenticode. Derive a code-signing certificate with the same identity/key
    # in a temporary folder; nothing is copied into the repository.
    & $OpenSsl req -new -x509 -key $keyPath -subj $subject -days 3650 -sha256 `
        -addext 'basicConstraints=critical,CA:FALSE' `
        -addext 'keyUsage=critical,digitalSignature' `
        -addext 'extendedKeyUsage=codeSigning' `
        -out $derivedCert 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Failed to derive code-signing certificate' }

    & $OpenSsl pkcs12 -export -inkey $keyPath -in $derivedCert -out $pfxPath `
        -passout "pass:$password" 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Failed to export temporary PFX' }

    $flags = [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::EphemeralKeySet -bor
             [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::Exportable
    $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($pfxPath, $password, $flags)

    $sig = Set-AuthenticodeSignature -FilePath $Exe -Certificate $cert -HashAlgorithm SHA256
    Write-Host "Signed: $Exe"
    Write-Host "Publisher: $($cert.Subject)"
    Write-Host "Signature status: $($sig.Status) - $($sig.StatusMessage)"
    if ($sig.Status -ne 'Valid' -and $sig.Status -ne 'UnknownError') {
        throw "Unexpected signature status: $($sig.Status)"
    }
    Write-Host 'Note: self-signed certificates do not remove SmartScreen warnings.'
}
finally {
    Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
