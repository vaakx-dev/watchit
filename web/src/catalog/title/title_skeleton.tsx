export function TitleSkeleton() {
  return <section className="title-head" role="status" aria-label="Loading title">
    <div className="title-backdrop skeleton-block" aria-hidden="true" />
    <div className="title-body" aria-hidden="true">
      <div className="skeleton-heading"><span className="skeleton-line" /></div>
      <span className="skeleton-line skeleton-metadata" />
      <div className="title-buttons"><span className="skeleton-block skeleton-button" /><span className="skeleton-block skeleton-button" /></div>
      <div className="skeleton-synopsis"><span className="skeleton-line" /><span className="skeleton-line" /></div>
    </div>
  </section>;
}
