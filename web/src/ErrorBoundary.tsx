import React from 'react';
import { AlertTriangle, RefreshCw } from 'lucide-react';

type ErrorBoundaryProps = {
  children: React.ReactNode;
  resetKey?: string | number;
  title?: string;
  description?: string;
  fullPage?: boolean;
  onReset?: () => void;
  onDismiss?: () => void;
  dismissLabel?: string;
};

type ErrorBoundaryState = {
  error: Error | null;
};

export class ErrorBoundary extends React.Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo) {
    console.error('1Question render error:', error, info.componentStack);
  }

  componentDidUpdate(prevProps: ErrorBoundaryProps) {
    if (this.state.error && prevProps.resetKey !== this.props.resetKey) {
      this.setState({ error: null });
    }
  }

  private handleRetry = () => {
    this.setState({ error: null });
    this.props.onReset?.();
  };

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    const {
      title = '当前视图暂时无法显示',
      description = '界面渲染时发生异常。你可以重试当前区域，或切换左侧导航继续使用其他功能。',
      fullPage = false,
      onDismiss,
      dismissLabel = '关闭',
    } = this.props;
    return (
      <section
        role="alert"
        className={'error-boundary-card' + (fullPage ? ' is-root' : '')}
        aria-live="assertive"
      >
        <div className="error-boundary-head">
          <AlertTriangle size={20} aria-hidden="true" />
          <h2>{title}</h2>
        </div>
        <p>{description}</p>
        {error.message && <p className="error-boundary-detail">{error.message}</p>}
        <div className="error-boundary-actions">
          <button type="button" className="primary" onClick={this.handleRetry}>
            <RefreshCw size={15} />
            重试
          </button>
          {fullPage && (
            <button type="button" className="secondary" onClick={() => window.location.reload()}>
              刷新页面
            </button>
          )}
          {onDismiss && (
            <button type="button" className="secondary" onClick={onDismiss}>
              {dismissLabel}
            </button>
          )}
        </div>
      </section>
    );
  }
}
