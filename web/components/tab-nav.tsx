import Link from "next/link";

export interface TabDefinition {
  href: string;
  label: string;
  active: boolean;
  count?: number | null;
}

/**
 * Tabs are links with a `?tab=` query parameter, not client-side state, so each
 * tab is bookmarkable and server-rendered.
 */
export function TabNav({
  tabs,
  label,
}: {
  tabs: TabDefinition[];
  label: string;
}) {
  return (
    <nav className="tabs" aria-label={label}>
      <ul className="tab-list">
        {tabs.map((tab) => (
          <li key={tab.href}>
            <Link
              href={tab.href}
              prefetch={false}
              className={tab.active ? "tab tab-active" : "tab"}
              aria-current={tab.active ? "page" : undefined}
            >
              {tab.label}
              {typeof tab.count === "number" ? (
                <span className="tab-count">{tab.count.toLocaleString("en-US")}</span>
              ) : null}
            </Link>
          </li>
        ))}
      </ul>
    </nav>
  );
}
