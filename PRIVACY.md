# Glint privacy policy

> **DRAFT.** This document is a draft until the owner approves it. It is not legal advice.
> Draft date: 2026-12-24. Effective date: none until approval.

This policy tells you which data Glint uses, where the data goes, and how you can delete it.

"We" means REPLACE_ME_LEGAL_NAME, REPLACE_ME_COUNTRY, the publisher of Glint.
Glint is a free, open-source program that runs on your Windows PC.

## Summary

- Glint has no telemetry, no accounts, no ads and no cookies.
- We do not operate a server for Glint. Your tasks, screenshots and audio do not come to us.
- With a cloud provider, Glint sends data from your screen to the provider that you select.
- Password fields are masked. Other private content on your screen can be visible to the provider.

## Data that goes to the AI provider

You select the provider in Settings and use your own account or key. Before the first request to a provider, Glint shows
what it sends and asks for your agreement. Without your agreement, the Glint app sends nothing to that provider. The
command line tool `glint-cli` does not ask. Glint can send these items:

| Item | When |
|---|---|
| The text of your task, and your extra instructions from Settings | You start a task that needs the model |
| Names and types of the controls in the active window | During the task |
| The names of your saved secrets, not their values | Glint connects to the provider |
| Screenshots | During the task, when the model needs to see the screen |
| Text from documents, web pages, a selection or the screen | You ask Glint to use that text, for example for a summary or a translation |
| Microphone audio and pictures of the screen | Live voice is on |
| Your API key | Glint connects to the provider or tests the key |

- **Live voice** works with OpenAI, Google Gemini and OpenRouter. It sends microphone audio and pictures of the screen while the session is on.
- **ChatGPT sign-in** uses the Codex program from OpenAI. Glint downloads it from the npm registry after you agree. You sign in on the OpenAI website.
- **OpenRouter, Vercel AI Gateway and TrustedRouter** are gateways. They can send your data to the company that operates the model.
- **A custom server** receives the same data as other providers. You select the address.
- **The local model** runs on your PC. Tasks with the local model do not go to an AI provider.

The provider uses the data under its own terms and privacy policy. Read them before you use the provider. We do not control how long a provider keeps your data or where the provider processes it. The provider can be in a different country.

### Password fields and other private content

Glint makes password fields black in the pictures that it sends or saves. It also leaves password fields out of the list of controls. If Glint cannot check a window for password fields, it does not use the picture.

This protection finds only the fields that a program identifies to Windows as password fields. Messages, emails, names, bank data, documents and passwords that are shown as usual text can be visible. Close private windows before you start a task.

### Conditions for Google Gemini

The [Gemini API Additional Terms of Service](https://ai.google.dev/gemini-api/terms) apply when you select Gemini. We read them on 2026-12-24. They include these conditions:

- You must be 18 or older.
- Google offers the API to developers for professional or business use, not for consumer use.
- With the unpaid service, Google uses your content and the replies to improve its products. Human reviewers can read them. Do not send sensitive, confidential or personal data to the unpaid service.
- An app that is available to users in the European Economic Area, the United Kingdom or Switzerland can use only the paid service. If you are in one of these places, use Glint only with a paid Gemini service.

## Data that goes to other services

| Service | Data | When | How to stop it |
|---|---|---|---|
| GitHub | A request for the newest release. GitHub can see your IP address and the name `glint-updater`. | At most one time each 24 hours, when Glint starts. On by default. | Turn off the update check in Settings |
| Microsoft | Your speech, if Windows uses online speech recognition | Only when the local speech program does not start and Glint uses Windows speech | Turn off online speech recognition in Windows Settings |
| Wikipedia | The topic of your report | You ask Glint for a research report | Do not use the research command |

Glint also opens websites in your browser when you ask for it. The privacy policies of those websites apply.

Dictation usually uses a Whisper program on your PC. That audio does not leave your PC.

## Data on your PC

| Data | Location | Content |
|---|---|---|
| Action log | `%APPDATA%\Glint\actions.log` and `actions.log.1` | Time, action, window title and result. Commands that you say or type can be in the log. Text that Glint types is recorded as a length only. Each file has a limit of about 5 MB. |
| Screenshots | `%APPDATA%\Glint\screenshots`, or the folder that you choose for a named screenshot | Pictures that you ask Glint to save |
| Workflows | `%APPDATA%\Glint\workflows` | The steps of tasks that you save. The steps can include typed text. |
| Recordings | `Videos\Glint` in your user folder | Screen recordings that you start, without sound |
| Dictation audio | `%APPDATA%\Glint\last-dictation.wav` | The last spoken line. Off by default. Each new line replaces the old one. |
| Settings and state | `%APPDATA%\Glint` | Your settings, the time of the last update check, and the list of moved files for undo |
| API keys and saved secrets | Windows Credential Manager | The keys and secrets that you save |

The model does not receive the value of a saved secret from the vault. When Glint types a secret in a field that is not a password field, the value can be visible in a later screenshot.

## How long the data stays and how to delete it

Local data stays on your PC until you delete it. You can delete the files at any time.
When you turn off "Save last dictation audio" and save the settings, Glint deletes the audio file.

The uninstaller keeps your data unless you select the option to delete it. That option deletes `%APPDATA%\Glint`, `%LOCALAPPDATA%\Glint` and the saved keys and secrets. It does not delete `Videos\Glint`. Delete that folder yourself.

To delete data that a provider holds, use the tools of that provider.

## Your rights

Privacy laws, for example the GDPR in the European Economic Area and the United Kingdom, can give you the right to access, correct, delete, move or restrict your personal data, or to object to its use. You can also complain to your data protection authority.

We do not hold the data that Glint uses on your PC. For data at a provider, contact the provider. If you send us a message, for example by email or in a GitHub issue, we use it only to answer you and to correct Glint. GitHub issues are public. You can ask us to delete a message that you sent.

## Security

Glint uses encrypted connections to cloud providers. A custom server on your own network can use a connection without encryption. No program can guarantee full security.

## Children

Glint is not made for children. Some providers have a minimum age. Obey the age limit of your provider.

## Changes

We can change this policy. We put the new version and its date in this file.

## Contact

REPLACE_ME_LEGAL_NAME, REPLACE_ME_COUNTRY
Email: REPLACE_ME_CONTACT_EMAIL
