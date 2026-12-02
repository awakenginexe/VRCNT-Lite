# VRCNT-Lite

A send-only Windows companion to [VRCNT](https://github.com/awakenginexe/VRCNT). Lite streams your microphone to Microsoft's Edge speech service for recognition, translates each finished phrase, and sends it to the VRChat chatbox over local OSC.

Download the Windows x64 setup file from [GitHub Releases](https://github.com/awakenginexe/VRCNT-Lite/releases/latest). Starting with 1.0.0, Lite checks for updates when you open it. It downloads a newer signed version, installs it for the current Windows user and reopens automatically. If GitHub is unavailable, you can keep using the installed version.

## Use

1. Enable **OSC → Enabled** in VRChat’s Action Menu. The title bar shows **OSC is connected** once VRChat is receiving on port 9000.
2. Choose **My language** and **Their language** (click either one and type to search), then press the mic button. Lite uses the Windows default microphone unless you pick another with the arrow next to the mic button.
3. **Include original** adds the spoken text underneath the translation when it fits. At VRChat’s 144-character limit, the translation takes priority.

While you talk and while a phrase is translating, VRChat shows the typing bubble above your avatar. The newest phrase appears in Lite straight away and is marked **Translating…** until it is sent; earlier messages from the session stay listed above it.

Lite remembers the language pair and resumes listening on the next launch if you close it while listening. **Pause** releases the microphone. Recognition uses the same unofficial Edge speech stream as Kikitan and VRCNT (126 spoken languages and regional variants), so Microsoft can change or limit it. Internet access is required.

Open **Settings → App language** to choose English, Thai, Simplified Chinese, Traditional Chinese, Japanese, or Korean. Select **Save settings** to remember your choice. The speech and translation languages stay selected independently.

**Translation service** defaults to key-free Google Translate. You can select Google Cloud Translation Basic v2 or Gemini with your own API key. Gemini accepts an editable text-generation model ID. Keys are stored in Windows Credential Manager. Provider limits and availability apply.

## Build on Windows

With Node.js, Rust’s MSVC toolchain, the Visual Studio C++ build tools and Edge WebView2 installed:

```powershell
npm ci
npm run dev
npm test
cargo test --manifest-path src-tauri/Cargo.toml
npm run build
```

The Windows installer is written to `src-tauri/target/release/bundle/nsis/`.

## Publish an update

Bump the version in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock`. Run `npm run build:release` on Windows. On the signing PC it reads `%USERPROFILE%\.tauri\vrcnt-lite-updater.key` and its Windows-protected password. On another machine, supply the same private key and its password through `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

Tag the tested commit `v<version>` and attach the setup EXE, its `.sig` and `latest.json` from the printed directory to a single GitHub release. Publish it as **Latest** once all three are attached. Installed copies can reach this feed when the repository is public.

## Credits

- Flag artwork: [Twemoji](https://github.com/twitter/twemoji) by Twitter, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), unchanged. It ships as the "Twemoji Country Flags" font from [country-flag-emoji-polyfill](https://github.com/talkjs/country-flag-emoji-polyfill) (MIT, © 2022 TalkJS).
- Icons: [Tabler Icons](https://tabler.io/icons) (MIT).
