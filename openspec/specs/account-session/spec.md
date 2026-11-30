# account-session Specification

## Purpose
Lets the user sign in to a Yandex account once and keeps that session available to the client until it expires or the user signs out.

## Requirements

### Requirement: Sign in through an embedded web page
When no valid session exists, the client SHALL show a sign-in window that loads the Yandex Telemost web page and lets the user complete the standard Yandex sign-in, including two-factor and organization (Yandex 360) steps, without leaving the app. On macOS the page is shown inside the client's own window; on Linux and Windows see "Separate sign-in window on Linux and Windows".

#### Scenario: First launch without a session
- **WHEN** the app starts and no stored session exists
- **THEN** the sign-in window opens instead of the chat window

#### Scenario: Sign-in completes
- **WHEN** the user finishes signing in and the page reports a signed-in account
- **THEN** the sign-in window closes and the chat window opens for that account

#### Scenario: User closes the sign-in window
- **WHEN** the user closes the sign-in window before signing in
- **THEN** the app quits without storing anything

### Requirement: Separate sign-in window on Linux and Windows
On Linux and Windows the page SHALL be shown in a separate window of the client opened for the sign-in, while the client's own window shows that it is waiting, with a Cancel action. The separate window SHALL close when the sign-in finishes, is cancelled or the client quits.

#### Scenario: Separate sign-in window on Linux and Windows
- **GIVEN** the client runs on Linux or Windows and no session exists
- **WHEN** the app starts
- **THEN** a window with the Yandex page opens, the client's own window says it is waiting for the sign-in and offers Cancel

#### Scenario: Cancel while waiting
- **GIVEN** the sign-in page is open in its separate window
- **WHEN** the user chooses Cancel in the client's window
- **THEN** the sign-in page window closes, the app quits and nothing is stored

#### Scenario: The client is closed during the sign-in
- **GIVEN** the sign-in page is open in its separate window
- **WHEN** the client's process ends for any reason
- **THEN** the sign-in page window closes as well

### Requirement: Sign-in cookies stay inside the client
The page's cookies SHALL reach the client only through the client itself and SHALL NOT be written to any file, log, argument list or environment variable on the way (other processes of the same user are not excluded, as for the stored session).

#### Scenario: Cookies stay inside
- **WHEN** a sign-in completes on Linux or Windows
- **THEN** no file other than the stored session, and no log line, argument or environment variable, contains a cookie value

### Requirement: A missing web view is reported
When the web view cannot be created, the client SHALL say what to install (see `cross-platform-runtime`) instead of showing a blank window; on Linux the run script SHALL report a missing system library before the client starts.

#### Scenario: Web view runtime missing on Windows
- **GIVEN** the WebView2 runtime is not installed
- **WHEN** the sign-in is needed
- **THEN** the client shows what to install and quits when the message is closed, storing nothing

#### Scenario: Web view libraries missing on Linux
- **GIVEN** the system libraries of the web view are not installed
- **WHEN** the Linux run script is started
- **THEN** the terminal shows the install line, the script exits with a non-zero status, the client is not started and nothing is stored

### Requirement: Session reuse across launches
The client SHALL store the session in the project's git-ignored `.runtime/` directory, readable only by the current OS user, and SHALL reuse it on later launches without showing the sign-in window.

#### Scenario: Relaunch with a stored session
- **GIVEN** a session stored by a previous sign-in
- **WHEN** the app starts
- **THEN** the chat window opens without the sign-in window

#### Scenario: Stored session file permissions
- **WHEN** the client writes the session
- **THEN** the file is readable and writable only by its owner

### Requirement: Session expiry is detected
The client SHALL treat a server response that rejects the session as expiry: it SHALL discard the stored session and show the sign-in window again.

#### Scenario: Server rejects the stored session
- **GIVEN** a stored session that the server no longer accepts
- **WHEN** the client uses it
- **THEN** the stored session is deleted and the sign-in window opens

### Requirement: Sign out
The client SHALL let the user sign out; signing out SHALL delete the stored session and the local cache for that account.

#### Scenario: User signs out
- **WHEN** the user chooses sign out
- **THEN** the session and that account's cache are deleted and the sign-in window opens

### Requirement: Session secrets stay local
The client SHALL NOT write session cookies or tokens to logs, standard output or any location other than the stored session.

#### Scenario: Diagnostics output
- **WHEN** the client or the developer probe logs a request
- **THEN** cookie and token values are absent from the output
