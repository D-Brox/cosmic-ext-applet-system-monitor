# Configuring the applet

You can configure the applet editing the files in `~/.config/cosmic/dev.DBrox.CosmicSystemMonitor/v2/`.

The main configuration is divided in 3 files:

- [Components](./Components.md): controls what resource monitors are displayed and how they are viewed
- [Sampling](./Sampling.md): controls the speed of the sampling and how many samples are stored for each of the resources monitored
- [Layout](./Layout.md): controls the padding and spacing of the components

These popup-related files are also available:

- `tooltip_enabled` (`true`/`false`): show tooltips when hovering the in-panel charts
- `popup_expanded` (list, e.g. `["cpu", "gpu0"]`): popup sections that are open. Keys: `cpu`, `mem`, `disk`, `net`, the gpus `gpu{n}`, plus `disk-mounted` and `disk-others` for the drive lists.

Clicking the applet toggles the popup with charts, the current values and a color legend for CPU, memory, disk, network, and every GPU.
With an empty `components` list the applet shows an icon to toggle the popup.
