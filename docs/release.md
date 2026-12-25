# Glint release

## Build
1. Run `scripts\fetch-vendor.ps1`, then `scripts\fetch-redist.ps1`.
2. Install NSIS 3.
3. Set the version in `[workspace.package]` of `Cargo.toml`.
4. Run `powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1`.

| Switch | Effect |
|---|---|
| `-UseDebug` | Packages `target\debug`. Test only. Do not ship. |
| `-SkipBuild` | Uses the existing release build. |
| `-NoModel` | Builds without the Qwen3-VL model section. |

The script replaces `dist\`. Output:
- `Glint-<version>-win-x64-Setup.exe`
- `Glint-<version>-win-x64.zip` (portable, no Qwen model, no VC++ runtime)
- `Qwen3VL-2B-Instruct-Q4_K_M.gguf` and `mmproj-Qwen3VL-2B-Instruct-F16.gguf`
- `SHA256SUMS`

## Speech files
`scripts\fetch-vendor.ps1` also fetches these. It checks each SHA-256.

| File | Bytes | Installed to |
|---|---|---|
| `whisper-bin-win-cuda-12.4.0-x64.zip` (whisper.cpp b5907) | 735571214 | `vendor\whisper\cuda\` |
| `ggml-large-v3-turbo-q5_0.bin` | 574041195 | `vendor\whisper\` |

These two files are for a build from source only. The installer leaves them out, because the NVIDIA DLLs have
their own licence terms. A source build uses the CUDA server and the large model when `nvcuda.dll` (NVIDIA driver) exists.
Otherwise, or if that server does not start, it uses the CPU server and `ggml-base-q5_1.bin`.

## Size limit
NSIS stops near 2 GB. The speech files fill most of it, so the Qwen3-VL model is not inside the Setup exe.
The build copies the two `.gguf` files into `dist\`. For `/MODEL`, keep them in the same folder as the Setup exe.
GitHub Releases accepts files up to 2 GiB each.

## Signing
Set `GLINT_SIGN_THUMBPRINT` to a code signing certificate thumbprint (REPLACE_ME_CODE_SIGNING_CERT).
If it is not set, the files are unsigned and SmartScreen shows a warning.

## Installer options
| Option | Effect |
|---|---|
| `/S` | Silent install. |
| `/D=<path>` | Install folder. Put it last. Do not use quotes. |
| `/NOAUTOSTART` | Does not add the autostart entry. |
| `/MODEL` | Installs the Qwen3-VL model from the folder of the Setup exe. |

Default folder: `%LOCALAPPDATA%\Programs\Glint`.
The installer refuses a folder that has a `vendor` folder but no `glint.exe` (exit code 2).
The VC++ runtime installer asks for administrator rights only when the runtime is missing.

## Uninstall
`uninstall.exe /S` removes the program and keeps user data.
`uninstall.exe /S /PURGE` also runs `glint.exe --purge-credentials` and deletes
`%APPDATA%\Glint` and `%LOCALAPPDATA%\Glint`.

## Check before publish
1. Make sure that `glint.exe --purge-credentials` deletes the saved keys and exits.
2. Run a silent install and uninstall in a new folder.
3. Test an upgrade while Glint runs.
4. Test on a PC without the VC++ runtime.
5. Publish the Setup exe, the zip, `SHA256SUMS` and `THIRD-PARTY-NOTICES.txt` together. The tag is `v<version>`.
6. Do not upload the two `.gguf` files. The release text links to the pinned files of Qwen on Hugging Face. `SHA256SUMS` has their hashes.
7. Change the version, the size and the download links in `site/index.html`, `site/llms.txt`, `README.md` and `docs/for-agents.md`, run `python scripts/build-agents-page.py`, then deploy the site (docs/landing-page.md).
