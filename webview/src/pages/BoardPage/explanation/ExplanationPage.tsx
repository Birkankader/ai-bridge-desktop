import { Suspense, lazy, type ComponentProps } from 'react';

const ExplanationView = lazy(() => import('./ExplanationView').then(module => ({ default: module.ExplanationView })));

/** The explanation of a pull request. Its code and its texts are loaded when somebody opens one. */
export function ExplanationPage(props: ComponentProps<typeof ExplanationView>) {
  return <Suspense fallback={null}><ExplanationView {...props} /></Suspense>;
}
