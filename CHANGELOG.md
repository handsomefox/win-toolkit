# Changelog

Releases before 0.2.4 are listed on the [releases page](https://github.com/handsomefox/win-toolkit/releases).

## 0.5.4

- Use the app's Windows manifest, which earlier builds stored under a name that Windows ignores. It
  lets the app open paths longer than 260 characters on systems that allow them.
- Update the libraries that draw the window and call Windows, along with smaller dependencies.

## 0.5.3

- Update the libraries that read JSON, handle dates, and call Windows, along with smaller
  dependencies. The JSON library update clears three security advisories: RUSTSEC-2026-0649,
  RUSTSEC-2026-0650, and RUSTSEC-2026-0659.

## 0.5.2

- Update the library that handles dates.

## 0.5.1

- Update the libraries that handle dates, unpack app updates, and read web addresses, along with
  smaller dependencies. The web address library update clears a security advisory,
  RUSTSEC-2026-0592.
- Build with Rust 1.100.1.

## 0.5.0

- Opening Windows Toolkit while it is already open brings the open window to the front instead of
  starting a second copy.
- **Startup** also lists the 32-bit `Run` key for all users, and the Startup folders: yours and the
  one for all users. Enabling or disabling an entry in your Startup folder writes the same setting
  that Task Manager writes.
- **Set Ultimate Performance power plan** replaces **Add Ultimate Performance power plan**. It adds
  the plan only the first time, then makes it the active plan. The old action added another copy
  of the plan on every click. To remove copies it left behind, open **Control Panel** > **Power
  Options**.
- The app stays open while an operation runs, and says why. Closing it during `sfc` or `DISM` left
  the tool running out of sight, with no way to see its progress or result.
- **Release IP address** and **Renew IP address** ask for administrator rights, which Windows
  needs for both. Without them, the run could fail.
- Tools that run without administrator rights, such as `ipconfig`, `powercfg`, and `dxdiag`, start
  from the Windows system folder by full path. A file with the same name in the app's folder could
  have run instead.
- The `runs` folder keeps the newest 50 operation logs and deletes older ones. It grew with every
  elevated run.
- **Overview** collects the system information in the background, so the window keeps responding
  while it reads the drives.
- Build with Rust 1.100.0.

## 0.4.8

- **Reset Windows Update** works when Application Identity is running, as it is on current Windows
  11. It could not stop the Cryptographic service while a service that depends on it ran, so the
  reset failed before renaming anything. It now also stops the running services that depend on it,
  on BITS, or on Windows Update, such as Application Identity and the AppLocker filter, and starts
  them again afterwards, as the confirmation says.
- **Reset Windows Update** can run more than once. The second run failed because the `.old` folders
  from the first were still there. It now uses `.old1`, `.old2`, and so on, and still deletes
  nothing; delete the older folders yourself once Windows Update works.
- Elevated operations start `cmd.exe` and Windows PowerShell from the Windows system folder by full
  path. A file named `cmd.exe` in the folder the app was started from, or a `powershell.exe` in a
  folder earlier on the search path, could have been run with administrator rights.
- **Show memory compression state** shows the state again. Since 0.2.3 it failed with exit code 1
  and no output.
- A startup entry that cannot be changed shows why under **Startup**. While another operation ran,
  the checkbox snapped back without an explanation.
- Updates installed from this version on are safer with two copies of the app open. A copy that
  starts while another installs an update no longer deletes that download, and a copy no longer
  installs an older update over a newer one that another copy installed. Files you keep beside the
  app, and logs you renamed to keep, are no longer deleted at startup.

## 0.4.7

- **Check system drive** checks the drive Windows is installed on. It always checked `C:`, so a
  Windows installed on another drive was never checked.
- **Create a System Restore point** reports success when Windows makes room for the new point by
  deleting the oldest one. Those runs were reported as failed.
- Open programs, files, and folders with COM initialized first, as Microsoft asks of callers of
  the Windows shell. Some file types open through shell extensions that need it.
- Opening a second copy of the app while the first has an update waiting no longer deletes the
  first copy's download.

## 0.4.6

- Report **Create a System Restore point** as failed when Windows creates no restore point, for
  example within 24 hours of the last one. 0.4.5 still reported those runs as successful.

## 0.4.5

- **Check for updates** in **About** checks GitHub right away as it opens the update window. It
  only opened the window.
- Cap each day's log file at 10 MiB, so a runaway log cannot fill the disk.
- Get the self-updater, the update window, logging, and the folder lookups from [handsomefox/app-internals](https://github.com/handsomefox/app-internals),
  which all five apps share, instead of a copy inside this app.

## 0.4.4

- Get the self-updater from its own repository, [handsomefox/app-update](https://github.com/handsomefox/app-update), instead of a copy
  inside this app. Checking for, downloading, and installing an update work as before.

## 0.4.3

- Keep a running operation in the output panel until it finishes. **Dismiss** and four other
  buttons could clear it mid-run, which unlocked **Restart to update** during `sfc` or `DISM`.
- Report **Create a System Restore point** as failed when Windows does not create one. It
  reported success.
- Fail the running operation when the background worker stops unexpectedly. The panel showed
  "Running…" forever.
- Label the **Open logs folder** run from **About** the same way as the one in **Diagnostics**.
- Refuse an app update whose checksum on GitHub cannot be read, instead of skipping that check.
- Retry putting the current version back when installing an app update fails.

## 0.4.2

- New installs check for a new version each time the app starts. Existing installs keep their
  setting. To change it, open **About** > **App updates**.
- Keep a found update visible after a restart. With a check period of a day or longer, a restart
  hid the new version until the next check was due.
- Remove the line in **App updates** that said no check had run, which appeared beside the time
  of the last check.

## 0.4.1

- Give Windows Toolkit its own icon, a wrench and a screwdriver, in place of the Windows Cleaner
  broom.
- Update eframe and egui_extras to 0.37. The first launch after this update opens at the default
  window size and position, and the output panel returns to its default height. Later launches
  remember both again.
- Update flate2 to 1.1.10, serde to 1.0.229, serde_json to 1.0.154, sha2 to 0.11.1,
  windows-registry to 0.100.0, and zip to 9.2.0.

## 0.4.0

- Windows Toolkit can now update itself from its GitHub releases. It checks once a day, and when
  a new version is out, a chip in the header names it. Click the chip to read what changed since
  your version, then download the update, skip that version, or leave it for later. The download
  must match its published SHA-256 checksums before it replaces the app, and a restart finishes
  the install. A restart waits for a running operation, so it never interrupts `sfc` or `DISM`.
  To check more or less often, or never, open **About** > **App updates**.
- Getting 0.4.0 itself is still a manual download. Later versions install from inside the app.

## 0.3.4

- Replace the yanked clipboard-win 5.4.1 with 5.4.3, and update tokio to 1.54.1.

## 0.3.3

- Update jiff to 0.2.38 and embed-resource to 3.0.12.

## 0.3.2

- Update thiserror to 2.0.21, and replace the yanked yoke-derive 0.8.3 with 0.8.4.

## 0.3.1

- Fix the repository link in the About section, which did not open.

## 0.3.0

- Update egui from 0.35 to 0.36, along with smaller dependencies.
- Build with Rust 1.98.1.

## 0.2.4

- Ship `win-toolkit-<version>-windows-x86_64.zip`, which holds a folder of the same name with
  `win-toolkit.exe`, `README.md`, and `LICENSE` in it, beside a `SHA256SUMS` file. The
  executable used to be `Windows Toolkit.exe`, and was also attached on its own. Windows still
  shows it as Windows Toolkit.
- Show the release version in the executable's properties. Releases 0.2.2 and 0.2.3 still
  said 0.2.1 there.
