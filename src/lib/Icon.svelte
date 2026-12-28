<script lang="ts">
  const paths = {
    hosts: "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
    sync: "M20 11a8 8 0 0 0-14-4L4 9 M4 4v5h5 M4 13a8 8 0 0 0 14 4l2-2 M20 20v-5h-5",
    sidebar: "M4 5h16v14H4z M10 5v14",
    pin: "M9 4h6l-1 6 4 4H6l4-4z M12 14v6",
    plus: "M12 5v14 M5 12h14",
    minimize: "M4 12h16",
    maximize: "M5 5h14v14H5z",
    restore: "M4 8h12v12H4z M8 8V4h12v12h-4",
    close: "M5 5l14 14 M19 5L5 19",
    key: "M14 4a5 5 0 0 0-5.8 7.6L3 17v4h4v-3h3l3-3a5.6 5.6 0 1 0 1-11z M16 8h.01",
    search: "M20 20l-5-5 M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0z",
    terminal: "M4 5h16v14H4z M7 9l3 3-3 3 M13 15h4",
    file: "M6 3h8l4 4v14H6z M14 3v5h4 M9 12h6 M9 16h6",
    folder: "M3 6h6l2 2h10v11H3z",
    home: "M4 11l8-7 8 7 M6 10v10h12V10",
    up: "M12 19V5 M6 11l6-6 6 6",
    snippet: "M8 7l-5 5 5 5 M16 7l5 5-5 5 M13 5l-2 14",
    forward: "M4 8h13 M13 4l4 4-4 4 M20 16H7 M11 12l-4 4 4 4",
    cloud: "M7 18a4 4 0 0 1-.6-8A6 6 0 0 1 18 9.5a4.3 4.3 0 0 1 0 8.5z",
    edit: "M4 16L16 4l4 4L8 20l-5 1z M14 6l4 4",
    arrow: "M5 12h14 M14 7l5 5-5 5",
    down: "M7 10l5 5 5-5",
    sun: "M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0z M12 2v2 M12 20v2 M2 12h2 M20 12h2 M5 5l1.5 1.5 M17.5 17.5L19 19 M5 19l1.5-1.5 M17.5 6.5L19 5",
    shield: "M12 3l8 3v6c0 4.5-3.2 7.7-8 9-4.8-1.3-8-4.5-8-9V6z M9 12l2 2 4-4",
    info: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z M12 11v5 M12 8h.01",
    moon: "M20 14A8 8 0 0 1 10 4a8.6 8.6 0 1 0 10 10z",
  };
  let { name, size = 16 }: { name: keyof typeof paths; size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
     stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={paths[name]} />
</svg>
