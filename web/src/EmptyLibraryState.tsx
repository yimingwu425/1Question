import { ArrowRight, PackagePlus } from 'lucide-react';

export function EmptyLibraryState({
  title = '本地题库还没有题目',
  description = '请前往「数据包管理」拖入 .1qpack 数据包，或扫描从 1Paper 导出的 QP / MS 原卷文件夹，即可开始查看考纲分布、挑题与智能组卷。',
}: {
  title?: string;
  description?: string;
}) {
  return (
    <section className="empty-library-state" aria-label="本地题库为空">
      <div className="empty-library-icon" aria-hidden="true">
        <PackagePlus size={24} />
      </div>
      <h2>{title}</h2>
      <p>{description}</p>
      <div className="empty-library-actions">
        <a className="primary" href="#/packs">
          前往数据包管理
          <ArrowRight size={16} />
        </a>
      </div>
    </section>
  );
}
