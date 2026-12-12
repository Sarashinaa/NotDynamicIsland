# Security Policy

## Reporting a Vulnerability

If you discover a security issue (for example: command injection in launcher/assistant actions, path traversal in file drop/export handlers, clipboard privacy marker bypasses, or insecure WinHTTP handling), **please do not open a public GitHub issue**.

Instead, report it privately via **GitHub Private Vulnerability Reporting**:

- [Report a security vulnerability](https://github.com/Sarashinaa/NotDynamicIsland/security/advisories/new)

Please include:
- A clear description of the vulnerability and potential impact
- Step-by-step reproduction instructions
- Windows version and relevant build/commit details

## Sensitive User Configuration

All user secrets and runtime files (such as optional Groq API keys, private iCal feed URLs, todo data, and cached telemetry) are stored outside the repository under `%APPDATA%\NotDynamicIsland\`, `%LOCALAPPDATA%\NotDynamicIsland\`, or `%USERPROFILE%\.groq\`. Never commit personal tokens or logs into Pull Requests.
