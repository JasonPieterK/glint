# Error codes

Glint shows each error as a message, a next step and a code. The code does not change between versions or languages.
The table in `crates/glint-core/src/errors.rs` holds the codes. The texts are in `crates/glint-core/src/i18n.rs`.

- The pill and Settings show the code in small text.
- `glint-cli` prints the code. With `--json` it prints `code`, `error` and `next`.
- `%APPDATA%\Glint\actions.log` holds the code and the cause. `crash.log` holds `GL-INT-002` and the place of the crash.
- An error without a code of its own gets `GL-INT-001`.

Words in braces, for example `{name}`, change with each error. Retry says if the same action can work without a change.

## CFG: Settings

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-CFG-001 | Glint could not save the settings. | Windows did not write config.json. | Make sure that the disk has space and that no other program uses the file. | Yes |
| GL-CFG-002 | These settings were not valid and have their default value now: {name}. | config.json holds values that Glint does not know. | Open Settings and check the values, then press Save. | No |
| GL-CFG-003 | The settings file is damaged. Glint uses the last copy or the default settings. | config.json is not valid JSON. Glint uses the last copy or the defaults. | Open Settings and check the values, then press Save. | No |
| GL-CFG-004 | No AI provider is set. | The settings name no provider, or an unknown one. | Choose a provider in Settings. | No |
| GL-CFG-005 | This hotkey is not valid. | The hotkey has no modifier or a key that Glint cannot use. | Record a different hotkey in Settings. | No |
| GL-CFG-006 | The two hotkeys are the same. | Both hotkey settings hold the same keys. | Record a different hotkey in Settings. | No |
| GL-CFG-007 | Another app uses this hotkey. | Another program registered the same hotkey first. | Record a different hotkey in Settings. | No |
| GL-CFG-008 | The base URL is not valid. | The base URL is not a valid https address, or holds a key. | Enter an address like https://gateway.example.com/v1 in Settings. | No |
| GL-CFG-009 | That value is not valid for this setting. | The value has the wrong type or is out of range. | Use a value that this setting allows. | No |
| GL-CFG-010 | There is no setting named {name}. | config.json has no setting with that name. | Run `glint-cli config get` to see the names. | No |
| GL-CFG-011 | The CLI cannot change this setting. | Only the app can change this setting. | Use the Glint app for this. | No |
| GL-CFG-012 | No usable model is set. | No model is set, or the model cannot read pictures. | Choose a different model in Settings. | No |
| GL-CFG-013 | Windows did not give Glint your user folder. | Windows gives no APPDATA, USERPROFILE or SystemRoot value. | Sign out of Windows, sign in, then start Glint again. | No |
| GL-CFG-014 | The settings are saved, but Windows refused the change to open at login. | Windows did not write the Run key. | Change it in Windows Settings. | No |

## KEY: Keys and sign-in

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-KEY-001 | No AI is set up. Direct commands still work. | No key is saved for the provider. | Add an API key or choose a provider in Settings. | No |
| GL-KEY-002 | The provider refused the API key. | HTTP 401 or 403, or a key with characters that are not allowed. | Paste the full key in Settings, then test it. | No |
| GL-KEY-003 | This looks like a {label} key. | The start of the key belongs to a different provider. | Paste the key of the provider that you chose, or choose the provider of this key. | No |
| GL-KEY-004 | This key is not for the provider that you chose. | The key does not have the form that the provider uses. | Paste the key of the provider that you chose, or choose the provider of this key. | No |
| GL-KEY-005 | Glint could not use Windows Credential Manager. | Windows Credential Manager gave an error. | Sign out of Windows, sign in, then start Glint again. | Yes |
| GL-KEY-006 | You are not signed in to ChatGPT. | ChatGPT mode has no active sign-in. | Sign in with ChatGPT in Settings. | No |
| GL-KEY-007 | The ChatGPT sign-in did not complete. | The user cancelled, the time ran out, or the link was not from OpenAI. | Sign in with ChatGPT in Settings. | Yes |
| GL-KEY-008 | That secret name is not valid. | The name is empty, too long or has other characters. | Use 1 to 40 letters, digits, - or _ for the name. | No |
| GL-KEY-009 | A secret with that name exists already. | A saved secret has the same name. | Use a different name. | No |
| GL-KEY-010 | There is no saved secret named {name}. | The task names a secret that is not saved. | Add the secret in Settings, Secrets. | No |

