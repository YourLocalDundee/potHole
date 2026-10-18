// next/dynamic for the phone build: the app has no server rendering, so React.lazy does the job.
import { lazy, Suspense, type ComponentType, type ReactNode } from "react";

interface Options { ssr?: boolean; loading?: () => ReactNode }

export default function dynamic<P extends object>(
  load: () => Promise<{ default: ComponentType<P> } | ComponentType<P>>,
  options: Options = {},
): ComponentType<P> {
  const Lazy = lazy(async () => {
    const m = await load();
    return "default" in m ? (m as { default: ComponentType<P> }) : { default: m as ComponentType<P> };
  });
  return function Dynamic(props: P) {
    return (
      <Suspense fallback={options.loading ? options.loading() : null}>
        <Lazy {...props} />
      </Suspense>
    );
  };
}
