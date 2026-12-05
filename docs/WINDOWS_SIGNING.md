# Signing Still for Windows

Windows shows **Unknown publisher** because the current beta is not signed with a certificate that Windows trusts. Changing the ZIP or the source code cannot remove that warning.

## What is needed

1. Get a trusted Windows code-signing certificate or use a trusted cloud-signing service.
2. Build the optimized `Still.exe`.
3. Sign the EXE with SHA-256 and an RFC 3161 timestamp.
4. Verify that Windows reports a valid signature.
5. Create the release ZIP only after the EXE is signed.

The signing key and its password must never be committed to GitHub.

## Example commands

Run these with Microsoft's SignTool after replacing the placeholders with the certificate and timestamp details supplied by the signing provider:

```powershell
signtool sign /fd SHA256 /tr <timestamp-url> /td SHA256 /a Still.exe
signtool verify /pa /v Still.exe
Get-AuthenticodeSignature .\Still.exe
```

A trusted signature removes **Unknown publisher**. Microsoft SmartScreen reputation can still take time to build for a new application, so early downloads may occasionally receive an extra warning even after signing.

Until Still is signed, publish only through the official GitHub repository, include SHA-256 checksums with every release, and never tell users to disable SmartScreen.
