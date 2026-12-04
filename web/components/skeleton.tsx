/**
 * Suspense fallbacks. They are deliberately neutral: no numbers, no fake rows
 * with data, only a shape hint that something is loading.
 */
export function TableSkeleton({
  rows = 8,
  columns = 5,
  label = "Loading rows",
}: {
  rows?: number;
  columns?: number;
  label?: string;
}) {
  return (
    <div className="skeleton" role="status" aria-live="polite" aria-busy="true">
      <span className="visually-hidden">{label}…</span>
      <div className="skeleton-table" aria-hidden="true">
        {Array.from({ length: rows }, (_, rowIndex) => (
          <div className="skeleton-row" key={rowIndex}>
            {Array.from({ length: columns }, (_, columnIndex) => (
              <span
                className={columnIndex === 0 ? "skeleton-cell skeleton-cell-wide" : "skeleton-cell"}
                key={columnIndex}
              />
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

export function StatsSkeleton({ cards = 4 }: { cards?: number }) {
  return (
    <div className="skeleton" role="status" aria-live="polite" aria-busy="true">
      <span className="visually-hidden">Loading summary…</span>
      <div className="stat-grid" aria-hidden="true">
        {Array.from({ length: cards }, (_, index) => (
          <div className="stat-card skeleton-card" key={index}>
            <span className="skeleton-cell" />
            <span className="skeleton-cell skeleton-cell-wide" />
          </div>
        ))}
      </div>
    </div>
  );
}

export function DetailSkeleton({ rows = 6 }: { rows?: number }) {
  return (
    <div className="skeleton" role="status" aria-live="polite" aria-busy="true">
      <span className="visually-hidden">Loading details…</span>
      <div className="field-list" aria-hidden="true">
        {Array.from({ length: rows }, (_, index) => (
          <div className="field" key={index}>
            <span className="skeleton-cell" />
            <span className="skeleton-cell skeleton-cell-wide" />
          </div>
        ))}
      </div>
    </div>
  );
}