## NET: Network

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-NET-001 | Glint could not connect to the service. | The request did not reach the server. | Make sure that this PC is online, then try again. | Yes |
| GL-NET-002 | The service did not answer in time. | The server did not answer before the time limit. | Make sure that this PC is online, then try again. | Yes |
| GL-NET-003 | The connection stopped before the reply was complete. | The connection closed before the reply was complete. | Try again. | Yes |
| GL-NET-004 | The service has a problem. | HTTP 5xx from the provider. | Wait a short time, then try again. | Yes |
| GL-NET-005 | The web page did not load. | The page did not load, or it is not a public https page. | Make sure that this PC is online, then try again. | Yes |

## AI: AI model

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-AI-001 | The provider account has no credit or reached its limit. | HTTP 402, or the account reached its limit. | Add credit to the account of the provider, or choose a different provider. | No |
| GL-AI-002 | The provider limits the number of requests. | HTTP 429. | Wait a short time, then try again. | Yes |
| GL-AI-003 | The provider does not offer this model to you. | HTTP 404, or the key has no access to the model. | Choose a different model in Settings. | No |
| GL-AI-004 | The provider refused the request. | A different HTTP 4xx status, or the service is not available in the region. | Make sure that your account and region have access, then try again. | No |
| GL-AI-005 | The AI model did not give a usable reply. | The reply was empty, too large or not in the expected form. | Try again. | Yes |
| GL-AI-006 | Glint stopped after too many steps. | The task reached the step limit. | Give Glint a smaller task. | No |
| GL-AI-007 | Glint stopped because the same action repeated. | The model asked for the same action again on the same screen. | Tell Glint what to do next. | No |
| GL-AI-008 | The local model cannot do this task. | The task needs a model that is larger than the local one. | Choose a cloud provider in Settings. | No |
| GL-AI-009 | The Codex program does not work. | The Codex program is missing, did not start or stopped. | Install the newest Codex in Settings, ChatGPT sign-in. | Yes |
| GL-AI-010 | Glint could not install Codex. | The download stopped, changed or did not match its checksum. | Make sure that this PC is online, then try again. | Yes |
| GL-AI-011 | Live voice does not work with this provider. | The chosen provider has no live voice. | Choose OpenAI, Gemini or OpenRouter in Settings. | No |

## LOC: Local model and speech engine

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-LOC-001 | The local model files were not found. | The path of the server or the model is empty or wrong. | Set the server and model files in Settings, Local mode. | No |
| GL-LOC-002 | The local model server did not start. | llama-server did not start, stopped, or was not ready in time. | Test the local model in Settings, Local mode. | Yes |
| GL-LOC-003 | The speech model was not found. | whisper-server or its model file is missing. | Set the speech server and model in Settings, Voice and dictation. | No |
| GL-LOC-004 | The speech engine stopped. | The speech engine stopped or gave a bad reply. | Try again. | Yes |
| GL-LOC-005 | Online speech recognition is off in Windows. | The Windows privacy setting for speech is off. | Turn on online speech recognition in Windows Settings, Privacy and security, Speech. | No |

## MIC: Microphone and speaker

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-MIC-001 | No microphone was found. | Windows reports no input device. | Connect a microphone and allow it in Windows Settings, Privacy and security. | No |
| GL-MIC-002 | The microphone does not work. | The device stopped, or its format is not supported. | Connect a microphone and allow it in Windows Settings, Privacy and security. | Yes |
| GL-MIC-003 | No usable speaker was found. | Windows reports no output device, or its format is not supported. | Choose a different device in Windows Settings, Sound. | No |

## UIA: Controls on the screen

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-UIA-001 | Glint cannot find "{name}" on the screen. | No control, chat or text on the screen has that name. | Make sure that the item is on the screen, then use its exact name. | Yes |
| GL-UIA-002 | More than one item matches "{name}". | More than one control has that name. | Say which one you mean. | No |
| GL-UIA-003 | The item is covered, off the screen or gone. Glint did not click. | The control is covered, off screen or gone. | Look at the screen. Do this step yourself if it is not done. | Yes |
| GL-UIA-004 | Glint used "{name}", but could not confirm a change. | The click or text had no visible effect. Glint does not repeat an action that can pay, send or delete. | Look at the screen. Do this step yourself if it is not done. | No |
| GL-UIA-005 | "{name}" is disabled. | The program disabled the control. | Look at the screen. Do this step yourself if it is not done. | Yes |
| GL-UIA-006 | The program does not respond. | The program does not answer UI Automation. | Wait for the program, or start it again. | Yes |
| GL-UIA-007 | Glint could not check for password fields, so it did nothing. | Glint could not make sure that the field is not a password field. | Do this step yourself. | No |
| GL-UIA-008 | The screen did not change in time. | The screen did not reach the expected state in time. | Try again. | Yes |

