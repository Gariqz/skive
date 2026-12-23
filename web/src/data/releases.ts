export interface ReleaseInfo {
  version: string;
  repoUrl: string;
  releaseUrl: string;
  windowsSetupUrl: string;
  windowsZipUrl: string;
  macosDmgUrl: string;
  checksumsUrl: string;
  windowsPsCommand: string;
  macosShCommand: string;
}

export const RELEASE_INFO: ReleaseInfo = {
  version: 'v0.4.0',
  repoUrl: 'https://github.com/Gariqz/skive',
  releaseUrl: 'https://github.com/Gariqz/skive/releases/tag/v0.4.0',
  windowsSetupUrl: 'https://github.com/Gariqz/skive/releases/download/v0.4.0/Skive-Setup-x64.exe',
  windowsZipUrl: 'https://github.com/Gariqz/skive/releases/download/v0.4.0/Skive-Windows-x64.zip',
  macosDmgUrl: 'https://github.com/Gariqz/skive/releases/download/v0.4.0/Skive-macOS-Universal.dmg',
  checksumsUrl: 'https://github.com/Gariqz/skive/releases/download/v0.4.0/SHA256SUMS.txt',
  windowsPsCommand: 'irm https://raw.githubusercontent.com/Gariqz/skive/main/scripts/install-windows.ps1 | iex',
  macosShCommand: 'curl -fsSL https://raw.githubusercontent.com/Gariqz/skive/main/scripts/install-macos.sh | bash',
};

export const RELEASE: ReleaseInfo = RELEASE_INFO;
