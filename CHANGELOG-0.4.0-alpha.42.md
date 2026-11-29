# 0.4.0-alpha.42

- Settings is a centred modal dialog (new `gui/settings.rs`) instead of a floating window that covered the log toolbar: closes with ✕, Esc or a click outside; paths stay on one line (full path on hover).
- The "Claude Science log" view no longer lists the launcher's own lines (its name and config path contain "Claude Science").
- GUI smoke test also opens and closes Settings.
