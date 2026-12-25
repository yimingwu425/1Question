export function EmptyLibraryState() {
  return (
    <section className="empty-library-state" role="region" aria-label="本地题库为空">
      <svg
        className="empty-library-cube"
        width="56"
        height="56"
        viewBox="0 0 56 56"
        aria-hidden="true"
      >
        <path
          d="M28 6 47 17 28 28 9 17Z"
          fill="var(--fold-face)"
          stroke="var(--fold-light)"
          strokeWidth="1"
        />
        <path d="M9 17 28 28v22L9 39Z" fill="var(--fold-light)" />
        <path d="M47 17 28 28v22l19-11Z" fill="var(--fold-mid)" />
        <path d="M28 28v22l7-4V24Z" fill="var(--fold-deep)" opacity="0.9" />
      </svg>
      <p className="empty-library-copy">本地题库还没有题目</p>
      <a className="primary" href="#/packs">
        前往数据包管理
      </a>
    </section>
  );
}