## INP: Keyboard, mouse and commands

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-INP-001 | Glint does not know that key. | Glint does not know the key or chord. | Say the command in different words. | No |
| GL-INP-002 | Windows did not let Glint type or click here. | The front window runs as administrator, or a system panel has the focus. | Bring the correct window to the front, then try again. | Yes |
| GL-INP-003 | The clipboard is busy. | Another program holds the clipboard. | Try again. | Yes |
| GL-INP-004 | Glint cannot see your keys. Esc twice does not stop a task. | Windows did not install the keyboard hook. Esc twice does not stop a task. | Start Glint again. Until then, use the Stop button. | No |
| GL-INP-005 | Glint does not understand that command. | The command has a missing or bad value. | Say the command in different words. | No |
| GL-INP-006 | Glint stopped because you typed. | The user typed while Glint worked. | Try again. | Yes |
| GL-INP-007 | There is no text to use. | No text is selected, or the clipboard has no text. | Select or copy some text, then try again. | No |

## WIN: Windows and programs

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-WIN-001 | A different window came to the front. Glint did nothing there. | A different window came to the front during the task. | Bring the correct window to the front, then try again. | Yes |
| GL-WIN-002 | There is no window to use. | No window is open, or the window closed. | Bring the correct window to the front, then try again. | No |
| GL-WIN-003 | Glint cannot find the program {name}. | No installed program or open window has that name. | Make sure that the program is installed and open, then use its exact name. | No |
| GL-WIN-004 | More than one name matches: {names}. | More than one program or device has that name. | Say which one you mean. | No |
| GL-WIN-005 | That screen is not connected. | The screen number has no connected monitor. | Choose a connected screen in Settings, Display. | No |
| GL-WIN-006 | Glint could not take a picture of the screen. | Windows gave no picture of the screen. | Try again. | Yes |
| GL-WIN-007 | Glint does not do this action, to protect Windows. | The action can end Windows, Glint or a system program. | Do this step yourself. | No |
| GL-WIN-008 | Windows did not make the change. | Windows returned an error for the change. | Change it in Windows Settings. | Yes |
| GL-WIN-009 | This PC does not have that function. | The hardware or the Windows version does not have this function. | No step is necessary. | No |
| GL-WIN-010 | The media app did not do this. | No media app plays, or the app does not support the request. | Start the media app, then try again. | Yes |
| GL-WIN-011 | The command did not work. | PowerShell or a Windows tool ended with an error. | Try again. | Yes |
| GL-WIN-012 | This action is not available here. | This mode of Glint does not support the action. | Use the Glint app for this. | No |
| GL-WIN-013 | Windows did not open it. | Windows did not start the program. | Make sure that the program is installed and open, then use its exact name. | Yes |
| GL-WIN-014 | There is no layout named {name}. | No saved layout has that name. | Save the layout first. | No |
| GL-WIN-015 | Glint could not use the window layout. | Glint could not read, save or place the layout. | Save the layout first. | No |
| GL-WIN-016 | Glint cannot find the browser tab or its menu item. | The browser shows no active tab or no such menu item. | Look at the screen. Do this step yourself if it is not done. | No |
| GL-WIN-017 | This Windows version is too old for Glint. | The build number of Windows is below 17763. | Install Windows 10 version 1809 or newer. | No |
| GL-WIN-018 | Glint cannot find {name}. The closest names are: {names}. | No installed program has that name, and some names are near it. | Say which one you mean. | No |

