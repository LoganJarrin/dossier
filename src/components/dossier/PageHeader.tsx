import type { ReactNode } from "react";

interface PageHeaderProps {
  /** Text, or a control such as an inline title editor. */
  title: ReactNode;
  description?: string;
  actions?: ReactNode;
}

/** "Overview · Real-time …" header from the ZeroLeaks reference. */
export function PageHeader({ title, description, actions }: PageHeaderProps) {
  return (
    <header className="flex items-center gap-3 border-b px-6 py-3.5">
      <h1 className="min-w-0 text-[15px] font-medium">{title}</h1>
      {description && (
        <p className="truncate text-[13px] text-muted-foreground">
          <span className="mr-2 text-faint">·</span>
          {description}
        </p>
      )}
      <div className="ml-auto flex items-center gap-2">{actions}</div>
    </header>
  );
}
