# What's new in ewe

<!-- One topic per ewe minor release, newest first; a patch release
     (0.40.1) folds into its minor. Sources, checked 2026-11-21:
     `gh release list -R prj786/ewe` and `gh release view vX.Y.Z-beta`
     (the dates), the pull requests behind each release (prj786/ewe #77,
     #79, #81, #82, #83, #84, #85, #86, #87: their descriptions say what
     changed), the vault's 12-Reference/Version Ledger.md on origin/main (the
     apps' versions in each wave) and the repos themselves for the labels.
     0.46 and 0.47 are not released: they come from the 2026-11-21 wave
     plan (Phase A + L, and Phase S with Shaun 0.3 from ewe-companion#8);
     fix their versions and words at release. scripts/news.sh helps
     refresh this file from the release notes. Keys stay version spellings
     only: the companion picks the topic for the installed version itself.
     Comments never reach a model. -->

## What's new in ewe 0.61
keys: ewe 0.61, version 0.61, 0.61 update
Released 1 January 2027 as ewe 0.61.0-beta, with Settings 0.32, Sync 0.21 and Shaun 0.5.3. There is one Files now: "Show in folder" always opens ewe's Files (or the file manager you chose), also on computers where the old Nemo was still installed, and ewe offers once to remove what older versions left behind. The terminal and Zed take every colour from your colour scheme, and Zed writes in ewe's own typeface. Your account can no longer start anything by itself: a start-up command or shortcut you add on one computer waits for your yes on the others, and so does a synced folder that holds keys or settings. Apps installed on both start as before.

## What's new in ewe 0.60
keys: ewe 0.60, version 0.60, 0.60 update
Released 30 December 2026 as ewe 0.60.0-beta, with Settings 0.31 and Shaun 0.5.2. Glass covers the whole desktop: with it on, Quick settings, menus, notifications, plugin panels and Shaun are see-through and blurred like the bar and the dock, all from the one Opacity slider, and never below 50 % so they stay readable. Dialogs, Welcome and the Overview stay solid. The pointer shrinks a little while you press a mouse button (Settings, Keyboard and mouse, Cursor, Click effect turns it off). Icons in the dock answer the pointer: the logo's windows part, a letter comes out of its envelope, a key turns; the icon itself keeps its size.

## What's new in ewe 0.59
keys: ewe 0.59, version 0.59, 0.59 update
Released 30 December 2026 as ewe 0.59.0-beta. ewe has a new logo: a sheep made of five tiled windows. Each part is a side of ewe's character: the windows are calm and make room for each other, the head has a mind of its own and wears your accent colour, and the earring says ewe is open to more, whatever you add to it. While the computer starts, one square splits into the windows and grows a head and an earring, then folds back and starts again until the desktop is ready. ewe's own apps go by their plain names: Settings, Sync, Files, Player, Viewer, Web, Safe, Mail and Mobile, without "ewe" in front. They wear the icons of the Papirus set, like your other apps. Nothing moved: your settings, passwords and mail are where they were, and searching the launcher for "ewe" still finds them.

## What's new in ewe 0.58
keys: ewe 0.58, version 0.58, 0.58 update
Released 29 December 2026 as ewe 0.58.0-beta, with Files 0.10. Apps, folders and files have full-colour icons that follow your colour scheme and accent: pick another scheme in Settings, Appearance, and the icons change with it at once, in the dock, the launcher, Files and every other app. The top bar and the buttons keep their line icons.

## What's new in ewe 0.57
keys: ewe 0.57, version 0.57, 0.57 update
Released 14 December 2026 as ewe 0.57.0-beta, with Shaun 0.5 (ewe-companion 0.5.0-beta) and Settings 0.29. Games behave like games: a Steam game opens fullscreen on the game display (your external screen when one is connected), its frames go straight to the screen, and an optional frame rate cap keeps a screen without variable refresh smooth (Settings, Power, Gaming). Game mode's new Auto level is quiet on a laptop (Balanced) and full speed on a desktop (Ultra). On Intel laptops, quiet power limits hold Balanced at the processor's base power like Windows does: on for new installs, and one switch in Settings, Power for computers that updated. The memory meter shows how much memory graphics use. Shaun has "What you can do": after an install and after every update he checks this computer and suggests settings, each with Do it and Undo. Commands Shaun runs keep going with their output in his panel and a Stop button, and a command in a terminal is watched too, without ever seeing your password. The Assistant can look at the system on its own inside a sealed sandbox; anything that changes the computer is a card with the exact command.

## What's new in ewe 0.56
keys: ewe 0.56, version 0.56, 0.56 update
Released 12 December 2026 as ewe 0.56.0-beta, with Shaun 0.4 (ewe-companion 0.4.0-beta). Shaun has an Assistant, Claude Duet's powers on your own computer: turn on the star in Shaun's quick actions and your own Claude Code, with the apps you connected on claude.ai, briefs you each morning, checks in every few hours with only what is urgent, runs routines you describe ("every friday at 3 pm, list what I committed to this week") and does tasks in the background ("assistant, …"). Before it sends, shares, changes or deletes anything, a card shows exactly what, with Allow once and Deny; it has no shell and no access to your files, and "assistant off" stops everything at once.

## What's new in ewe 0.47
keys: ewe 0.47, version 0.47, 0.47 update
ewe 0.47.0-beta brings Shaun 0.3 (the ewe-companion package 0.3.0-beta and the Shaun plugin 0.7.0). With Claude Code, answers start in about a second and stream in as they are written (Claude Code runs lean and stays warm), and Shaun looks things up before it answers and does up to three things in one reply. With no AI at all it tells the time anywhere, converts units and counts days, reads the battery, memory, CPU and disks, moves windows and switches workspaces, and keeps what you ask it to ("remember that …"). It looks things up offline in the ArchWiki and the manual pages, and in your own notes in ~/Documents/Shaun ("Shaun, learn this: …"). It plays music from your library or a link, says what is playing and why something won't play, switches the keyboard language or adds typing in another one, translates what you copied (with a model), finds a PDF about something, folds the bar or moves the dock when you ask, and tells you what is new after an update.
<!-- the versions are the wave's targets (not tagged yet); the powers are ewe-companion feat/shaun-knowledge. -->

## What's new in ewe 0.46
keys: ewe 0.46, version 0.46, 0.46 update
ewe 0.46.0-beta comes with ewe apps 0.2, Settings 0.26, ewe Browser 0.9 and Komble 0.24. Player plays links from YouTube, Twitch, news sites like the BBC and many others (Ctrl+L, or Play in Player in ewe Browser's right-click menu; Vimeo does not play: it protects its videos), and when something does not play it says why in plain words. Komble's Popular has the official Stremio, and Stremio Enhanced gets its streaming server with one click. iPhone photos (HEIC) open in Viewer and Files, subtitles and text files in any encoding read right, and audio and subtitle tracks show their language's own name. Settings → Keyboard and mouse → Typing in other languages adds Chinese, Japanese, Korean, Vietnamese and Indian languages (Ctrl+Space), and the new Language page checks your spelling and offers Firefox, Thunderbird and LibreOffice in your language. Time and place → Formats sets how dates and numbers are written, and the bar's clock follows it (24 hours where your region uses them).
<!-- the versions are WAVE-CONTRACT's targets (not tagged yet); the labels were checked against the merged branches (a-player, a-komble, l-ewe, l-settings, l-browser) on 2026-11-21. -->

## What's new in ewe 0.45
keys: ewe 0.45, version 0.45, 0.45 update
Released 20 November 2026 as ewe 0.45.0-beta, with Settings 0.25, ewe apps 0.1.1, Komble 0.23.1, Sync 0.17.1, Safe 0.5.1 and the Dock plugin 1.5. A crowded bar can fold: Settings → Layout → Top bar → Fold the extras tucks tray icons, plugin buttons and the tiling switch behind an arrow. The dock can show on the main display, on every display or on none (Komble → Plugins → Dock → Show the dock on). The bar's cards (System monitor, clipboard, Places, Music) look alike, and Quick settings lost its Screenshot button: the bar's camera and the Print key take screenshots. Fullscreen video no longer makes an external monitor blink, and Files, Player and Viewer fit narrow windows.

## What's new in ewe 0.44
keys: ewe 0.44, version 0.44, 0.44 update
Released 19 November 2026 as ewe 0.44.0-beta, with ewe apps 0.1 (Files, Player, Viewer), Settings 0.24, Sync 0.17, Komble 0.23 and ewe Browser 0.8.4. ewe's own Files, Player and Viewer replace Nemo, Engrampa, imv, Zathura and mpv, and the codecs for nearly every video and music format come with ewe. The install is lighter (no NVIDIA driver on Intel or AMD computers), Komble quits when you close it, and Sync uses far less memory in the background. Sync signs in with your Nextcloud name and password, `ewe-settings --page=<page>` opens a Settings page, and Default apps gained Music player, Document viewer and Archives. ewe Browser sends videos to Player.

## What's new in ewe 0.43
keys: ewe 0.43, version 0.43, 0.43 update
Released 19 November 2026 as ewe 0.43.0-beta, with Komble 0.22.1, ewe Browser 0.8.3 and nine updated plugins. A polish pass: apps that open on another workspace (Window rules) and Steam's notifications no longer pull you away, clicking a minimized app brings it back, and Super+B brings the open browser forward. Alt+F4 closes a window, Ctrl+Alt+T opens a terminal and Ctrl+Alt+Delete asks to sign out. The pointer follows Settings → Cursor in every app, the dock, the launcher, the Overview, the desktop and Places got right-click menus, and notifications show their buttons. Right-click a file to compress it, extract an archive (RAR too) or set a picture as wallpaper.

## What's new in ewe 0.42
keys: ewe 0.42, version 0.42, 0.42 update
Released 8 November 2026 as ewe 0.42.0-beta, with Settings 0.23 and Shaun 0.2.4. Chinese, Japanese and Korean text shows instead of boxes (the Source Han Sans font comes with ewe). Settings → Keyboard and mouse → Cursor sets the pointer's size and colour. Game mode does something now: Balanced quiets notifications and turns effects off, and Ultra also raises the power profile and closes ewe's background apps. It is a Quick settings tile, Settings → Power → Gaming and `ewe-game` in a terminal, and it can turn on by itself while a Steam game runs.

## What's new in ewe 0.41
keys: ewe 0.41, version 0.41, 0.41 update
Released 8 November 2026 as ewe 0.41.0-beta, with Komble 0.22, Sync 0.16.2, the System monitor 2.0.1 and VPN 1.0.3. A diet for memory: ewe tunes the computer's compressed swap, keeps the system journal under 1 GB, and switches the keyboard layout for each window far more cheaply. The System monitor no longer counts the graphics cache as used memory, and it reads less often while only the bar shows it. AppImages from Komble start faster (Chrome in half a second instead of 1.2).

## What's new in ewe 0.40
keys: ewe 0.40, version 0.40, 0.40 update, ewe 0.40.1
Released 4 November 2026 as ewe 0.40.0-beta (0.40.1 followed on 5 November), with Safe 0.5, Sync 0.16.1 and ewe Browser 0.8.2. Sharing this computer works from another network with nobody at it: the connection survives a Wi-Fi drop, the terminal reconnects by itself, and a paired computer still works after it restarts (0.40.1). Safe asks for its password once per start of the computer and no longer locks by itself, and its SSH keys ask once per start too. Wi-Fi power saving is off while connected, so connections hold.

## What's new in ewe 0.39
keys: ewe 0.39, version 0.39, 0.39 update
Released 1 November 2026 as ewe 0.39.0-beta, with Settings 0.22, Komble 0.21, Sync 0.16, Safe 0.4, ewe Browser 0.8, Cast 0.13 and the System monitor 2.0. A new look across ewe: Quick settings is one page (header, tiles, shortcuts, sliders, notifications, battery) whose pages open in place, with a Power page. Settings has four groups and Find a setting (Ctrl+F), and Komble shows one row per plugin, with a sheet for its options. Safe became the SSH agent every ssh asks (SSH → Make Safe your SSH agent), and the System monitor moved into the top bar. The apps are named ewe and a word: Settings, Sync, Safe, ewe Browser, Cast.

## What's new in ewe 0.38
keys: ewe 0.38, version 0.38, 0.38 update
Released 1 November 2026 as ewe 0.38.0-beta, with Sync 0.15.1 and ewe Browser 0.7. The network says what is true: the bar shows the connection that carries your traffic and whether there is internet, and the wired row says when a cable waits for an address or the network does not answer, with Reconnect. Share this computer (Quick settings → Sharing) lets your other ewe computers pair once with an 8-digit code, then open a terminal, reach the files and browse the web from it (ewe Browser's remote workspace). Tailscale comes with ewe, set up from the Wi-Fi page, to reach your computers from anywhere. Every computer gets compressed swap in memory (zram).