## FIL: Files

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-FIL-001 | Glint cannot find "{name}" in your folders. | No file or folder in your folders has that name. | Check the name, or say the full path. | No |
| GL-FIL-002 | More than one file or folder fits: {name} | More than one file or folder has that name. | Check the name, or say the full path. | No |
| GL-FIL-003 | Glint could not read the file. | The file is locked, damaged or not allowed. | Make sure that the disk has space and that no other program uses the file. | Yes |
| GL-FIL-004 | Glint could not save the file. | The disk is full, the file is locked, or the folder is not allowed. | Make sure that the disk has space and that no other program uses the file. | Yes |
| GL-FIL-005 | The file is too large for this action. | The file is over the size limit, or the files differ too much. | Use a smaller file. | No |
| GL-FIL-006 | There is nothing to save or copy yet. | No earlier answer or written text exists. | Finish a task first. | No |
| GL-FIL-007 | There are no file changes to undo. | The undo log holds no change. | No step is necessary. | No |
| GL-FIL-008 | Glint could not read the undo log. | The undo log is damaged or locked. | Do this step yourself. | No |
| GL-FIL-009 | Glint cannot use that file name. | The name has characters that Windows does not allow, or it is taken. | Use a different name. | No |
| GL-FIL-010 | Glint found no text there. | Text recognition found nothing, or Windows OCR gave an error. | Try again. | No |
| GL-FIL-011 | Glint can write only Latin letters in a PDF file. | The PDF writer supports Latin letters only. | Save the text as a Word file. | No |
| GL-FIL-012 | Glint found no source for this topic. | The search gave no source for the topic. | Say the command in different words. | No |
| GL-FIL-013 | Glint found no picture with that name. | No picture has that name. | Check the name, or say the full path. | No |
| GL-FIL-014 | Glint cannot read that type of file or that folder. | The file type is not supported, or the file is outside your user folders. | Use a supported file from your user folders. | No |

## SAF: Safety

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-SAF-001 | You did not allow that action. | You chose Do not allow. | Try again and choose Allow if you want this action. | No |
| GL-SAF-002 | Glint opens only http and https addresses. | The address is not http or https, or a path was given as a program. | Use an address that starts with https://. | No |
| GL-SAF-003 | Glint does not click or type in its own windows or while a question is open. | A question is open, or the target is a Glint window. | Answer the open question first, or do this step yourself. | No |
| GL-SAF-004 | Glint does not do this action, because it is not safe. | The action is not on the list of safe commands, or the task did not ask for it. | Do this step yourself. | No |
| GL-SAF-005 | You stopped the task. | You stopped the task with Stop, Esc twice or Ctrl+C. | Start the task again when you are ready. | No |
| GL-SAF-006 | Glint needs your agreement before it sends data to {name}. | The provider has no consent yet. | Read the page in Settings, then start the task again. Commands that run on this PC still work. | No |
| GL-SAF-007 | Glint stopped this step, because you gave a new instruction. | You gave an instruction while a question was open. | Try again. | Yes |

## WFL: Workflows and routines

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-WFL-001 | There is no workflow named {name}. | No saved workflow has that name. | Say "list workflows" to see the names. | No |
| GL-WFL-002 | There are no steps to save. | No finished task or watched step exists. | Finish a task first. | No |
| GL-WFL-003 | Step {n} failed. {e} | One step of the workflow gave an error. The message shows the error of that step. | Look at the screen. Do this step yourself if it is not done. | No |
| GL-WFL-004 | A saved step is not a command that Glint knows. | A saved step or routine line is not a command that Glint knows. | Correct that step, then save the workflow again. | No |
| GL-WFL-005 | There is no next item. | The list has no more items, or no saved steps ran before. | Run the saved steps from the start. | No |
| GL-WFL-006 | Glint is busy with a task. | Only one task can run at a time. | Stop the running task first. | Yes |
| GL-WFL-007 | There are no saved tabs named {name}. | No saved set of tabs has that name. | Say "save work tabs a.com b.com" with your own name and addresses. | No |
| GL-WFL-008 | There is no routine named {name}. | No saved routine has that name. | Use a different name. | No |
| GL-WFL-009 | Glint could not save the workflow. | The name has no usable character, or Windows did not write the file. | Use a different name. | Yes |

## UPD: Updates

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-UPD-001 | Glint could not check for updates. | GitHub gave an error or no valid release. | Try again later, or download Glint from its GitHub page. | Yes |
| GL-UPD-002 | Glint could not download the update. | The download stopped, or Windows did not write the file. | Try again later, or download Glint from its GitHub page. | Yes |
| GL-UPD-003 | The update is not safe. Glint did not install it. | The file does not match SHA256SUMS, or it is not from GitHub. | Try again later, or download Glint from its GitHub page. | No |
| GL-UPD-004 | Windows did not start the installer. | Windows did not start the installer. | Try again later, or download Glint from its GitHub page. | Yes |

## INT: Internal

| Code | Message | Cause | Next step | Retry |
|---|---|---|---|---|
| GL-INT-001 | Something went wrong in Glint. | Glint has no code for this error. The logs have the cause. | Try again. If it occurs again, report this code with the logs from Settings. | Yes |
| GL-INT-002 | A part of Glint stopped. The task ended. | A part of Glint stopped (panic). crash.log has the place. | Try again. If it occurs again, report this code with the logs from Settings. | Yes |
