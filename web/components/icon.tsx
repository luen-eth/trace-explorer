const shapes = {
  search: "M20.5 20.5l-5-5 M17.5 10.5a7 7 0 1 1-14 0 7 7 0 0 1 14 0",
  down: "M6 9l6 6 6-6",
  right: "M4 12h16m-6-6 6 6-6 6",
  left: "M20 12H4m6 6-6-6 6-6",
  moon: "M20.7 14a9 9 0 0 1-10.9-11A9.2 9.2 0 1 0 20.7 14Z",
  sun: "M12 2v2m0 16v2m10-10h-2M4 12H2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0Z",
  menu: "M3 6h18M3 12h18M3 18h18",
  close: "M5 5l14 14M5 19 19 5",
  eth: "M12 2l6 10-6 3-6-3 6-10ZM6 15l6 7 6-7-6 3-6-3Z",
  metadata: "M5 3h10l4 4v14H5z M14 3v5h5M9 12h6M9 16h4",
  token: "M20 12a8 8 0 1 1-16 0 8 8 0 1 1 16 0ZM12 8l4 4-4 4-4-4z",
  trace: "M7 8v8m0-4h6a4 4 0 0 0 4-4M9.5 5.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0ZM19.5 5.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0ZM9.5 18.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Z",
  queue: "M9 6h12M9 12h12M9 18h12M3 6h1m-1 6h1m-1 6h1",
  blocks: "M12 2l9 5-9 5-9-5z M3 12l9 5 9-5M3 17l9 5 9-5",
  gas: "M3 21h12M5 21V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v17M5 10h8m0 3h2a2 2 0 0 1 2 2v2a2 2 0 0 0 4 0V9l-4-4m1 2v3h3",
  transfer: "M3 8h17l-4-4m5 12H4l4 4",
  time: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M12 7v5l3 2",
  pause: "M8 6v12M16 6v12",
  play: "M7 5l11 7-11 7z",
  copy: "M9 9h11v12H9z M5 15H3V3h11v2",
  check: "M4 12l5 5L20 6",
};

export function Icon({ name, size = 18 }: { name: keyof typeof shapes; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
      strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={shapes[name]} />
    </svg>
  );
}
