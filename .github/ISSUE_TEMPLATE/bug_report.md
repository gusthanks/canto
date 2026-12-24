---
name: Bug report
about: Create a report to help us improve
title: ''
labels: bug
assignees: ''

---

**Describe the bug**
A clear and concise description of what the bug is.

**To Reproduce**
Steps to reproduce the behavior:
1. Go to '...'
2. Click on '....'
3. Scroll down to '....'
4. See error

**Screenshots**
If applicable, add screenshots to help explain your problem.

**General information:**
 - Distribution:
 - Installation method [e.g. Flatpak, built from source]:
 - Canto Version:
 - Arch [e.g. x86_64, aarch64]:
 - Desktop [e.g. GNOME, KDE]:
 - Display server [e.g. wayland, x11]:
 - Device used [e.g. desktop, phone]:

**Logs:**
Canto keeps its log in a file, not in the system journal:
- Flatpak: `~/.var/app/io.github.gusthanks.Canto/.local/state/canto/canto.log`
- built from source or installed from a package: `~/.local/state/canto/canto.log`

The session before it is `canto.prev.log` in the same folder. Opening Canto again starts the file over, so after a crash copy it before you reopen the app. Please paste the relevant part below. It can name what you played or searched for: cut what you would rather not post.
<details><summary>Log output</summary>

```
(paste logs here)
```

</details>

**Additional context**
Add any other context about the problem here.
